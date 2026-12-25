#![windows_subsystem = "windows"]

use ccdeploy::{
    args::{self, Args},
    setup::{Env, Options, LICENSE, VERSION},
};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

struct App {
    env: Env,
    args: Args,
    busy: AtomicBool,
    installed: Mutex<Option<PathBuf>>,
    removed: Mutex<Option<PathBuf>>,
}

#[derive(Serialize)]
struct Info {
    uninstall: bool,
    upgrade: bool,
    version: &'static str,
    dir: String,
    desktop: bool,
    autostart: bool,
    license: &'static str,
    sandbox: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Choice {
    dir: String,
    desktop: bool,
    autostart: bool,
}

#[tauri::command]
fn info(app: State<'_, Arc<App>>) -> Info {
    let env = &app.env;
    let (dir, error) = if app.args.uninstall {
        match env.uninstall_dir() {
            Ok(d) => (d, None),
            Err(e) => (PathBuf::new(), Some(e)),
        }
    } else {
        (app.args.dir.as_ref().map(PathBuf::from).unwrap_or_else(|| env.suggested_dir()), None)
    };
    let upgrade = dir.join("CrosshairOverlay.exe").is_file();
    Info {
        uninstall: app.args.uninstall,
        upgrade,
        version: VERSION,
        dir: dir.display().to_string(),
        desktop: env.has_desktop_shortcut(),
        autostart: env.has_autostart(),
        license: LICENSE,
        sandbox: env.sandbox.is_some(),
        error,
    }
}

#[tauri::command]
fn check_dir(app: State<'_, Arc<App>>, dir: String) -> Result<(), String> {
    app.env.check_dir(&dir).map(|_| ())
}

fn reporter(window: WebviewWindow) -> impl FnMut(u8, &str) {
    move |percent, label| {
        let label = serde_json::to_string(label).unwrap_or_default();
        let _ = window.eval(format!("window.setProgress?.({percent}, {label})"));
        // The work takes milliseconds; a short pause keeps each step readable.
        std::thread::sleep(std::time::Duration::from_millis(220));
    }
}

/// Runs one install or uninstall off the UI thread, never two at once.
async fn exclusive(app: Arc<App>, job: impl FnOnce(&App) -> Result<(), String> + Send + 'static) -> Result<(), String> {
    if app.busy.swap(true, Ordering::SeqCst) {
        return Err("Already working.".into());
    }
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || job(&worker)).await;
    app.busy.store(false, Ordering::SeqCst);
    let result = result.map_err(|e| e.to_string())?;
    if let Err(e) = &result {
        app.env.log(&format!("failed: {e}"));
    }
    result
}

#[tauri::command]
async fn install(app: State<'_, Arc<App>>, window: WebviewWindow, choice: Choice) -> Result<(), String> {
    exclusive(app.inner().clone(), move |app| {
        if app.args.uninstall {
            return Err("Not available while uninstalling.".into());
        }
        let options = Options { dir: choice.dir, desktop: choice.desktop, autostart: Some(choice.autostart) };
        let dir = app.env.install(&options, &mut reporter(window))?;
        *app.installed.lock().unwrap() = Some(dir);
        Ok(())
    })
    .await
}

#[tauri::command]
async fn uninstall(app: State<'_, Arc<App>>, window: WebviewWindow) -> Result<(), String> {
    exclusive(app.inner().clone(), move |app| {
        if !app.args.uninstall {
            return Err("Not available while installing.".into());
        }
        let dir = app.env.uninstall_dir()?;
        app.env.uninstall(&mut reporter(window))?;
        *app.removed.lock().unwrap() = Some(dir);
        Ok(())
    })
    .await
}

#[tauri::command]
fn finish(app: State<'_, Arc<App>>, window: WebviewWindow, launch: bool) {
    if launch {
        if let Some(dir) = app.installed.lock().unwrap().as_ref() {
            app.env.launch(dir);
        }
    }
    let _ = window.close();
}

#[tauri::command]
fn drag(window: WebviewWindow) {
    let _ = window.start_dragging();
}

#[tauri::command]
fn minimize(window: WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
fn close(app: State<'_, Arc<App>>, window: WebviewWindow) {
    if !app.busy.load(Ordering::SeqCst) {
        let _ = window.close();
    }
}

fn run_silent(env: &Env, args: &Args) -> Result<(), String> {
    let mut log = |percent: u8, label: &str| env.log(&format!("{percent:3}% {label}"));
    if args.uninstall {
        let dir = env.uninstall_dir()?;
        env.uninstall(&mut log)?;
        env.finish_uninstall(&dir);
    } else {
        let dir = match &args.dir {
            Some(d) => d.clone(),
            None => env.suggested_dir().display().to_string(),
        };
        // An update keeps the shortcut and autostart choices the user already has.
        let options = Options { dir, desktop: env.has_desktop_shortcut(), autostart: None };
        let target = std::path::PathBuf::from(&options.dir);
        env.install(&options, &mut log)?;
        if args.relaunch {
            env.launch(&target);
        }
    }
    Ok(())
}

fn main() {
    let args = args::parse(std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()));
    let env = match Env::detect(&args) {
        Ok(env) => env,
        Err(_) => std::process::exit(1),
    };
    if args.silent {
        let code = match run_silent(&env, &args) {
            Ok(()) => 0,
            Err(e) => {
                env.log(&format!("failed: {e}"));
                1
            }
        };
        std::process::exit(code);
    }

    let webview_data = env
        .sandbox
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("CrosshairOverlaySetup-webview");
    let state = Arc::new(App {
        env,
        args,
        busy: AtomicBool::new(false),
        installed: Mutex::new(None),
        removed: Mutex::new(None),
    });
    let on_exit = state.clone();
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![info, check_dir, install, uninstall, finish, drag, minimize, close])
        .setup(move |app| {
            let title = if app.state::<Arc<App>>().args.uninstall { "Remove Crosshair Overlay" } else { "Crosshair Overlay Setup" };
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title(title)
                .inner_size(760.0, 520.0)
                .resizable(false)
                .maximizable(false)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .center()
                .data_directory(webview_data)
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("could not start the setup window")
        .run(move |_, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(dir) = on_exit.removed.lock().unwrap().take() {
                    on_exit.env.finish_uninstall(&dir);
                }
            }
        });
}
