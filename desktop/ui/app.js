const LIVE_URL = "api/live";
const pollMs = 1000;
const PAGE_TITLES = {
  live: "Live",
  sessions: "Sessions",
  "path-health": "Path health",
  settings: "Settings",
  map: "Sessions",
  details: "Session details",
  server: "Server details",
};

let pendingPage = null;
let pendingUntil = 0;
let pollBoostTimers = [];
let appliedPage = "live";

function post(action, payload) {
  if (window.ipc && typeof window.ipc.postMessage === "function") {
    window.ipc.postMessage(JSON.stringify({ action, ...payload }));
  }
}

function markBusy(control, busyLabel) {
  if (!control || control.dataset.busy === "1") return;
  control.dataset.busy = "1";
  control.dataset.idleLabel = control.textContent || "";
  control.disabled = true;
  control.classList.add("is-busy");
  if (busyLabel) control.textContent = busyLabel;
}

function clearBusy(control) {
  if (!control || control.dataset.busy !== "1") return;
  control.dataset.busy = "0";
  control.disabled = false;
  control.classList.remove("is-busy");
  if (control.dataset.idleLabel != null) {
    control.textContent = control.dataset.idleLabel;
  }
}

function postBusy(control, action, payload, busyLabel) {
  markBusy(control, busyLabel || "Working…");
  post(action, payload);
  pollSoon();
}

function pollSoon() {
  for (const timer of pollBoostTimers) clearTimeout(timer);
  pollBoostTimers = [];
  void poll();
  for (const ms of [40, 120, 280, 600]) {
    pollBoostTimers.push(setTimeout(() => void poll(), ms));
  }
}

function navKeyForPage(page) {
  if (page === "details") return "live";
  if (page === "server" || page === "map") return "sessions";
  return page;
}

function setActiveNav(page) {
  const activeNav = navKeyForPage(page);
  document.querySelectorAll(".nav-item[data-nav]").forEach((item) => {
    const active = item.dataset.nav === activeNav;
    item.classList.toggle("active", active);
    if (active) item.setAttribute("aria-current", "page");
    else item.removeAttribute("aria-current");
  });
}

function showLoadingPane(page) {
  leavePage();
  const paneEl = $("web-pane");
  if (!paneEl) return;
  paneEl.replaceChildren();
  paneEl.closest("main").scrollTop = 0;
  const loading = document.createElement("div");
  loading.className = "page-loading";
  loading.setAttribute("aria-busy", "true");
  loading.setAttribute("aria-live", "polite");
  const heading = document.createElement("h1");
  heading.textContent = PAGE_TITLES[page] || "Loading";
  const spinner = document.createElement("div");
  spinner.className = "page-loading-spinner";
  spinner.setAttribute("aria-hidden", "true");
  const copy = document.createElement("p");
  copy.className = "muted";
  copy.textContent = "Loading…";
  loading.append(heading, spinner, copy);
  paneEl.append(loading);
}

function showPageShell(page) {
  const live = page === "live";
  $("web-live").hidden = !live;
  $("web-pane").hidden = live;
  setActiveNav(page);
  if (live) leavePage();
  else showLoadingPane(page);
}

function navigateOptimistic(page) {
  if (!page || (pendingPage === page && Date.now() < pendingUntil)) return;
  if (page === appliedPage && !pendingPage) {
    setActiveNav(page);
    return;
  }
  pendingPage = page;
  pendingUntil = Date.now() + 4000;
  showPageShell(page);
  post("navigate", { page });
  pollSoon();
}

function $(id) {
  return document.getElementById(id);
}

function statusLabel(phase) {
  return phase === "match_active" ? "MATCH ACTIVE" : "WAITING FOR MATCH";
}

let pathSetupBound = false;

function renderHealthChip(label, value, ok, onClick, title) {
  const chip = document.createElement(onClick ? "button" : "span");
  chip.className = `health-chip ${ok ? "ok" : "warn"}${onClick ? " is-action" : ""}`;
  chip.append(node("span", label, "health-chip-label"), node("strong", value));
  if (onClick) {
    chip.type = "button";
    chip.title = title || "";
    chip.addEventListener("click", onClick);
  }
  return chip;
}

function node(tag, text, className) {
  const el = document.createElement(tag);
  if (text != null) el.textContent = text;
  if (className) el.className = className;
  return el;
}

function pathSetupPayload(test) {
  return {
    router: $("setup-router")?.value?.trim() ?? "",
    first: $("setup-isp-first")?.value?.trim() ?? "",
    upstream: $("setup-isp-upstream")?.value?.trim() ?? "",
    test: Boolean(test),
  };
}

function initPathSetup() {
  if (pathSetupBound) return;
  pathSetupBound = true;
  $("setup-save")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, "path-targets", pathSetupPayload(false), "Saving…");
  });
  $("setup-test")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, "path-targets", pathSetupPayload(true), "Testing…");
  });
  $("setup-suggest")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, "suggest-hops", undefined, "Tracing…");
  });
  $("setup-router-ssh")?.addEventListener("click", () => {
    post("open-router");
    post("navigate", { page: "settings" });
  });
  $("setup-settings")?.addEventListener("click", () => post("navigate", { page: "settings" }));
  $("setup-back")?.addEventListener("click", () => post("onboarding", { command: "back" }));
  $("setup-next")?.addEventListener("click", (event) => {
    const step = $("path-setup")?.dataset?.step || "";
    if (step === "path") {
      post("path-targets", pathSetupPayload(false));
    }
    postBusy(event.currentTarget, "onboarding", { command: "next" }, "Working…");
  });
  $("setup-skip-router")?.addEventListener("click", () => post("onboarding", { command: "skip-router" }));
  $("setup-open-router")?.addEventListener("click", () => post("onboarding", { command: "open-router" }));
  $("setup-finish")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, "onboarding", { command: "finish" }, "Finishing…");
  });
  $("setup-launch-admin")?.addEventListener("change", (event) => {
    post("set-preference", { key: "launch-admin", value: Boolean(event.currentTarget.checked) });
  });
  $("setup-cod-ocr")?.addEventListener("change", (event) => {
    post("set-preference", { key: "cod-ocr", value: Boolean(event.currentTarget.checked) });
  });
}

