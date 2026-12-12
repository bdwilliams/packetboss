"use strict";

let currentPage = "";
let pane;
let pageParts;
let pageData;
let searchTimer;
let worldLand;

function node(tag, text, className) {
  const element = document.createElement(tag);
  if (text != null) element.textContent = text;
  if (className) element.className = className;
  return element;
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

function button(label, onClick, className = "btn outline") {
  const control = node("button", label, className);
  control.type = "button";
  control.addEventListener("click", () => {
    markBusy(control, "Working…");
    onClick();
  });
  return control;
}

function action(label, name, payload, className) {
  return button(label, () => {
    if (name === "navigate" && payload?.page && typeof showPageShell === "function") {
      pendingPage = payload.page;
      pendingUntil = Date.now() + 4000;
      showPageShell(payload.page);
    }
    post(name, payload);
    if (typeof pollSoon === "function") pollSoon();
  }, className);
}

function toolbar(...children) {
  const bar = node("div", null, "page-toolbar");
  bar.append(...children);
  return bar;
}

function panel(title) {
  const element = node("section", null, "pane-card");
  if (title) element.append(node("h2", title));
  return element;
}

function section(parent, title) {
  const element = panel(title);
  parent.append(element);
  return element;
}

function title(value, ...buttons) {
  pane.append(toolbar(node("h1", value), ...buttons));
}

function field(label, value, options = {}) {
  const wrapper = node("label", label, "field");
  const control = node("input");
  Object.assign(control, { value: value ?? "", ...options });
  wrapper.append(control);
  return { wrapper, control };
}

function buildTable(columns, rows) {
  const wrap = node("div", null, "pane-table-wrap");
  const table = node("table", null, "pane-table");
  const head = table.createTHead().insertRow();
  for (const label of columns) {
    const cell = node("th", label);
    cell.scope = "col";
    head.append(cell);
  }
  const body = table.createTBody();
  for (const values of rows) {
    const row = body.insertRow();
    for (const value of values) {
      const cell = row.insertCell();
      if (value instanceof Node) cell.append(value);
      else cell.textContent = value ?? "—";
    }
  }
  wrap.append(table);
  return wrap;
}

function update(element, data, render) {
  const signature = JSON.stringify(data);
  if (element.rendered !== signature) {
    element.replaceChildren(...render(data));
    element.rendered = signature;
  }
}

function lines(values = []) {
  const list = node("ul", null, "pane-list");
  for (const value of values) list.append(node("li", value));
  return list;
}

function eventsList(events) {
  if (!events?.length) return [node("p", "No matching events.", "muted")];
  return events.map((event) => {
    const disclosure = node("details", null, "event-detail");
    disclosure.append(
      node("summary", `${event.time} · ${event.severity} · ${event.summary}`),
      node("p", [event.endpoint, event.detail].filter(Boolean).join(" · ")),
    );
    return disclosure;
  });
}

function diagnosticPanel(parent) {
  const wrapper = section(parent, "Data sources");
  const rows = node("div");
  const details = node("details");
  const sockets = node("div");
  details.append(node("summary", "Discovered game sockets"), sockets);
  wrapper.append(rows, details);
  return { rows, sockets, details };
}

function renderDiagnostics(target, data) {
  update(target.rows, data.diagnostics || [], (rows) => [buildTable(
    ["Collector", "Cadence", "Freshness", "Status"],
    rows.map((row) => [row.name, row.cadence, row.age, row.status || "Waiting"]),
  )]);
  target.details.hidden = !data.sockets?.length;
  update(target.sockets, data.sockets || [], (sockets) => [lines(sockets)]);
}

function openSession(index) {
  post("select-session", { index });
  if (typeof pollSoon === "function") pollSoon();
}

function backToSessionList() {
  post("navigate", { page: "sessions" });
  if (typeof showPageShell === "function") {
    pendingPage = "sessions";
    pendingUntil = Date.now() + 4000;
    showPageShell("sessions");
  }
  if (typeof pollSoon === "function") pollSoon();
}

function mountSessions(data) {
  const mode = data.mode === "detail" ? "detail" : "list";
  if (mode === "detail") {
    title("Match review", button("Back to sessions", backToSessionList, "btn outline"));
    const detail = node("div", null, "session-detail");
    const hero = node("div", null, "session-hero");
    const canvas = node("canvas", null, "session-hero-canvas");
    canvas.width = 1200;
    canvas.height = 320;
    canvas.setAttribute("aria-hidden", "true");
    const overlay = node("div", null, "session-hero-overlay");
    hero.append(canvas, overlay);
    const body = node("div", null, "session-detail-body");
    const review = node("article", null, "session-review pane-card");
    const same = section(body, "Other sessions on this server");
    const sameRows = node("div", null, "same-server-list");
    same.append(sameRows);
    body.prepend(review);
    detail.append(hero, body);
    pane.append(detail);
    const map = {
      canvas,
      hero: true,
      zoom: 4.5,
      heat: false,
      fit: true,
      list: node("div"),
      summary: node("p"),
    };
    worldLand ||= fetch("world-land.txt").then((response) => response.text()).then((text) =>
      text.trim().split(/\r?\n/).map((line) => line.split(/\s+/).map((point) => point.split(",").map(Number)))
    ).catch(() => []);
    worldLand.then((land) => { map.land = land; drawMap(map); });
    pageParts = { mode, map, overlay, review, same, sameRows };
    return;
  }

  title(
    "Sessions",
    action("Export ISP report", "export-report", { copy: false }),
    action("Copy ISP report", "export-report", { copy: true }),
  );
  const search = field("Search dates, servers, and findings", data.query, { type: "search" });
  const filter = node("div", null, "page-toolbar");
  const grid = node("div", null, "session-grid");
  const raw = node("details", null, "sessions-raw");
  const rawRows = node("div");
  raw.append(node("summary", "Raw probe captures"), rawRows);
  pane.append(search.wrapper, filter, grid, raw);
  search.control.addEventListener("input", () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      post("filter-sessions", { query: search.control.value, endpoint: pageData.endpoint });
      if (typeof pollSoon === "function") pollSoon();
    }, 240);
  });
  pageParts = { mode, search, filter, grid, raw, rawRows };
}

