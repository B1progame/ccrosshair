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

/* Which dot of the title bar each screen belongs to. */
const INSTALL_STEPS = { names: ["License", "Options", "Install", "Finish"], at: { license: 0, options: 1, progress: 2, done: 3 } };
const REMOVE_STEPS = { names: ["Confirm", "Remove", "Finish"], at: { confirm: 0, progress: 1, done: 2 } };

function markSteps(name) {
  const set = info?.uninstall ? REMOVE_STEPS : INSTALL_STEPS;
  const now = set.at[name] ?? -1;
  if ($("steps").children.length !== set.names.length) {
    $("steps").replaceChildren(...set.names.map((text) => Object.assign(document.createElement("li"), { textContent: text })));
  }
  [...$("steps").children].forEach((item, i) => {
    item.className = i === now ? "now" : i < now ? "past" : "";
    if (i === now) item.setAttribute("aria-current", "step");
    else item.removeAttribute("aria-current");
  });
  $("steps").hidden = name === "welcome" || name === "error";
}

function show(name) {
  current = name;
  for (const screen of document.querySelectorAll(".screen")) {
    const on = screen.dataset.screen === name;
    screen.classList.toggle("on", on);
    screen.inert = !on;
  }
  $("x").hidden = name === "progress";
  markSteps(name);
  requestAnimationFrame(() => document.querySelector(`[data-screen="${name}"] h1`)?.focus({ preventScroll: true }));
}

/* The license file is hard wrapped; rebuild paragraphs and headings without changing any words. */
function renderLicense(text) {
  const blocks = text.replace(/\r/g, "").split(/\n\s*\n/).map((b) => b.trim()).filter(Boolean);
  $("legal").replaceChildren(...blocks.map((block, i) => {
    const heading = i > 0 && /^\d+\.\s/.test(block) && !block.includes("\n");
    const element = document.createElement(i === 0 ? "h2" : heading ? "h3" : "p");
    element.textContent = i === 0 ? block : block.replace(/\n/g, " ");
    return element;
  }));
}

function readProgress() {
  const box = $("legal");
  const room = box.scrollHeight - box.clientHeight;
  $("readMeter").style.transform = `scaleX(${room > 0 ? Math.min(1, box.scrollTop / room) : 1})`;
}

window.setProgress = (percent, label) => {
  for (const ring of document.querySelectorAll(".fill")) ring.style.strokeDashoffset = 100 - percent;
  $("gauge").setAttribute("aria-valuenow", percent);
  $("percent").textContent = percent;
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
  if (!$("accept").checked) return show("license");
  if (!(await dirOk())) return;
  run("install", { choice: { dir: $("dir").value, desktop: $("desktop").checked, autostart: $("autostart").checked } });
}

$("start").onclick = () => { show("license"); readProgress(); };
$("licenseBack").onclick = () => show("welcome");
$("accept").onchange = () => { $("licenseNext").disabled = !$("accept").checked; };
$("licenseNext").onclick = () => { if ($("accept").checked) show("options"); };
$("legal").addEventListener("scroll", readProgress, { passive: true });
$("back").onclick = () => show("license");
$("install").onclick = startInstall;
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
  if (current === "options") show("license");
  else if (current === "license") show("welcome");
});
addEventListener("contextmenu", (event) => { if (event.target.tagName !== "INPUT") event.preventDefault(); });

invoke("info").then((result) => {
  info = result;
  $("sandbox").hidden = !info.sandbox;
  $("dir").value = info.dir;
  $("where").textContent = info.dir;
  $("desktop").checked = info.desktop;
  $("autostart").checked = info.autostart;
  renderLicense(info.license);
  $("version").textContent = $("removeVersion").textContent = `Version ${info.version}`;
  $("doneByline").textContent = `Version ${info.version} by B1progame (Benji)`;
  if (info.upgrade && !info.uninstall) {
    $("lead").textContent = "Update your install. Profiles and settings stay as they are.";
    $("startText").textContent = "Start update";
    $("install").textContent = "Update";
  }
  if (info.uninstall) {
    document.body.classList.add("removing");
    $("brand").textContent = "Remove Crosshair Overlay";
    $("retry").hidden = Boolean(info.error);
    if (info.error) return fail(info.error);
    return show("confirm");
  }
  show("welcome");
}).catch(fail);