function renderSetupSteps(steps, current) {
  const host = $("setup-steps");
  if (!host) return;
  if (!steps?.length) {
    host.hidden = true;
    host.replaceChildren();
    return;
  }
  host.hidden = false;
  const labels = {
    welcome: "Welcome",
    path: "Path probes",
    options: "Options",
    router: "Router SSH",
    done: "Done",
  };
  host.replaceChildren(
    ...steps.map((step) => {
      const item = document.createElement("li");
      item.textContent = labels[step] || step;
      item.className = step === current ? "is-current" : "";
      if (steps.indexOf(step) < steps.indexOf(current)) item.classList.add("is-done");
      return item;
    }),
  );
}

function applyPathSetup(setup) {
  const panel = $("path-setup");
  if (!panel) return;
  const dashboardParts = ["live-metrics", "path-section", "dashboard-alerts"];
  if (!setup) {
    panel.hidden = true;
    for (const id of dashboardParts) {
      const el = $(id);
      if (el) el.hidden = false;
    }
    const chart = $("chart-section");
    if (chart) chart.hidden = false;
    return;
  }
  panel.hidden = false;
  for (const id of dashboardParts) {
    const el = $(id);
    if (el) el.hidden = true;
  }
  const chart = $("chart-section");
  if (chart) chart.hidden = true;
  const onboarding = setup.mode === "onboarding";
  const step = setup.step || "welcome";
  panel.dataset.step = step;
  panel.dataset.mode = setup.mode || "path";
  renderSetupSteps(onboarding ? setup.steps : [], step);
  setText("setup-headline", setup.headline);
  setText("setup-detail", setup.detail);
  const syncField = (id, value) => {
    const input = $(id);
    if (!input || document.activeElement === input) return;
    if (input.lastValue !== value) {
      input.value = value ?? "";
      input.lastValue = value;
    }
  };
  syncField("setup-router", setup.router);
  syncField("setup-isp-first", setup.isp_first);
  syncField("setup-isp-upstream", setup.isp_upstream);
  const editable = setup.editable !== false;
  for (const id of ["setup-router", "setup-isp-first", "setup-isp-upstream"]) {
    const input = $(id);
    if (input) input.disabled = !editable;
  }
  const showPath = !onboarding || step === "path";
  const showOptions = onboarding && step === "options" && setup.show_windows_options;
  const pathFields = $("setup-path-fields");
  const pathActions = $("setup-path-actions");
  const options = $("setup-options");
  const onboardActions = $("setup-onboarding-actions");
  if (pathFields) pathFields.hidden = !showPath;
  if (pathActions) pathActions.hidden = onboarding ? step !== "path" : false;
  if (options) options.hidden = !showOptions;
  if (onboardActions) onboardActions.hidden = !onboarding;
  const admin = $("setup-launch-admin");
  if (admin && document.activeElement !== admin) admin.checked = Boolean(setup.launch_admin);
  const ocr = $("setup-cod-ocr");
  if (ocr && document.activeElement !== ocr) ocr.checked = Boolean(setup.cod_ocr);
  const busy = Boolean(setup.path_busy);
  for (const id of ["setup-save", "setup-test", "setup-suggest"]) {
    const btn = $(id);
    if (!btn) continue;
    if (!busy) clearBusy(btn);
    btn.disabled = busy || !editable || btn.dataset.busy === "1";
  }
  for (const id of ["setup-next", "setup-finish", "setup-back", "setup-skip-router", "setup-open-router"]) {
    const btn = $(id);
    if (!btn) continue;
    if (btn.dataset.busy !== "1") clearBusy(btn);
  }
  const back = $("setup-back");
  if (back) back.hidden = !onboarding || step === "welcome";
  const next = $("setup-next");
  if (next) {
    next.hidden = !onboarding || step === "done";
    next.textContent = step === "router" ? "Continue without SSH" : "Continue";
  }
  const skip = $("setup-skip-router");
  if (skip) skip.hidden = !(onboarding && step === "router");
  const openRouter = $("setup-open-router");
  if (openRouter) openRouter.hidden = !(onboarding && step === "router");
  const finish = $("setup-finish");
  if (finish) finish.hidden = !(onboarding && step === "done");
  const status = $("setup-status");
  if (status) {
    const text = setup.path_status || "";
    status.hidden = !text;
    status.textContent = text;
  }
}

function setText(id, text) {
  const el = $(id);
  if (el) el.textContent = text ?? "";
}

function renderPaths(rows) {
  const body = $("path-rows");
  if (!body) return;
  body.innerHTML = "";
  for (const row of rows || []) {
    const tr = document.createElement("tr");
    tr.insertCell().textContent = row.label;
    const status = document.createElement("div");
    status.className = `status-cell ${row.status_kind}`;
    const dot = document.createElement("span");
    dot.className = "dot";
    status.append(dot, row.status);
    tr.insertCell().append(status);
    tr.insertCell().textContent = row.result;
    body.appendChild(tr);
  }
}

const chartView = { chart: null, match: false };
let chartCanvasSize = { w: 0, h: 0 };

function resizeChartCanvas() {
  const wrap = document.querySelector(".chart-canvas-wrap");
  const canvas = $("chart");
  if (!wrap || !canvas) return false;
  const dpr = window.devicePixelRatio || 1;
  const w = Math.max(1, Math.floor(wrap.clientWidth));
  const h = Math.max(1, Math.floor(wrap.clientHeight));
  if (w === chartCanvasSize.w && h === chartCanvasSize.h) return false;
  chartCanvasSize = { w, h };
  canvas.width = Math.floor(w * dpr);
  canvas.height = Math.floor(h * dpr);
  canvas.style.width = `${w}px`;
  canvas.style.height = `${h}px`;
  const ctx = canvas.getContext("2d");
  if (ctx) ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return true;
}

const liveHistory = {
  fps: [],
  ft: [],
  gpu: [],
  cpu: [],
  ping: [],
  loss: [],
};

function parseNum(str) {
  if (typeof str === "number" && Number.isFinite(str)) return str;
  if (typeof str !== "string") return null;
  const m = str.match(/-?\d+(?:\.\d+)?/);
  return m ? Number(m[0]) : null;
}

function pushHistory(arr, val) {
  arr.push(val);
  if (arr.length > 180) arr.shift();
}