function sessionGridCard(row) {
  const card = node("button", null, "session-grid-card");
  card.type = "button";
  card.addEventListener("click", () => {
    markBusy(card, "Opening…");
    openSession(row.id);
  });
  const top = node("div", null, "session-card-top");
  top.append(
    node("strong", row.when || "Session"),
    node("span", row.duration || "—", "session-card-duration"),
  );
  const place = [row.location, row.endpoint].filter(Boolean).join(" · ") || "Server unconfirmed";
  card.append(
    top,
    node("div", place, "session-card-place"),
    node("div", row.headline || row.outcome || "No major findings", "session-card-headline"),
  );
  const badges = node("div", null, "session-card-badges");
  if (row.game_loss_events > 0) badges.append(node("span", `Game loss ×${row.game_loss_events}`, "badge warn"));
  if (row.probe_loss_events > 0) badges.append(node("span", `Probe burst ×${row.probe_loss_events}`, "badge high"));
  if (row.visits > 1) badges.append(node("span", `${row.visits} visits`, "badge"));
  if (row.ended) badges.append(node("span", row.ended, "badge"));
  card.append(badges);
  return card;
}

function renderSessionDetail(entry) {
  if (!entry) return [node("p", "Session not found.", "muted")];
  if (entry.points && !entry.review) {
    const children = [node("h2", entry.title || "Raw capture")];
    if (entry.points?.length) children.push(probeChart(entry.points));
    children.push(lines(entry.details || []));
    return children;
  }
  const review = entry.review || {};
  const children = [];
  const head = node("div", null, "session-review-head");
  head.append(node("h2", entry.title || "Session"));
  if (review.duration) head.append(node("span", review.duration, "session-review-duration"));
  children.push(head);
  children.push(node("p", review.headline || entry.outcome || "Review", "session-review-headline"));
  if (review.window) children.push(node("p", review.window, "muted"));
  if (review.ended) {
    children.push(node(
      "p",
      review.ended_detail ? `${review.ended} — ${review.ended_detail}` : review.ended,
      "session-review-ended",
    ));
  }
  const chips = node("div", null, "session-review-chips");
  chips.append(node("span", `${review.game_loss_events || 0} game-loss events`, "badge"));
  chips.append(node("span", `${review.probe_loss_events || 0} probe bursts`, "badge"));
  children.push(chips);
  const actions = [];
  if (entry.endpoint) actions.push(action("Server details", "open-server", { endpoint: entry.endpoint }));
  actions.push(action("Copy ISP report", "export-report", { copy: true }));
  children.push(toolbar(...actions));
  const timeline = review.timeline || [];
  children.push(node("h3", "Match timeline"));
  if (!timeline.length) {
    children.push(node("p", "No timeline events in this capture.", "muted"));
  } else {
    const list = node("ol", null, "session-timeline");
    for (const item of timeline) {
      const row = node("li", null, item.notable ? "notable" : "");
      row.append(
        node("span", item.time, "session-timeline-time"),
        node("strong", item.summary),
      );
      if (item.detail) row.append(node("p", item.detail, "muted"));
      list.append(row);
    }
    children.push(list);
  }
  const path = review.path_summary || [];
  children.push(node("h3", "Path and server summary"));
  if (!path.length) children.push(node("p", "No path summary lines were archived.", "muted"));
  else children.push(lines(path));
  const extras = node("details", null, "session-review-raw");
  extras.append(node("summary", "Full archive details"));
  extras.append(lines(entry.details || []));
  if (entry.events?.length) extras.append(...eventsList(entry.events));
  children.push(extras);
  return children;
}

function renderHeroOverlay(overlay, entry) {
  const location = entry?.location || "Location unknown";
  const hostname = entry?.hostname || entry?.review?.hostname || "Hostname unknown";
  const endpoint = entry?.endpoint || "IP:port unknown";
  overlay.replaceChildren(
    node("div", location, "session-hero-kicker"),
    node("div", hostname, "session-hero-title"),
    node("div", endpoint, "session-hero-endpoint"),
  );
}

function renderSessions(data) {
  const mode = data.mode === "detail" ? "detail" : "list";
  if (!pageParts || pageParts.mode !== mode) {
    leavePage();
    currentPage = "sessions";
    pane = document.getElementById("web-pane");
    pane.replaceChildren();
    pane.closest("main").scrollTop = 0;
    mountSessions(data);
  }
  if (pageParts.mode === "detail") {
    const entry = data.detail;
    renderMap(pageParts.map, entry?.map || data.map || {});
    renderHeroOverlay(pageParts.overlay, entry);
    update(pageParts.review, entry, renderSessionDetail);
    const same = entry?.same_server;
    pageParts.same.hidden = !same?.rows?.length;
    update(pageParts.sameRows, same, (value) => {
      if (!value?.rows?.length) return [node("p", "No other sessions on this server yet.", "muted")];
      const intro = node("p", `${value.visits} visit${value.visits === 1 ? "" : "s"} on ${value.endpoint}`, "muted");
      const list = node("div", null, "same-server-list");
      for (const row of value.rows) {
        const item = node("button", null, row.current ? "same-server-item current" : "same-server-item");
        item.type = "button";
        item.disabled = Boolean(row.current);
        item.addEventListener("click", () => openSession(row.id));
        item.append(
          node("strong", row.when || row.title),
          node("span", row.duration || "", "session-card-duration"),
          node("div", row.headline || row.outcome || "", "session-card-headline"),
        );
        list.append(item);
      }
      return [intro, list];
    });
    return;
  }

  const { search, filter, grid, raw, rawRows } = pageParts;
  update(filter, data.endpoint, (endpoint) => endpoint ? [
    node("span", `Filtered to ${endpoint}`, "status-accent"),
    button("Show all servers", () => {
      post("filter-sessions", { query: search.control.value, endpoint: null });
      if (typeof pollSoon === "function") pollSoon();
    }),
  ] : []);
  update(grid, data.rows || [], (rows) => {
    if (!rows.length) return [node("p", "No sessions match this filter.", "muted")];
    return rows.map((row) => sessionGridCard(row));
  });
  raw.hidden = Boolean(data.endpoint);
  update(rawRows, data.raw || [], (stamps) => [toolbar(...stamps.map((stamp) =>
    action(stamp, "select-capture", { stamp }, "table-button")))]);
}

