(function () {
const state = {
  meta: null,
  page: null,
  current: null,
  selectedId: null,
  selectedText: null,
  mode: "select",
  preset: null,
  orientation: "portrait",
  viewportFit: false,
  editMode: true,
  editorBound: false,
  display: null,
  displayKey: null,
  insTab: "text",
  modePath: null,
  hovered: null,
  review: [],
  reviewFilter: "all",
  lastPreviewDrag: 0,
  history: { undo: 0, redo: 0 },
  mutating: 0,
  pollInFlight: false,
  pollTimer: null,
  realtime: null,
  realtimeConnected: false,
  presenceVersion: 0,
  realtimeReconnectTimer: null,
  realtimeBackoff: 250,
  metaRefreshTimer: null,
  pendingRemotePage: null,
  pendingSettingsRefresh: false,
  discardingLocalDraft: false,
  unloading: false,
};

let uiSaveRunning = false;
let uiSavePending = false;
let agentCopiedTimer = null;

/// The browser build has no desktop config file; its page state lives here.
function hasWebViewStorage() {
  return Boolean(window.s2eWebStorage);
}

function readWebView() {
  if (!hasWebViewStorage()) return null;
  try {
    return JSON.parse(localStorage.getItem("s2e-view-state")) || null;
  } catch {
    return null;
  }
}

function writeWebView(value) {
  if (!hasWebViewStorage()) return;
  try {
    localStorage.setItem("s2e-view-state", JSON.stringify(value));
  } catch {
    // Private mode or a full quota: the in-memory session keeps working.
  }
}

const EYE_ICON =
  '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M1 12s4-7 11-7 11 7 11 7-4 7-11 7S1 12 1 12z"/><circle cx="12" cy="12" r="3"/></svg>';
const PENCIL_ICON =
  '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4 12.5-12.5z"/></svg>';
const CHECK_ICON =
  '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><polyline points="20 6 9 17 4 12"/></svg>';
const NEXT_ICON =
  '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><polyline points="9 18 15 12 9 6"/></svg>';

const $ = (id) => document.getElementById(id);
const clamp = (value, min, max) => Math.min(Math.max(value, min), max);

async function api(method, url, body) {
  const mutating = method !== "GET";
  if (mutating) state.mutating += 1;
  try {
    const headers = { "X-S2E-Client": "user" };
    if (body !== undefined) headers["Content-Type"] = "application/json";
    const response = await fetch(url, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) {
      throw new Error((await response.text()) || response.statusText);
    }
    const type = response.headers.get("content-type") || "";
    return type.includes("json") ? response.json() : response;
  } finally {
    if (mutating) state.mutating -= 1;
  }
}

function setStatus(text, level = "info") {
  if (!text) return;
  const toast = document.createElement("div");
  toast.className = `toast ${level}`;
  toast.textContent = text;
  $("toasts").append(toast);
  setTimeout(
    () => {
      toast.classList.add("hide");
      setTimeout(() => toast.remove(), 300);
    },
    level === "error" ? 6000 : level === "warn" ? 4500 : 3000
  );
}

/// A toast that stays until the caller removes it, with a spinner.
function setBusyStatus(text) {
  const toast = document.createElement("div");
  toast.className = "toast busy";
  const spinner = document.createElement("span");
  spinner.className = "spinner";
  spinner.setAttribute("aria-hidden", "true");
  const label = document.createElement("span");
  label.textContent = text;
  toast.append(spinner, label);
  $("toasts").append(toast);
  return toast;
}

function clearBusyStatus(toast) {
  if (!toast) return;
  toast.classList.add("hide");
  setTimeout(() => toast.remove(), 300);
}

function readThemeChoice() {
  const match = document.cookie.match(/(?:^|; )s2e-theme=(auto|light|dark)/);
  return match ? match[1] : "auto";
}

function writeThemeChoice(choice) {
  document.cookie = `s2e-theme=${choice}; path=/; max-age=31536000; SameSite=Lax`;
}

function applyTheme(choice, persist) {
  const systemDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  const resolved = choice === "auto" ? (systemDark ? "dark" : "light") : choice;
  document.documentElement.dataset.theme = resolved;
  document.querySelectorAll("#theme button").forEach((button) => {
    button.classList.toggle("active", button.dataset.themeChoice === choice);
  });
  if (persist) writeThemeChoice(choice);
}

function readReadingTheme() {
  const match = document.cookie.match(/(?:^|; )s2e-reading-theme=(light|dark)/);
  return match ? match[1] : "light";
}

function writeReadingTheme(choice) {
  document.cookie = `s2e-reading-theme=${choice}; path=/; max-age=31536000; SameSite=Lax`;
}

const SUN_ICON =
  '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"/></svg>';
const MOON_ICON =
  '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>';

function updateReadingThemeButton() {
  const dark = readReadingTheme() === "dark";
  const button = $("reading-theme");
  button.innerHTML = dark ? SUN_ICON : MOON_ICON;
  button.title = dark ? "Light result" : "Dark result";
  button.setAttribute("aria-label", button.title);
  button.classList.toggle("active", dark);
}

function applyReadingTheme() {
  const doc = $("epub").contentDocument;
  if (!doc || !doc.head) return;
  const dark = readReadingTheme() === "dark";
  let style = doc.getElementById("s2e-reading-theme");
  if (!dark) {
    style?.remove();
    return;
  }
  if (!style) {
    style = doc.createElement("style");
    style.id = "s2e-reading-theme";
    doc.head.append(style);
  }
  style.textContent =
    "html, body { background: #141414; color: #e8e4dc; }" +
    "h1, h2, h3, h4, p, li, aside, td { color: #e8e4dc !important; }" +
    "img { opacity: .94; }";
}

function readReadingStyle() {
  const family =
    (document.cookie.match(/(?:^|; )s2e-font-family=(serif|sans-serif|monospace)/) || [])[1] ||
    "serif";
  const size = Number(
    (document.cookie.match(/(?:^|; )s2e-font-size=(\d+)/) || [])[1] || 18
  );
  return { family, size: clamp(size, 12, 32) };
}

function writeReadingStyle() {
  const family = $("font-family").value;
  const size = clamp(Number($("font-size").value) || 18, 12, 32);
  $("font-size").value = size;
  document.cookie = `s2e-font-family=${family}; path=/; max-age=31536000; SameSite=Lax`;
  document.cookie = `s2e-font-size=${size}; path=/; max-age=31536000; SameSite=Lax`;
}

function applyReadingStyle() {
  const { family, size } = readReadingStyle();
  const frame = $("epub");
  const doc = frame.contentDocument;
  if (!doc || !doc.body) return;
  doc.body.style.fontFamily = family;
  doc.body.style.fontSize = `${size}px`;
}

const INSPECTOR_TABS = ["text", "review", "settings"];

function readInspectorTab() {
  const value = new URLSearchParams(location.search).get("insTab");
  return INSPECTOR_TABS.includes(value) ? value : "text";
}

function updateUrl() {
  const params = new URLSearchParams(location.search);
  if (state.current !== null && state.current !== undefined) {
    params.set("page", state.current + 1);
  }
  params.set("insTab", state.insTab || "text");
  history.replaceState(null, "", `${location.pathname}?${params.toString()}`);
}

async function boot() {
  state.insTab = readInspectorTab();
  showTab(state.insTab);
  applyTheme(readThemeChoice(), false);
  $("theme").querySelectorAll("button").forEach((button) => {
    button.onclick = () => applyTheme(button.dataset.themeChoice, true);
  });
  window
    .matchMedia("(prefers-color-scheme: dark)")
    .addEventListener("change", () => {
      if (readThemeChoice() === "auto") applyTheme("auto", false);
    });

  updateReadingThemeButton();
  $("reading-theme").onclick = () => {
    writeReadingTheme(readReadingTheme() === "dark" ? "light" : "dark");
    updateReadingThemeButton();
    applyReadingTheme();
    queueUiSave();
  };

  const reading = readReadingStyle();
  $("font-family").value = reading.family;
  $("font-size").value = reading.size;
  $("font-family").onchange = () => {
    writeReadingStyle();
    applyReadingStyle();
    queueUiSave();
  };
  $("font-size").onchange = () => {
    writeReadingStyle();
    applyReadingStyle();
    queueUiSave();
  };
  $("epub").addEventListener("load", () => {
    applyReadingStyle();
    applyReadingTheme();
    wirePreview();
  });

  state.meta = await api("GET", "/api/meta");
  renderProgress(state.meta.progress);
  renderPresence(state.meta.presence);
  startSessionPoll();
  const creditsVersion = $("credits-version");
  if (creditsVersion) creditsVersion.textContent = state.meta.version || "v?";
  const ui = state.meta.ui || {};
  const storedView = readWebView();
  const view = { ...ui, ...(storedView?.ui || {}) };
  if (storedView && state.meta.source && Number.isInteger(storedView.pages?.[state.meta.source])) {
    view.current_page = storedView.pages[state.meta.source];
  }
  const previewAtRoot = location.pathname !== "/edit";
  if (state.meta.editor) {
    for (const link of [$("view-link"), $("sidebar-view-link")]) {
      link.hidden = false;
      link.onclick = (event) => {
        event.preventDefault();
        applyMode(!editing());
      };
    }
    $("save-project").hidden = false;
    $("export").hidden = false;
    const initialEdit =
      view.mode === "preview" ? false : view.mode === "edit" ? true : !previewAtRoot;
    applyMode(initialEdit, false, false);
  } else {
    document.body.classList.toggle("read-only", Boolean(state.meta.read_only));
    setSettingsDisabled(Boolean(state.meta.read_only));
  }
  window.addEventListener("popstate", () => {
    if (state.meta?.editor) applyMode(location.pathname !== "/", false, false);
  });
  state.preset = state.meta.presets.some((preset) => preset.id === view.preset)
    ? view.preset
    : state.meta.presets[0].id;
  state.viewportFit = typeof view.fit === "boolean" ? view.fit : true;
  state.orientation = view.orientation === "landscape" ? "landscape" : "portrait";
  buildPresets();
  applyProjectUi(view);
  await refreshDisplay();
  watchResolution();
  setInterval(checkDisplay, 1000);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) {
      checkDisplay();
      if (!state.meta) return;
      if (state.realtimeConnected) resyncRealtime().catch((error) => setStatus(error.message, "error"));
      else pollSession();
    }
  });

  $("prev").onclick = () => move(-1);
  $("next").onclick = () => move(1);
  $("split-action").onclick = () => splitAction();
  $("page-input").onchange = () => jump(Number($("page-input").value));
  // A press would place the caret and drop the selection; take the press over
  // so the whole page number stays selected, ready to be typed over.
  $("page-input").addEventListener("mousedown", (event) => {
    event.preventDefault();
    $("page-input").focus();
    $("page-input").select();
  });
  updateFitButton();
  updateOrientationButton();
  $("fit-view").onclick = () => {
    state.viewportFit = !state.viewportFit;
    updateFitButton();
    applyViewport();
    queueUiSave();
  };
  $("orientation").onclick = () => {
    state.orientation = state.orientation === "portrait" ? "landscape" : "portrait";
    updateOrientationButton();
    applyViewport();
    queueUiSave();
  };
  window.addEventListener("beforeunload", (event) => {
    state.unloading = true;
    try {
      state.realtime?.close();
    } catch {
      // already closed
    }
    if (!state.dirty) return;
    event.preventDefault();
    event.returnValue = "";
  });
  const listen = window.__TAURI__?.event?.listen;
  if (listen) {
    listen("s2e-close-requested", () => closeWithGuard())
      .then(() => s2eTauriInvoke()?.("arm_close_guard"))
      .catch(() => {});
  }
  window.addEventListener("keydown", (event) => {
    const target = event.target;
    const typing =
      target?.isContentEditable ||
      ["INPUT", "TEXTAREA", "SELECT"].includes(target?.tagName);
    const key = event.key.toLowerCase();

    // Escape closes a popup first; the popup's own listener handles it. Then it
    // leaves whatever field has focus, and only after that closes the inspector.
    if (event.key === "Escape") {
      if (!$("confirm").hidden || document.querySelector(".kind-menu")) return;
      event.preventDefault();
      if (typing) {
        target.blur();
        return;
      }
      if ($("sidebar").classList.contains("open")) {
        toggleSidebar(false);
      } else if (editing()) {
        applyMode(false, true);
      }
      return;
    }

    // Saving and exporting are global; they work from the inspector too.
    if (event.metaKey || event.ctrlKey) {
      // Ctrl+S stays "save" so the standard shortcut never changes meaning;
      // with Shift it saves a copy.
      if (key === "s") {
        event.preventDefault();
        if (editing()) saveProject(event.shiftKey);
        return;
      }
      if (key === "e" && event.shiftKey) {
        event.preventDefault();
        if (editing()) exportBook();
        return;
      }
    }

    // Tab shortcuts: Control only, never Cmd — Cmd+Q and Cmd+W belong to macOS.
    // They also open the inspector, and work while a field has focus.
    if (event.ctrlKey && !event.metaKey && !event.shiftKey && editing()) {
      const tabs = { q: "text", w: "review", e: "settings" };
      if (tabs[key]) {
        event.preventDefault();
        toggleSidebar(true);
        showTab(tabs[key]);
        return;
      }
    }

    if (typing) return;

    if (event.metaKey || event.ctrlKey) {
      // Ctrl+S stays "save" so the standard shortcut never changes meaning.
      if (!editing()) return;
      if (key === "z") {
        event.preventDefault();
        stepHistory(event.shiftKey);
      } else if (key === "y") {
        event.preventDefault();
        stepHistory(true);
      } else if (key === "enter") {
        event.preventDefault();
        splitAction();
      }
      return;
    }
    if (event.altKey) return;

    // Page navigation works in preview too.
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      move(-1);
      return;
    }
    if (event.key === "ArrowRight") {
      event.preventDefault();
      move(1);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      move(10);
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      move(-10);
      return;
    }
    if (key === "g") {
      event.preventDefault();
      const input = $("page-input");
      input.focus();
      input.select();
      return;
    }
    if (key === "i") {
      event.preventDefault();
      toggleSidebar();
      return;
    }
    if (key === "e") {
      event.preventDefault();
      if (state.meta?.editor) applyMode(!editing(), true);
      return;
    }

    if (!editing()) return;

    if (key === "n") {
      event.preventDefault();
      const next = nextUnresolved();
      if (next === null) setStatus("All findings resolved", "success");
      else selectPage(next);
      return;
    }
    if (key === "p") {
      event.preventDefault();
      const previous = previousUnresolved();
      if (previous === null) setStatus("All findings resolved", "success");
      else selectPage(previous);
      return;
    }

    // Single-key tools, for working with the inspector closed.
    const modes = { a: "select", s: "add", d: "figure", f: "text" };
    if (modes[key] && !event.shiftKey) {
      event.preventDefault();
      setMode(modes[key]);
      return;
    }
    if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      deleteSelected();
      return;
    }
    if (key === "u" && !event.shiftKey) {
      event.preventDefault();
      stepHistory(false);
    } else if (key === "r" && !event.shiftKey) {
      event.preventDefault();
      stepHistory(true);
    }
  });
  window.onresize = () => {
    fitPage();
    applyViewport();
    applyRowStacking();
    checkDisplay();
  };

  $("sidebar-toggle").onclick = () => toggleSidebar();
  $("review-badge").onclick = () => {
    toggleSidebar(true);
    writeInspectorOpen(true);
    showTab("review");
  };
  document.querySelectorAll(".tabs button[data-tab]").forEach((button) => {
    button.onclick = () => showTab(button.dataset.tab);
  });

  if (state.meta.settings) fillSettings(state.meta.settings);
  document.querySelectorAll("#settings input, #settings select").forEach((input) => {
    input.addEventListener("input", updateSettingsButtons);
    input.addEventListener("change", updateSettingsButtons);
    input.addEventListener("blur", () => {
      if (!state.pendingSettingsRefresh) return;
      setTimeout(() => {
        if (isSettingsFieldActive()) return;
        state.pendingSettingsRefresh = false;
        refreshMeta().catch((error) => setStatus(error.message, "error"));
      }, 0);
    });
  });
  $("remote-notice-reload").addEventListener("mousedown", (event) => event.preventDefault());
  $("remote-notice-dismiss").addEventListener("mousedown", (event) => event.preventDefault());
  $("remote-notice-reload").onclick = () => reloadPendingRemotePage();
  $("remote-notice-dismiss").onclick = () => clearRemoteNotice();
  const copyAgentCommand = $("agent-connect-copy");
  if (copyAgentCommand) {
    copyAgentCommand.addEventListener("mousedown", (event) =>
      event.preventDefault()
    );
    copyAgentCommand.onclick = async () => {
      const input = $("agent-connect-command");
      const value = input.value;
      if (!value || value === "(unavailable)") return;
      let copied = false;
      if (navigator.clipboard?.writeText) {
        try {
          await navigator.clipboard.writeText(value);
          copied = true;
        } catch {
          copied = false;
        }
      }
      if (!copied) {
        input.focus();
        input.select();
        try {
          copied = document.execCommand("copy");
        } catch {
          copied = false;
        }
      }
      if (!copied) {
        setStatus("could not copy the connect command", "error");
        return;
      }
      input.select();
      const feedback = $("agent-connect-copied");
      if (feedback) {
        feedback.hidden = false;
        if (agentCopiedTimer) clearTimeout(agentCopiedTimer);
        agentCopiedTimer = setTimeout(() => {
          feedback.hidden = true;
          agentCopiedTimer = null;
        }, 1500);
      }
    };
  }
  if (state.meta.editor) {
    $("settings-path").textContent = state.meta.settings_path || "(unavailable)";
    $("project-path").textContent =
      state.meta.project ||
      state.meta.bundle ||
      (hasTauri() ? "(chosen on the first save)" : "(downloaded on save)");
    $("output-path").textContent =
      state.meta.output ||
      (hasTauri() ? "(chosen on the first export)" : "(downloaded on export)");
  }
  updateAgentConnection();
  if (state.meta.editor && !state.editorBound) {
    bindEditor();
    state.editorBound = true;
  }

  $("page-image").addEventListener("load", () => {
    fitPage();
    if (editing()) renderOverlays();
  });

  if (state.meta.editor && readInspectorOpen()) toggleSidebar(true);
  await loadReview();
  if (state.meta.pages.length) {
    const requested = Number(new URLSearchParams(location.search).get("page"));
    const requestedPage =
      Number.isInteger(requested) && requested > 0 ? requested - 1 : null;
    const savedPage = Number.isInteger(view.current_page) ? view.current_page : null;
    const wanted =
      state.meta.pages.find((page) => page.page === requestedPage)?.page ??
      state.meta.pages.find((page) => page.page === savedPage)?.page ??
      state.meta.pages[0].page;
    await selectPage(wanted);
  }
  if (state.meta.editor) connectRealtime();
}