function drawSparkline(id, values, color, minMax) {
  const canvas = $(id);
  if (!canvas) return;
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = canvas.clientWidth || 120;
  const h = canvas.clientHeight || 32;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  const slice = values.slice(-45);
  const valid = slice.filter((v) => v != null && Number.isFinite(v));
  if (valid.length < 2) {
    ctx.strokeStyle = "rgba(98, 113, 121, 0.35)";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(2, h - 6);
    ctx.lineTo(w - 2, h - 6);
    ctx.stroke();
    return;
  }
  let lo = minMax ? minMax[0] : Math.min(...valid);
  let hi = minMax ? minMax[1] : Math.max(...valid);
  if (hi - lo < 1) {
    lo = Math.max(0, lo - 1);
    hi = lo + 2;
  }
  ctx.strokeStyle = color;
  ctx.lineWidth = 2;
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  ctx.beginPath();
  let started = false;
  for (let i = 0; i < slice.length; i++) {
    const v = slice[i];
    if (v == null || !Number.isFinite(v)) {
      started = false;
      continue;
    }
    const x = (i / Math.max(1, slice.length - 1)) * (w - 4) + 2;
    const y = h - 4 - ((Math.min(hi, Math.max(lo, v)) - lo) / (hi - lo)) * (h - 8);
    if (!started) {
      ctx.moveTo(x, y);
      started = true;
    } else {
      ctx.lineTo(x, y);
    }
  }
  ctx.stroke();
}

function redrawChart() {
  drawChart($("chart"), chartView.chart, chartView.match);
}

const CHART_FONT = '11px "Barlow Semi Condensed", "Segoe UI", system-ui, sans-serif';
const CHART_COLORS = {
  bg: "#12181c",
  grid: "#222c32",
  axis: "#7a8a93",
  label: "#b5c2c9",
  ft: "#c084fc",
  gpu: "#f59e0b",
  cpu: "#38bdf8",
  ping: "#14d890",
  public: "#e8ac0f",
  loss: "#f87171",
};

function drawLaneSeries(ctx, pts, x0, y0, pw, ph, maxVal, color, width, dashed) {
  if (!pts || !pts.length) return;
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = width || 2;
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  if (dashed) ctx.setLineDash([4, 4]);
  ctx.beginPath();
  let started = false;
  for (let i = 0; i < pts.length; i++) {
    const [xFrac, yVal] = pts[i];
    if (yVal == null || !Number.isFinite(yVal)) {
      started = false;
      continue;
    }
    const xPos = x0 + Math.max(0, Math.min(1, xFrac)) * pw;
    const yPos = y0 + (1 - Math.min(yVal, maxVal) / maxVal) * ph;
    if (!started) {
      ctx.moveTo(xPos, yPos);
      started = true;
    } else {
      ctx.lineTo(xPos, yPos);
    }
  }
  ctx.stroke();
  ctx.restore();
}

function histToFrac(arr) {
  const n = arr.length;
  if (!n) return [];
  const offset = Math.max(0, 180 - n);
  const out = [];
  for (let i = 0; i < n; i++) {
    out.push([(offset + i) / 179, arr[i]]);
  }
  return out;
}

function chartPtsToFrac(pts) {
  if (!pts || !pts.length) return [];
  return pts.map(([x, y]) => [x / 180, y]);
}

function drawChart(canvas, chart, match) {
  if (!canvas || !chart) return;
  const ctx = canvas.getContext("2d");
  const w = canvas.clientWidth || canvas.width;
  const h = canvas.clientHeight || canvas.height;
  if (w < 2 || h < 2) return;
  const incidents = Array.isArray(chart.incidents) ? chart.incidents : [];
  ctx.font = CHART_FONT;
  const labelW = Math.max(
    ...["Frame Time (ms)", "GPU Usage (%)", "CPU Usage (%)", "Game Latency (ms)", "Packet Loss (%)"]
      .map((text) => ctx.measureText(text).width),
  );
  const pad = { l: Math.ceil(labelW) + 16, r: 12, t: incidents.length ? 22 : 6, b: 18 };
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = CHART_COLORS.bg;
  ctx.fillRect(0, 0, w, h);

  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;
  const incidentX = (sec) => pad.l + (Math.max(0, Math.min(180, sec)) / 180) * plotW;
  for (const inc of incidents) {
    const x0 = incidentX(inc.start);
    const x1 = inc.end == null ? w - pad.r : incidentX(inc.end);
    ctx.fillStyle = incidentColor(inc.tone, 0.14);
    ctx.fillRect(x0, pad.t, Math.max(3, x1 - x0), plotH);
  }

  const pingSeries = match && chart.game_ping && chart.game_ping.length
    ? chartPtsToFrac(chart.game_ping)
    : histToFrac(liveHistory.ping);
  const pubSeries = chartPtsToFrac(chart.public_rtt);
  const lossSeries = match && chart.game_loss && chart.game_loss.length
    ? chartPtsToFrac(chart.game_loss)
    : histToFrac(liveHistory.loss);

  let pingPeak = 60;
  for (const [, v] of pingSeries) if (v > pingPeak) pingPeak = v;
  for (const [, v] of pubSeries) if (v > pingPeak) pingPeak = v;
  const pingMax = Math.max(60, Math.ceil((pingPeak * 1.15) / 20) * 20);

  let ftPeak = 40;
  for (const v of liveHistory.ft) if (v != null && v > ftPeak) ftPeak = v;
  const ftMax = Math.max(40, Math.ceil((ftPeak * 1.15) / 20) * 20);

  const lanes = [
    { name: "Frame Time", unit: "(ms)", max: ftMax, color: CHART_COLORS.ft, pts: histToFrac(liveHistory.ft) },
    { name: "GPU Usage", unit: "(%)", max: 100, color: CHART_COLORS.gpu, pts: histToFrac(liveHistory.gpu) },
    { name: "CPU Usage", unit: "(%)", max: 100, color: CHART_COLORS.cpu, pts: histToFrac(liveHistory.cpu) },
    { name: "Game Latency", unit: "(ms)", max: pingMax, color: CHART_COLORS.ping, pts: pingSeries, ref: pubSeries, refColor: CHART_COLORS.public },
    { name: "Packet Loss", unit: "(%)", max: 5, color: CHART_COLORS.loss, pts: lossSeries },
  ];

  const laneGap = 5;
  const laneH = (plotH - laneGap * (lanes.length - 1)) / lanes.length;

  ctx.font = CHART_FONT;
  for (let i = 0; i < lanes.length; i++) {
    const lane = lanes[i];
    const y0 = pad.t + i * (laneH + laneGap);
    const yMid = y0 + laneH * 0.5;
    const yBot = y0 + laneH;

    ctx.strokeStyle = CHART_COLORS.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(pad.l, yBot);
    ctx.lineTo(w - pad.r, yBot);
    ctx.stroke();

    ctx.textBaseline = "middle";
    ctx.textAlign = "left";
    ctx.fillStyle = CHART_COLORS.label;
    ctx.fillText(lane.name, 8, yMid);
    ctx.fillStyle = CHART_COLORS.axis;
    ctx.fillText(lane.unit, 8 + ctx.measureText(`${lane.name} `).width, yMid);

    if (lane.ref && lane.ref.length) {
      drawLaneSeries(ctx, lane.ref, pad.l, y0 + 2, plotW, laneH - 4, lane.max, lane.refColor, 1.3, true);
    }
    drawLaneSeries(ctx, lane.pts, pad.l, y0 + 2, plotW, laneH - 4, lane.max, lane.color, 2, false);
  }

  // Shared bottom time axis
  ctx.fillStyle = CHART_COLORS.axis;
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = "left";
  ctx.fillText("-3m", pad.l, h - 4);
  ctx.textAlign = "center";
  ctx.fillText("-1m30s", pad.l + plotW * 0.5, h - 4);
  ctx.textAlign = "right";
  ctx.fillText("now", w - pad.r, h - 4);

  drawIncidentMarkers(ctx, incidents, incidentX, pad, plotH, w);
}