function probeChart(points) {
  const canvas = node("canvas", null, "archive-chart");
  canvas.width = 840;
  canvas.height = 160;
  canvas.setAttribute("aria-label", "Latency from archived probes");
  const ctx = canvas.getContext("2d");
  const first = points[0][0];
  const duration = Math.max(1, points.at(-1)[0] - first);
  const max = Math.max(1, ...points.map((item) => item[1]));
  ctx.strokeStyle = "#2ee6a8";
  ctx.lineWidth = 2;
  ctx.beginPath();
  points.forEach(([time, ms], index) => {
    const x = 8 + (time - first) / duration * 824;
    const y = 150 - ms / max * 135;
    if (index) ctx.lineTo(x, y);
    else ctx.moveTo(x, y);
  });
  ctx.stroke();
  return canvas;
}

function renderRequirements(host, rows) {
  update(host, rows || [], (items) => {
    if (!items.length) {
      return [node("p", "No setup checks available.", "muted")];
    }
    const list = node("ul", null, "setup-checklist");
    for (const item of items) {
      const row = node("li", null, `setup-check ${item.ok ? "ok" : item.severity || "warn"}`);
      const head = node("div", null, "setup-check-head");
      head.append(
        node("span", item.title, "setup-check-title"),
        node("span", item.status, "setup-check-status"),
      );
      row.append(head, node("p", item.detail, "setup-check-detail"));
      list.append(row);
    }
    return [list];
  });
}

function mountSettings(data) {
  title(
    "Settings",
    action("Start recording", "start-recording"),
    action("Test sound", "test-sound"),
    action("Check for updates", "check-updates"),
    action("Copy debug dump", "copy-debug-dump"),
  );
  const requirements = section(pane, "What you need");
  const requirementsHost = node("div");
  requirements.append(requirementsHost);
  const prefs = section(pane, "Monitoring and startup");
  const controls = node("div", null, "settings-grid");
  const detection = node("select");
  const profileLabel = node("label", "Detection profile", "field");
  profileLabel.append(detection);
  const port = field("Game port", data.game_port, { type: "number", min: 1, max: 65535 });
  const profileControls = toolbar(profileLabel, port.wrapper);
  const buildInfo = node("p", null, "muted build-id");
  const intelNote = node("p", null, "muted");
  const path = section(pane, "Path probe targets");
  const router = field("Router LAN IP", data.router);
  const first = field("ISP first hop", data.isp_first);
  const upstream = field("ISP upstream", data.isp_upstream);
  const targets = (test) => post("path-targets", {
    router: router.control.value, first: first.control.value, upstream: upstream.control.value, test,
  });
  const save = button("Save targets", () => targets(false));
  const test = button("Test targets", () => targets(true));
  const suggest = action("Suggest ISP hops", "suggest-hops");
  const pathStatus = node("p", null, "muted");
  const wizardHost = node("div");
  const updateStatus = node("p", null, "muted");
  prefs.append(
    profileControls,
    controls,
    intelNote,
    buildInfo,
    updateStatus,
    toolbar(
      action("Set up router SSH", "open-router"),
      action("Replay first-run setup", "onboarding", { command: "restart" }),
    ),
  );
  path.append(toolbar(router.wrapper, first.wrapper, upstream.wrapper), toolbar(save, test, suggest), pathStatus);
  pane.append(wizardHost);
  const setProfile = () => {
    const profile = pageData.profiles.find((item) => item[0] === detection.value);
    if (profile?.[2] != null && detection.value !== pageData.profile) port.control.value = profile[2];
    post("set-profile", { profile: detection.value, port: Number(port.control.value) || 25565 });
  };
  detection.addEventListener("change", setProfile);
  port.control.addEventListener("change", setProfile);
  pageParts = { requirementsHost, controls, detection, port, router, first, upstream, save, test, suggest, pathStatus,
    buildInfo, intelNote, updateStatus, wizardHost, wizard: null, diagnostics: diagnosticPanel(pane) };
}

