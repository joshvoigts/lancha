const { invoke } = window.__TAURI__.core;

const byId = (id) => document.getElementById(id);

/**
 * The filter bar. "Mine" and "All" are rules; the rest name a plist directory
 * tree, so "Global" covers /Library/LaunchAgents and /Library/LaunchDaemons.
 */
const SCOPES = [
  ["mine", "Mine"],
  ["all", "All"],
  ["user-agent", "User Agents"],
  ["global", "Global"],
  ["system", "System"],
];

/** What the Location column calls each plist directory. */
const LOCATIONS = {
  "user-agent": "User Agents",
  "global-agent": "Global Agents",
  "global-daemon": "Global Daemons",
  "system-agent": "System Agents",
  "system-daemon": "System Daemons",
};

/**
 * StartCalendarInterval columns, in the order the form shows them. The ranges
 * mirror `CalendarEntry::fields` in launchd.rs, which is what actually rejects
 * an out-of-range value.
 */
const CALENDAR_FIELDS = [
  ["month", "Month", 1, 12],
  ["day", "Day", 1, 31],
  ["weekday", "Weekday", 0, 7],
  ["hour", "Hour", 0, 23],
  ["minute", "Minute", 0, 59],
];

const el = {
  search: byId("search"),
  scopes: byId("scopes"),
  count: byId("count"),
  rows: byId("rows"),
  empty: byId("empty"),
  message: byId("message"),
  newJob: byId("new"),
  refresh: byId("refresh"),
};

const form = {
  root: byId("editor"),
  element: byId("editor-form"),
  title: byId("editor-title"),
  hint: byId("editor-hint"),
  path: byId("f-path"),
  scope: byId("f-scope"),
  scopeRow: byId("f-scope-row"),
  label: byId("f-label"),
  program: byId("f-program"),
  arguments: byId("f-arguments"),
  interval: byId("f-interval"),
  calendarBody: byId("f-calendar-body"),
  calendar: byId("f-calendar"),
  calendarAdd: byId("f-calendar-add"),
  cwd: byId("f-cwd"),
  stdout: byId("f-stdout"),
  stderr: byId("f-stderr"),
  runAtLoad: byId("f-runatload"),
  keepAlive: byId("f-keepalive"),
  log: byId("editor-log"),
  reveal: byId("editor-reveal"),
  raw: byId("editor-raw"),
  cancel: byId("editor-cancel"),
};

const log = {
  root: byId("log"),
  title: byId("log-title"),
  status: byId("log-status"),
  stderr: byId("log-stderr"),
  stdout: byId("log-stdout"),
  hint: byId("log-hint"),
  close: byId("log-close"),
};

let jobs = []; // last scan, straight from the backend
let ownedPrefix = ""; // e.g. "com.example." — backs the "Mine" filter
let scope = "mine"; // selected filter; the user's own jobs by default
let query = ""; // lowercased label filter
let busy = false; // a launchctl command is in flight
let inspected = null; // the job the log sheet is showing, if any
let logTimer = null;
let logBusy = false; // an inspect call is in flight

/** Row elements by job path, with the signature each was built from. Rebuilding
 *  the table wholesale every three seconds would throw away whatever the
 *  inspector has selected, so a row is only replaced when its job changed. */
const rowCache = new Map();

// Rendering

/** Everything the UI knows about a job is derived from this one string. */
function health(job) {
  if (job.pid) return "running";
  if (job.loaded) return job.lastExit ? "failed" : "idle";
  return "stopped";
}

/**
 * "Mine" is a label-prefix rule and "All" is everything; the rest are
 * locations. A chip named "global" covers "global-agent" and "global-daemon"
 * alike, so the chip slug is just the common prefix of its plist scopes.
 */
function inScope(job) {
  if (scope === "all") return true;
  if (scope === "mine") return job.label.startsWith(ownedPrefix);
  return job.scope === scope || job.scope.startsWith(`${scope}-`);
}

function visible() {
  return jobs.filter((job) => inScope(job) && job.label.toLowerCase().includes(query));
}

/** Assigning `textContent` swaps in a fresh text node; skip it if nothing moved. */
function setText(element, text) {
  if (element.textContent !== text) element.textContent = text;
}