function incidentColor(tone, alpha) {
  const rgb = {
    red: "248, 113, 113",
    amber: "232, 172, 15",
    green: "20, 216, 144",
    gray: "122, 138, 147",
  }[tone] || "248, 113, 113";
  return `rgba(${rgb}, ${alpha})`;
}

function drawIncidentMarkers(ctx, incidents, incidentX, pad, plotH, w) {
  let lastLabelRight = -Infinity;
  for (const inc of incidents) {
    const x = incidentX(inc.start);
    ctx.save();
    ctx.strokeStyle = incidentColor(inc.tone, 0.9);
    ctx.lineWidth = 1.5;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(x, pad.t);
    ctx.lineTo(x, pad.t + plotH);
    ctx.stroke();
    ctx.restore();

    const text = `${inc.label}${inc.active ? " · active" : ""}`;
    ctx.font = CHART_FONT;
    const tw = ctx.measureText(text).width + 12;
    let lx = Math.min(Math.max(x - tw / 2, pad.l), w - pad.r - tw);
    if (lx < lastLabelRight + 4) continue;
    lastLabelRight = lx + tw;
    ctx.fillStyle = incidentColor(inc.tone, 0.22);
    ctx.strokeStyle = incidentColor(inc.tone, 0.85);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.roundRect(lx, 3, tw, 16, 5);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = "#ffd6da";
    ctx.textAlign = "left";
    ctx.textBaseline = "middle";
    ctx.fillText(text, lx + 6, 11.5);
  }
}

