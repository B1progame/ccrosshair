"use strict";
const $ = (id) => document.getElementById(id);
// Outside Tauri (opened in a browser) a stand-in makes the screens clickable.
const invoke = window.__TAURI__?.core.invoke ?? (async (command) => {
  if (command === "info") {
    return { uninstall: location.hash === "#uninstall", upgrade: false, version: "2.0.0", dir: "C:\\Example\\Crosshair Overlay",
      desktop: false, autostart: false, license: "License text", sandbox: true, error: null };
  }
  if (command === "install" || command === "uninstall") {
    for (const p of [20, 50, 80, 100]) { await new Promise((r) => setTimeout(r, 400)); window.setProgress(p, "Preview"); }
  }
});

let info;
let current = "welcome";

function show(name) {
  current = name;
  for (const screen of document.querySelectorAll(".screen")) {
    const on = screen.dataset.screen === name;
    screen.classList.toggle("on", on);
    screen.inert = !on;
  }
  $("x").hidden = name === "progress";
  requestAnimationFrame(() => document.querySelector(`[data-screen="${name}"] h1`)?.focus({ preventScroll: true }));
}

window.setProgress = (percent, label) => {
  $("ring").style.strokeDashoffset = 100 - percent;
  $("gauge").setAttribute("aria-valuenow", percent);
  $("step").textContent = label;
};

function fail(message) {
  $("errorText").textContent = String(message);
  show("error");
}

async function dirOk() {
  try {
    await invoke("check_dir", { dir: $("dir").value });
    $("dirError").textContent = "";
    $("dir").removeAttribute("aria-invalid");
    return true;
  } catch (error) {
    $("dirError").textContent = String(error);
    $("dir").setAttribute("aria-invalid", "true");
    show("options");
    return false;
  }
}

async function run(command, args) {
  $("working").textContent = command === "install" ? "Installing" : "Removing";
  window.setProgress(0, "Starting");
  show("progress");
  const started = performance.now();
  try {
    await invoke(command, args);
  } catch (error) {
    return fail(error);
  }
  // Let the ring finish before moving on.
  await new Promise((r) => setTimeout(r, Math.max(550, 1200 - (performance.now() - started))));
  const removed = command === "uninstall";
  $("doneTitle").textContent = removed ? "Removed" : "Ready to go";
  $("doneText").textContent = removed
    ? "Crosshair Overlay has been removed. Your settings were kept."
    : "Crosshair Overlay is installed. You can find it in the Start menu.";
  $("launchRow").hidden = removed;
  $("finish").textContent = removed ? "Close" : "Finish";
  show("done");
}

async function startInstall() {
  if (!(await dirOk())) return;
  run("install", { choice: { dir: $("dir").value, desktop: $("desktop").checked, autostart: $("autostart").checked } });
}

$("install").onclick = startInstall;
$("install2").onclick = startInstall;
$("options").onclick = () => show("options");
$("back").onclick = async () => { if (await dirOk()) show("welcome"); };
$("license").onclick = () => show("license");
$("licenseBack").onclick = () => show("options");
$("dir").onchange = dirOk;
$("remove").onclick = () => run("uninstall");
$("finish").onclick = () => invoke("finish", { launch: !info.uninstall && $("launch").checked });
for (const id of ["x", "keep", "errorClose"]) $(id).onclick = () => invoke("close");
$("min").onclick = () => invoke("minimize");
$("retry").onclick = () => show(info.uninstall ? "confirm" : "options");
$("bar").addEventListener("mousedown", (event) => {
  if (event.button === 0 && !event.target.closest("button")) invoke("drag");
});
addEventListener("keydown", (event) => {
  if (event.key !== "Escape") return;
  if (current === "license") show("options");
  else if (current === "options") show("welcome");
});
addEventListener("contextmenu", (event) => { if (event.target.tagName !== "INPUT") event.preventDefault(); });

invoke("info").then((result) => {
  info = result;
  $("sandbox").hidden = !info.sandbox;
  $("dir").value = info.dir;
  $("where").textContent = info.dir;
  $("desktop").checked = info.desktop;
  $("autostart").checked = info.autostart;
  $("legal").textContent = info.license;
  $("meta").textContent = `Version ${info.version}. Installs for your account only, no administrator needed.`;
  if (info.upgrade && !info.uninstall) {
    $("lead").textContent = "Update your install. Profiles and settings stay as they are.";
    $("install").textContent = $("install2").textContent = "Update";
  }
  if (info.uninstall) {
    $("brand").textContent = "Remove Crosshair Overlay";
    $("retry").hidden = Boolean(info.error);
    if (info.error) return fail(info.error);
    return show("confirm");
  }
  show("welcome");
}).catch(fail);