function render() {
  for (const chip of el.scopes.children) {
    chip.classList.toggle("on", chip.dataset.scope === scope);
    if (chip.dataset.scope === "mine" && ownedPrefix) {
      chip.title = `${ownedPrefix}*`;
    }
  }

  const shown = visible();
  setText(el.count, `${shown.length} of ${jobs.length}`);
  el.empty.hidden = shown.length > 0;
  setText(el.empty, emptyMessage());

  // Reuse the row a job already has unless it was built from a different
  // signature, then drop the leftovers and put the rest in order.
  const next = shown.map((job) => {
    const signature = rowSignature(job);
    const known = rowCache.get(job.path);
    const element =
      known && known.signature === signature ? known.element : row(job);
    rowCache.set(job.path, { signature, element });
    return element;
  });

  const wanted = new Set(next);
  for (const child of [...el.rows.children]) {
    if (!wanted.has(child)) child.remove();
  }

  let cursor = el.rows.firstElementChild;
  for (const element of next) {
    if (element === cursor) cursor = cursor.nextElementSibling;
    else el.rows.insertBefore(element, cursor);
  }

  const live = new Set(jobs.map((job) => job.path));
  for (const path of rowCache.keys()) {
    if (!live.has(path)) rowCache.delete(path);
  }
}

/** Everything `row()` draws, so a change here means the row has to be rebuilt. */
function rowSignature(job) {
  return [
    busy,
    health(job),
    job.label,
    job.disabled,
    job.scope,
    job.pid,
    job.loaded,
    job.lastExit,
  ].join("\u0000");
}

function emptyMessage() {
  if (query) return "No jobs match this filter.";
  if (scope === "mine") {
    return `Nothing labelled ${ownedPrefix}* yet — press ⌘N to create one.`;
  }
  return "No jobs match this filter.";
}

function row(job) {
  const state = health(job);
  const tr = document.createElement("tr");
  // Health is the dot's one colour language; `disabled` is a separate axis — a
  // job can be loaded and disabled at the same time — so it rides on the name
  // instead, where it costs the label no width.
  tr.className = job.disabled ? `${state} disabled` : state;
  // The row opens the job; only its buttons act on it directly.
  tr.onclick = (event) => {
    if (event.target.closest("button, td.actions")) return;
    openEditor(job);
  };

  const dot = document.createElement("td");
  dot.className = "status";
  dot.append(marker(state));
  tr.append(dot);

  const name = document.createElement("td");
  name.className = "label";
  name.title = `${job.path}\n(click to edit)`;
  const text = document.createElement("span");
  text.className = "name";
  text.textContent = job.label;
  name.append(text);
  tr.append(name);

  tr.append(cell(LOCATIONS[job.scope] ?? job.scope, "where"));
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

function button(text, title, onClick, disabled = false) {
  const element = document.createElement("button");
  element.textContent = text;
  element.title = title;
  element.disabled = disabled || busy;
  element.onclick = onClick;
  return element;
}

function action(text, title, verb, job, disabled = false) {
  return button(text, title, () => run(verb, job), disabled);
}

// Editor

async function openEditor(job) {
  if (!job) {
    showDraft({
      path: "",
      scope: "user-agent",
      label: ownedPrefix,
      program: "",
      arguments: [],
      workingDirectory: "",
      runAtLoad: true,
      keepAlive: false,
      startInterval: null,
      calendarInterval: [],
      stdoutPath: "",
      stderrPath: "",
    });
    return;
  }

  try {
    showDraft(await invoke("read_job", { path: job.path }));
  } catch (error) {
    say(`could not read ${job.label} — ${error}`, true);
  }
}

/** One StartCalendarInterval row: five optional numbers and a remove button. */
function calendarRow(entry = {}) {
  const row = document.createElement("div");
  row.className = "calendar-row";

  for (const [field, key, min, max] of CALENDAR_FIELDS) {
    const input = document.createElement("input");
    input.type = "number";
    input.min = min;
    input.max = max;
    input.title = `${key} ${min}–${max} — blank matches any`;
    input.setAttribute("aria-label", `${key} ${min}–${max}, blank matches any`);
    input.value = entry[field] ?? "";
    row.append(input);
  }

  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "remove";
  remove.textContent = "×";
  remove.title = "Remove this time";
  remove.onclick = () => {
    row.remove();
    // No rows, no calendar: the block folds back to the "+ Add a time" button.
    form.calendarBody.hidden = form.calendar.children.length === 0;
  };
  row.append(remove);

  return row;
}

function showDraft(draft) {
  const editing = Boolean(draft.path);
  form.title.textContent = editing ? "Edit job" : "New job";
  form.path.value = draft.path;
  form.scopeRow.hidden = editing;
  // The file verbs only make sense once there is a file on disk.
  for (const control of [form.log, form.reveal, form.raw]) control.hidden = !editing;
  form.label.value = draft.label;
  form.program.value = draft.program;
  form.arguments.value = (draft.arguments ?? []).join("\n");
  form.interval.value = draft.startInterval ?? "";
  form.calendar.replaceChildren(...(draft.calendarInterval ?? []).map(calendarRow));
  form.calendarBody.hidden = form.calendar.children.length === 0;
  form.cwd.value = draft.workingDirectory;
  form.stdout.value = draft.stdoutPath;
  form.stderr.value = draft.stderrPath;
  form.runAtLoad.checked = draft.runAtLoad;
  form.keepAlive.checked = draft.keepAlive;
  form.hint.textContent = "";
  form.root.hidden = false;

  // Put the caret after the reverse-DNS prefix so naming is one motion.
  form.label.focus();
  form.label.setSelectionRange(form.label.value.length, form.label.value.length);
}

function closeEditor() {
  form.root.hidden = true;
}

function draftFromForm() {
  const interval = Number.parseInt(form.interval.value, 10);
  return {
    path: form.path.value,
    scope: form.scope.value,
    label: form.label.value.trim(),
    program: form.program.value.trim(),
    arguments: form.arguments.value
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean),
    workingDirectory: form.cwd.value.trim(),
    runAtLoad: form.runAtLoad.checked,
    keepAlive: form.keepAlive.checked,
    startInterval: Number.isNaN(interval) ? null : interval,
    calendarInterval: calendarFromForm(),
    stdoutPath: form.stdout.value.trim(),
    stderrPath: form.stderr.value.trim(),
  };
}