function applyPayload(data) {
  const page = data.page || "live";
  if (pendingPage && Date.now() < pendingUntil && page !== pendingPage) {
    return;
  }
  if (pendingPage && page === pendingPage) {
    pendingPage = null;
    pendingUntil = 0;
  } else if (pendingPage && Date.now() >= pendingUntil) {
    pendingPage = null;
    pendingUntil = 0;
  }
  appliedPage = page;
  const live = page === "live";
  $("web-live").hidden = !live;
  $("web-pane").hidden = live;
  const topActions = $("topbar-actions");
  if (topActions) topActions.hidden = page !== "live" && page !== "details";
  setActiveNav(page);
  setText("app-message-text", data.message || "");
  const appMessage = $("app-message");
  if (appMessage) appMessage.hidden = !data.message;
  clearBusy($("btn-save-replay"));
  clearBusy($("btn-stop-capture"));
  clearBusy($("btn-resume-capture"));
  clearBusy($("btn-test-capture"));
  if (!live) {
    renderPage(page, { ...(data.page_data || {}), bandwidth: data.bandwidth });
    return;
  }
  leavePage();
  const match = data.phase === "match_active";
  document.body.classList.toggle("phase-match", match);
  document.body.classList.toggle("phase-waiting", !match);

  setText("status-label", data.status || statusLabel(data.phase));
  const monitoring = $("monitoring-pill");
  if (monitoring) {
    const showMonitoring = Boolean(data.network_monitoring) && !match;
    monitoring.hidden = !showMonitoring;
  }
  let detection = (data.detection || "").trim();
  if (data.debug_logging && data.build_id) {
    const source = data.endpoint_source ? ` · source ${data.endpoint_source}` : "";
    detection = detection
      ? `${detection} · ${data.build_id}${source}`
      : `${data.build_id}${source}`;
  } else if (data.endpoint_source) {
    detection = detection
      ? `${detection} · source ${data.endpoint_source}`
      : `Match endpoint source · ${data.endpoint_source}`;
  }
  const detectionLine = $("detection-status");
  if (detectionLine) detectionLine.hidden = true;
  const healthRow = $("health-row");
  if (healthRow) {
    const h = data.health || {};
    const chips = [
      renderHealthChip("Admin", h.elevated_label || "—", Boolean(h.elevated)),
      renderHealthChip("Path", h.path_label || "—", Boolean(h.path_live)),
      renderHealthChip(
        "Router",
        h.router_enrichment ? h.router_label || "—" : "Off",
        h.router_enrichment ? Boolean(h.router_ok) : true
      ),
      renderHealthChip(
        "Link",
        h.link_label || "—",
        Boolean(h.link_ok),
        (h.link_label || "").startsWith("Testing")
          ? null
          : () => {
            post("run-speedtest");
            pollSoon();
          },
        h.link_ok
          ? "Re-run the Cloudflare link speedtest (up to ~625 MB down on fast links; not during a match)"
          : "Run the Cloudflare link speedtest now (up to ~625 MB down on fast links; not during a match)"
      ),
    ];
    if (data.bandwidth) {
      chips.push(
        renderHealthChip(
          "PC BW",
          `↓${data.bandwidth.download || "—"} ↑${data.bandwidth.upload || "—"}`,
          true,
          () => post("toggle-details"),
          "Open Session details for per-app PC bandwidth"
        )
      );
    }
    if (h.ocr_show) {
      chips.push(renderHealthChip("OCR", h.ocr_label || "—", Boolean(h.ocr_ok)));
    }
    healthRow.replaceChildren(...chips);
  }
  applyPathSetup(data.path_setup);
  const confirm = $("btn-confirm");
  if (confirm) {
    confirm.hidden = !data.can_confirm;
    if (confirm.dataset.busy === "1" && !data.can_confirm) {
      clearBusy(confirm);
    } else if (confirm.dataset.busy !== "1" && data.confirm_label) {
      confirm.textContent = data.confirm_label;
      confirm.dataset.idleLabel = data.confirm_label;
    }
  }
  const rec = $("recording");
  if (rec) {
    if (match && data.recording) {
      rec.hidden = false;
      rec.textContent = data.recording;
    } else {
      rec.hidden = true;
    }
  }
  renderCapturePill(data.recording_intel || {});

  const finish = $("btn-finish");
  if (finish) {
    finish.hidden = !data.recording_active;
    const finishLabel = data.correcting_cod ? "Not in a game" : "Finish session";
    finish.dataset.action = data.correcting_cod ? "not-in-game" : "finish-session";
    finish.classList.toggle("btn-outline-danger", data.correcting_cod);
    if (finish.dataset.busy !== "1") {
      finish.textContent = finishLabel;
      finish.dataset.idleLabel = finishLabel;
    } else if (!data.recording_active) {
      clearBusy(finish);
      finish.textContent = finishLabel;
    }
  }

  const details = $("btn-details");
  if (details) {
    const detailsLabel = data.details_open ? "Hide details" : "Session details";
    if (details.dataset.busy !== "1") {
      details.textContent = detailsLabel;
      details.dataset.idleLabel = detailsLabel;
    } else {
      clearBusy(details);
      details.textContent = detailsLabel;
    }
  }

  const gr = data.game_reports || {};
  setText("game-sub", gr.subtitle);
  setText("game-latency", gr.latency);
  setText("game-latency-label", gr.latency_label);
  const latencyEl = $("game-latency");
  if (latencyEl) {
    latencyEl.classList.toggle("is-high", gr.latency_tone === "high");
    latencyEl.classList.toggle("is-ok", gr.latency_tone === "ok");
  }
  const avgEl = $("game-latency-avg");
  if (avgEl) {
    const avg = (gr.latency_avg || "").trim();
    avgEl.hidden = !avg;
    avgEl.textContent = avg;
  }
  setText("game-loss", gr.loss);
  setText("game-loss-label", gr.loss_label);
  applyBaselines(data.baselines || []);

  const pc = data.packetboss_checks || {};
  setText("check-primary", pc.primary);
  setText("check-primary-label", pc.primary_label);
  setText("check-secondary", pc.secondary);
  setText("check-secondary-label", pc.secondary_label);

  renderPaths(data.paths);
  renderSystemHealth(data.system_health, data.system_detail);
  renderIntel(data, match);

  const standby = $("standby-banner");
  if (standby) standby.hidden = true;

  renderBadServerAlert(data.bad_server_alert);

  const eventBanner = $("event-banner");
  const evidence = $("event-evidence");
  if (eventBanner) {
    const ev = data.recent_event;
    const showEvent = match && ev && (ev.body || "").trim().length > 0;
    const showStandby = Boolean(data.standby) && !match && data.monitoring_active;
    eventBanner.hidden = false;
    eventBanner.classList.remove(
      "tone-green",
      "tone-amber",
      "tone-red",
      "tone-gray",
      "is-recovered",
      "is-idle",
      "is-standby"
    );
    if (showEvent) {
      const tone = ev.tone || "red";
      eventBanner.classList.add(`tone-${tone}`);
      if (ev.active === false) eventBanner.classList.add("is-recovered");
      setText("event-kicker", ev.active === false ? "RECOVERED" : "DIAGNOSIS");
      setText("event-badge", ev.headline || "GAME IMPACT");
      const duration =
        ev.duration_secs != null ? ` · ${ev.duration_secs}s` : "";
      const causeText = ev.classification
        ? `Likely Cause: ${ev.classification}${duration}`
        : (ev.headline || "Active incident");
      setText("event-cause", causeText);
      const confEl = $("event-conf");
      if (confEl) {
        confEl.hidden = !ev.confidence;
        confEl.textContent = ev.confidence ? `${ev.confidence} Confidence` : "";
      }
      const body = ev.summary || ev.body || "";
      setText("event-body", body);
      $("event-body").title = body;
      eventBanner.dataset.incidentId = ev.incident_id || "";
      eventBanner.style.cursor = "pointer";
      if (evidence) {
        evidence.hidden = evidence.dataset.open !== "1";
        if (evidence.dataset.open === "1") {
          renderEvidence(evidence, ev);
        }
      }
    } else if (showStandby) {
      eventBanner.classList.add("is-standby");
      setText("event-kicker", "STANDBY");
      setText("event-badge", data.recording_active ? "RECORDING" : "WAITING");
      setText("event-cause", data.recording_active ? "Recording active" : "Waiting for match");
      const confEl = $("event-conf");
      if (confEl) confEl.hidden = true;
      const body = detection
        || (data.recording_active
          ? "Recording started · waiting for in-game telemetry before labeling this a match"
          : "Waiting for game traffic · network checks are running");
      setText("event-body", body);
      $("event-body").title = body;
      eventBanner.dataset.incidentId = "";
      eventBanner.style.cursor = "default";
      if (evidence) {
        evidence.hidden = true;
        evidence.dataset.open = "0";
        evidence.replaceChildren();
      }
    } else {
      eventBanner.classList.add("is-idle");
      setText("event-kicker", "STATUS");
      setText("event-badge", match ? "CLEAR" : "MONITORING");
      setText("event-cause", match ? "All systems clear" : "Monitoring Live");
      const confEl = $("event-conf");
      if (confEl) confEl.hidden = true;
      const body = (!match && detection)
        || (match
          ? "No active diagnosis"
          : data.monitoring_active
            ? "Network checks running · waiting for a match"
            : "Network monitoring idle");
      setText("event-body", body);
      $("event-body").title = body;
      eventBanner.dataset.incidentId = "";
      eventBanner.style.cursor = "default";
      if (evidence) {
        evidence.hidden = true;
        evidence.dataset.open = "0";
        evidence.replaceChildren();
      }
    }
  }

  // Push rolling 1 Hz history for sparklines + Experience Timeline lanes
  const sys = data.system_health || {};
  pushHistory(liveHistory.fps, parseNum(sys.fps));
  pushHistory(liveHistory.ft, parseNum(sys.frame_time_max) ?? parseNum(sys.frame_time));
  pushHistory(liveHistory.gpu, parseNum(sys.gpu));
  pushHistory(liveHistory.cpu, parseNum(sys.cpu));
  pushHistory(liveHistory.ping, parseNum(gr.primary));
  pushHistory(liveHistory.loss, parseNum(gr.loss));

  drawSparkline("spark-fps", liveHistory.fps, "#14d890");
  drawSparkline("spark-ping", liveHistory.ping, "#14d890");
  drawSparkline("spark-loss", liveHistory.loss, "#f87171", [0, 5]);

  // Session bar independent probe pill
  const probeSummary = pc.primary && pc.primary !== "—"
    ? `${pc.primary} · ${pc.secondary || "0%"}`
    : "No independent RTT";
  setText("checks-pill-val", probeSummary);

  // Experience Summary rows
  const tones = sys.tones || {};
  const setSum = (id, dotId, text, tone) => {
    setText(id, text);
    const cell = $(dotId);
    if (cell) {
      cell.classList.remove("ok", "warn", "bad");
      cell.classList.add(tone === "red" ? "bad" : tone === "amber" ? "warn" : "ok");
    }
    setText(dotId.replace("-dot", "-status"), tone === "red" ? "Issue" : tone === "amber" ? "Watch" : "OK");
  };
  setSum(
    "sum-perf-val",
    "sum-perf-dot",
    sys.fps && sys.fps !== "—" ? `${sys.fps} FPS · ${sys.frame_time || "—"}` : "Waiting for telemetry",
    tones.frame_time === "red" || tones.fps === "red" ? "red" : tones.frame_time === "amber" ? "amber" : "green"
  );
  const lossVal = parseNum(gr.loss);
  setSum(
    "sum-net-val",
    "sum-net-dot",
    lossVal != null ? `${lossVal > 0 ? `${gr.loss} packet loss` : "Stable (0% loss)"}` : (pc.primary && pc.primary !== "—" ? `Public ${pc.primary}` : "Monitoring path"),
    lossVal != null && lossVal >= 2 ? "red" : lossVal != null && lossVal > 0 ? "amber" : "green"
  );
  const sysStressed = ["cpu", "gpu", "ram", "ssd"].some((k) => tones[k] === "red" || tones[k] === "amber");
  setSum(
    "sum-sys-val",
    "sum-sys-dot",
    sysStressed ? (sys.detail || "Resource pressure detected") : "Within normal ranges",
    ["cpu", "gpu", "ram", "ssd"].some((k) => tones[k] === "red") ? "red" : sysStressed ? "amber" : "green"
  );
  setSum(
    "sum-probe-val",
    "sum-probe-dot",
    pc.primary && pc.primary !== "—" ? `${pc.primary} (${pc.subtitle || "probe"})` : (pc.subtitle || "No independent RTT"),
    "green"
  );

  // Network subsystem card badge + bar
  const netBadge = $("badge-net");
  const netBar = $("bar-net");
  const probeLoss = parseNum(pc.secondary) || 0;
  const netTone = probeLoss >= 5 ? "red" : probeLoss > 0 ? "amber" : "green";
  if (netBadge) {
    netBadge.textContent = netTone === "red" ? "Loss" : netTone === "amber" ? "Watch" : "Healthy";
    netBadge.className = `sub-badge tone-${netTone}`;
  }
  if (netBar) {
    const rttNum = parseNum(pc.primary);
    netBar.style.width = `${rttNum != null ? Math.min(100, Math.max(12, Math.round((rttNum / 100) * 100))) : 15}%`;
    netBar.className = `tone-${netTone}`;
  }

  // Footer live timestamp
  const nowStr = new Date().toLocaleTimeString([], { hour12: false });
  setText("footer-updated", `Last Update: ${nowStr}`);
  setText("footer-status", match ? "Match Active" : "Monitoring Live");

  const chartSection = $("chart-section");
  if (chartSection) {
    chartSection.hidden = Boolean(data.path_setup);
    if (!chartSection.hidden) {
      chartView.chart = data.chart || null;
      chartView.match = match;
      setText("chart-title", "Experience Timeline");
      resizeChartCanvas();
      redrawChart();
    }
  }
}