function renderProgress(progress) {
  const strip = $("detect-progress");
  const text = $("detect-progress-text");
  if (!strip || !text) return;
  strip.classList.remove("failed");
  if (!progress || progress.state === "ready") {
    strip.hidden = true;
    return;
  }
  strip.hidden = false;
  if (progress.state === "failed") {
    text.textContent = `Detection failed: ${progress.error || "unknown error"}`;
    strip.classList.add("failed");
    return;
  }
  text.textContent = `Detecting ${progress.done} / ${progress.total}`;
}

function renderPresence(presence) {
  const chip = $("presence-chip");
  const text = $("presence-text");
  if (!chip || !text) return;
  chip.classList.remove("idle", "working", "error", "same-page");
  const agent = presence && presence.agent;
  if (!agent || agent.connected === false) {
    chip.hidden = true;
    chip.onclick = null;
    chip.removeAttribute("data-status");
    chip.dataset.jump = "false";
    return;
  }
  const status = ["idle", "working", "error"].includes(agent.status)
    ? agent.status
    : "idle";
  const agentPage = Number.isInteger(agent.page) ? agent.page : null;
  const loaded =
    agentPage !== null &&
    state.meta?.pages?.some((page) => page.page === agentPage);
  const samePage = loaded && state.current === agentPage;
  let label = agentPage === null ? "Agent · connected" : `Agent · p. ${agentPage + 1}`;
  if (samePage) label += " · same page";
  text.textContent = label;
  chip.dataset.status = status;
  chip.classList.add(status);
  if (samePage) chip.classList.add("same-page");
  const statusTitle =
    status === "working"
      ? "Agent is making changes"
      : status === "error"
        ? "Agent reported an error"
        : "Agent is idle";
  chip.dataset.jump = String(loaded && !samePage);
  chip.title = loaded
    ? samePage
      ? `${statusTitle} · You and the agent are on the same page`
      : `${statusTitle} · Jump to the agent's page`
    : `${statusTitle} · Agent connected`;
  chip.setAttribute("aria-label", chip.title);
  chip.hidden = false;
  chip.onclick =
    loaded && !samePage
      ? () => {
          if (state.current !== agentPage) selectPage(agentPage);
        }
      : null;
}

function adoptMeta(meta, presenceVersion) {
  if (
    presenceVersion !== undefined &&
    presenceVersion !== state.presenceVersion &&
    state.meta?.presence
  ) {
    meta.presence = state.meta.presence;
  }
  state.meta = meta;
  renderProgress(meta.progress);
  renderPresence(meta.presence);
  updateAgentConnection();
}

function updateAgentConnection() {
  const section = $("agent-connection");
  if (!section) return;
  if (!state.meta?.editor) {
    section.hidden = true;
    return;
  }
  section.hidden = false;
  const input = $("agent-connect-command");
  const copy = $("agent-connect-copy");
  const target = $("agent-connect-target");
  const port = location.port || "";
  const command = port ? `/s2e:connect ${port}` : "(unavailable)";
  if (input.value !== command) input.value = command;
  copy.disabled = !port;
  const project =
    state.meta.project ||
    state.meta.bundle ||
    state.meta.source ||
    "live session";
  target.textContent = port
    ? `127.0.0.1:${port} · ${project}`
    : "No live port available";
}

function reportPresence(page) {
  if (!state.meta?.editor || !Number.isInteger(page)) return;
  api("PUT", "/api/presence", { client: "user", page }).catch(() => {});
}

function startSessionPoll() {
  if (state.pollTimer) return;
  scheduleSessionPoll();
}

function scheduleSessionPoll(delay) {
  if (state.pollTimer) clearTimeout(state.pollTimer);
  const wait =
    delay === undefined ? (state.realtimeConnected ? 5000 : 1000) : delay;
  state.pollTimer = setTimeout(() => {
    state.pollTimer = null;
    pollSession();
  }, wait);
}

async function pollSession() {
  if (document.hidden || !state.meta) return;
  if (state.pollInFlight) return;
  state.pollInFlight = true;
  try {
    const previous = state.meta;
    const presenceVersion = state.presenceVersion;
    const meta = await api("GET", "/api/meta");
    adoptMeta(meta, presenceVersion);
    if (meta.progress?.state === "detecting") {
      const before = previous.pages.find((page) => page.page === state.current);
      const after = meta.pages.find((page) => page.page === state.current);
      if (after) {
        $("page-count").textContent = `/ ${meta.pages.length}`;
      }
      const becameReady = before?.ready === false && after?.ready === true;
      const changed =
        before &&
        after &&
        (before.regions !== after.regions || before.findings !== after.findings);
      if (
        state.current !== undefined &&
        state.current !== null &&
        (becameReady || changed)
      ) {
        await selectPage(state.current);
      }
    } else if (
      meta.progress?.state === "ready" &&
      previous?.progress?.state === "detecting"
    ) {
      if (meta.editor && !state.editorBound) {
        bindEditor();
        state.editorBound = true;
      }
      applyMode(Boolean(state.editMode), false, false);
      await loadReview();
      if (meta.pages.length) {
        await selectPage(state.current ?? meta.pages[0].page);
      }
    } else if (meta.progress?.state === "ready") {
      const pageMeta = meta.pages.find((page) => page.page === state.current);
      const localRevision = state.page?.revision;
      if (
        pageMeta &&
        localRevision !== undefined &&
        pageMeta.revision !== localRevision &&
        state.mutating === 0
      ) {
        if (isLocalDraftActive()) {
          showRemoteNotice(state.current, pageMeta.revision);
        } else {
          await refreshCurrentPage();
        }
      }
      const reviewChanged =
        meta.unresolved !== previous?.unresolved ||
        meta.pages.some((page) => {
          const old = previous?.pages.find((entry) => entry.page === page.page);
          return old && (old.review !== page.review || old.findings !== page.findings);
        });
      if (reviewChanged) await loadReview();
    }
  } catch (error) {
    setStatus(error.message, "error");
  } finally {
    state.pollInFlight = false;
    if (!document.hidden) scheduleSessionPoll();
  }
}

function isSettingsFieldActive() {
  const active = document.activeElement;
  return Boolean(
    active &&
      active.closest?.("#settings") &&
      ["INPUT", "SELECT", "TEXTAREA"].includes(active.tagName)
  );
}

function isLocalDraftActive() {
  const active = document.activeElement;
  if (!active) return false;
  if (active.closest?.(".text-value.editing") || active.isContentEditable && active.closest?.("#text")) {
    return true;
  }
  return isSettingsFieldActive();
}

function showRemoteNotice(page, revision) {
  state.pendingRemotePage = { page, revision };
  const notice = $("remote-notice");
  const text = $("remote-notice-text");
  if (!notice || !text) return;
  text.textContent = `Page ${page + 1} changed remotely`;
  notice.hidden = false;
}

function clearRemoteNotice() {
  state.pendingRemotePage = null;
  const notice = $("remote-notice");
  if (notice) notice.hidden = true;
}

async function reloadPendingRemotePage() {
  const pending = state.pendingRemotePage;
  state.discardingLocalDraft = true;
  try {
    if (document.activeElement && typeof document.activeElement.blur === "function") {
      document.activeElement.blur();
    }
    clearRemoteNotice();
    await refreshCurrentPage(true, pending?.revision ?? null);
  } finally {
    state.discardingLocalDraft = false;
  }
}

async function refreshCurrentPage(force = false, expectedRevision = null) {
  if (state.current === null || state.current === undefined) return false;
  if (!force && isLocalDraftActive()) return false;
  const current = state.current;
  try {
    const page = await api("GET", `/api/page/${current}`);
    if (state.current !== current) return false;
    if (expectedRevision !== null && page.revision < expectedRevision) return false;
    const selected = state.selectedId;
    adoptPage(page);
    state.selectedId =
      selected !== null && page.regions?.some((region) => region.id === selected)
        ? selected
        : null;
    state.selectedText = null;
    renderText();
    renderOverlays();
    renderPreview();
    if (
      state.pendingRemotePage &&
      state.pendingRemotePage.page === current &&
      page.revision >= state.pendingRemotePage.revision
    ) {
      clearRemoteNotice();
    }
    return true;
  } catch (error) {
    setStatus(error.message, "error");
    return false;
  }
}

function scheduleMetaRefresh() {
  if (state.metaRefreshTimer) return;
  state.metaRefreshTimer = setTimeout(() => {
    state.metaRefreshTimer = null;
    refreshMeta().catch((error) => setStatus(error.message, "error"));
  }, 120);
}

async function refreshMeta() {
  const previous = state.meta;
  const presenceVersion = state.presenceVersion;
  const meta = await api("GET", "/api/meta");
  adoptMeta(meta, presenceVersion);
  if (meta.settings) {
    if (isSettingsFieldActive()) {
      state.pendingSettingsRefresh = true;
    } else {
      fillSettings(meta.settings);
    }
  }
  const pageMeta = meta.pages?.find((page) => page.page === state.current);
  if (pageMeta && state.page && pageMeta.revision !== state.page.revision) {
    if (state.mutating > 0) {
      scheduleMetaRefresh();
    } else if (isLocalDraftActive()) {
      showRemoteNotice(state.current, pageMeta.revision);
    } else {
      await refreshCurrentPage(false, pageMeta.revision);
    }
  }
  if (meta.unresolved !== previous?.unresolved) await loadReview();
}

