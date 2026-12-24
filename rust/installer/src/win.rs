//! Thin wrappers over the Win32 calls: known folders, shortcuts, processes.
use crate::rules;
use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    core::{Interface, GUID, HSTRING, PWSTR},
    Win32::{
        Foundation::CloseHandle,
        System::{
            Com::*,
            Diagnostics::ToolHelp::*,
            Threading::*,
        },
        UI::Shell::*,
    },
};

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
        CoTaskMemFree(Some(raw.0 as *const _));
        Some(path)
    }
}

pub fn local_app_data() -> Option<PathBuf> {
    known(&FOLDERID_LocalAppData)
}
pub fn programs_menu() -> Option<PathBuf> {
    known(&FOLDERID_Programs)
}
pub fn desktop() -> Option<PathBuf> {
    known(&FOLDERID_Desktop)
}

fn wide(path: &Path) -> HSTRING {
    HSTRING::from(path.as_os_str())
}

/// Runs `f` with COM initialised on the current thread.
fn with_com<T>(f: impl FnOnce() -> windows::core::Result<T>) -> windows::core::Result<T> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = f();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

pub fn create_shortcut(link: &Path, target: &Path, arguments: &str) -> Result<(), String> {
    with_com(|| unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.SetPath(&wide(target))?;
        shell.SetArguments(&HSTRING::from(arguments))?;
        if let Some(dir) = target.parent() {
            shell.SetWorkingDirectory(&wide(dir))?;
        }
        shell.cast::<IPersistFile>()?.Save(&wide(link), true)
    })
    .map_err(|e| format!("Cannot create the shortcut {}: {e}", link.display()))
}

pub fn shortcut_target(link: &Path) -> Option<PathBuf> {
    if !link.is_file() {
        return None;
    }
    with_com(|| unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.cast::<IPersistFile>()?.Load(&wide(link), STGM_READ)?;
        let mut buffer = [0u16; 1024];
        shell.GetPath(&mut buffer, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Ok(PathBuf::from(OsString::from_wide(&buffer[..len])))
    })
    .ok()
}

/// Terminates processes running exactly this executable, and no others.
pub fn close_processes(exe: &Path) -> Result<u32, String> {
    let Some(name) = exe.file_name() else { return Ok(0) };
    let name: Vec<u16> = name.encode_wide().collect();
    let name = OsString::from_wide(&name).to_string_lossy().to_lowercase();
    // Resolves short names and links so both sides compare in the same form.
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let wanted = real(exe);
    let mut closed = 0;
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|e| e.to_string())?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let found = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            if found == name && entry.th32ProcessID != std::process::id() {
                let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;
                if let Ok(process) = OpenProcess(access, false, entry.th32ProcessID) {
                    let mut buffer = [0u16; 1024];
                    let mut size = buffer.len() as u32;
                    let path = PWSTR(buffer.as_mut_ptr());
                    if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path, &mut size).is_ok() {
                        let image = PathBuf::from(OsString::from_wide(&buffer[..size as usize]));
                        if rules::same_path(&real(&image), &wanted) && TerminateProcess(process, 0).is_ok() {
                            WaitForSingleObject(process, 5000);
                            closed += 1;
                        }
                    }
                    let _ = CloseHandle(process);
                }
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    Ok(closed)
}