function refreshChartLayout() {
  resizeChartCanvas();
  redrawChart();
}

function initChartLayout() {
  const wrap = document.querySelector(".chart-canvas-wrap");
  if (wrap && typeof ResizeObserver !== "undefined") {
    const ro = new ResizeObserver(() => refreshChartLayout());
    ro.observe(wrap);
  }
  window.addEventListener("resize", refreshChartLayout);
  refreshChartLayout();
}


let lastPayloadText = "";

async function poll() {
  if (document.hidden) return;
  try {
    const response = await fetch(LIVE_URL, { cache: "no-store" });
    if (!response.ok) return;
    const text = await response.text();
    if (text === lastPayloadText) return;
    lastPayloadText = text;
    applyPayload(JSON.parse(text));
  } catch (_) {
    /* offline until host serves first snapshot */
  }
}

document.addEventListener("visibilitychange", () => {
  if (!document.hidden) void poll();
});

function wireControls() {
  const beginDrag = (event) => {
    if (event.button !== 0) return;
    if (event.target.closest("button, .header-actions")) return;
    post("drag-window");
  };
  document.querySelector(".page-header")?.addEventListener("mousedown", beginDrag);
  document.querySelector(".topbar")?.addEventListener("mousedown", beginDrag);
  $("btn-finish")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, event.currentTarget.dataset.action || "finish-session", undefined, "Finishing…");
  });
  $("btn-confirm")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, "confirm-match", undefined, "Confirming…");
  });
  $("btn-details")?.addEventListener("click", (event) => {
    const btn = event.currentTarget;
    const opening = !String(btn.dataset.idleLabel || btn.textContent || "").includes("Hide");
    markBusy(btn, opening ? "Opening…" : "Closing…");
    pendingPage = opening ? "details" : "live";
    pendingUntil = Date.now() + 4000;
    showPageShell(pendingPage);
    post("toggle-details");
    pollSoon();
  });
  $("btn-save-replay")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, "save-replay", undefined, "Saving…");
  });
  $("btn-stop-capture")?.addEventListener("click", (event) => {
    event.stopPropagation();
    postBusy(event.currentTarget, "stop-capture", undefined, "Stopping…");
  });
  $("btn-resume-capture")?.addEventListener("click", (event) => {
    event.stopPropagation();
    postBusy(event.currentTarget, "resume-capture", undefined, "Starting…");
  });
  $("btn-test-capture")?.addEventListener("click", (event) => {
    postBusy(event.currentTarget, "test-capture", undefined, "Starting…");
  });
  $("btn-dismiss-message")?.addEventListener("click", () => {
    const banner = $("app-message");
    if (banner) banner.hidden = true;
    setText("app-message-text", "");
    post("dismiss-message");
  });
  $("event-banner")?.addEventListener("click", () => {
    const evidence = $("event-evidence");
    const banner = $("event-banner");
    if (!evidence || !banner) return;
    if (banner.classList.contains("is-idle") || banner.classList.contains("is-standby")) return;
    if (!banner.dataset.incidentId) return;
    const open = evidence.dataset.open === "1";
    evidence.dataset.open = open ? "0" : "1";
    evidence.hidden = open;
    if (!open) {
      // Evidence content refreshed on next poll via applyPayload.
      pollSoon();
    }
  });
  $("bad-server-actions")?.addEventListener("click", (event) => {
    const btn = event.target.closest("[data-bad-cmd]");
    if (!btn) return;
    event.preventDefault();
    postBusy(btn, "bad-server-command", { command: btn.dataset.badCmd }, "Working…");
  });
  document.querySelectorAll(".nav-item[data-nav]").forEach((btn) => {
    btn.addEventListener("click", () => navigateOptimistic(btn.dataset.nav));
  });
}

