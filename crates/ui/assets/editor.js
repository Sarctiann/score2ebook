const state = {
  meta: null,
  page: null,
  current: null,
  selectedId: null,
  mode: "select",
};

const $ = (id) => document.getElementById(id);
const clamp = (value, min, max) => Math.min(Math.max(value, min), max);

async function api(method, url, body) {
  const response = await fetch(url, {
    method,
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) {
    throw new Error((await response.text()) || response.statusText);
  }
  const type = response.headers.get("content-type") || "";
  return type.includes("json") ? response.json() : response;
}

function setStatus(text, isError = false) {
  const status = $("status");
  status.textContent = text;
  status.style.color = isError ? "#a00" : "";
}

async function boot() {
  state.meta = await api("GET", "/api/meta");
  fillSettings(state.meta.settings);
  renderPageList();
  $("paths").textContent = `project: ${state.meta.project || "(none)"}\noutput: ${state.meta.output}`;
  $("paths").style.whiteSpace = "pre-wrap";

  $("prev").onclick = () => move(-1);
  $("next").onclick = () => move(1);
  $("page-input").onchange = () => jump(Number($("page-input").value));
  $("delete").onclick = () => deleteSelected();
  $("export").onclick = () => exportBook();
  $("mode-select").onclick = () => setMode("select");
  $("mode-add").onclick = () => setMode("add");
  $("save-settings").onclick = () => saveSettings();
  $("redetect").onclick = () => redetect();

  document.querySelectorAll(".tabs button").forEach((button) => {
    button.onclick = () => showTab(button.dataset.tab);
  });

  $("page-image").addEventListener("load", () => renderOverlays());
  $("overlay").addEventListener("pointerdown", (event) => {
    if (state.mode !== "add" || event.target !== $("overlay")) return;
    addRegion(event);
  });

  if (state.meta.pages.length) {
    await selectPage(state.meta.pages[0].page);
  }
}

function renderPageList() {
  const list = $("page-list");
  list.innerHTML = "";
  for (const page of state.meta.pages) {
    const button = document.createElement("button");
    button.dataset.page = page.page;
    button.innerHTML = `${page.page + 1} <small>${page.kind} · ${page.regions}</small>`;
    button.onclick = () => selectPage(page.page);
    list.append(button);
  }
}

function markPageList() {
  document.querySelectorAll("#page-list button").forEach((button) => {
    button.classList.toggle("active", Number(button.dataset.page) === state.current);
  });
}

async function selectPage(index) {
  setStatus("loading…");
  try {
    state.page = await api("GET", `/api/page/${index}`);
    state.current = index;
    state.selectedId = null;
    $("page-input").value = index + 1;
    $("page-count").textContent = `/ ${state.meta.pages.length}`;
    $("kind").textContent = state.page.kind;
    markPageList();

    const image = $("page-image");
    image.src = `/pdf/${index}.png`;
    if (image.complete) renderOverlays();

    renderCrops();
    renderText();
    setStatus("");
  } catch (error) {
    setStatus(error.message, true);
  }
}

function move(delta) {
  if (!state.meta || !state.meta.pages.length) return;
  const index = state.meta.pages.findIndex((page) => page.page === state.current);
  const next = clamp(index + delta, 0, state.meta.pages.length - 1);
  if (next !== index) selectPage(state.meta.pages[next].page);
}

function jump(pageNumber) {
  const index = pageNumber - 1;
  const known = state.meta.pages.some((page) => page.page === index);
  if (known) {
    selectPage(index);
  } else {
    setStatus(`page ${pageNumber} is not loaded`, true);
  }
}

function setMode(mode) {
  state.mode = mode;
  $("mode-select").classList.toggle("active", mode === "select");
  $("mode-add").classList.toggle("active", mode === "add");
  $("overlay").style.cursor = mode === "add" ? "crosshair" : "";
}

function showTab(name) {
  document.querySelectorAll(".tabs button").forEach((button) => {
    button.classList.toggle("active", button.dataset.tab === name);
  });
  for (const tab of ["crops", "text", "settings"]) {
    $(tab).hidden = tab !== name;
  }
}

function styleBox(element, rect) {
  const [width, height] = state.page.size;
  element.style.left = `${(rect.x0 / width) * 100}%`;
  element.style.top = `${(rect.y0 / height) * 100}%`;
  element.style.width = `${((rect.x1 - rect.x0) / width) * 100}%`;
  element.style.height = `${((rect.y1 - rect.y0) / height) * 100}%`;
}

function renderOverlays() {
  if (!state.page) return;
  const overlay = $("overlay");
  overlay.innerHTML = "";

  for (const block of state.page.absorbed) {
    const element = document.createElement("div");
    element.className = "absorbed";
    element.title = `absorbed: ${block.text}`;
    styleBox(element, block.rect);
    overlay.append(element);
  }

  for (const block of state.page.text) {
    const element = document.createElement("div");
    element.className = "text";
    element.title = `${block.kind}: ${block.text}`;
    styleBox(element, block.rect);
    overlay.append(element);
  }

  for (const region of state.page.regions) {
    overlay.append(buildRegion(region));
  }
}

function buildRegion(region) {
  const element = document.createElement("div");
  element.className = "region" + (region.id === state.selectedId ? " selected" : "");
  element.dataset.id = region.id;
  styleBox(element, region.rect);

  element.addEventListener("pointerdown", (event) => {
    if (event.target.classList.contains("handle")) return;
    event.stopPropagation();
    selectRegion(region.id);
    startDrag(event, region, "move", element, false);
  });

  for (const handle of ["nw", "n", "ne", "e", "se", "s", "sw", "w"]) {
    const grip = document.createElement("span");
    grip.className = `handle h-${handle}`;
    grip.addEventListener("pointerdown", (event) => {
      event.stopPropagation();
      selectRegion(region.id);
      startDrag(event, region, handle, element, false);
    });
    element.append(grip);
  }

  return element;
}

function selectRegion(id) {
  state.selectedId = id;
  document.querySelectorAll(".region").forEach((element) => {
    element.classList.toggle("selected", Number(element.dataset.id) === id);
  });
}

function point(event) {
  const image = $("page-image");
  const box = image.getBoundingClientRect();
  const [width, height] = state.page.size;
  if (!box.width || !box.height) return { x: 0, y: 0 };
  return {
    x: clamp(((event.clientX - box.left) * width) / box.width, 0, width),
    y: clamp(((event.clientY - box.top) * height) / box.height, 0, height),
  };
}

function startDrag(event, region, mode, element, isNew) {
  event.preventDefault();
  const start = point(event);
  const original = { ...region.rect };
  const [width, height] = state.page.size;
  let changed = false;

  const onMove = (moveEvent) => {
    const current = point(moveEvent);
    const dx = current.x - start.x;
    const dy = current.y - start.y;
    const rect = { ...original };

    if (mode === "move") {
      rect.x0 = clamp(original.x0 + dx, 0, width - 4);
      rect.y0 = clamp(original.y0 + dy, 0, height - 4);
      rect.x1 = clamp(original.x1 + dx, rect.x0 + 4, width);
      rect.y1 = clamp(original.y1 + dy, rect.y0 + 4, height);
    } else {
      if (mode.includes("w")) rect.x0 = clamp(original.x0 + dx, 0, original.x1 - 4);
      if (mode.includes("e")) rect.x1 = clamp(original.x1 + dx, original.x0 + 4, width);
      if (mode.includes("n")) rect.y0 = clamp(original.y0 + dy, 0, original.y1 - 4);
      if (mode.includes("s")) rect.y1 = clamp(original.y1 + dy, original.y0 + 4, height);
    }

    region.rect = rect;
    changed = true;
    styleBox(element, rect);
  };

  const onUp = async () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    if (!changed && !isNew) return;
    if (isNew) {
      const rect = region.rect;
      if (rect.x1 - rect.x0 < 4 || rect.y1 - rect.y0 < 4) {
        element.remove();
        return;
      }
      state.page.regions.push(region);
    }
    await saveRegions();
  };

  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

function addRegion(event) {
  const start = point(event);
  const region = {
    id: 0,
    rect: { x0: start.x, y0: start.y, x1: start.x, y1: start.y },
    system_ids: [],
    caption: null,
    source: "manual",
  };
  const element = document.createElement("div");
  element.className = "region selected";
  element.dataset.id = "0";
  styleBox(element, region.rect);
  $("overlay").append(element);
  state.selectedId = 0;
  startDrag(event, region, "se", element, true);
}

async function saveRegions() {
  setStatus("saving…");
  try {
    const adding = state.selectedId === 0;
    const data = await api("PUT", `/api/page/${state.current}/regions`, state.page.regions);
    state.page.regions = data.regions;
    state.page.revision = data.revision;
    if (adding && state.page.regions.length) {
      state.selectedId = state.page.regions[state.page.regions.length - 1].id;
    } else {
      const stillThere = state.page.regions.some((region) => region.id === state.selectedId);
      if (!stillThere) state.selectedId = null;
    }
    renderOverlays();
    renderCrops();
    renderText();
    updatePageListCount(state.page.regions.length);
    setStatus("saved");
  } catch (error) {
    setStatus(error.message, true);
    await reloadPage();
  }
}

async function reloadPage() {
  try {
    state.page = await api("GET", `/api/page/${state.current}`);
    state.selectedId = null;
    renderOverlays();
    renderCrops();
    renderText();
    updatePageListCount(state.page.regions.length);
  } catch (error) {
    setStatus(error.message, true);
  }
}

function updatePageListCount(count) {
  const entry = state.meta.pages.find((page) => page.page === state.current);
  if (entry) entry.regions = count;
  renderPageList();
  markPageList();
}

async function deleteSelected() {
  if (state.selectedId === null || state.selectedId === 0) return;
  state.page.regions = state.page.regions.filter((region) => region.id !== state.selectedId);
  state.selectedId = null;
  await saveRegions();
}

function renderCrops() {
  const box = $("crops");
  box.innerHTML = "";
  if (!state.page.regions.length) {
    box.textContent = "No regions on this page.";
    return;
  }
  for (const region of state.page.regions) {
    const item = document.createElement("div");
    item.className = "crop";
    const label = document.createElement("div");
    label.className = "label";
    label.textContent = `region ${region.id} · ${region.source}`;
    const image = document.createElement("img");
    image.alt = `region ${region.id}`;
    image.src = `/api/page/${state.current}/regions/${region.id}.png?rev=${state.page.revision}`;
    item.append(label, image);
    box.append(item);
  }
}

function renderText() {
  const box = $("text");
  box.innerHTML = "";
  const add = (title, blocks) => {
    const heading = document.createElement("h3");
    heading.textContent = `${title} (${blocks.length})`;
    box.append(heading);
    for (const block of blocks) {
      const row = document.createElement("div");
      row.className = "text-block";
      const kind = document.createElement("span");
      kind.className = "kind";
      kind.textContent = block.kind;
      const text = document.createElement("span");
      text.textContent = block.text;
      row.append(kind, text);
      box.append(row);
    }
  };
  add("Text", state.page.text);
  add("Absorbed (inside the image)", state.page.absorbed);
}

function fillSettings(settings) {
  $("setting-width").value = settings.target_width_px;
  $("setting-dpi").value = settings.dpi;
  $("setting-screen").value = settings.screen_px_height;
}

async function saveSettings() {
  const settings = {
    target_width_px: Number($("setting-width").value),
    dpi: Number($("setting-dpi").value),
    screen_px_height: Number($("setting-screen").value),
  };
  try {
    const data = await api("PUT", "/api/settings", settings);
    state.meta.settings = data.settings;
    renderCrops();
    setStatus("settings saved");
  } catch (error) {
    setStatus(error.message, true);
  }
}

async function redetect() {
  if (!confirm("Re-detect with the current settings? Manual edits will be lost.")) return;
  setStatus("detecting…");
  try {
    state.meta = await api("POST", "/api/detect");
    fillSettings(state.meta.settings);
    renderPageList();
    if (state.meta.pages.length) {
      await selectPage(state.meta.pages[0].page);
    }
    setStatus("detected");
  } catch (error) {
    setStatus(error.message, true);
  }
}

async function exportBook() {
  setStatus("exporting…");
  try {
    const data = await api("POST", "/api/export");
    setStatus(`exported ${data.output} in ${data.elapsed_ms} ms`);
  } catch (error) {
    setStatus(error.message, true);
  }
}

boot();