function renderSettings(data) {
  const state = pageParts;
  renderRequirements(state.requirementsHost, data.requirements);
  update(state.controls, data.toggles || [], (toggles) => toggles.map(([key, label, checked]) => {
    const toggle = node("input");
    toggle.type = "checkbox";
    toggle.checked = checked;
    toggle.addEventListener("change", () => post("set-preference", { key, value: toggle.checked }));
    const row = node("label", null, "check-field");
    row.append(toggle, node("span", label));
    return row;
  }));
  update(state.detection, data.profiles || [], (profiles) => profiles.map(([name]) => new Option(name, name)));
  state.detection.value = data.profile || "";
  state.detection.disabled = !data.editable_detection;
  if (document.activeElement !== state.port.control) state.port.control.value = data.game_port ?? "";
  state.port.wrapper.hidden = !data.profiles?.find(([profile]) => profile === data.profile)?.[1];
  state.port.control.disabled = !data.editable_detection;
  for (const [key, value] of [
    ["router", data.router], ["first", data.isp_first], ["upstream", data.isp_upstream],
  ]) {
    const control = state[key].control;
    if (control.lastSnapshot !== value && document.activeElement !== control) control.value = value ?? "";
    control.lastSnapshot = value;
  }
  state.save.disabled = !data.editable_detection || Boolean(data.path_busy);
  state.test.disabled = state.suggest.disabled = Boolean(data.path_busy);
  if (!data.path_busy) {
    clearBusy(state.save);
    clearBusy(state.test);
    clearBusy(state.suggest);
  }
  state.pathStatus.textContent = data.path_status || "";
  if (state.buildInfo) {
    const path = data.debug_log_path ? ` · ${data.debug_log_path}` : "";
    state.buildInfo.textContent = data.debug_logging
      ? `Build ${data.build_id || "unknown"} · debug logging on${path}`
      : `Build ${data.build_id || "unknown"} · debug logging off`;
  }
  if (state.updateStatus) {
    state.updateStatus.textContent = data.update_status || "";
    state.updateStatus.hidden = !data.update_status;
  }
  if (state.intelNote && data.intelligence) {
    const intel = data.intelligence;
    const encoder = intel.encoder ? ` · ${intel.encoder}` : "";
    state.intelNote.textContent =
      `${intel.note || ""} Hotkey ${intel.hotkey || "F8"}${encoder}. Pre ${intel.pre_event_secs || 30}s / post ${intel.post_event_secs || 15}s.`;
  }
  renderDiagnostics(state.diagnostics, data);
  renderRouterWizard(state, data.wizard);
}

function renderRouterWizard(state, wizard) {
  if (!wizard) {
    state.wizardHost.replaceChildren();
    state.wizard = null;
    return;
  }
  if (!state.wizard) {
    const card = panel("Router SSH setup");
    const fields = Object.fromEntries([
      ["router", "Router LAN IP"], ["client", "Gaming PC LAN IP"], ["username", "SSH user"],
      ["port", "SSH port"], ["key", "Private key file name"], ["hosts", "Known hosts file name"],
    ].map(([key, label]) => [key, field(label, wizard[key])]));
    const command = (name) => post("router-command", {
      command: name,
      ...Object.fromEntries(Object.entries(fields).map(([key, value]) => [key, value.control.value.trim()])),
    });
    const buttons = [
      ["Generate keypair", "generate"], ["Fetch router host key", "host-key"],
      ["Copy public key", "copy-key"], ["Test connection", "test"],
      ["Enable router enrichment", "enable"], ["Close setup", "close"],
    ].map(([label, name]) => button(label, () => command(name)));
    const publicKey = node("pre", null, "public-key");
    const status = node("p", null, "muted");
    card.append(toolbar(...Object.values(fields).map((value) => value.wrapper)),
      node("p", "Add the public key to the router account before testing.", "muted"),
      publicKey, toolbar(...buttons), status);
    state.wizardHost.append(card);
    state.wizard = { buttons, status, publicKey };
  }
  const { buttons, status, publicKey } = state.wizard;
  status.textContent = wizard.status || "";
  publicKey.textContent = wizard.public_key || "";
  publicKey.hidden = !wizard.public_key;
  for (let i = 0; i < buttons.length - 1; i++) buttons[i].disabled = wizard.busy;
  buttons[4].disabled ||= !wizard.verified;
}

function serverInfo(data) {
  const caption = node("p", [data.hostname, data.location].filter(Boolean).join(" · "), "muted");
  const previous = node("p", `${data.sessions || 0} sessions · ${data.loss_sessions || 0} reported loss`);
  return [node("h2", data.key), caption,
    node("p", [data.latency, data.source].filter(Boolean).join(" · ")), previous,
    node("p", [data.observed && "Observed " + data.observed, data.grade, data.jitter, data.loss].filter(Boolean).join(" · "), "muted"),
    data.note ? node("p", data.note) : node("p", data.blocked ? "Endpoint blocked" : ""),
    toolbar(
      action("Same-server sessions", "filter-sessions", { query: "", endpoint: data.key }),
      action("Server details", "open-server", { endpoint: data.key }),
    )];
}

function renderServer(data) {
  update(pageParts.body, data, (server) => [
    ...serverInfo(server),
    toolbar(action("Resolve hostname and location", "server-command", { command: "locate" }),
      action("Remember as bad", "server-command", { command: "mark-bad" }),
      action("Forget server", "server-command", { command: "forget" }),
      action(server.blocked ? "Unblock endpoint" : "Block endpoint", "server-command",
        { command: server.blocked ? "unblock" : "block" })),
    node("p", server.message, "muted"),
  ]);
}

function mapPanel(parent, live = false) {
  const box = section(parent, live ? "Game server location" : "Server locations");
  const canvas = node("canvas", null, "map-canvas");
  canvas.width = 900;
  canvas.height = 400;
  canvas.setAttribute("aria-label", "Map of detected server locations");
  const list = node("div");
  const summary = node("p", null, "muted");
  const state = { canvas, list, summary, live, zoom: 1, heat: false, fit: true };
  const zoom = (factor) => { state.zoom = Math.max(1, Math.min(8, state.zoom * factor)); drawMap(state); };
  const controls = toolbar(
    button("Zoom in", () => zoom(1.4)), button("Zoom out", () => zoom(1 / 1.4)),
    button("Reset map", () => { state.zoom = 1; state.fit = false; drawMap(state); }),
    button("Toggle heat map", (event) => {
      state.heat = !state.heat;
      event.currentTarget.setAttribute("aria-pressed", String(state.heat));
      drawMap(state);
    }),
  );
  if (!live) controls.append(
    action("All time", "map-range", { range: "all" }), action("7 days", "map-range", { range: "7" }),
    action("30 days", "map-range", { range: "30" }), action("Locate unmapped servers", "locate-servers"),
  );
  box.append(controls, canvas, summary, list);
  worldLand ||= fetch("world-land.txt").then((response) => response.text()).then((text) =>
    text.trim().split(/\r?\n/).map((line) => line.split(/\s+/).map((point) => point.split(",").map(Number)))
  ).catch(() => []);
  worldLand.then((land) => { state.land = land; drawMap(state); });
  return state;
}