function renderBadServerAlert(alert) {
  const banner = $("bad-server-banner");
  if (!banner) return;
  const show = Boolean(alert && (alert.summary || "").trim());
  banner.hidden = !show;
  if (!show) return;
  setText("bad-server-badge", alert.headline || "BAD SERVER");
  const body = alert.summary || "";
  setText("bad-server-body", body);
  const bodyEl = $("bad-server-body");
  if (bodyEl) bodyEl.title = body;
  const blockBtn = banner.querySelector('[data-bad-cmd="block"]');
  if (blockBtn) {
    blockBtn.title = alert.can_firewall
      ? "Block outbound traffic to this endpoint via Windows Firewall"
      : "Remember as blocked (firewall rules are Windows-only)";
  }
}

function renderSystemHealth(strip, detail) {
  const row = $("system-health");
  const note = $("system-health-detail");
  if (!row) return;
  row.hidden = !strip;
  if (!strip) {
    if (note) note.hidden = true;
    return;
  }
  const setMetric = (id, value, tone) => {
    const el = $(id);
    if (!el) return;
    el.textContent = value || "—";
    el.classList.remove("tone-green", "tone-amber", "tone-red", "tone-gray");
    el.classList.add(`tone-${tone || "gray"}`);
  };
  const tones = strip.tones || {};
  setMetric("sys-fps", strip.fps, tones.fps);
  setMetric("sys-frame-time", strip.frame_time, tones.frame_time);
  const measuredFrames = strip.frame_source === "PresentMon app presents";
  setText("sys-frame-label", measuredFrames ? "Frame avg (1 s)" : "Frame estimate");
  setText("sys-frame-stats", `1% low ${strip.low_1pct || "—"} · p95 ${strip.frame_time_p95 || "—"}`);
  setText("sys-frame-source", strip.frame_source || "No frame telemetry");
  const frameSource = $("sys-frame-source");
  if (frameSource) frameSource.title = strip.frame_capture_status || "";
  const frameStats = $("sys-frame-stats");
  if (frameStats) frameStats.title = "Five-second window. 1% low is 1000 divided by the mean of the slowest 1% of app present intervals (at least 100 frames). p95 is the 95th percentile frame interval. The timeline uses the one-second maximum when available.";
  setMetric("sys-cpu", strip.cpu, tones.cpu);
  setMetric("sys-gpu", strip.gpu, tones.gpu);
  setMetric("sys-vram", strip.vram, tones.vram);
  setMetric("sys-ram", strip.ram, tones.ram);
  setMetric("sys-ssd", strip.ssd, tones.ssd);

  const setSub = (badgeId, barId, pctStr, tone) => {
    const t = tone || "green";
    const badge = $(badgeId);
    if (badge) {
      badge.textContent = t === "red" ? "Bottleneck" : t === "amber" ? "Watch" : "Healthy";
      badge.className = `sub-badge tone-${t}`;
    }
    const bar = $(barId);
    if (bar) {
      const n = parseNum(pctStr);
      bar.style.width = `${n != null ? Math.min(100, Math.max(4, Math.round(n))) : 0}%`;
      bar.className = `tone-${t}`;
    }
  };
  setSub("badge-gpu", "bar-gpu", strip.gpu, tones.gpu === "red" || tones.vram === "red" ? "red" : tones.gpu === "amber" || tones.vram === "amber" ? "amber" : "green");
  setSub("badge-cpu", "bar-cpu", strip.cpu, tones.cpu);
  setSub("badge-ram", "bar-ram", strip.ram, tones.ram);
  setSub("badge-ssd", "bar-ssd", strip.ssd, tones.ssd);
  if (note) {
    // Only show the detail line when something is stressed — quiet when healthy.
    const tones = Object.values(strip.tones || {});
    const stressed = tones.some((t) => t === "amber" || t === "red");
    const text = stressed ? (strip.detail || "") : "";
    note.hidden = !text;
    note.textContent = text || "";
  }
}

