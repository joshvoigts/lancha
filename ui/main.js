const { invoke } = window.__TAURI__.core;

const SCOPES = [
  ["user-agent", "User Agents"],
  ["global-agent", "Global Agents"],
  ["system-agent", "System Agents"],
  ["global-daemon", "Global Daemons"],
  ["system-daemon", "System Daemons"],
];

const NAMES = Object.fromEntries(SCOPES);

const el = {
  search: document.getElementById("search"),
  scopes: document.getElementById("scopes"),
  count: document.getElementById("count"),
  rows: document.getElementById("rows"),
  empty: document.getElementById("empty"),
  message: document.getElementById("message"),
};

let jobs = []; // last scan, straight from the backend
let scope = "all"; // selected location filter
let query = ""; // lowercased label filter
let busy = false; // a launchctl command is in flight

// Rendering

/** Everything the UI knows about a job is derived from this one string. */
function health(job) {
  if (job.pid) return "running";
  if (job.loaded) return job.lastExit ? "failed" : "idle";
  return "stopped";
}

function visible() {
  return jobs.filter(
    (job) => (scope === "all" || job.scope === scope) && job.label.toLowerCase().includes(query),
  );
}

function render() {
  for (const chip of el.scopes.children) {
    chip.classList.toggle("on", chip.dataset.scope === scope);
  }

  const shown = visible();
  el.count.textContent = `${shown.length} of ${jobs.length}`;
  el.empty.hidden = shown.length > 0;
  el.rows.replaceChildren(...shown.map(row));
}

function row(job) {
  const state = health(job);
  const tr = document.createElement("tr");
  tr.className = state;

  const dot = document.createElement("td");
  dot.className = "status";
  dot.append(marker(state));
  tr.append(dot);

  const name = document.createElement("td");
  name.className = "label";
  name.textContent = job.label;
  name.title = `${job.path}\n(click to reveal in Finder)`;
  name.onclick = () => run("reveal", job, false);
  if (job.disabled) {
    const badge = document.createElement("span");
    badge.className = "badge";
    badge.textContent = "disabled";
    badge.title = "Disabled in launchd's overrides database";
    name.append(badge);
  }
  tr.append(name);

  tr.append(cell(NAMES[job.scope] ?? job.scope, "where"));
  tr.append(cell(job.pid ?? "–", "num"));
  tr.append(cell(job.loaded ? (job.lastExit ?? 0) : "–", "num"));

  const actions = document.createElement("td");
  actions.className = "actions";
  const running = Boolean(job.pid);
  actions.append(
    action(running ? "Stop" : "Start", running ? "Send SIGTERM" : "kickstart", running ? "stop" : "start", job, !job.loaded),
    action("Restart", "kickstart -k", "restart", job, !job.loaded),
    action(job.loaded ? "Unload" : "Load", job.loaded ? "bootout" : "bootstrap", job.loaded ? "unload" : "load", job),
    action(job.disabled ? "Enable" : "Disable", "Toggle launchd's disabled override", job.disabled ? "enable" : "disable", job),
  );
  tr.append(actions);

  return tr;
}

function marker(state) {
  const dot = document.createElement("span");
  dot.className = `dot ${state}`;
  dot.title = state;
  return dot;
}

function cell(text, className) {
  const td = document.createElement("td");
  td.className = className;
  td.textContent = text;
  return td;
}

function action(text, title, verb, job, disabled = false) {
  const button = document.createElement("button");
  button.textContent = text;
  button.title = title;
  button.disabled = disabled || busy;
  button.onclick = () => run(verb, job);
  return button;
}

// Data

async function refresh() {
  if (busy) return;
  try {
    jobs = await invoke("list_jobs");
    render();
  } catch (error) {
    say(`scan failed — ${error}`, true);
  }
}

async function run(verb, job, announce = true) {
  if (busy) return;
  busy = true;
  render();
  try {
    await invoke("job_action", {
      action: verb,
      path: job.path,
      label: job.label,
      domain: job.domain,
    });
    if (announce) say(`${verb}: ${job.label}`);
  } catch (error) {
    say(`${verb} failed — ${error}`, true);
  } finally {
    busy = false;
    await refresh();
  }
}

let messageTimer;
function say(text, isError = false) {
  el.message.textContent = text;
  el.message.classList.toggle("error", isError);
  clearTimeout(messageTimer);
  messageTimer = setTimeout(() => {
    el.message.textContent = "";
  }, 6000);
}

// Wiring

function buildScopes() {
  for (const [slug, name] of [["all", "All"], ...SCOPES]) {
    const chip = document.createElement("button");
    chip.className = "chip";
    chip.dataset.scope = slug;
    chip.textContent = name;
    chip.onclick = () => {
      scope = slug;
      render();
    };
    el.scopes.append(chip);
  }
}

el.search.addEventListener("input", () => {
  query = el.search.value.trim().toLowerCase();
  render();
});

document.getElementById("refresh").onclick = () => refresh();

buildScopes();
refresh();
setInterval(refresh, 3000);