function renderMap(state, data) {
  const signature = JSON.stringify(data);
  if (state.signature === signature) return;
  state.signature = signature;
  state.data = data;
  state.summary.textContent = `${data.mapped || 0} mapped sessions · ${data.unmapped || 0} unmapped${data.message ? " · " + data.message : ""}`;
  update(state.list, data.points || [], (points) => points.length ? [buildTable(
    ["Location", "Sessions", "Reported loss", "Endpoints"],
    points.map((point) => [point.current ? point.label + " · Current" : point.label,
      point.sessions, point.spikes,
      toolbar(...point.endpoints.map((key) => action(key, "open-server", { endpoint: key }, "table-button")))]),
  )] : []);
  drawMap(state);
}

function drawMap(state) {
  const ctx = state.canvas.getContext("2d");
  const { width, height } = state.canvas;
  const points = state.data?.points || [];
  const active = points.find((point) => point.current);
  const focus = (state.hero || (state.live && state.fit) || state.data?.focus) && active;
  const zoom = state.zoom * (state.hero ? 1 : focus ? 2.5 : 1) * (state.hero && focus ? 1 : 1);
  const heroZoom = state.hero ? Math.max(state.zoom || 4.5, 4) : zoom;
  const centerLon = focus ? active.lon : 0;
  const centerLat = focus ? active.lat : 8;
  const scale = state.hero ? heroZoom : zoom;
  const project = (lon, lat) => [
    width / 2 + (lon - centerLon) * width / 360 * scale,
    height / 2 - (lat - centerLat) * height / 180 * scale,
  ];
  ctx.fillStyle = state.hero ? "#0b1218" : "#101923";
  ctx.fillRect(0, 0, width, height);
  ctx.fillStyle = state.hero ? "#1a2832" : "#263640";
  ctx.strokeStyle = state.hero ? "#2d3d48" : "#455460";
  for (const polygon of state.land || []) {
    ctx.beginPath();
    polygon.forEach(([lon, lat], index) => {
      const [x, y] = project(lon, lat);
      if (index) ctx.lineTo(x, y);
      else ctx.moveTo(x, y);
    });
    ctx.closePath();
    ctx.fill();
    ctx.stroke();
  }
  for (const point of [...points].sort((a, b) => Number(a.current) - Number(b.current))) {
    const [x, y] = project(point.lon, point.lat);
    if (state.hero && !point.current) {
      ctx.fillStyle = "rgba(148, 166, 178, 0.35)";
      ctx.beginPath();
      ctx.arc(x, y, 3, 0, Math.PI * 2);
      ctx.fill();
      continue;
    }
    const radius = state.hero
      ? 9
      : state.heat
        ? Math.min(24, 5 + Math.sqrt(point.sessions) * 3)
        : 5;
    ctx.fillStyle = point.current ? "#2ee6a8" : state.heat ? "#e3a76480" : "#94a6b2";
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();
    if (state.hero && point.current) {
      ctx.strokeStyle = "rgba(46, 230, 168, 0.45)";
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.arc(x, y, 18, 0, Math.PI * 2);
      ctx.stroke();
    }
  }
}

function mountDetails() {
  title("Session details", action("Back to Live", "toggle-details"), action("Copy last spike", "copy-spike"));
  const endpoint = section(pane, "Match endpoint");
  const path = section(pane, "Network path evidence");
  const recorder = section(pane, "Session annotations");
  const loss = field("In-game packet loss (%)", 0, { type: "number", min: 0, max: 100, step: "0.1" });
  const mark = button("Record loss", () => post("mark-loss", { percent: Number(loss.control.value) }));
  const clear = node("input");
  clear.type = "checkbox";
  clear.addEventListener("change", () => post("mark-clear", { clear: clear.checked }));
  const clearLabel = node("label", null, "check-field");
  clearLabel.append(clear, node("span", "Session felt clear"));
  const confirm = action("Confirm server with Packet Monitor", "confirm-server");
  recorder.append(toolbar(loss.wrapper, mark, clearLabel, action("Retry OCR", "retry-ocr"),
    confirm, action("Finish session", "finish-session")));
  pageParts = {
    endpoint,
    path,
    map: mapPanel(pane, true),
    diagnostics: diagnosticPanel(pane),
    incidents: section(pane, "Diagnosed incidents"),
    system: section(pane, "System performance"),
    replays: section(pane, "Replay bookmarks"),
    events: section(pane, "Session events"),
    recorder,
    clear,
    confirm,
  };
}

