(function () {
const tauriInvoke = window.__TAURI__?.core?.invoke;
const $ = (id) => document.getElementById(id);
let sourcePath = null;
let bundle = false;
let busy = false;

function value(id) {
  return $(id).value.trim();
}

function setStatus(message, error = false) {
  $("status").textContent = message;
  $("status").classList.toggle("error", error);
}

function report(error) {
  setStatus(String(error), true);
}

function applyKind() {
  const disabled = busy || bundle;
  $("pages-from").disabled = disabled;
  $("pages-to").disabled = disabled;
  $("pages-note").textContent = bundle
    ? "The bundle carries its own pages."
    : "Leave both empty for the whole document.";
}

function setBusy(next) {
  busy = next;
  for (const id of ["source", "open", "browse-source"]) {
    if ($(id)) $(id).disabled = next;
  }
  applyKind();
}

function pageRange() {
  const from = value("pages-from");
  const to = value("pages-to");
  if (!from && !to) return "";
  for (const [name, value] of [["From", from], ["To", to]]) {
    if (value && !/^[1-9]\d*$/.test(value)) {
      throw new Error(`${name} must be a positive page number.`);
    }
  }
  if (from && to && Number(from) > Number(to)) {
    throw new Error("From must not be greater than To.");
  }
  if (from && to) return `${from}-${to}`;
  if (from) return `${from}-`;
  return `1-${to}`;
}

function describeSource(name) {
  bundle = name.toLowerCase().endsWith(".s2e");
  if (bundle) {
    $("pages-from").value = "";
    $("pages-to").value = "";
  }
  applyKind();
}

function describeFile() {
  const file = $("source").files[0];
  $("kind").textContent = file ? file.name : "";
  describeSource(file ? file.name : "");
  setStatus("");
}

async function pickSource() {
  const path = await tauriInvoke("pick_source");
  if (!path) return;
  sourcePath = path;
  $("source-path").textContent = path;
  $("kind").textContent = "";
  describeSource(path);
  setStatus("");
}

async function openEditor() {
  if (busy) return;

  const payload = tauriInvoke && sourcePath
    ? { url: "/api/open-path", method: "POST", body: undefined }
    : { url: "/api/open", method: "POST", body: $("source").files[0] };
  if (tauriInvoke && !sourcePath) {
    setStatus("Choose a document or project.", true);
    return;
  }
  if (!tauriInvoke && !payload.body) {
    setStatus("Choose a document or project.", true);
    return;
  }

  let pages = "";
  try {
    pages = bundle ? "" : pageRange();
  } catch (error) {
    report(error);
    return;
  }

  setBusy(true);
  setStatus("Opening… detection can take a while");
  try {
    const query = tauriInvoke
      ? new URLSearchParams({ path: sourcePath, pages })
      : new URLSearchParams({ name: payload.body.name, pages });
    const response = await fetch(`${payload.url}?${query}`, {
      method: payload.method,
      body: payload.body,
    });
    if (!response.ok) {
      throw new Error((await response.text()) || response.statusText);
    }
    const data = await response.json();
    window.location.href = data.url;
  } catch (error) {
    setBusy(false);
    report(error);
  }
}

if (tauriInvoke) {
  $("file-row").hidden = true;
  $("native-row").hidden = false;
  $("browse-source").onclick = () => pickSource().catch(report);
} else {
  $("source").onchange = describeFile;
}
applyKind();
$("open").onclick = () => openEditor().catch(report);

})();