/** Rows left entirely blank are dropped: launchd reads `{}` as "every minute". */
function calendarFromForm() {
  const entries = [...form.calendar.children].map((row) => {
    const inputs = [...row.querySelectorAll("input")];
    const entry = {};
    CALENDAR_FIELDS.forEach(([field], index) => {
      const value = Number.parseInt(inputs[index].value, 10);
      if (!Number.isNaN(value)) entry[field] = value;
    });
    return entry;
  });

  return entries.filter((entry) => Object.keys(entry).length > 0);
}

// Inspect

async function openLog(job) {
  inspected = job;
  clearInterval(logTimer);
  log.title.textContent = job.label;
  log.hint.textContent = "";
  log.status.textContent = "…";
  log.stderr.textContent = "…";
  log.stdout.textContent = "…";
  log.root.hidden = false;

  await refreshLog();
  logTimer = setInterval(refreshLog, 1500);
}

async function refreshLog() {
  const job = inspected;
  if (!job || logBusy) return;
  logBusy = true;
  try {
    const view = await invoke("inspect", {
      path: job.path,
      label: job.label,
      domain: job.domain,
    });
    if (inspected !== job) return; // the sheet moved on while we were waiting
    log.hint.textContent = "";
    log.status.textContent =
      view.status || "launchd has no record of this job — it is not loaded.";
    log.stderr.textContent = logBody(view.stderr);
    log.stdout.textContent = logBody(view.stdout);
  } catch (error) {
    if (inspected === job) log.hint.textContent = String(error);
  } finally {
    logBusy = false;
  }
}

function logBody(text) {
  if (text === null) return "no log file set for this job";
  return text || "(empty)";
}

function closeLog() {
  inspected = null;
  clearInterval(logTimer);
  log.root.hidden = true;
}

// Data

async function refresh() {
  if (busy) return;
  try {
    const snapshot = await invoke("list_jobs");
    jobs = snapshot.jobs;
    ownedPrefix = snapshot.ownedPrefix;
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
  for (const [slug, name] of SCOPES) {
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

el.refresh.onclick = () => refresh();
el.newJob.onclick = () => openEditor(null);
form.cancel.onclick = closeEditor;
form.calendarAdd.onclick = () => {
  form.calendarBody.hidden = false;
  const row = calendarRow();
  form.calendar.append(row);
  row.querySelector("input").focus();
};
form.root.onclick = (event) => {
  if (event.target === form.root) closeEditor();
};
log.close.onclick = closeLog;
log.root.onclick = (event) => {
  if (event.target === log.root) closeLog();
};

/** `edit` and `reveal` are `/usr/bin/open` verbs: only the path matters. */
function openPath(verb) {
  invoke("job_action", {
    action: verb,
    path: form.path.value,
    label: form.label.value,
    domain: "",
  }).catch((error) => say(String(error), true));
}

form.log.onclick = () => {
  // The log needs the domain, which only the last scan knows.
  const job = jobs.find((candidate) => candidate.path === form.path.value);
  if (job) openLog(job);
  else say("that job is not in the list any more — press ↻", true);
};

form.reveal.onclick = () => openPath("reveal");

form.raw.onclick = () => {
  openPath("edit");
  closeEditor();
};

form.element.onsubmit = async (event) => {
  event.preventDefault();
  busy = true;
  try {
    say(await invoke("save_job", { draft: draftFromForm() }));
    closeEditor();
  } catch (error) {
    form.hint.textContent = String(error);
    return;
  } finally {
    busy = false;
  }
  await refresh();
};

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !log.root.hidden) {
    closeLog();
  } else if (event.key === "Escape" && !form.root.hidden) {
    closeEditor();
  } else if (
    event.key === "n" &&
    event.metaKey &&
    form.root.hidden &&
    log.root.hidden
  ) {
    event.preventDefault();
    openEditor(null);
  }
});

buildScopes();
refresh();
setInterval(refresh, 3000);