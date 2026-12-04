(function () {
const tauriInvoke = window.__TAURI__?.core?.invoke;
const $ = (id) => document.getElementById(id);
let sourcePath = null;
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

function setBusy(next) {
  busy = next;
  for (const id of ["source", "pages", "open", "browse-source"]) {
    if ($(id)) $(id).disabled = next;
  }
}

function describeFile() {
  const file = $("source").files[0];
  $("kind").textContent = file ? file.name : "";
  setStatus("");
}

async function pickSource() {
  const path = await tauriInvoke("pick_source");
  if (!path) return;
  sourcePath = path;
  $("source-path").textContent = path;
  $("kind").textContent = "";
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

  setBusy(true);
  setStatus("Opening… detection can take a while");
  try {
    const query = tauriInvoke
      ? new URLSearchParams({ path: sourcePath, pages: value("pages") })
      : new URLSearchParams({ name: payload.body.name, pages: value("pages") });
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
$("open").onclick = () => openEditor().catch(report);

})();