function renderDetails(data) {
  update(pageParts.endpoint, data.endpoint, (endpoint) => endpoint ? serverInfo(endpoint) : [
    node("h2", "Match endpoint"), node("p", "Waiting for a confirmed server.", "muted"),
  ]);
  update(pageParts.path, data.path || [], (rows) => [node("h2", "Network path evidence"),
    buildTable(["Path", "Status", "Result"], rows.map((row) => [row.label, row.status, row.result]))]);
  pageParts.recorder.hidden = !data.recording;
  pageParts.clear.checked = Boolean(data.clear);
  pageParts.confirm.hidden = !data.can_confirm_server;
  renderMap(pageParts.map, data.map || {});
  renderDiagnostics(pageParts.diagnostics, data);
  update(pageParts.system, data.system_health || data.system, () => {
    const strip = data.system_health || {};
    const sys = data.system || {};
    const lines = [
      `FPS ${strip.fps || "—"} · Frame ${strip.frame_time || "—"} · CPU ${strip.cpu || "—"} · GPU ${strip.gpu || "—"}`,
      `VRAM ${strip.vram || "—"} · RAM ${strip.ram || "—"} · SSD ${strip.ssd || "—"}`,
    ];
    if (sys.self_metrics?.collector_overhead_ms?.value != null) {
      lines.push(
        `PacketBoss collector overhead ${Number(sys.self_metrics.collector_overhead_ms.value).toFixed(1)} ms`
      );
    }
    if (Array.isArray(sys.notes) && sys.notes.length) {
      lines.push(sys.notes[0]);
    }
    return [node("h2", "System performance"), ...lines.map((line) => node("p", line, "muted"))];
  });
  update(pageParts.incidents, data.incidents || [], (incidents) => {
    if (!incidents.length) {
      return [
        node("h2", "Diagnosed incidents"),
        node("p", data.baseline_summary || "No correlated incidents in this session yet.", "muted"),
      ];
    }
    return [
      node("h2", "Diagnosed incidents"),
      ...(data.baseline_summary ? [node("p", data.baseline_summary, "muted")] : []),
      ...incidents.map((incident) => {
        const card = node("article", null, "replay-card");
        card.append(node("div", incident.headline || incident.classification, "replay-game"));
        card.append(
          node(
            "div",
            `${incident.classification || ""} · ${incident.severity || ""} · ${incident.confidence || ""} · ${incident.duration_secs || 0}s`,
            "replay-meta"
          )
        );
        if (incident.summary) card.append(node("div", incident.summary, "replay-stats"));
        if (incident.recommended_action) {
          card.append(node("div", incident.recommended_action, "replay-date"));
        }
        return card;
      }),
    ];
  });
  update(pageParts.replays, data.replays || [], (clips) => {
    if (!clips.length) {
      return [
        node("h2", "Replay bookmarks"),
        node("p", "Use Save Replay or F8 to bookmark the rolling telemetry window.", "muted"),
      ];
    }
    return [
      node("h2", "Replay bookmarks"),
      ...clips.map((clip) => {
        const card = node("article", null, "replay-card");
        card.append(node("div", clip.classification || clip.id, "replay-game"));
        card.append(
          node(
            "div",
            `${clip.severity || ""}${clip.has_video ? " · video" : " · telemetry"}`,
            "replay-meta"
          )
        );
        if (clip.created) card.append(node("div", clip.created, "replay-date"));
        return card;
      }),
    ];
  });
  update(pageParts.events, data.events || [], (events) => [node("h2", "Session events"), ...eventsList(events)]);
}

function leavePage() {
  if (!currentPage) return;
  if (currentPage === "replays") stopReplayOverlay();
  clearTimeout(searchTimer);
  currentPage = "";
  pageParts = null;
}

function mountPathHealth(data) {
  const windowSelect = node("select");
  windowSelect.setAttribute("aria-label", "Path health window");
  windowSelect.append(
    new Option("Last 24 hours", "24h"),
    new Option("Last 7 days", "7d"),
    new Option("All retained", "all"),
  );
  windowSelect.value = ["7d", "all"].includes(data.window) ? data.window : "24h";
  windowSelect.addEventListener("change", () => {
    post("path-health-window", { window: windowSelect.value });
    if (typeof pollSoon === "function") pollSoon();
  });
  const retention = field("Keep days", data.retention_days ?? 7, {
    type: "number",
    min: data.min_retention_days ?? 1,
    max: data.max_retention_days ?? 90,
  });
  retention.control.setAttribute("aria-label", "Path health retention days");
  const saveRetention = button("Save retention", () => {
    post("path-health-days", { days: Number(retention.control.value) || 7 });
    if (typeof pollSoon === "function") pollSoon();
  });
  title(
    "Path health",
    windowSelect,
    action("Copy ISP log", "export-path-health", { copy: true }),
    action("Export ISP log", "export-path-health", { copy: false }),
  );
  const retentionBar = toolbar(retention.wrapper, saveRetention);
  pane.append(retentionBar);
  pageParts = {
    honesty: section(pane),
    cadence: section(pane, "Cadence"),
    hops: section(pane, "By hop"),
    density: section(pane, "Density"),
    timeline: section(pane, "Incidents"),
    window: windowSelect,
    retention: retention.control,
  };
}

function pathDensity(density) {
  const wrap = node("div", null, "path-density");
  const counts = density?.counts || [];
  const labels = density?.labels || [];
  const max = Math.max(1, ...counts);
  counts.forEach((count, index) => {
    const col = node("div", null, "path-density-col");
    const bar = node("div", null, "path-density-bar");
    bar.style.height = `${Math.max(count ? 12 : 2, Math.round((count / max) * 72))}px`;
    bar.title = `${labels[index] || ""}: ${count}`;
    col.append(bar, node("span", labels[index] || "", "path-density-label"));
    wrap.append(col);
  });
  return wrap;
}

function pathIncidentList(incidents, total) {
  if (!incidents?.length) {
    return [node("p", "No path incidents recorded in this window yet. Leave PacketBoss running to build a journal.", "muted")];
  }
  const nodes = incidents.map((incident) => {
    const hops = (incident.hops || []).join(" · ") || "public";
    const match = incident.in_match ? " · in match" : "";
    const disclosure = node("details", null, "event-detail");
    disclosure.append(
      node("summary", `${incident.time} · ${incident.severity} · ${incident.summary}`),
      node("p", `${hops}${match} · ${incident.missed}/${incident.total} public probes missed`),
      node("p", incident.detail || "", "muted"),
    );
    return disclosure;
  });
  if (total > incidents.length) {
    nodes.push(node(
      "p",
      `Showing ${incidents.length} of ${total} incidents. Export or copy the ISP log for the full window.`,
      "muted",
    ));
  }
  return nodes;
}