function scheduleRealtimeReconnect() {
  if (state.unloading || !state.meta?.editor) return;
  if (state.realtimeReconnectTimer) return;
  const delay = state.realtimeBackoff;
  const jitter = Math.floor(Math.random() * delay * 0.25);
  state.realtimeBackoff = Math.min(5000, Math.max(250, state.realtimeBackoff * 2));
  state.realtimeReconnectTimer = setTimeout(() => {
    state.realtimeReconnectTimer = null;
    connectRealtime();
  }, delay + jitter);
}

function connectRealtime() {
  if (!state.meta?.editor || typeof WebSocket === "undefined") return;
  if (
    state.realtime &&
    (state.realtime.readyState === WebSocket.OPEN || state.realtime.readyState === WebSocket.CONNECTING)
  ) {
    return;
  }
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  let socket;
  try {
    socket = new WebSocket(`${scheme}://${location.host}/ws`);
  } catch {
    scheduleRealtimeReconnect();
    return;
  }
  state.realtime = socket;
  socket.onopen = () => {
    if (state.realtime !== socket) return;
    state.realtimeConnected = true;
    state.realtimeBackoff = 250;
    resyncRealtime().catch((error) => setStatus(error.message, "error"));
  };
  socket.onmessage = (message) => {
    if (state.realtime !== socket) return;
    let event;
    try {
      event = JSON.parse(message.data);
    } catch {
      return;
    }
    if (!event || typeof event.type !== "string") return;
    handleRealtimeEvent(event).catch((error) => setStatus(error.message, "error"));
  };
  const closed = () => {
    if (state.realtime !== socket) return;
    state.realtime = null;
    state.realtimeConnected = false;
    socket.onopen = null;
    socket.onmessage = null;
    socket.onclose = null;
    socket.onerror = null;
    scheduleRealtimeReconnect();
  };
  socket.onclose = closed;
  socket.onerror = () => {
    try {
      socket.close();
    } catch {
      // already closed
    }
    closed();
  };
}

async function resyncRealtime() {
  const previous = state.meta;
  const presenceVersion = state.presenceVersion;
  const meta = await api("GET", "/api/meta");
  adoptMeta(meta, presenceVersion);
  if (meta.settings) {
    if (isSettingsFieldActive()) state.pendingSettingsRefresh = true;
    else fillSettings(meta.settings);
  }
  if (editing()) await loadReview();
  if (state.current !== null && state.current !== undefined && state.page) {
    const pageMeta = meta.pages?.find((page) => page.page === state.current);
    if (pageMeta && pageMeta.revision !== state.page.revision && state.mutating === 0) {
      if (isLocalDraftActive()) showRemoteNotice(state.current, pageMeta.revision);
      else await refreshCurrentPage(false, pageMeta.revision);
    }
  } else if (meta.unresolved !== previous?.unresolved) {
    await loadReview();
  }
}

async function handleRealtimeEvent(event) {
  switch (event.type) {
    case "hello":
      return;
    case "page-changed": {
      const entry = state.meta?.pages?.find((page) => page.page === event.page);
      if (entry && Number.isInteger(event.revision)) entry.revision = event.revision;
      if (
        event.page === state.current &&
        state.page &&
        event.revision !== state.page.revision &&
        state.mutating === 0
      ) {
        if (isLocalDraftActive()) {
          showRemoteNotice(event.page, event.revision);
        } else {
          const applied = await refreshCurrentPage(false, event.revision);
          if (!applied && isLocalDraftActive()) showRemoteNotice(event.page, event.revision);
        }
      }
      scheduleMetaRefresh();
      return;
    }
    case "review-changed": {
      if (typeof event.unresolved === "number") state.meta.unresolved = event.unresolved;
      await loadReview();
      scheduleMetaRefresh();
      return;
    }
    case "presence-changed": {
      state.presenceVersion += 1;
      if (state.meta) state.meta.presence = event.presence;
      renderPresence(event.presence);
      return;
    }
    case "settings-changed": {
      if (isSettingsFieldActive()) {
        state.pendingSettingsRefresh = true;
      } else {
        await refreshMeta();
      }
      return;
    }
    case "meta-changed":
      await refreshMeta();
      return;
    default:
      return;
  }
}

function buildPresets() {
  const box = $("sizes");
  box.innerHTML = "";
  for (const preset of state.meta.presets) {
    const button = document.createElement("button");
    button.textContent = preset.label;
    button.dataset.id = preset.id;
    button.classList.toggle("active", preset.id === state.preset);
    button.onclick = () => {
      state.preset = preset.id;
      box.querySelectorAll("button").forEach((other) => {
        other.classList.toggle("active", other === button);
      });
      applyViewport();
      queueUiSave();
    };
    box.append(button);
  }
}

function bindEditor() {
  $("undo").onclick = () => stepHistory(false);
  $("redo").onclick = () => stepHistory(true);
  $("mode-select").onclick = () => setMode("select");
  $("mode-add").onclick = () => setMode("add");
  $("mode-figure").onclick = () => setMode("figure");
  $("mode-text").onclick = () => setMode("text");
  $("delete").onclick = () => deleteSelected();
  $("save-project").onclick = (event) => saveProject(event.shiftKey);
  $("export").onclick = () => exportBook();
  $("save-settings").onclick = () => saveSettings();
  $("save-defaults").onclick = () => saveSettings(true);
  $("redetect").onclick = () => redetect();

  $("overlay").addEventListener("pointerdown", (event) => {
    if (event.target !== $("overlay")) return;
    if (state.mode === "text") {
      startTextBox(event);
      return;
    }
    if (state.mode === "add" || state.mode === "figure") {
      addRegion(event);
      return;
    }
    const at = point(event);
    const index = state.page?.text.findIndex(
      (block) =>
        at.x >= block.rect.x0 &&
        at.x <= block.rect.x1 &&
        at.y >= block.rect.y0 &&
        at.y <= block.rect.y1
    );
    if (index !== undefined && index >= 0) {
      focusBlock(index);
      return;
    }
    clearSelection();
  });
  $("overlay").addEventListener("pointermove", (event) => {
    if (!state.page || state.page.text.length === 0) return;
    const at = point(event);
    const index = state.page.text.findIndex(
      (block) =>
        at.x >= block.rect.x0 &&
        at.x <= block.rect.x1 &&
        at.y >= block.rect.y0 &&
        at.y <= block.rect.y1
    );
    setHovered(index < 0 ? null : index);
  });
  $("overlay").addEventListener("pointerleave", () => setHovered(null));

  // Fade the findings panel while the pointer is on it or within 50 px, so the
  // page behind it can be read and edited. It keeps `pointer-events: none`, so
  // the press goes to the page underneath.
  document.addEventListener("pointermove", (event) => {
    const panel = $("page-findings");
    if (!panel || panel.hidden) return;
    const box = panel.getBoundingClientRect();
    const dx = Math.max(box.left - event.clientX, 0, event.clientX - box.right);
    const dy = Math.max(box.top - event.clientY, 0, event.clientY - box.bottom);
    panel.classList.toggle("dim", Math.hypot(dx, dy) <= 50);
  });
}

function readInspectorOpen() {
  return /(?:^|; )s2e-inspector=open/.test(document.cookie);
}

function writeInspectorOpen(open) {
  document.cookie = `s2e-inspector=${open ? "open" : "closed"}; path=/; max-age=31536000; SameSite=Lax`;
}

function toggleSidebar(force) {
  const sidebar = $("sidebar");
  const open =
    force === undefined ? !sidebar.classList.contains("open") : force;
  sidebar.classList.toggle("open", open);
  const toggle = $("sidebar-toggle");
  toggle.textContent = open ? "\u00d7" : "\u22ef";
  toggle.title = open ? "Close inspector" : "Open inspector";
  if (force === undefined) writeInspectorOpen(open);
}

function showTab(name) {
  state.insTab = name;
  document.querySelectorAll(".tabs button[data-tab]").forEach((button) => {
    button.classList.toggle("active", button.dataset.tab === name);
  });
  for (const tab of INSPECTOR_TABS) {
    $(tab).hidden = tab !== name;
  }
  renderSelection();
  updateUrl();
  syncModeLinks();
}

function editing() {
  return Boolean(state.meta?.editor) && state.editMode && !state.meta?.read_only;
}

function applyMode(edit, push, persist = true) {
  if (!state.meta?.editor) return;
  state.editMode = edit;
  state.modePath = edit ? "/" : "/edit";
  const label = edit ? "Preview" : "Edit";
  const icon = edit ? EYE_ICON : PENCIL_ICON;
  for (const link of [$("view-link"), $("sidebar-view-link")]) {
    link.title = label;
    link.setAttribute("aria-label", label);
    link.innerHTML = icon;
  }
  document.body.classList.toggle("read-only", !edit);
  document.body.classList.toggle("inspect", true);
  const reviewTab = document.querySelector('.tabs button[data-tab="review"]');
  if (reviewTab) reviewTab.hidden = !edit;
  if (!edit && state.insTab === "review") showTab("text");
  setSettingsDisabled(!edit);
  if (edit) {
    if (state.page) renderOverlays();
  } else {
    $("overlay").innerHTML = "";
  }
  renderSelection();
  renderFindings();
  syncHistory(state.page);
  if (push) {
    const params = new URLSearchParams(location.search);
    if (state.current !== null && state.current !== undefined) {
      params.set("page", state.current + 1);
    }
    params.set("insTab", state.insTab || "text");
    history.pushState(null, "", `${edit ? "/edit" : "/"}?${params.toString()}`);
  }
  syncModeLinks();
  if (persist) queueUiSave();
}

function unresolvedReviews() {
  return state.review.filter((entry) => entry.status !== "resolved");
}

const FINDING_LABELS = {
  possible_figure: "Possible figure",
  zero_regions: "No regions",
  text_inside_region: "Text inside a region",
  region_clips_block: "Crop clips text",
  region_aspect_outlier: "Odd crop shape",
  notation_outside_region: "Notation outside a crop",
  page_image_dropped: "Image page dropped",
  scrambled_reading_order: "Reading order",
  angle_spread: "Skew",
  missing_drop_cap: "Missing drop cap",
  illegible_text: "Illegible text",
};

function findingLabel(kind) {
  return FINDING_LABELS[kind] || String(kind).replace(/_/g, " ");
}

/// Reading order, the same order the server sends: the row above and below a
/// page are the pages around it in the book.
function sortReview() {
  state.review.sort((a, b) => a.page - b.page);
}

function reviewKindCounts() {
  const counts = new Map();
  for (const entry of state.review) {
    for (const finding of entry.findings) {
      counts.set(finding.kind, (counts.get(finding.kind) || 0) + 1);
    }
  }
  return [...counts].sort((a, b) =>
    findingLabel(a[0]).localeCompare(findingLabel(b[0]))
  );
}

function filteredReview() {
  if (state.reviewFilter === "all") return state.review;
  return state.review.filter((entry) =>
    entry.findings.some((finding) => finding.kind === state.reviewFilter)
  );
}

async function loadReview() {
  if (!editing()) {
    state.review = [];
    updateReviewUi();
    return;
  }
  try {
    state.review = await api("GET", "/api/review");
  } catch (error) {
    state.review = [];
    setStatus(error.message, "error");
  }
  updateReviewUi();
}

function updateReviewUi() {
  sortReview();
  renderReview();
  revealCurrentReview();
  const pending = unresolvedReviews().length;

  const badge = $("review-badge");
  badge.hidden = !editing() || pending === 0;
  $("review-badge-count").textContent = pending;
  badge.title = `${pending} page${pending === 1 ? "" : "s"} pending review — open review`;
  badge.setAttribute("aria-label", badge.title);

  updateSplitAction();
}

/// Keeps the row of the page in the viewer on screen, so the row the split
/// control is about is always the one in sight.
function revealCurrentReview() {
  if (state.insTab !== "review") return;
  const row = document.querySelector("#review .review-row.current");
  if (row) row.scrollIntoView({ block: "nearest" });
}

function reviewEmpty(text) {
  const empty = document.createElement("p");
  empty.className = "review-empty";
  empty.textContent = text;
  return empty;
}

function reviewTools() {
  const tools = document.createElement("div");
  tools.className = "review-tools";

  const counts = reviewKindCounts();
  if (
    state.reviewFilter !== "all" &&
    !counts.some(([kind]) => kind === state.reviewFilter)
  ) {
    state.reviewFilter = "all";
  }

  const filter = document.createElement("select");
  filter.id = "review-filter";
  filter.title = "Show only pages with one finding kind";
  filter.setAttribute("aria-label", filter.title);
  const all = document.createElement("option");
  all.value = "all";
  all.textContent = `All findings · ${state.review.length}`;
  filter.append(all);
  for (const [kind, count] of counts) {
    const option = document.createElement("option");
    option.value = kind;
    option.textContent = `${findingLabel(kind)} · ${count}`;
    filter.append(option);
  }
  filter.value = state.reviewFilter;
  filter.onchange = () => {
    state.reviewFilter = filter.value;
    renderReview();
  };

  const pending = filteredReview().filter((entry) => entry.status !== "resolved");
  const resolve = document.createElement("button");
  resolve.type = "button";
  resolve.id = "review-resolve";
  resolve.disabled = pending.length === 0;
  resolve.textContent =
    pending.length === 0 ? "Nothing pending" : `Resolve ${pending.length}`;
  resolve.title =
    state.reviewFilter === "all"
      ? "Mark every pending page resolved"
      : `Mark every pending page with "${findingLabel(state.reviewFilter)}" resolved`;
  resolve.onclick = () => resolveFiltered();
  tools.append(filter, resolve);
  return tools;
}

