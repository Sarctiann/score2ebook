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

function relativeTime(seconds) {
  if (!seconds) return "";
  const delta = Math.max(0, Math.floor(Date.now() / 1000) - seconds);
  if (delta < 60) return "just now";
  if (delta < 3600) return `${Math.floor(delta / 60)} min ago`;
  if (delta < 86400) return `${Math.floor(delta / 3600)} h ago`;
  if (delta < 86400 * 30) return `${Math.floor(delta / 86400)} d ago`;
  return `${Math.floor(delta / (86400 * 30))} mo ago`;
}

async function loadRecents() {
  try {
    const response = await fetch("/api/recent");
    const entries = response.ok ? await response.json() : [];
    const list = $("recent-list");
    list.innerHTML = "";
    for (const entry of entries) {
      const item = document.createElement("li");
      const open = document.createElement("button");
      open.type = "button";
      open.className = "recent-open" + (entry.exists ? "" : " missing");
      open.title = entry.path;
      const name = document.createElement("span");
      name.className = "recent-name";
      name.textContent = entry.name;
      const age = document.createElement("span");
      age.className = "recent-age";
      age.textContent = relativeTime(entry.opened_at);
      const dir = document.createElement("span");
      dir.className = "recent-dir";
      dir.textContent = entry.dir;
      open.append(name, age, dir);
      open.onclick = () => openRecent(entry.path);
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "recent-remove";
      remove.title = "Remove from recent";
      remove.textContent = "×";
      remove.onclick = async (event) => {
        event.stopPropagation();
        await fetch(`/api/recent/remove?${new URLSearchParams({ path: entry.path })}`, {
          method: "POST",
        });
        loadRecents();
      };
      item.append(open, remove);
      list.append(item);
    }
    $("recent-field").hidden = entries.length === 0;
  } catch (error) {
    $("recent-field").hidden = true;
  }
}

async function openRecent(path) {
  if (busy) return;
  setBusy(true);
  setStatus("Opening… detection can take a while");
  try {
    const response = await fetch(
      `/api/open-path?${new URLSearchParams({ path, pages: "" })}`,
      { method: "POST" }
    );
    if (!response.ok) {
      throw new Error((await response.text()) || response.statusText);
    }
    const data = await response.json();
    window.location.href = data.url;
  } catch (error) {
    setBusy(false);
    report(error);
    loadRecents();
  }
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
  // The previous editor page may have left unsaved changes behind; the start
  // screen never has any, so the window close stays unguarded here.
  tauriInvoke("set_dirty", { dirty: false }).catch(() => {});
  $("file-row").hidden = true;
  $("native-row").hidden = false;
  $("browse-source").onclick = () => pickSource().catch(report);
} else {
  $("source").onchange = describeFile;
}
applyKind();
loadRecents();
$("open").onclick = () => openEditor().catch(report);

})();