function renderPathHealth(data) {
  const windowValue = ["7d", "all"].includes(data.window) ? data.window : "24h";
  if (pageParts.window && pageParts.window.value !== windowValue) {
    pageParts.window.value = windowValue;
  }
  if (
    pageParts.retention
    && document.activeElement !== pageParts.retention
    && Number(pageParts.retention.value) !== Number(data.retention_days ?? 7)
  ) {
    pageParts.retention.value = data.retention_days ?? 7;
    pageParts.retention.min = data.min_retention_days ?? 1;
    pageParts.retention.max = data.max_retention_days ?? 90;
  }
  const cadence = data.cadence || {};
  const hops = data.hops || {};
  update(pageParts.honesty, data.honesty || "", (text) => [
    node("p", text, "muted path-honesty"),
  ]);
  update(pageParts.cadence, cadence, (stats) => {
    const row = node("div", null, "path-stat-row");
    row.append(
      pathStat("Incidents", String(stats.count ?? 0)),
      pathStat("Median gap", stats.median_gap_label || "—"),
      pathStat("Longest quiet", stats.longest_quiet_label || "—"),
    );
    return [
      node("h2", "Cadence"),
      node("p", stats.headline || "—", "path-cadence-headline"),
      row,
    ];
  });
  update(pageParts.hops, hops, (counts) => {
    const row = node("div", null, "path-stat-row");
    row.append(
      pathStat("Router", String(counts.router ?? 0)),
      pathStat("ISP", String(counts.isp ?? 0)),
      pathStat("Public", String(counts.public ?? 0)),
    );
    return [node("h2", "By hop"), row];
  });
  update(pageParts.density, data.density || {}, (density) => [
    node("h2", "Density"),
    pathDensity(density),
  ]);
  update(pageParts.timeline, {
    incidents: data.incidents || [],
    total: data.incident_total ?? (data.incidents || []).length,
  }, ({ incidents, total }) => [
    node("h2", "Incidents"),
    ...pathIncidentList(incidents, total),
  ]);
}

function pathStat(label, value) {
  const card = node("div", null, "path-stat");
  card.append(node("span", value, "path-stat-value"), node("span", label, "path-stat-label"));
  return card;
}

function mountReplays() {
  title("Replays");
  pageParts = {
    note: section(pane),
    player: section(pane, "Player"),
    gallery: section(pane, "Clips"),
    selectedId: null,
    telemetry: null,
    overlayTimer: null,
  };
}

function stopReplayOverlay() {
  if (pageParts?.overlayTimer) {
    clearInterval(pageParts.overlayTimer);
    pageParts.overlayTimer = null;
  }
}

function formatOverlayValue(v, digits = 0) {
  if (v == null || Number.isNaN(Number(v))) return "—";
  return Number(v).toFixed(digits);
}

function sampleAtTime(telemetry, tSec) {
  if (!telemetry || !telemetry.length) return null;
  const tMs = Math.max(0, tSec) * 1000;
  const origin = telemetry[0].t_mono_ms || 0;
  let best = telemetry[0];
  let bestDelta = Infinity;
  for (const sample of telemetry) {
    const rel = (sample.t_mono_ms || 0) - origin;
    const delta = Math.abs(rel - tMs);
    if (delta < bestDelta) {
      best = sample;
      bestDelta = delta;
    }
  }
  return best;
}

function renderOverlayHud(overlay, sample, preset) {
  overlay.replaceChildren();
  if (!sample) {
    overlay.append(node("div", "Waiting for telemetry…", "replay-overlay-line"));
    return;
  }
  const showNet = preset !== "system";
  const showSys = preset === "system" || preset === "full";
  const showMin = preset === "minimal";
  const lines = [];
  if (showNet || showMin) {
    lines.push(`Game ${formatOverlayValue(sample.game_latency_ms)} ms · loss ${formatOverlayValue(sample.game_loss_pct, 1)}%`);
  }
  if (showNet && !showMin) {
    lines.push(
      `Server ${formatOverlayValue(sample.server_latency_ms)} ms · router ${formatOverlayValue(sample.router_latency_ms)} ms`
    );
    if (sample.jitter_ms != null) lines.push(`Jitter ${formatOverlayValue(sample.jitter_ms, 1)} ms`);
  }
  if (showSys) {
    lines.push(
      `CPU ${formatOverlayValue(sample.cpu_pct, 0)}% · GPU ${formatOverlayValue(sample.gpu_pct, 0)}% · FPS ${formatOverlayValue(sample.fps, 0)}`
    );
  }
  for (const line of lines) {
    overlay.append(node("div", line, "replay-overlay-line"));
  }
}