function findingDot(severity) {
  const dot = document.createElement("span");
  dot.className = `finding-dot sev-${severity || 0}`;
  dot.setAttribute("aria-hidden", "true");
  return dot;
}

function reviewRow(entry) {
  const row = document.createElement("div");
  row.className = `review-row ${entry.status}`;
  row.classList.toggle("current", entry.page === state.current);
  row.setAttribute("role", "button");
  row.tabIndex = 0;
  row.title = "Open this page";

  const head = document.createElement("div");
  head.className = "review-head";

  const page = document.createElement("span");
  page.textContent = `pag ${entry.page + 1}`;
  const count = document.createElement("span");
  count.className = "review-count";
  count.textContent =
    entry.findings.length === 1
      ? "1 finding"
      : `${entry.findings.length} findings`;

  const status = document.createElement(
    entry.status === "resolved" ? "button" : "span"
  );
  status.className = "review-status";
  status.textContent = entry.status;
  if (entry.status === "resolved") {
    status.type = "button";
    status.title = "Mark as pending again";
    status.onclick = (event) => {
      event.stopPropagation();
      setReviewStatus(entry.page, "pending");
    };
  }

  head.append(page, count, status);

  if (entry.status !== "resolved") {
    const check = document.createElement("button");
    check.className = "review-check icon-button";
    check.type = "button";
    check.title = "Mark page resolved";
    check.setAttribute("aria-label", check.title);
    check.innerHTML = CHECK_ICON;
    check.onclick = (event) => {
      event.stopPropagation();
      setReviewStatus(entry.page, "resolved");
    };
    head.append(check);
  }
  row.append(head);

  const findings = document.createElement("ul");
  findings.className = "review-findings";
  for (const finding of entry.findings) {
    const item = document.createElement("li");
    const label = document.createElement("span");
    label.className = "finding-kind";
    label.textContent = findingLabel(finding.kind);
    const detail = document.createElement("span");
    detail.className = "finding-detail";
    detail.textContent = ` — ${finding.detail}`;
    item.append(findingDot(finding.severity), label, detail);
    findings.append(item);
  }
  row.append(findings);

  const open = async () => {
    await selectPage(entry.page);
    closeSidebar();
  };
  row.onclick = open;
  row.onkeydown = (event) => {
    if (event.target !== row) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      open();
    }
  };
  return row;
}

function renderReview() {
  const box = $("review");
  box.innerHTML = "";

  if (state.review.length === 0) {
    box.append(reviewEmpty("No findings"));
    return;
  }

  box.append(reviewTools());

  const entries = filteredReview();
  if (entries.length === 0) {
    box.append(reviewEmpty("No pages with that finding"));
    return;
  }
  for (const entry of entries) box.append(reviewRow(entry));
}

/// Resolves the pages the filter currently shows, after a confirm. One request
/// and one history entry per page, so each resolved page can be undone.
async function resolveFiltered() {
  const pending = filteredReview().filter((entry) => entry.status !== "resolved");
  if (pending.length === 0) return;
  const what =
    state.reviewFilter === "all"
      ? `all ${pending.length} pending pages`
      : `the ${pending.length} pending page${
          pending.length === 1 ? "" : "s"
        } with "${findingLabel(state.reviewFilter)}"`;
  if (!(await appConfirm(`Mark ${what} resolved?`))) return;

  const busy = setBusyStatus("resolving…");
  try {
    const payload =
      state.reviewFilter === "all" ? {} : { kind: state.reviewFilter };
    state.review = await api("POST", "/api/review/resolve", payload);
    for (const entry of state.review) {
      const metaPage = state.meta.pages.find((item) => item.page === entry.page);
      if (metaPage) {
        metaPage.review = entry.status;
        metaPage.findings = entry.findings.length;
      }
    }
    if (state.page && pending.some((entry) => entry.page === state.current)) {
      adoptPage(await api("GET", `/api/page/${state.current}`));
      renderText();
    }
    markDirty();
    updateReviewUi();
    clearBusyStatus(busy);
    setStatus(
      `${pending.length} page${pending.length === 1 ? "" : "s"} resolved`,
      "success"
    );
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
  }
}

async function setReviewStatus(page, status, silent = false) {
  try {
    const entry = await api("PUT", `/api/page/${page}/review`, {
      status,
      record: !silent,
    });
    const index = state.review.findIndex((item) => item.page === page);
    if (index >= 0) {
      state.review[index] = entry;
    } else if (entry.findings.length > 0) {
      state.review.push(entry);
    }
    const metaPage = state.meta.pages.find((item) => item.page === page);
    if (metaPage) {
      metaPage.review = entry.status;
      metaPage.findings = entry.findings.length;
    }
    if (state.page && state.current === page) {
      state.page.review = entry.status;
      if (entry.history) setHistory(entry.history);
      renderFindings();
    }
    if (!silent) markDirty();
    updateReviewUi();
  } catch (error) {
    if (!silent) setStatus(error.message, "error");
  }
}

function closeSidebar() {
  toggleSidebar(false);
  writeInspectorOpen(false);
}

/// The next pending page in queue order after the current one, wrapping.
function nextUnresolved() {
  if (unresolvedReviews().length === 0) return null;
  const at = state.review.findIndex((entry) => entry.page === state.current);
  if (at < 0) {
    return state.review.find((entry) => entry.status !== "resolved").page;
  }
  for (let step = 1; step <= state.review.length; step += 1) {
    const entry = state.review[(at + step) % state.review.length];
    if (entry.status !== "resolved") return entry.page;
  }
  return null;
}

/// The pending page before the current one in queue order, wrapping.
function previousUnresolved() {
  if (unresolvedReviews().length === 0) return null;
  const at = state.review.findIndex((entry) => entry.page === state.current);
  if (at < 0) {
    const pending = state.review.filter((entry) => entry.status !== "resolved");
    return pending[pending.length - 1].page;
  }
  for (let step = 1; step <= state.review.length; step += 1) {
    const entry =
      state.review[(at - step + state.review.length) % state.review.length];
    if (entry.status !== "resolved") return entry.page;
  }
  return null;
}

function updateSplitAction() {
  const button = $("split-action");
  if (!button) return;

  if (!editing() || unresolvedReviews().length === 0) {
    button.hidden = true;
    return;
  }

  const entry = state.review.find((item) => item.page === state.current);
  const pendingHere = Boolean(entry) && entry.status !== "resolved";
  button.hidden = false;
  button.dataset.state = entry ? entry.status : "none";
  button.classList.toggle("check", pendingHere);
  button.classList.toggle("next", !pendingHere);
  button.innerHTML = pendingHere ? CHECK_ICON : NEXT_ICON;
  button.title = pendingHere
    ? "Resolve and go to the next finding (Cmd Enter)"
    : "Go to the next finding (Cmd Enter)";
  button.setAttribute("aria-label", button.title);
}

async function splitAction() {
  const entry = state.review.find((item) => item.page === state.current);
  if (entry && entry.status !== "resolved") {
    await setReviewStatus(state.current, "resolved");
  }
  const next = nextUnresolved();
  if (next === null) {
    setStatus("All findings resolved", "success");
    return;
  }
  await selectPage(next);
}

function setSettingsDisabled(disabled) {
  document.querySelectorAll("#settings input, #settings select").forEach((control) => {
    control.disabled = disabled;
  });
}

async function selectPage(index) {
  try {
    const entry = state.meta.pages.find((page) => page.page === index);
    if (!entry) throw new Error(`page ${index + 1} is not loaded`);

    state.current = index;
    state.selectedId = null;
    renderPresence(state.meta.presence);
    reportPresence(index);
    updateUrl();
    syncModeLinks();
    if (editing() && entry.findings > 0 && entry.review === "pending") {
      await setReviewStatus(index, "visited", true);
    }
    $("page-input").value = index + 1;
    $("page-count").textContent = `/ ${state.meta.pages.length}`;
    $("kind").textContent = entry.kind;

    if (!state.meta.read_only || (state.meta.editor && entry.ready !== false)) {
      adoptPage(await api("GET", `/api/page/${index}`));
      renderText();
    } else {
      state.page = null;
    }

    const image = $("page-image");
    layoutPdfColumn();
    image.src = await assetUrl(`/pdf/${index}.png`);
    if (image.complete) {
      fitPage();
      if (editing()) renderOverlays();
    }

    renderPreview();
    updateSplitAction();
    updateReviewUi();
    setStatus("");
    queueUiSave();
  } catch (error) {
    setStatus(error.message, "error");
  }
}

/// The web client turns a server path into a Blob URL because its data lives in
/// a worker; the desktop app uses the path as-is.
async function assetUrl(path) {
  return window.s2eUrl ? window.s2eUrl(path) : path;
}

async function renderPreview() {
  const frame = $("epub");
  const notice = $("notice");

  if (state.meta.read_only && !state.meta.editor) {
    const entry = state.meta.pages.find((page) => page.page === state.current);
    if (!entry || !entry.has_content || !entry.anchor) {
      frame.src = "about:blank";
      notice.hidden = false;
      notice.textContent = "no content on this page";
      return;
    }
    notice.hidden = true;
    frame.src = await assetUrl(`/epub/ch/${entry.chapter}.xhtml#${entry.anchor}`);
    applyViewport();
    return;
  }

  const page = state.page;
  if (!page || (page.text.length === 0 && page.regions.length === 0)) {
    frame.src = "about:blank";
    notice.hidden = false;
    notice.textContent = "no content on this page";
    applyViewport();
    return;
  }
  notice.hidden = true;
  frame.src = await assetUrl(`/api/page/${state.current}/preview?rev=${page.revision}`);
  applyViewport();
}

// Mirrors the 14px padding on both sides of `.pane`.
const PAGE_PADDING = 28;
// The EPUB pane never shrinks below this slice of the window.
const MIN_PREVIEW_WIDTH = 320;

/// Gives the PDF pane the width its page needs at full height, so the page is
/// never narrowed by the column; the EPUB pane keeps the rest.
function layoutPdfColumn() {
  const main = document.querySelector("main");
  const pane = main && main.querySelector(".pane");
  if (!main || !pane) return;

  const image = $("page-image");
  const size = state.page && state.page.size;
  const ratio =
    image.naturalWidth && image.naturalHeight
      ? image.naturalWidth / image.naturalHeight
      : size && size[1]
        ? size[0] / size[1]
        : null;
  if (!ratio) return;

  const available = Math.max(1, pane.clientHeight - PAGE_PADDING);
  // Landscape pages and narrow windows stop growing here so the preview keeps
  // a usable slice; the page is then width-limited, never cropped.
  const max = Math.max(
    PAGE_PADDING + 1,
    main.clientWidth - Math.max(MIN_PREVIEW_WIDTH, main.clientWidth * 0.3)
  );
  const width = clamp(
    Math.ceil(ratio * available) + PAGE_PADDING,
    PAGE_PADDING + 1,
    max
  );
  main.style.setProperty("--pdf-column", `${width}px`);
}

/// Fits the whole PDF page inside the left column, preserving its aspect.
function fitPage() {
  layoutPdfColumn();
  const image = $("page-image");
  if (!image.naturalWidth || !image.naturalHeight) return;
  const pane = image.closest(".pane");
  const availableWidth = Math.max(1, pane.clientWidth - PAGE_PADDING);
  const availableHeight = Math.max(1, pane.clientHeight - PAGE_PADDING);
  const scale = Math.min(
    availableWidth / image.naturalWidth,
    availableHeight / image.naturalHeight
  );
  const wrap = $("page-wrap");
  wrap.style.width = `${Math.round(image.naturalWidth * scale)}px`;
  wrap.style.height = `${Math.round(image.naturalHeight * scale)}px`;
  // The column resize shrank the EPUB pane: keep the preview fitted.
  if (state.meta?.presets?.length) applyViewport();
}

function updateOrientationButton() {
  const portrait = state.orientation === "portrait";
  $("orientation").title = portrait ? "Landscape" : "Portrait";
  $("orientation").setAttribute(
    "aria-label",
    portrait ? "Switch to landscape" : "Switch to portrait"
  );
}

function applyProjectUi(ui) {
  if (ui.font_family) $("font-family").value = ui.font_family;
  if (ui.font_size) $("font-size").value = clamp(ui.font_size, 12, 32);
  if (ui.font_family || ui.font_size) {
    writeReadingStyle();
    applyReadingStyle();
  }
  if (ui.reading_theme === "dark" || ui.reading_theme === "light") {
    writeReadingTheme(ui.reading_theme);
    updateReadingThemeButton();
    applyReadingTheme();
  }
  updateFitButton();
  applyViewport();
}

function uiPayload() {
  return {
    preset: state.preset,
    orientation: state.orientation,
    fit: state.viewportFit,
    font_family: $("font-family").value,
    font_size: Number($("font-size").value),
    reading_theme: readReadingTheme(),
    mode: state.editMode ? "edit" : "preview",
    current_page: state.current,
  };
}

function queueUiSave() {
  if (!state.meta?.editor) return;
  uiSavePending = true;
  if (uiSaveRunning) return;
  uiSaveRunning = true;
  (async () => {
    while (uiSavePending) {
      uiSavePending = false;
      await saveUiSettings();
    }
    uiSaveRunning = false;
  })();
}

async function saveUiSettings() {
  const payload = uiPayload();
  // The browser build has no config file: keep its own view state locally.
  if (hasWebViewStorage()) {
    const stored = readWebView() || { ui: {}, pages: {} };
    const { current_page, ...ui } = payload;
    stored.ui = { ...(stored.ui || {}), ...ui };
    if (state.meta?.source && Number.isInteger(current_page)) {
      stored.pages = stored.pages || {};
      stored.pages[state.meta.source] = current_page;
    }
    writeWebView(stored);
  }
  try {
    await api("PUT", "/api/ui", payload);
  } catch (error) {
    setStatus(error.message, "error");
  }
}

function markDirty() {
  if (!state.meta?.bundle && state.meta?.project) return;
  state.dirty = true;
  $("save-project").classList.add("dirty");
  syncNativeDirty(true);
}