function applyBaselines(rows) {
  const latency = rows.find((r) => r.metric === "game_latency");
  const loss = rows.find((r) => r.metric === "game_loss");
  const setBaseline = (id, hit) => {
    const el = $(id);
    if (!el) return;
    if (!hit) {
      el.hidden = true;
      el.textContent = "";
      return;
    }
    el.hidden = false;
    el.textContent = `Typical: ${hit.typical} (${hit.delta})`;
    el.classList.remove("tone-green", "tone-amber", "tone-red", "tone-gray");
    el.classList.add(`tone-${hit.tone || "gray"}`);
  };
  setBaseline("game-latency-baseline", latency);
  setBaseline("game-loss-baseline", loss);
}

function renderCapturePill(rec) {
  const pill = $("capture-pill");
  const stopBtn = $("btn-stop-capture");
  const resumeBtn = $("btn-resume-capture");
  const testBtn = $("btn-test-capture");
  if (testBtn) {
    testBtn.hidden = !rec.can_test;
    testBtn.title = rec.ffmpeg_installed === false
      ? "FFmpeg is not installed — click for details"
      : "Start an FFmpeg capture test without a match";
  }
  if (!pill) return;
  const missing = Boolean(rec.enabled && rec.ffmpeg_installed === false);
  const show = Boolean(rec.rolling || rec.paused || missing);
  pill.hidden = !show;
  pill.classList.toggle("is-paused", Boolean(rec.paused) && !rec.rolling);
  pill.classList.toggle("is-missing", missing && !rec.rolling);
  const label = $("capture-label");
  if (label) {
    if (rec.rolling) {
      const kind = rec.testing ? "TEST CAPTURE" : "FFMPEG CAPTURE";
      label.textContent = rec.encoder ? `${kind} · ${rec.encoder}` : kind;
    } else if (rec.paused) {
      label.textContent = "CAPTURE STOPPED";
    } else if (missing) {
      label.textContent = "FFMPEG NOT INSTALLED";
    }
  }
  if (stopBtn) stopBtn.hidden = !rec.can_stop;
  if (resumeBtn) resumeBtn.hidden = !rec.can_resume;
}

function renderIntel(data, match) {
  const row = $("intel-row");
  const rep = data.reputation;
  const rec = data.recording_intel || {};
  if (row) {
    const insufficient = /insufficient/i.test(rep?.grade || "");
    const showRep = match && rep && (rep.flagged || (rep.matches > 0 && !insufficient));
    row.hidden = !showRep;
    const card = $("reputation-card");
    if (card) {
      card.hidden = !showRep;
      if (showRep) {
        const grade = rep.flagged ? `${rep.grade || "—"} · FLAGGED` : (rep.grade || "");
        setText("reputation-grade", `${(rep.label || "SERVER").toUpperCase()} — ${grade}`.toUpperCase());
        setText("reputation-label", rep.exact ? "Exact endpoint history" : "Regional history");
        setText("reputation-summary", rep.summary || "");
      }
    }
    const recordingCard = $("recording-card");
    if (recordingCard) recordingCard.hidden = true;
    const hint = $("hotkey-hint");
    if (hint) {
      hint.hidden = false;
      hint.textContent = `${rec.hotkey || "F8"} bookmark`;
    }
  }
  renderBandwidth(data.bandwidth);
}

function renderBandwidth(data) {
  const panel = $("bandwidth-panel");
  if (!panel) return;
  panel.hidden = !data;
  if (!data) return;
  setText("bandwidth-summary", `PC bandwidth · Down ${data.download || "—"} · Up ${data.upload || "—"}${data.attribution_available ? "" : " · Apps unavailable"}`);
  setText("bandwidth-scope", data.scope || "PC adapter unavailable");
  setText("bandwidth-capacity", data.capacity_summary || "No speedtest reference yet. Run a speedtest in Settings outside a match.");
  const reason = $("bandwidth-reason");
  if (reason) {
    reason.textContent = [data.reason, data.attribution_reason].filter(Boolean).join(" ");
    reason.hidden = !reason.textContent;
  }
  const top = $("bandwidth-top");
  if (top) {
    top.textContent = data.top ? `Top observed background app: ${data.top}` : "";
    top.hidden = !data.top;
  }
  const rows = $("bandwidth-rows");
  if (!rows) return;
  rows.replaceChildren();
  for (const process of data.processes || []) {
    const row = document.createElement("tr");
    for (const text of [`${process.name}${process.is_game ? " (game)" : ""} · PID ${process.pid}`, process.download, process.upload]) {
      const cell = document.createElement("td");
      cell.textContent = text || "—";
      row.append(cell);
    }
    rows.append(row);
  }
  if (!rows.children.length) {
    const row = document.createElement("tr");
    const cell = document.createElement("td");
    cell.colSpan = 3;
    cell.textContent = data.attribution_available ? "No app traffic attributed in this interval." : "Application attribution unavailable — see status above.";
    row.append(cell);
    rows.append(row);
  }
}

function renderEvidence(host, ev) {
  host.replaceChildren();
  const addList = (title, items) => {
    if (!items || !items.length) return;
    const h = document.createElement("div");
    h.className = "evidence-title";
    h.textContent = title;
    host.append(h);
    const ul = document.createElement("ul");
    ul.className = "evidence-list";
    for (const item of items) {
      const li = document.createElement("li");
      li.textContent = item;
      ul.append(li);
    }
    host.append(ul);
  };
  addList("Synchronized observations", ev.supporting);
  addList("Healthy / disagreeing checks", ev.contradictory);
  addList("Missing evidence", ev.missing_evidence);
  if (ev.recommended_action) {
    const action = document.createElement("p");
    action.className = "evidence-action";
    const label = document.createElement("span");
    label.className = "evidence-action-label";
    label.textContent = "Next check: ";
    action.append(label, document.createTextNode(ev.recommended_action));
    host.append(action);
  }
  if (ev.confidence) {
    const conf = document.createElement("p");
    conf.className = "evidence-meta";
    conf.textContent = `Confidence: ${ev.confidence}`;
    host.append(conf);
  }
}

wireControls();
initPathSetup();
initChartLayout();
poll();
setInterval(poll, pollMs);