async function openReplayPlayer(clip, data) {
  stopReplayOverlay();
  pageParts.selectedId = clip.id;
  pageParts.mountedPlayerId = clip.id;
  const player = pageParts.player;
  player.replaceChildren(node("h2", "Player"));
  const stage = node("div", null, "replay-player");
  const overlay = node("div", null, "replay-overlay");
  overlay.dataset.preset = clip.overlay_preset || data.overlay_preset || "network";

  if (clip.has_video && clip.video_url) {
    const video = document.createElement("video");
    video.className = "replay-video";
    video.controls = true;
    video.playsInline = true;
    video.preload = "metadata";
    video.src = clip.video_url;
    stage.append(video, overlay);
    player.append(stage);
    player.append(
      node(
        "p",
        `${clip.classification || "clip"} · ${clip.severity || ""} · overlay ${overlay.dataset.preset}`,
        "muted"
      )
    );

    let telemetry = pageParts.telemetry;
    if (!telemetry || pageParts.telemetryClipId !== clip.id) {
      try {
        const res = await fetch(clip.telemetry_url || `/api/replay/${clip.id}/telemetry.json`);
        telemetry = res.ok ? await res.json() : [];
      } catch {
        telemetry = [];
      }
      pageParts.telemetry = telemetry;
      pageParts.telemetryClipId = clip.id;
    }

    const tick = () => {
      if (currentPage !== "replays") {
        stopReplayOverlay();
        return;
      }
      const sample = sampleAtTime(telemetry, video.currentTime || 0);
      renderOverlayHud(overlay, sample, overlay.dataset.preset);
    };
    video.addEventListener("timeupdate", tick);
    video.addEventListener("play", () => {
      stopReplayOverlay();
      pageParts.overlayTimer = setInterval(tick, 200);
    });
    video.addEventListener("pause", stopReplayOverlay);
    video.addEventListener("ended", stopReplayOverlay);
    tick();
  } else {
    stage.append(node("div", "Telemetry-only bookmark (no gameplay video).", "replay-video-empty"), overlay);
    player.append(stage);
    try {
      const res = await fetch(clip.telemetry_url || `/api/replay/${clip.id}/telemetry.json`);
      const telemetry = res.ok ? await res.json() : [];
      pageParts.telemetry = telemetry;
      pageParts.telemetryClipId = clip.id;
      const mid = telemetry[Math.floor(telemetry.length / 2)] || telemetry[0] || null;
      renderOverlayHud(overlay, mid, overlay.dataset.preset);
    } catch {
      renderOverlayHud(overlay, null, overlay.dataset.preset);
    }
  }
}

function renderReplays(data) {
  const note = pageParts.note;
  note.replaceChildren();
  const statusBits = [];
  if (data.rolling) statusBits.push("video buffer rolling");
  else if (data.video_enabled) statusBits.push(data.recording_ready ? "capture ready" : "waiting for encoder/match");
  if (data.encoder) statusBits.push(data.encoder);
  note.append(
    node(
      "p",
      data.note ||
        `Hotkey ${data.hotkey || "F8"} bookmarks the rolling window. Video capture stays opt-in.`
    )
  );
  if (statusBits.length) {
    note.append(node("p", statusBits.join(" · "), "muted"));
  }

  const clips = data.clips || [];
  if (pageParts.selectedId) {
    const selected = clips.find((c) => c.id === pageParts.selectedId);
    if (!selected) {
      stopReplayOverlay();
      pageParts.player.replaceChildren(node("h2", "Player"), node("p", "Select a clip to review.", "muted"));
      pageParts.selectedId = null;
      pageParts.mountedPlayerId = null;
    } else if (pageParts.mountedPlayerId !== selected.id) {
      openReplayPlayer(selected, data);
      pageParts.mountedPlayerId = selected.id;
    }
  } else if (!pageParts.player.querySelector(".replay-player")) {
    pageParts.player.replaceChildren(node("h2", "Player"), node("p", "Select a clip to review.", "muted"));
  }

  const gallery = pageParts.gallery;
  gallery.replaceChildren(node("h2", "Clips"));
  if (!clips.length) {
    gallery.append(node("p", "No replay bookmarks yet. Use Save Replay or F8 during a match."));
    return;
  }
  const grid = node("div", null, "replay-gallery");
  for (const clip of clips) {
    const card = node("article", null, "replay-card");
    if (clip.id === pageParts.selectedId) card.classList.add("selected");
    card.tabIndex = 0;
    card.setAttribute("role", "button");
    card.append(node("div", clip.game || "Unknown game", "replay-game"));
    card.append(
      node(
        "div",
        `${clip.classification || "bookmark"} · ${clip.severity || "unknown"}`,
        "replay-meta"
      )
    );
    const stats = [];
    if (clip.peak_loss_pct != null) stats.push(`Loss ${Number(clip.peak_loss_pct).toFixed(1)}%`);
    if (clip.peak_latency_ms != null) stats.push(`Ping ${Math.round(clip.peak_latency_ms)} ms`);
    if (clip.duration_secs != null) stats.push(`${Math.round(clip.duration_secs)}s`);
    if (clip.has_video) stats.push("Video");
    if (clip.protected) stats.push("Protected");
    card.append(node("div", stats.join(" · ") || "Telemetry only", "replay-stats"));
    if (clip.created) card.append(node("div", clip.created, "replay-date"));
    const open = () => openReplayPlayer(clip, data);
    card.addEventListener("click", open);
    card.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        open();
      }
    });
    grid.append(card);
  }
  gallery.append(grid);
}

function renderPage(name, data) {
  pageData = data;
  if (currentPage !== name) {
    leavePage();
    currentPage = name;
    pane = document.getElementById("web-pane");
    pane.replaceChildren();
    pane.closest("main").scrollTop = 0;
    switch (name) {
      case "sessions":
      case "map":
        mountSessions(data);
        break;
      case "replays":
        mountReplays();
        break;
      case "path-health": mountPathHealth(data || {}); break;
      case "settings": mountSettings(data); break;
      case "details": mountDetails(); break;
      case "server":
        title("Server details", action("Back to Sessions", "navigate", { page: "sessions" }));
        pageParts = { body: section(pane) };
        break;
    }
  }
  switch (name) {
    case "sessions":
    case "map":
      renderSessions(data);
      break;
    case "replays":
      renderReplays(data || {});
      break;
    case "path-health": renderPathHealth(data || {}); break;
    case "settings": renderSettings(data); break;
    case "details": renderDetails(data); break;
    case "server": renderServer(data); break;
  }
}