function clearDirty() {
  state.dirty = false;
  $("save-project").classList.remove("dirty");
  syncNativeDirty(false);
}

/// Mirrors the dirty dot into the desktop shell, which intercepts the window
/// close and asks the page to decide.
function syncNativeDirty(dirty) {
  const invoke = s2eTauriInvoke();
  if (!invoke) return;
  invoke("set_dirty", { dirty }).catch(() => {});
}

/// The desktop window wants to close. Offer to write the bundle first; the shell
/// waits for `close_now` or keeps the window open.
async function closeWithGuard() {
  if (!state.dirty) {
    await closeWindow();
    return;
  }
  const answer = await appChoose(
    "This session has changes that are not in a bundle yet. Save before closing?",
    { ok: "Save and close", alt: "Close without saving", danger: false }
  );
  if (answer === "cancel") return;
  if (answer === "alt") {
    await closeWindow();
    return;
  }
  await saveProject();
  if (!state.dirty) await closeWindow();
}

async function closeWindow() {
  const invoke = s2eTauriInvoke();
  if (!invoke) return;
  try {
    await invoke("close_now");
  } catch (error) {
    setStatus(String(error), "error");
  }
}

/// Adopts a page payload (from a GET or an edit response) and refreshes what
/// the undo and redo controls can do.
function adoptPage(value) {
  state.page = value;
  syncHistory(value);
  return value;
}

function syncHistory(page) {
  setHistory(page?.history);
}

function setHistory(counts) {
  state.history = { undo: counts?.undo || 0, redo: counts?.redo || 0 };
  $("undo").disabled = !editing() || state.history.undo === 0;
  $("redo").disabled = !editing() || state.history.redo === 0;
}

async function stepHistory(forward) {
  if (!editing() || !state.page) return;
  const busy = setBusyStatus(forward ? "redoing…" : "undoing…");
  try {
    const path = forward ? "redo" : "undo";
    const value = await api("POST", `/api/page/${state.current}/${path}`);
    adoptPage(value);
    state.selectedId = null;
    state.selectedText = null;
    renderOverlays();
    renderText();
    renderPreview();
    await loadReview();
    markDirty();
    clearBusyStatus(busy);
    setStatus(forward ? "redone" : "undone", "success");
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
  }
}

/// Pixels per CSS inch the browser assumes when the display is unknown.
const CSS_DPI = 96;

function screenKey() {
  return `${screen.width}x${screen.height}@${window.devicePixelRatio}`;
}

/// Asks the local server which display the page is on. The server reads the
/// panel size from the OS; the browser only knows how many CSS px it spans.
async function refreshDisplay() {
  const key = screenKey();
  try {
    const data = await api(
      "GET",
      `/api/display?w=${screen.width}&h=${screen.height}&dpr=${window.devicePixelRatio}`
    );
    state.display = data.display || null;
  } catch {
    state.display = null;
  }
  state.displayKey = key;
  applyViewport();
}

/// Re-measures when the browser moves to another display or the zoom changes.
function checkDisplay() {
  if (screenKey() !== state.displayKey) refreshDisplay();
}

/// The dppx media query only fires when the ratio changes; re-arm it after
/// every change. The poll below covers displays that share a dpr.
function watchResolution() {
  const query = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
  query.addEventListener(
    "change",
    () => {
      watchResolution();
      checkDisplay();
    },
    { once: true }
  );
}

/// Scale that draws the panel at its real size. Each axis uses its own mm
/// ratio and the smaller scale wins.
function physicalScale(preset, width, height, landscape) {
  const panelW = landscape ? preset.height_mm : preset.width_mm;
  const panelH = landscape ? preset.width_mm : preset.height_mm;
  const display = state.display;
  const sx = display
    ? (panelW * screen.width) / (width * display.mm_w)
    : ((panelW / 25.4) * CSS_DPI) / width;
  const sy = display
    ? (panelH * screen.height) / (height * display.mm_h)
    : ((panelH / 25.4) * CSS_DPI) / height;
  return Math.min(sx, sy);
}

function updateFitButton() {
  const button = $("fit-view");
  button.classList.toggle("active", state.viewportFit);
  button.title = state.viewportFit ? "Actual size" : "Fit to available space";
  button.setAttribute("aria-label", button.title);
}

function applyViewport() {
  const preset =
    state.meta.presets.find((candidate) => candidate.id === state.preset) ||
    state.meta.presets[0];
  const landscape = state.orientation === "landscape";
  const width = landscape ? preset.height : preset.width;
  const height = landscape ? preset.width : preset.height;
  const natural = physicalScale(preset, width, height, landscape);

  const frame = $("epub");
  const wrap = $("frame-wrap");
  const pane = frame.closest(".pane");
  const fit = Math.min(
    (pane.clientWidth - 28) / width,
    (pane.clientHeight - 28) / height
  );
  const scale = state.viewportFit ? fit : natural;

  frame.style.width = width + "px";
  frame.style.height = height + "px";
  frame.style.transform = `scale(${scale})`;
  wrap.style.width = Math.round(width * scale) + "px";
  wrap.style.height = Math.round(height * scale) + "px";

  const badge = $("scale-badge");
  if (state.viewportFit) {
    const percent = Math.round((scale / natural) * 100);
    badge.hidden = percent >= 100;
    badge.textContent = `${percent}%`;
    badge.classList.remove("warn");
    badge.title = `Fitted to ${percent}% of the device's real size`;
  } else if (state.display) {
    const ppi = Math.round(screen.width / (state.display.mm_w / 25.4));
    badge.hidden = false;
    badge.textContent = "100%";
    badge.classList.remove("warn");
    badge.title = `Real size on a ${ppi} ppi display`;
  } else {
    badge.hidden = false;
    badge.textContent = "estimated";
    badge.classList.add("warn");
    badge.title = hasTauri()
      ? "The display size is unknown; assuming 96 dpi"
      : "The web version cannot measure your screen, so this size is only an " +
        "estimate. Download the desktop app for a true-size preview: " +
        "https://github.com/Sarctiann/score2ebook/releases";
  }
}

function move(delta) {
  if (!state.meta || !state.meta.pages.length) return;
  const index = state.meta.pages.findIndex((page) => page.page === state.current);
  const next = clamp(index + delta, 0, state.meta.pages.length - 1);
  if (next !== index) selectPage(state.meta.pages[next].page);
}

function syncModeLinks() {
  if (!state.modePath) return;
  const params = new URLSearchParams();
  if (state.current !== null && state.current !== undefined) {
    params.set("page", state.current + 1);
  }
  params.set("insTab", state.insTab || "text");
  const href = `${state.modePath}?${params.toString()}`;
  for (const link of [$("view-link"), $("sidebar-view-link")]) link.href = href;
}

function jump(pageNumber) {
  if (!Number.isInteger(pageNumber) || pageNumber < 1) {
    $("page-input").value = (state.current ?? 0) + 1;
    return;
  }
  const index = pageNumber - 1;
  const known = state.meta.pages.some((page) => page.page === index);
  if (known) {
    selectPage(index);
  } else {
    setStatus(`page ${pageNumber} is not loaded`, "error");
  }
}

function setMode(mode) {
  state.mode = mode;
  $("mode-select").classList.toggle("active", mode === "select");
  $("mode-add").classList.toggle("active", mode === "add");
  $("mode-figure").classList.toggle("active", mode === "figure");
  $("mode-text").classList.toggle("active", mode === "text");
  document.body.classList.toggle(
    "adding",
    mode === "add" || mode === "figure" || mode === "text"
  );
  renderSelection();
}

/// The region or text block the inspector acts on; a region wins when both
/// fields somehow agree.
function selectedItem() {
  if (state.selectedId !== null) return { kind: "region", id: state.selectedId };
  if (state.selectedText !== null) return { kind: "text", id: state.selectedText };
  return null;
}

function findRegion(id) {
  return state.page?.regions.find((region) => region.id === id) || null;
}

function findTextBlock(id) {
  return state.page?.text.find((block) => block.id === id) || null;
}

function clearSelection() {
  state.selectedId = null;
  state.selectedText = null;
  applySelection();
}

/// Repaints the selected state on the page, the flow list and the inspector
/// without rebuilding them, so a click never interrupts an edit in progress.
function applySelection() {
  document.querySelectorAll(".region").forEach((element) => {
    element.classList.toggle(
      "selected",
      state.selectedId !== null && Number(element.dataset.id) === state.selectedId
    );
  });
  document.querySelectorAll("#overlay .text").forEach((element) => {
    element.classList.toggle(
      "selected",
      state.selectedText !== null &&
        Number(element.dataset.textId) === state.selectedText
    );
  });
  document.querySelectorAll("#text .flow-row").forEach((row) => {
    const selected =
      row.dataset.flowKind === "region"
        ? state.selectedId !== null &&
          Number(row.dataset.flowId) === state.selectedId
        : state.selectedText !== null &&
          Number(row.dataset.textId) === state.selectedText;
    row.classList.toggle("selected", selected);
  });
  renderSelection();
}

function selectionButton(label, title, action, disabled) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = label;
  button.title = title;
  button.disabled = Boolean(disabled);
  button.onclick = action;
  return button;
}

function renderSelection() {
  const box = $("selection");
  if (!box) return;
  box.innerHTML = "";
  const item = selectedItem();
  const visible = editing() && state.insTab === "text" && item !== null;
  box.hidden = !visible;
  if (!visible) return;

  const region = item.kind === "region" ? findRegion(item.id) : null;
  const block = item.kind === "text" ? findTextBlock(item.id) : null;
  if (!region && !block) {
    box.hidden = true;
    return;
  }

  const title = document.createElement("div");
  title.className = "selection-title";
  if (region) {
    const kind = region.kind === "figure" ? "Figure" : "Score";
    const width = Math.round(region.rect.x1 - region.rect.x0);
    const height = Math.round(region.rect.y1 - region.rect.y0);
    title.textContent = `${kind} region #${region.id} · ${width} × ${height} pt`;
  } else {
    title.textContent = `Text block #${block.id} · ${block.kind}`;
  }
  box.append(title);

  if (block) {
    const text = document.createElement("p");
    text.className = "selection-text";
    text.textContent = block.text;
    box.append(text);
  }
  if (region?.caption) {
    const caption = document.createElement("p");
    caption.className = "selection-text";
    caption.textContent = `Caption: ${region.caption}`;
    box.append(caption);
  }

  const actions = document.createElement("div");
  actions.className = "selection-actions";
  if (region) {
    const other = region.kind === "figure" ? "score" : "figure";
    actions.append(
      selectionButton(
        other === "figure" ? "As figure" : "As score",
        "A figure owns every block it touches; a score only the blocks it holds",
        () => runEdit({ op: "region", id: region.id, kind: other })
      ),
      selectionButton(
        "As text",
        "Remove the crop and return the text it absorbed to the page",
        () => runEdit({ op: "region", id: region.id, kind: null })
      )
    );
  } else {
    actions.append(
      selectionButton(
        "As figure",
        "Turn the block into a figure: its pixels, not its text, go into the book",
        () => runEdit({ op: "figure", block: block.id })
      )
    );
  }
  box.append(actions);

  const hint = document.createElement("p");
  hint.className = "hint";
  hint.textContent =
    "The Text tool groups the text inside a box and splits what the box cuts.";
  box.append(hint);
}

