const invoke = window.__TAURI__?.core?.invoke;
const $ = (id) => document.getElementById(id);
let previous = { project: "", output: "" };
let busy = false;

function value(id) {
  return $(id).value.trim();
}

function setStatus(message, error = false) {
  $("status").textContent = message;
  $("status").classList.toggle("error", error);
}

function setBusy(next) {
  busy = next;
  for (const id of [
    "source",
    "pages",
    "project",
    "output",
    "browse-source",
    "browse-project",
    "browse-output",
    "open",
  ]) {
    $(id).disabled = next;
  }
  if (!next) applyKind();
}

let lastSuggestions = null;

function applyKind() {
  const bundle = lastSuggestions?.kind === "bundle";
  const exists = Boolean(lastSuggestions?.project_exists);
  $("pages").disabled = busy || bundle || exists;
  $("project").disabled = busy || bundle;
  $("browse-project").disabled = busy || bundle;
  $("pages-note").textContent = bundle
    ? "The bundle carries its own project and pages."
    : exists
      ? "The project already exists; it decides the pages."
      : "Used only when the project is new.";
}

async function describe() {
  const source = value("source");
  lastSuggestions = null;
  if (!source) {
    setStatus("");
    $("kind").textContent = "";
    applyKind();
    return;
  }
  try {
    const suggestions = await invoke("describe_source", { source });
    lastSuggestions = suggestions;
    if (suggestions.kind === "bundle") $("pages").value = "";
    $("kind").textContent =
      suggestions.kind === "bundle"
        ? "Bundle"
        : `${suggestions.pages} pages`;
    if (!value("project") || value("project") === previous.project) {
      $("project").value = suggestions.project || "";
    }
    if (!value("output") || value("output") === previous.output) {
      $("output").value = suggestions.output || "";
    }
    previous = {
      project: suggestions.project || "",
      output: suggestions.output || "",
    };
    setStatus("");
    applyKind();
  } catch (error) {
    $("kind").textContent = "";
    setStatus(String(error), true);
    applyKind();
  }
}

async function pickSource() {
  const path = await invoke("pick_source");
  if (!path) return;
  $("source").value = path;
  previous = { project: "", output: "" };
  await describe();
}

async function pickProject() {
  const path = await invoke("pick_project", {
    default: value("project") || null,
  });
  if (path) $("project").value = path;
}

async function pickOutput() {
  const path = await invoke("pick_output", {
    default: value("output") || null,
  });
  if (path) $("output").value = path;
}

async function openEditor() {
  if (busy) return;
  const source = value("source");
  const output = value("output");
  if (!source) {
    setStatus("Choose a source.", true);
    return;
  }
  if (!output) {
    setStatus("Choose an output.", true);
    return;
  }

  setBusy(true);
  setStatus("Opening… detection can take a while");
  try {
    await invoke("open_session", {
      request: {
        source,
        pages: $("pages").disabled ? null : value("pages") || null,
        project: value("project") || null,
        output,
      },
    });
  } catch (error) {
    setBusy(false);
    setStatus(String(error), true);
  }
}

async function boot() {
  if (!invoke) {
    setStatus("This page must run inside s2eUI.", true);
    return;
  }
  $("browse-source").onclick = () => pickSource().catch(report);
  $("browse-project").onclick = () => pickProject().catch(report);
  $("browse-output").onclick = () => pickOutput().catch(report);
  $("open").onclick = () => openEditor().catch(report);
  $("source").onchange = () => describe().catch(report);

  try {
    const state = await invoke("initial_state");
    if (state.source) {
      $("source").value = state.source;
      await describe();
    } else {
      applyKind();
    }
  } catch (error) {
    report(error);
  }
}

function report(error) {
  setStatus(String(error), true);
}

boot();
