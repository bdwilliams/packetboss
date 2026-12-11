const LIVE_URL = "packetboss://localhost/api/live";
const pollMs = 1000;

function post(message) {
  if (window.ipc && typeof window.ipc.postMessage === "function") {
    window.ipc.postMessage(message);
  }
}

function $(id) {
  return document.getElementById(id);
}

function statusLabel(phase) {
  return phase === "match_active" ? "MATCH ACTIVE" : "WAITING FOR MATCH";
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
    const status = document.createElement("td");
    status.innerHTML = `<div class="status-cell ${row.status_kind}"><span class="dot"></span>${row.status}</div>`;
    tr.innerHTML = `<td>${row.label}</td>`;
    tr.appendChild(status);
    const result = document.createElement("td");
    result.textContent = row.result;
    tr.appendChild(result);
    body.appendChild(tr);
  }
}

function drawChart(canvas, chart, match) {
  if (!canvas || !chart) return;
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  const pad = { l: 48, r: 48, t: 16, b: 36 };
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#0f1218";
  ctx.fillRect(0, 0, w, h);

  const series = [
    { pts: chart.router_rtt, color: "#6b8cff", max: 60 },
    { pts: chart.public_rtt, color: "#54ded4", max: 60 },
  ];
  if (match) {
    series.push({ pts: chart.server_rtt, color: "#2ee6a8", max: 60 });
    series.push({ pts: chart.game_loss, color: "#ffb74c", max: 5, right: true });
  }

  const xmax = 180;
  ctx.strokeStyle = "#222832";
  ctx.lineWidth = 1;
  for (let g = 0; g <= 4; g++) {
    const y = pad.t + ((h - pad.t - pad.b) * g) / 4;
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(w - pad.r, y);
    ctx.stroke();
  }

  for (const s of series) {
    if (!s.pts || !s.pts.length) continue;
    ctx.strokeStyle = s.color;
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i < s.pts.length; i++) {
      const [x, yVal] = s.pts[i];
      const xPos = pad.l + (x / xmax) * (w - pad.l - pad.r);
      const yMax = s.max;
      const yPos = pad.t + (1 - yVal / yMax) * (h - pad.t - pad.b);
      if (i === 0) ctx.moveTo(xPos, yPos);
      else ctx.lineTo(xPos, yPos);
    }
    ctx.stroke();
  }

  ctx.fillStyle = "#76808e";
  ctx.font = "11px system-ui";
  ctx.fillText("0s", pad.l, h - 10);
  ctx.fillText("3m", w - pad.r - 16, h - 10);
}

function applyPayload(data) {
  const match = data.phase === "match_active";
  document.body.classList.toggle("phase-match", match);
  document.body.classList.toggle("phase-waiting", !match);

  setText("status-label", statusLabel(data.phase));
  const rec = $("recording");
  if (rec) {
    if (data.recording) {
      rec.hidden = false;
      rec.textContent = data.recording;
    } else {
      rec.hidden = true;
    }
  }

  const finish = $("btn-finish");
  if (finish) finish.hidden = !data.recording;

  const details = $("btn-details");
  if (details) {
    details.textContent = data.details_open
      ? "Hide session details"
      : "Full session details";
  }

  const gr = data.game_reports || {};
  setText("game-sub", gr.subtitle);
  setText("game-latency", gr.latency);
  setText("game-latency-label", gr.latency_label);
  setText("game-loss", gr.loss);
  setText("game-loss-label", gr.loss_label);

  const pc = data.packetboss_checks || {};
  setText("checks-sub", pc.subtitle);
  setText("check-primary", pc.primary);
  setText("check-primary-label", pc.primary_label);
  setText("check-secondary", pc.secondary);
  setText("check-secondary-label", pc.secondary_label);

  renderPaths(data.paths);

  const standby = $("standby-banner");
  if (standby) standby.hidden = !data.standby;

  const eventBanner = $("event-banner");
  if (eventBanner) {
    if (data.recent_event) {
      eventBanner.hidden = false;
      setText("event-body", data.recent_event.body);
    } else {
      eventBanner.hidden = true;
    }
  }

  const chart = data.chart || {};
  setText("chart-title", chart.title || "");
  drawChart($("chart"), chart, match);
}

async function poll() {
  try {
    const response = await fetch(LIVE_URL);
    if (!response.ok) return;
    const data = await response.json();
    applyPayload(data);
  } catch (_) {
    /* offline until host serves first snapshot */
  }
}

function wireControls() {
  const beginDrag = (event) => {
    if (event.button !== 0) return;
    if (event.target.closest("button, .chrome-controls, .header-actions")) return;
    post("drag-window");
  };
  $("window-chrome")?.addEventListener("mousedown", beginDrag);
  document.querySelector(".page-header")?.addEventListener("mousedown", beginDrag);
  $("btn-minimize")?.addEventListener("click", () => post("minimize"));
  $("btn-close")?.addEventListener("click", () => post("close"));
  $("btn-finish")?.addEventListener("click", () => post("finish-session"));
  $("btn-details")?.addEventListener("click", () => post("toggle-details"));
  document.querySelectorAll(".nav-item[data-nav]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nav = btn.getAttribute("data-nav");
      if (nav === "sessions") post("nav:sessions");
      if (nav === "settings") post("nav:settings");
    });
  });
}

wireControls();
poll();
setInterval(poll, pollMs);