/// Applies one structural edit and adopts the page the server returns, with
/// the item it says to keep selected.
async function runEdit(edit) {
  const busy = setBusyStatus("saving…");
  try {
    const value = await api("POST", `/api/page/${state.current}/edit`, edit);
    const focus = value.focus;
    delete value.focus;
    adoptPage(value);
    state.selectedId = focus?.kind === "region" ? focus.id : null;
    state.selectedText = focus?.kind === "text" ? focus.id : null;
    renderOverlays();
    renderText();
    renderPreview();
    markDirty();
    clearBusyStatus(busy);
    setStatus("saved", "success");
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
    await reloadPage();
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
  if (!state.page || !editing()) return;
  const overlay = $("overlay");
  overlay.innerHTML = "";

  for (const block of state.page.absorbed) {
    const element = document.createElement("div");
    element.className = "absorbed";
    element.title = `absorbed: ${block.text}`;
    styleBox(element, block.rect);
    overlay.append(element);
  }
  state.page.text.forEach((block, index) => {
    const element = document.createElement("div");
    element.className =
      "text" + (block.id === state.selectedText ? " selected" : "");
    element.dataset.block = index;
    element.dataset.textId = block.id;
    element.title = `${block.kind}: ${block.text}`;
    styleBox(element, block.rect);
    overlay.append(element);
  });
  for (const region of state.page.regions) {
    overlay.append(buildRegion(region));
  }
}

function buildRegion(region) {
  const element = document.createElement("div");
  element.className =
    "region" +
    (region.kind === "figure" ? " figure" : "") +
    (region.id === state.selectedId ? " selected" : "");
  element.dataset.id = region.id;
  styleBox(element, region.rect);
  if (typeof region.angle_deg === "number") {
    element.style.transform = `rotate(${-region.angle_deg}deg)`;
  }
  element.addEventListener("mouseenter", () => setHoveredRegion(region.id, true));
  element.addEventListener("mouseleave", () => setHoveredRegion(region.id, false));

  element.addEventListener("pointerdown", (event) => {
    if (state.mode === "text") {
      startTextBox(event);
      return;
    }
    if (event.target.classList.contains("handle")) return;
    event.stopPropagation();
    selectRegion(region.id);
    startDrag(event, region, "move", element, false);
  });

  const rotate = document.createElement("span");
  rotate.className = "handle h-rotate";
  const rotateHint = "Press `SHIFT` to adjust every rect in the page";
  rotate.dataset.tooltip = rotateHint;
  rotate.setAttribute("aria-label", rotateHint);
  rotate.addEventListener("mouseenter", (event) => showTooltip(rotateHint, event));
  rotate.addEventListener("mouseleave", hideTooltip);
  rotate.addEventListener("pointerdown", (event) => {
    event.stopPropagation();
    hideTooltip();
    startRotate(event, region, element);
  });
  rotate.addEventListener("dblclick", (event) => {
    event.stopPropagation();
    region.angle_deg = null;
    saveRegions();
  });
  element.append(rotate);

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

let tooltipTimer = null;

function showTooltip(text, event) {
  clearTimeout(tooltipTimer);
  tooltipTimer = setTimeout(() => {
    const tip = $("tooltip");
    tip.textContent = text;
    tip.hidden = false;
    tip.style.left = `${event.clientX + 14}px`;
    tip.style.top = `${event.clientY + 12}px`;
  }, 200);
}

function hideTooltip() {
  clearTimeout(tooltipTimer);
  const tip = $("tooltip");
  if (tip) tip.hidden = true;
}

function automaticAngle(region) {
  const systems = (region.system_ids || [])
    .map((id) => state.page.systems?.[id])
    .filter(Boolean);
  if (!systems.length) return 0;
  const sum = systems.reduce((total, system) => total + (system.angle_deg || 0), 0);
  return sum / systems.length;
}

function startRotate(event, region, element) {
  event.preventDefault();
  const every = event.shiftKey;
  const targets = every ? state.page.regions.slice() : [region];
  const base = region.angle_deg ?? automaticAngle(region);
  const start = point(event);
  const bubble = document.createElement("span");
  bubble.className = "angle-bubble";
  element.append(bubble);
  const show = (angle) => {
    for (const target of targets) {
      target.angle_deg = angle;
      const box =
        target === region
          ? element
          : document.querySelector(`.region[data-id="${target.id}"]`);
      if (box) box.style.transform = `rotate(${-angle}deg)`;
    }
    bubble.textContent = `${angle.toFixed(1)}°${every ? " · all" : ""}`;
  };
  show(base);
  const onMove = (moveEvent) => {
    const current = point(moveEvent);
    // Horizontal drag: 0.1 degrees per PDF point, clamped to ±15. Dragging
    // right tilts the box clockwise, the way the eye expects a dial to turn.
    const delta = -(current.x - start.x) * 0.1;
    let angle = base + delta;
    angle = ((angle + 540) % 360) - 180;
    angle = Math.max(-15, Math.min(15, angle));
    show(Math.round(angle * 10) / 10);
  };
  const onUp = async () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    bubble.remove();
    await saveRegions();
    if (typeof region.angle_deg === "number") {
      setStatus(
        every
          ? `all crop angles set to ${region.angle_deg.toFixed(1)}°`
          : `crop angle ${region.angle_deg.toFixed(1)}°`,
        "success"
      );
    } else {
      setStatus("crop angle reset", "success");
    }
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

/// Text mode: drag a box and ask the server to recover what is written there.
function startTextBox(event) {
  if (!state.page || !editing()) return;
  const start = point(event);
  event.preventDefault();
  event.stopPropagation();

  const preview = document.createElement("div");
  preview.className = "text-box-preview";
  $("overlay").append(preview);
  const [pageWidth, pageHeight] = state.page.size;
  const corner = { x: start.x, y: start.y };
  const draw = () => {
    const x0 = Math.min(start.x, corner.x);
    const y0 = Math.min(start.y, corner.y);
    const x1 = Math.max(start.x, corner.x);
    const y1 = Math.max(start.y, corner.y);
    preview.style.left = `${(x0 / pageWidth) * 100}%`;
    preview.style.top = `${(y0 / pageHeight) * 100}%`;
    preview.style.width = `${((x1 - x0) / pageWidth) * 100}%`;
    preview.style.height = `${((y1 - y0) / pageHeight) * 100}%`;
  };
  draw();

  const onMove = (moveEvent) => {
    const at = point(moveEvent);
    corner.x = at.x;
    corner.y = at.y;
    draw();
  };
  const onUp = async () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    preview.remove();
    const box = {
      x0: Math.min(start.x, corner.x),
      y0: Math.min(start.y, corner.y),
      x1: Math.max(start.x, corner.x),
      y1: Math.max(start.y, corner.y),
    };
    if (box.x1 - box.x0 < 8 || box.y1 - box.y0 < 8) {
      setStatus("the box is too small", "error");
      return;
    }
    await recoverTextBox(box);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

async function recoverTextBox(rect) {
  const busy = setBusyStatus("reading the box…");
  try {
    const value = await api("POST", `/api/page/${state.current}/text-box`, { rect });
    const focus = value.focus || null;
    const merged = value.merged || 0;
    const split = value.split || 0;
    const empty = Boolean(value.empty);
    const absorbed = value.absorbed_count || 0;
    delete value.focus;
    delete value.merged;
    delete value.split;
    delete value.empty;
    delete value.absorbed_count;
    adoptPage(value);
    state.selectedId = null;
    state.selectedText = null;
    renderOverlays();
    renderText();
    renderPreview();
    markDirty();
    clearBusyStatus(busy);

    if (!focus) {
      setStatus(
        absorbed > 0 ? "absorbed into the crop" : "nothing recognised",
        "info"
      );
      return;
    }
    if (empty) {
      setStatus("nothing recognised: empty block created", "info");
    } else if (merged > 0 || split > 0) {
      const parts = [];
      if (merged > 0) parts.push(`${merged} merged`);
      if (split > 0) parts.push(`${split} split`);
      setStatus(`text grouped: ${parts.join(", ")}`, "success");
    } else {
      setStatus("text recovered", "success");
    }
    if (absorbed > 0) {
      const plural = absorbed === 1 ? "" : "s";
      setStatus(`${absorbed} block${plural} absorbed into the crop`, "info");
    }
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
    await reloadPage();
  }
}

function selectRegion(id) {
  state.selectedId = id;
  state.selectedText = null;
  applySelection();
}

function selectText(id) {
  state.selectedId = null;
  state.selectedText = id;
  applySelection();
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

const DUPLICATE_COVERAGE = 0.8;

function duplicateOf(rect, excludeId = null) {
  const area = (r) => Math.max(0, r.x1 - r.x0) * Math.max(0, r.y1 - r.y0);
  for (const candidate of state.page.regions) {
    if (candidate.id === excludeId) continue;
    const width =
      Math.min(rect.x1, candidate.rect.x1) - Math.max(rect.x0, candidate.rect.x0);
    const height =
      Math.min(rect.y1, candidate.rect.y1) - Math.max(rect.y0, candidate.rect.y0);
    if (width <= 0 || height <= 0) continue;
    const smaller = Math.min(area(rect), area(candidate.rect));
    if (smaller > 0 && (width * height) / smaller >= DUPLICATE_COVERAGE) {
      return candidate;
    }
  }
  return null;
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

    if (isNew) {
      // A new region grows from the press point in any direction: the two
      // corners are the press and the pointer, not a fixed south-east handle.
      rect.x0 = Math.min(original.x0, current.x);
      rect.y0 = Math.min(original.y0, current.y);
      rect.x1 = Math.max(original.x0, current.x);
      rect.y1 = Math.max(original.y0, current.y);
    } else if (mode === "move") {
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
      const duplicate = duplicateOf(rect);
      if (duplicate) {
        element.remove();
        selectRegion(duplicate.id);
        setStatus(`region #${duplicate.id} already covers that area`, "info");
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
  const kind = state.mode === "figure" ? "figure" : "score";
  const region = {
    id: 0,
    kind,
    rect: { x0: start.x, y0: start.y, x1: start.x, y1: start.y },
    system_ids: [],
    caption: null,
    source: "manual",
  };
  const element = document.createElement("div");
  element.className = "region selected" + (kind === "figure" ? " figure" : "");
  element.dataset.id = "0";
  styleBox(element, region.rect);
  $("overlay").append(element);
  state.selectedId = 0;
  startDrag(event, region, "se", element, true);
}

async function saveRegions() {
  const busy = setBusyStatus("saving…");
  try {
    const adding = state.selectedId === 0;
    await api("PUT", `/api/page/${state.current}/regions`, state.page.regions);
    // The server re-absorbs the text a figure covers, so reload the page.
    adoptPage(await api("GET", `/api/page/${state.current}`));
    if (adding && state.page.regions.length) {
      state.selectedId = state.page.regions[state.page.regions.length - 1].id;
    } else if (!state.page.regions.some((region) => region.id === state.selectedId)) {
      state.selectedId = null;
    }
    state.selectedText = null;
    renderOverlays();
    renderText();
    renderPreview();
    markDirty();
    clearBusyStatus(busy);
    setStatus("saved", "success");
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
    await reloadPage();
  }
}

async function reloadPage() {
  try {
    adoptPage(await api("GET", `/api/page/${state.current}`));
    state.selectedId = null;
    state.selectedText = null;
    renderOverlays();
    renderText();
    renderPreview();
  } catch (error) {
    setStatus(error.message, "error");
  }
}

async function deleteSelected() {
  if (state.selectedId === null || state.selectedId === 0) return;
  await runEdit({ op: "region", id: state.selectedId, kind: null });
}

function renderText() {
  const box = $("text");
  box.innerHTML = "";
  if (!state.page) return;

  const byId = new Map(
    state.page.text.map((block, index) => [block.id, { block, index }])
  );
  const flow = state.page.flow || [];

  const heading = (title, count) => {
    const element = document.createElement("h3");
    element.textContent = `${title} (${count})`;
    box.append(element);
  };

  const textRow = (block, index, flowId) => {
    const row = document.createElement("div");
    row.className = "text-block flow-row";
    row.dataset.block = index;
    row.dataset.textId = block.id;
    row.dataset.flowKind = "text";
    row.dataset.flowId = flowId;
    row.dataset.blockKind = block.kind;

    const kind = document.createElement("span");
    kind.className = "kind flow-handle";
    kind.textContent = block.kind;
    kind.title = "Click to change the kind; drag to reorder";

    const value = document.createElement("div");
    value.className = "text-value";
    value.textContent = block.text;
    if (editing()) {
      value.contentEditable = "true";
      value.spellcheck = false;
      value.dataset.index = index;
      value.addEventListener("focus", () => {
        value.classList.add("editing");
        selectText(block.id);
      });
      value.addEventListener("blur", () => {
        value.classList.remove("editing");
        if (state.discardingLocalDraft) return;
        saveText(index, value.textContent);
      });
    }

    row.append(kind, value);
    row.addEventListener("mouseenter", () => setHovered(index));
    row.addEventListener("mouseleave", () => setHovered(null));
    if (editing()) {
      row.addEventListener("click", () => selectText(block.id));
    }
    attachFlowHandle(row, kind);
    return row;
  };

  const regionRow = (region) => {
    const row = document.createElement("div");
    row.className = "text-block flow-row region-row";
    row.dataset.flowKind = "region";
    row.dataset.flowId = region.id;

    const kind = document.createElement("span");
    kind.className = "kind flow-handle";
    kind.title = "Drag to reorder";
    const dot = document.createElement("span");
    dot.className = `flow-dot ${region.kind === "figure" ? "figure" : "score"}`;
    const label = region.kind === "figure" ? "Figure" : "Score";
    kind.append(dot, `${label} · #${region.id}`);

    row.append(kind);
    row.addEventListener("mouseenter", () => setHoveredRegion(region.id, true));
    row.addEventListener("mouseleave", () => setHoveredRegion(region.id, false));
    if (editing()) {
      row.addEventListener("click", () => selectRegion(region.id));
    }
    attachFlowHandle(row, kind);
    return row;
  };

  if (editing()) {
    const hint = document.createElement("p");
    hint.className = "hint";
    hint.textContent =
      "Click an item to select it, then reclassify it above. Drag a kind name to reorder the page.";
    box.append(hint);
  }

  heading("Page flow", flow.length);
  const list = document.createElement("div");
  list.className = "flow-list";
  for (const reference of flow) {
    if (reference.kind === "text") {
      const found = byId.get(reference.block);
      if (found) list.append(textRow(found.block, found.index, reference.block));
    } else {
      const region = state.page.regions.find(
        (item) => item.id === reference.region
      );
      if (region) list.append(regionRow(region));
    }
  }
  box.append(list);

  const furniture = state.page.text.filter(
    (block) => block.kind === "running_header"
  );
  if (furniture.length) {
    heading("Not in flow", furniture.length);
    for (const block of furniture) {
      const row = document.createElement("div");
      row.className = "text-block text-line-row";
      const kind = document.createElement("span");
      kind.className = "kind";
      kind.textContent = block.kind;
      const value = document.createElement("div");
      value.className = "text-value";
      value.textContent = block.text;
      row.append(kind, value);
      box.append(row);
    }
  }

  const absorbed = state.page.absorbed || [];
  if (absorbed.length) {
    heading("Absorbed (inside the image)", absorbed.length);
    for (const block of absorbed) {
      const row = document.createElement("div");
      row.className = "text-block text-line-row";
      const kind = document.createElement("span");
      kind.className = "kind";
      kind.textContent = block.kind;
      const value = document.createElement("div");
      value.className = "text-value";
      value.textContent = block.text;
      row.append(kind, value);
      box.append(row);
    }
  }

  applyRowStacking();
  applySelection();
  renderFindings();
}

/// Shows what the page under review is flagged for, in edit mode. The panel is
/// the page-level copy of the review row: same labels, same details.
function renderFindings() {
  const box = $("page-findings");
  if (!box) return;
  box.innerHTML = "";
  const page = state.page;
  if (!editing() || !page || !page.findings || page.findings.length === 0) {
    box.hidden = true;
    return;
  }

  const title = document.createElement("div");
  title.className = "page-findings-title";
  const status = page.review === "resolved" ? "resolved" : "needs a look";
  title.textContent =
    page.findings.length === 1
      ? `This page: 1 finding · ${status}`
      : `This page: ${page.findings.length} findings · ${status}`;
  box.append(title);

  const list = document.createElement("ul");
  for (const finding of page.findings) {
    const item = document.createElement("li");
    const label = document.createElement("span");
    label.className = "finding-kind";
    label.textContent = findingLabel(finding.kind);
    const detail = document.createElement("span");
    detail.className = "finding-detail";
    detail.textContent = ` — ${finding.detail}`;
    item.append(label, detail);
    list.append(item);
  }
  box.append(list);
  box.hidden = false;
}

function applyRowStacking() {
  document
    .querySelectorAll("#text .flow-row, #text .text-line-row")
    .forEach((row) => {
      const value = row.querySelector(".text-value");
      if (!value) return;
      row.classList.remove("stacked");
      const style = getComputedStyle(value);
      const lineHeight =
        parseFloat(style.lineHeight) || (parseFloat(style.fontSize) || 13) * 1.4;
      const height = value.getBoundingClientRect().height;
      row.classList.toggle("stacked", height > lineHeight * 1.6);
    });
}

function attachFlowHandle(row, handle) {
  if (!editing()) return;
  handle.addEventListener("pointerdown", (event) => startFlowRowDrag(event, row));
}

const BLOCK_KINDS = [
  ["prose", "Prose"],
  ["heading", "Heading"],
  ["subheading", "Subheading"],
  ["list_item", "List item"],
  ["note", "Note"],
  ["running_header", "Running header"],
  ["caption", "Caption"],
  ["footnote", "Footnote"],
];

let closeKindMenu = () => {};

/// A short click on a text row's kind opens a menu that changes the block's
/// kind. Dragging the same handle still reorders the flow.
function openKindMenu(row) {
  closeKindMenu();
  const blockId = Number(row.dataset.flowId);
  const block = state.page?.text.find((item) => item.id === blockId);
  if (!block) return;

  const menu = document.createElement("div");
  menu.className = "kind-menu";
  for (const [kind, label] of BLOCK_KINDS) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.classList.toggle("active", kind === block.kind);
    button.onclick = () => {
      closeKindMenu();
      if (kind !== block.kind) {
        runEdit({ op: "set_kind", block: blockId, kind });
      }
    };
    menu.append(button);
  }
  document.body.append(menu);

  const anchor = row.querySelector(".kind") || row;
  const at = anchor.getBoundingClientRect();
  menu.style.left = `${Math.max(
    8,
    Math.min(at.left, window.innerWidth - menu.offsetWidth - 8)
  )}px`;
  menu.style.top = `${Math.max(
    8,
    Math.min(at.bottom + 4, window.innerHeight - menu.offsetHeight - 8)
  )}px`;

  const outside = (event) => {
    if (!menu.contains(event.target)) closeKindMenu();
  };
  const onKey = (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closeKindMenu();
    }
  };
  const close = () => {
    menu.remove();
    document.removeEventListener("pointerdown", outside, true);
    document.removeEventListener("keydown", onKey, true);
    window.removeEventListener("resize", close);
    window.removeEventListener("scroll", close, true);
    if (closeKindMenu === close) closeKindMenu = () => {};
  };
  // The press that opened the menu is still bubbling; listen for the next one
  // only after it ends, or the menu closes itself.
  setTimeout(() => {
    if (!menu.isConnected) return;
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", onKey, true);
  }, 0);
  window.addEventListener("resize", close);
  window.addEventListener("scroll", close, true);
  closeKindMenu = close;
}

function flowRows() {
  return [...document.querySelectorAll("#text .flow-row")].map((row) => ({
    row,
    kind: row.dataset.flowKind,
    id: Number(row.dataset.flowId),
  }));
}

function flowRef(kind, id) {
  return kind === "text"
    ? { kind: "text", block: id }
    : { kind: "region", region: id };
}

function flowRowColor(kind, id) {
  if (kind === "text") return "#2b7cff";
  const region = state.page.regions.find((item) => item.id === id);
  return region?.kind === "figure" ? "#e6b800" : "#2a9d6f";
}

let flowDrag = null;

function startFlowRowDrag(event, row) {
  if (event.button !== 0 || !editing() || flowDrag) return;
  event.preventDefault();
  const origin = { x: event.clientX, y: event.clientY };
  let moved = false;

  const rows = flowRows();
  const index = rows.findIndex((candidate) => candidate.row === row);
  if (index < 0) return;

  const refs = rows.map((candidate) => flowRef(candidate.kind, candidate.id));
  const kind = row.dataset.flowKind;
  const id = Number(row.dataset.flowId);

  let unit = [index];
  if (kind === "region" && index > 0) {
    const previous = rows[index - 1];
    const block = state.page.text.find((candidate) => candidate.id === previous.id);
    if (previous.kind === "text" && block?.kind === "caption") {
      unit = [index - 1, index];
    }
  }

  const unitRefs = unit.map((position) => refs[position]);
  const remaining = refs.filter((_, position) => !unit.includes(position));
  const remainingRows = rows.filter((_, position) => !unit.includes(position));
  const color = flowRowColor(kind, id);
  const list = row.closest(".flow-list");

  const ghost = row.cloneNode(true);
  ghost.classList.add("flow-ghost");
  ghost.classList.remove("highlight", "selected", "dragging", "at-origin");
  ghost.removeAttribute("data-block");
  ghost.removeAttribute("data-flow-kind");
  ghost.removeAttribute("data-flow-id");
  ghost.removeAttribute("data-block-kind");
  ghost.style.width = `${row.getBoundingClientRect().width}px`;
  ghost.style.left = `${event.clientX + 12}px`;
  ghost.style.top = `${event.clientY + 12}px`;
  document.body.append(ghost);
  for (const position of unit) rows[position].row.classList.add("dragging");

  const line = document.createElement("div");
  line.className = "flow-line";
  line.style.background = color;
  line.hidden = true;
  list.append(line);

  const originalInsert = unit[0];
  let insertAt = null;

  const move = (moveEvent) => {
    if (
      Math.abs(moveEvent.clientX - origin.x) +
        Math.abs(moveEvent.clientY - origin.y) >
      5
    ) {
      moved = true;
    }
    ghost.style.left = `${moveEvent.clientX + 12}px`;
    ghost.style.top = `${moveEvent.clientY + 12}px`;
    let next = remainingRows.length;
    for (let position = 0; position < remainingRows.length; position += 1) {
      const rect = remainingRows[position].row.getBoundingClientRect();
      if (moveEvent.clientY < rect.top + rect.height / 2) {
        next = position;
        break;
      }
    }
    insertAt = next;

    const atOrigin = insertAt === originalInsert;
    for (const position of unit) {
      const original = rows[position].row;
      original.classList.toggle("at-origin", atOrigin);
      original.style.setProperty("--flow-color", color);
    }
    ghost.classList.remove("at-origin");
    ghost.style.removeProperty("--flow-color");
    line.hidden = atOrigin;
    if (!atOrigin) {
      const anchor = remainingRows[insertAt]?.row;
      if (anchor) {
        anchor.parentNode.insertBefore(line, anchor);
      } else {
        list.append(line);
      }
    }
  };

  const cleanup = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", finish);
    window.removeEventListener("pointercancel", cancel);
    ghost.remove();
    line.remove();
    for (const candidate of rows) {
      candidate.row.classList.remove("dragging", "at-origin");
      candidate.row.style.removeProperty("--flow-color");
    }
    flowDrag = null;
  };

  const finish = async () => {
    if (!moved) {
      // A click on the handle, not a drag: open the kind menu for the block.
      cleanup();
      if (kind === "text") openKindMenu(row);
      return;
    }
    if (insertAt === null || insertAt === originalInsert) {
      cleanup();
      return;
    }
    cleanup();
    const next = [...remaining];
    next.splice(insertAt, 0, ...unitRefs);
    await saveFlow(next);
  };

  const cancel = () => cleanup();

  flowDrag = { row };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", finish);
  window.addEventListener("pointercancel", cancel);
}

async function saveFlow(refs) {
  try {
    await api("PUT", `/api/page/${state.current}/flow`, { flow: refs });
    await reloadPage();
    markDirty();
  } catch (error) {
    setStatus(error.message, "error");
    await reloadPage();
  }
}


function setHoveredRegion(id, on) {
  document
    .querySelectorAll(`.region[data-id="${id}"]`)
    .forEach((element) => element.classList.toggle("highlight", on));
  document
    .querySelectorAll(`#text .region-row[data-flow-id="${id}"]`)
    .forEach((element) => element.classList.toggle("highlight", on));
  const doc = $("epub").contentDocument;
  doc?.querySelectorAll(`[data-region="${id}"]`).forEach((element) => {
    element.classList.toggle("s2e-highlight", on);
  });
}

function selectRegionFromPreview(id) {
  if (!editing()) return;
  state.selectedId = id;
  state.selectedText = null;
  renderOverlays();
  applySelection();
  const region = document.querySelector(`.region[data-id="${id}"]`);
  if (region) {
    region.classList.add("pulse");
    setTimeout(() => region.classList.remove("pulse"), 1600);
  }
}

function setHovered(index) {
  if (state.hovered === index) return;
  if (state.hovered !== null) highlightBlock(state.hovered, false);
  state.hovered = index;
  if (state.hovered !== null) highlightBlock(state.hovered, true);
}

function highlightBlock(index, on) {
  document
    .querySelectorAll(`[data-block="${index}"]`)
    .forEach((element) => element.classList.toggle("highlight", on));
  const doc = $("epub").contentDocument;
  doc?.querySelectorAll(`[data-block="${index}"]`).forEach((element) => {
    element.classList.toggle("s2e-highlight", on);
  });
}

function wirePreview() {
  const frame = $("epub");
  const doc = frame.contentDocument;
  if (!doc || !doc.head) return;
  const style = doc.createElement("style");
  style.textContent =
    ".s2e-highlight { outline: 2px solid #00838f; outline-offset: 2px; background: rgba(0, 131, 143, .12); }" +
    "@keyframes s2e-pulse { 0% { box-shadow: 0 0 0 0 rgba(0,131,143,.65); } 70% { box-shadow: 0 0 0 8px rgba(0,131,143,0); } 100% { box-shadow: 0 0 0 0 rgba(0,131,143,0); } }" +
    ".s2e-pulse { animation: s2e-pulse 0.8s ease-out 2; }" +
    "html, body { scrollbar-width: none; -ms-overflow-style: none; }" +
    "html::-webkit-scrollbar, body::-webkit-scrollbar { display: none; }" +
    "body { user-select: none; -webkit-user-select: none; }" +
    ".s2e-flow-dragging { opacity: .5; }" +
    ".s2e-flow-ghost { position: fixed; z-index: 9999; pointer-events: none; opacity: 1;" +
    " background: #ffffff; box-shadow: 0 6px 18px rgba(0, 0, 0, .35); }" +
    ".s2e-flow-dragging.at-origin { outline: 2px solid var(--flow-color, #2b7cff); outline-offset: 2px; }" +
    ".s2e-flow-line { position: fixed; z-index: 9998; height: 3px; pointer-events: none; }";
  doc.head.append(style);
  doc.querySelectorAll("[data-block]").forEach((element) => {
    const index = Number(element.getAttribute("data-block"));
    element.addEventListener("mouseenter", () => setHovered(index));
    element.addEventListener("mouseleave", () => setHovered(null));
    element.addEventListener("click", (event) => {
      event.preventDefault();
      if (Date.now() - state.lastPreviewDrag < 500) return;
      focusBlock(index);
    });
  });
  doc.querySelectorAll("[data-region]").forEach((element) => {
    const id = Number(element.getAttribute("data-region"));
    element.addEventListener("mouseenter", () => setHoveredRegion(id, true));
    element.addEventListener("mouseleave", () => setHoveredRegion(id, false));
    element.addEventListener("click", (event) => {
      event.preventDefault();
      if (Date.now() - state.lastPreviewDrag < 500) return;
      selectRegionFromPreview(id);
    });
  });
  wirePreviewFlowDrag(doc);
}

function previewFlowItems(doc) {
  return [...doc.querySelectorAll("[data-flow-block], [data-region]")];
}

function previewFlowRef(element) {
  if (element.hasAttribute("data-flow-block")) {
    return { kind: "text", block: Number(element.getAttribute("data-flow-block")) };
  }
  return { kind: "region", region: Number(element.getAttribute("data-region")) };
}

function previewFlowColor(element) {
  if (element.hasAttribute("data-flow-block")) return "#2b7cff";
  const id = Number(element.getAttribute("data-region"));
  const region = state.page.regions.find((candidate) => candidate.id === id);
  return region?.kind === "figure" ? "#e6b800" : "#2a9d6f";
}

function wirePreviewFlowDrag(doc) {
  if (!editing()) return;

  doc.querySelectorAll("[data-flow-block], [data-region]").forEach((element) => {
    element.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      const startX = event.clientX;
      const startY = event.clientY;
      let started = false;
      let ghost = null;
      let line = null;
      let moving = [];
      let dropIndex = null;

      const items = previewFlowItems(doc);
      const position = items.indexOf(element);
      moving = [element];
      if (element.hasAttribute("data-region") && position > 0) {
        const previous = items[position - 1];
        if (previous.classList.contains("caption")) moving.unshift(previous);
      }
      const originalIndex = items.indexOf(moving[0]);

      const cleanup = () => {
        doc.removeEventListener("pointermove", move);
        doc.removeEventListener("pointerup", up);
        doc.removeEventListener("pointercancel", cancel);
        ghost?.remove();
        line?.remove();
        moving.forEach((item) => {
          item.classList.remove("s2e-flow-dragging", "at-origin");
          item.style.removeProperty("--flow-color");
        });
        clearTimeout(timer);
      };

      const moveGhost = (moveEvent) => {
        if (ghost) {
          ghost.style.left = `${moveEvent.clientX + 12}px`;
          ghost.style.top = `${moveEvent.clientY + 12}px`;
        }
      };

      const beginDrag = () => {
        started = true;
        const rect = element.getBoundingClientRect();
        ghost = element.cloneNode(true);
        ghost.querySelectorAll("[data-block], [data-region]").forEach((child) => {
          child.removeAttribute("data-block");
          child.removeAttribute("data-flow-block");
          child.removeAttribute("data-region");
        });
        ghost.className = "s2e-flow-ghost";
        ghost.removeAttribute("data-block");
        ghost.removeAttribute("data-flow-block");
        ghost.removeAttribute("data-region");
        ghost.style.width = `${rect.width}px`;
        ghost.style.left = `${startX + 12}px`;
        ghost.style.top = `${startY + 12}px`;
        doc.body.append(ghost);
        moving.forEach((item) => item.classList.add("s2e-flow-dragging"));

        line = doc.createElement("div");
        line.className = "s2e-flow-line";
        line.style.background = previewFlowColor(element);
        line.hidden = true;
        doc.body.append(line);
      };

      const timer = setTimeout(() => {
        if (!started) beginDrag();
      }, 250);

      const cancel = () => cleanup();

      const move = (moveEvent) => {
        if (!started) {
          if (Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY) > 6) {
            cleanup();
          }
          return;
        }
        moveGhost(moveEvent);

        const candidates = previewFlowItems(doc).filter(
          (candidate) => !moving.includes(candidate)
        );
        dropIndex = null;
        let anchor = null;
        for (let index = 0; index < candidates.length; index += 1) {
          const rect = candidates[index].getBoundingClientRect();
          if (moveEvent.clientY < rect.top + rect.height / 2) {
            dropIndex = index;
            anchor = candidates[index];
            break;
          }
        }
        if (dropIndex === null) dropIndex = candidates.length;

        const atOrigin = dropIndex === originalIndex;
        moving.forEach((item) => {
          item.classList.toggle("at-origin", atOrigin);
          item.style.setProperty("--flow-color", previewFlowColor(element));
        });
        ghost.classList.remove("at-origin");
        line.hidden = atOrigin;
        if (!atOrigin) {
          const target = anchor ?? candidates[candidates.length - 1];
          if (target) {
            const rect = target.getBoundingClientRect();
            line.style.left = `${rect.left}px`;
            line.style.width = `${rect.width}px`;
            line.style.top = `${anchor ? rect.top : rect.bottom}px`;
          }
        }
      };

      const up = async () => {
        doc.removeEventListener("pointermove", move);
        doc.removeEventListener("pointerup", up);
        doc.removeEventListener("pointercancel", cancel);
        clearTimeout(timer);
        if (!started || dropIndex === null || dropIndex === originalIndex) {
          cleanup();
          return;
        }
        const movingRefs = moving.map(previewFlowRef);
        const candidates = previewFlowItems(doc).filter(
          (candidate) => !moving.includes(candidate)
        );
        const refs = candidates.map(previewFlowRef);
        refs.splice(Math.min(dropIndex, refs.length), 0, ...movingRefs);
        state.lastPreviewDrag = Date.now();
        cleanup();
        await saveFlow(refs);
      };

      doc.addEventListener("pointermove", move);
      doc.addEventListener("pointerup", up);
      doc.addEventListener("pointercancel", cancel);
    });
  });
}

function focusBlock(index) {
  if (!editing() || !state.page?.text[index]) return;
  toggleSidebar(true);
  showTab("text");
  selectText(state.page.text[index].id);
  const row = document.querySelector(`#text .text-block[data-block="${index}"]`);
  if (!row) return;

  row.scrollIntoView({ behavior: "smooth", block: "center" });
  const value = row.querySelector(".text-value");
  if (value && value.isContentEditable) {
    value.focus();
    const range = document.createRange();
    range.selectNodeContents(value);
    range.collapse(false);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
  }
  pulseBlock(index);
}

function pulseBlock(index) {
  const pulse = (element, className) => {
    element.classList.add(className);
    setTimeout(() => element.classList.remove(className), 1600);
  };
  document
    .querySelectorAll(`[data-block="${index}"]`)
    .forEach((element) => pulse(element, "pulse"));
  const doc = $("epub").contentDocument;
  doc?.querySelectorAll(`[data-block="${index}"]`).forEach((element) =>
    pulse(element, "s2e-pulse")
  );
}

async function saveText(index, text) {
  const block = state.page?.text[index];
  if (!block || block.text === text) return;
  block.text = text;
  try {
    const page = await api(
      "PUT",
      `/api/page/${state.current}/text`,
      state.page.text.map((item) => item.text)
    );
    adoptPage(page);
    const entry = state.meta?.pages?.find((item) => item.page === state.current);
    if (entry) entry.revision = page.revision;
    if (
      state.pendingRemotePage &&
      state.pendingRemotePage.page === state.current &&
      page.revision >= state.pendingRemotePage.revision
    ) {
      clearRemoteNotice();
    }
    renderPreview();
    markDirty();
    setStatus("text saved", "success");
  } catch (error) {
    setStatus(error.message, "error");
    await reloadPage();
  }
}

const STYLE_ENTRIES = ["h2", "h3", "note", "footnote", "caption"];

function fillSettings(settings) {
  $("setting-width").value = settings.target_width_px;
  $("setting-dpi").value = settings.dpi;
  $("setting-screen").value = settings.screen_px_height;
  $("setting-color").value = settings.color_mode || "grayscale";
  $("setting-detection").value = settings.detection_mode || "auto";
  $("setting-language").value = settings.language || "es";
  if (settings.text) {
    const round = (value) => Number(value.toFixed(2));
    $("setting-line-height").value = round(settings.text.line_height);
    for (const name of STYLE_ENTRIES) {
      const entry = settings.text[name];
      if (!entry) continue;
      $(`setting-${name}-size`).value = round(entry.size);
      $(`setting-${name}-bold`).checked = entry.bold;
      $(`setting-${name}-italic`).checked = entry.italic;
      $(`setting-${name}-divider`).checked = entry.divider;
      $(`setting-${name}-color`).value = entry.color;
    }
    const divider = settings.text.divider;
    if (divider) {
      $("setting-divider-width").value = round(divider.width);
      $("setting-divider-weight").value = round(divider.weight);
      $("setting-divider-color").value = divider.color;
    }
  }
  updateSettingsButtons();
}

function settingsFromForm() {
  return {
    target_width_px: Number($("setting-width").value),
    dpi: Number($("setting-dpi").value),
    screen_px_height: Number($("setting-screen").value),
    color_mode: $("setting-color").value,
    detection_mode: $("setting-detection").value,
    language: $("setting-language").value.trim(),
    text: {
      line_height: Number($("setting-line-height").value),
      ...Object.fromEntries(
        STYLE_ENTRIES.map((name) => [
          name,
          {
            size: Number($(`setting-${name}-size`).value),
            bold: $(`setting-${name}-bold`).checked,
            italic: $(`setting-${name}-italic`).checked,
            divider: $(`setting-${name}-divider`).checked,
            color: $(`setting-${name}-color`).value,
          },
        ])
      ),
      divider: {
        width: Number($("setting-divider-width").value),
        weight: Number($("setting-divider-weight").value),
        color: $("setting-divider-color").value,
      },
    },
  };
}

// Numbers come back from the server as f32, so compare with a tolerance.
function sameSettings(left, right) {
  if (!left || !right) return false;
  const same = (a, b) => {
    if (typeof a === "number" && typeof b === "number") {
      return Math.abs(a - b) < 0.005;
    }
    if (a && b && typeof a === "object" && typeof b === "object") {
      const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
      return [...keys].every((key) => same(a[key], b[key]));
    }
    return a === b;
  };
  return same(left, right);
}

function updateSettingsButtons() {
  if (!editing()) return;
  const current = settingsFromForm();
  $("save-settings").disabled = sameSettings(current, state.meta.settings);
  $("save-defaults").disabled = sameSettings(
    current,
    state.meta.saved_settings || state.meta.settings
  );
}

async function saveSettings(persist = false) {
  const settings = settingsFromForm();
  try {
    const data = await api("PUT", "/api/settings", settings);
    state.meta.settings = data.settings;
    markDirty();
    // Crops carry a revision: reload the page so the preview picks the new mode.
    await selectPage(state.current);
    if (persist) {
      const saved = await api("POST", "/api/settings/save", {});
      state.meta.saved_settings = saved.saved_settings;
      setStatus(`preferences saved to ${saved.path}`, "success");
    } else {
      setStatus("settings applied", "success");
    }
    updateSettingsButtons();
  } catch (error) {
    setStatus(error.message, "error");
  }
}

/// Asks the user to choose. `ok` and `alt` are the action labels; `alt` is
/// hidden unless given. Resolves to "ok", "alt" or "cancel".
function appChoose(message, { ok = "Continue", alt = null, danger = true } = {}) {
  return new Promise((resolve) => {
    const box = $("confirm");
    $("confirm-message").textContent = message;
    $("confirm-ok").textContent = ok;
    $("confirm-ok").className = danger ? "danger" : "";
    const alternative = $("confirm-alt");
    alternative.hidden = !alt;
    alternative.textContent = alt || "";
    alternative.className = danger ? "danger" : "";
    box.hidden = false;
    $("confirm-cancel").focus();
    const finish = (value) => {
      box.hidden = true;
      $("confirm-ok").onclick = null;
      alternative.onclick = null;
      $("confirm-cancel").onclick = null;
      window.removeEventListener("keydown", onKey);
      resolve(value);
    };
    const onKey = (event) => {
      if (event.key === "Escape") finish("cancel");
      if (event.key === "Enter") finish("ok");
    };
    $("confirm-ok").onclick = () => finish("ok");
    alternative.onclick = () => finish("alt");
    $("confirm-cancel").onclick = () => finish("cancel");
    window.addEventListener("keydown", onKey);
  });
}

function appConfirm(message) {
  return appChoose(message).then((answer) => answer === "ok");
}

async function redetect() {
  if (
    !(await appConfirm(
      "Re-detect with the current settings? Manual edits and review state will be lost."
    ))
  )
    return;
  const busy = setBusyStatus("detecting…");
  try {
    state.meta = await api("POST", "/api/detect");
    markDirty();
    fillSettings(state.meta.settings);
    updateAgentConnection();
    if (state.meta.progress?.state === "detecting") {
      document.body.classList.add("read-only");
      setSettingsDisabled(true);
      renderProgress(state.meta.progress);
      clearBusyStatus(busy);
      setStatus("detecting…", "info");
      return;
    }
    await loadReview();
    if (state.meta.pages.length) {
      await selectPage(state.meta.pages[0].page);
    }
    clearBusyStatus(busy);
    setStatus("detected", "success");
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
  }
}

// Tauri already defines a global `isTauri`; a function with that name fails
// to declare in the WKWebView and stops this whole script.
function hasTauri() {
  return Boolean(window.__TAURI__?.core?.invoke);
}

function s2eTauriInvoke() {
  return window.__TAURI__?.core?.invoke || null;
}

function defaultOutputPath() {
  const source = state.meta.source || "book.pdf";
  return source.replace(/\.[^./\\]+$/, "") + ".epub";
}

function defaultBundlePath() {
  const source = state.meta.bundle || state.meta.source || "book.pdf";
  return source.replace(/\.[^./\\]+$/, "") + ".S2E";
}

async function chooseOutputPath() {
  const invoke = s2eTauriInvoke();
  if (!invoke) return null;
  return invoke("pick_output", { default: defaultOutputPath() });
}

async function saveProject(saveAs = false) {
  const busy = setBusyStatus("saving…");
  try {
    // A session that already has a bundle writes back to it. Only a save-as,
    // or the first save of a session with no file yet, asks for a path.
    const known = state.meta.bundle || state.meta.project;
    if (!saveAs && known) {
      const data = await api("POST", "/api/save", {});
      clearDirty();
      clearBusyStatus(busy);
      if (state.meta.bundle) {
        state.meta.bundle = data.path;
      } else {
        state.meta.project = data.path;
      }
      $("project-path").textContent = data.path;
      updateAgentConnection();
      setStatus(`saved to ${data.path}`, "success");
      return;
    }

    if (!hasTauri()) {
      const data = await api("POST", "/api/save", { download: true });
      clearDirty();
      clearBusyStatus(busy);
      downloadFile(data.download);
      setStatus(`downloaded ${data.name}`, "success");
      return;
    }

    const pick = s2eTauriInvoke();
    if (!pick) {
      clearBusyStatus(busy);
      setStatus("the native save dialog is unavailable", "error");
      return;
    }
    const bundle = await pick("pick_bundle", {
      default: defaultBundlePath(),
    });
    if (!bundle) {
      clearBusyStatus(busy);
      return;
    }
    const data = await api("POST", "/api/save", { bundle });
    clearDirty();
    state.meta.bundle = data.path;
    state.meta.project = data.path;
    $("project-path").textContent = data.path;
    updateAgentConnection();
    clearBusyStatus(busy);
    setStatus(`bundle saved to ${data.path}`, "success");
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
  }
}

async function exportBook() {
  const busy = setBusyStatus("exporting…");
  try {
    if (!hasTauri() && !state.meta.output) {
      const data = await api("POST", "/api/export", {
        download: true,
        format: "epub",
      });
      clearDirty();
      clearBusyStatus(busy);
      downloadFile(data.download);
      const pending =
        data.unresolved > 0 ? ` · ${data.unresolved} pending review` : "";
      setStatus(`downloaded ${data.name}${pending}`, "success");
      return;
    }

    let output = state.meta.output;
    if (!output) {
      output = await chooseOutputPath();
      if (!output) {
        clearBusyStatus(busy);
        return;
      }
    }
    const data = await api("POST", "/api/export", output ? { output } : {});
    state.meta.output = data.output;
    $("output-path").textContent = data.output;
    updateAgentConnection();
    clearDirty();
    const pending =
      data.unresolved > 0 ? ` · ${data.unresolved} pending review` : "";
    clearBusyStatus(busy);
    setStatus(
      `exported ${data.output} in ${data.elapsed_ms} ms${pending}`,
      "success"
    );
  } catch (error) {
    clearBusyStatus(busy);
    setStatus(error.message, "error");
  }
}

async function downloadFile(url) {
  const link = document.createElement("a");
  link.href = await assetUrl(url);
  link.download = "";
  document.body.append(link);
  link.click();
  link.remove();
}

boot();

})();
