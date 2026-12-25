import { reactive } from "vue";
import {
  api,
  type Action,
  type AnimationValues,
  type App,
  type AppMemory,
  type Confirmation,
  type Connection,
  type ErrorKind,
  type HistoryList,
  type HistoryRecord,
  type Language,
  type ReturnedApp,
  type Settings,
  type Status,
  type Theme,
} from "./api";
import { formatBytes } from "./format";
import { applyLanguage, s } from "./strings";

export type LinkState = Connection["state"] | "idle" | "connecting" | "lost";

/** Changes smaller than this are normal background noise. */
const NOTICEABLE_BYTES = 1024 ** 2;
const APPROVAL_POLL_MS = 4000;

export const store = reactive({
  settings: null as Settings | null,
  link: "idle" as LinkState,
  device: null as Extract<Connection, { state: "connected" }> | null,
  status: null as Status | null,
  statusBusy: false,
  apps: null as App[] | null,
  appsReadAtMs: 0,
  appsBusy: false,
  memory: null as AppMemory | null,
  memoryBusy: false,
  animation: null as AnimationValues | null,
  returned: [] as ReturnedApp[],
  returnedCheckFailed: false,
  history: null as HistoryList | null,
  /** The action that is running now. */
  running: null as Action["kind"] | null,
  notice: null as { text: string; good: boolean } | null,
  error: "",
});

let pollTimer: number | undefined;
/** Grows with every new connection, so late answers from an old one are dropped. */
let session = 0;

export function errorKind(error: unknown): ErrorKind {
  // Refusals with a detail arrive as { blocked: "reason" }.
  const kind = typeof error === "object" && error ? Object.values(error)[0] : error;
  return typeof kind === "string" && kind in s.errors ? (kind as ErrorKind) : "failed";
}

function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
}

/** Shows the error and updates the connection when the box is gone. */
function report(error: unknown) {
  const kind = errorKind(error);
  if (kind === "disconnected" || kind === "timeout") store.link = "lost";
  else if (kind === "unauthorized") void connect();
  else if (kind === "adbMissing") store.link = "adbMissing";
  else store.error = s.errors[kind];
}

export async function start() {
  store.settings = await api.getSettings();
  applyTheme(store.settings.theme);
  applyLanguage(store.settings.language);
  if (store.settings.host) await connect();
}

export async function connect(quiet = false) {
  const current = ++session;
  window.clearTimeout(pollTimer);
  store.error = "";
  if (!quiet) store.link = "connecting";
  try {
    const result = await api.connect();
    if (current !== session) return;
    store.link = result.state;
    store.device = result.state === "connected" ? result : null;
  } catch (error) {
    if (current !== session) return;
    const kind = errorKind(error);
    store.link = kind === "adbMissing" ? "adbMissing" : "unreachable";
    if (kind !== "adbMissing") store.error = s.errors[kind];
  }
  if (store.link === "unauthorized") {
    pollTimer = window.setTimeout(() => void connect(true), APPROVAL_POLL_MS);
  }
  if (store.link === "connected") {
    await Promise.all([refreshStatus(), refreshDetails()]);
  }
}

/** Animation speed, and disabled apps that came back. */
export async function refreshDetails() {
  const current = session;
  const [animation, returned] = await Promise.allSettled([api.readAnimation(), api.readReturnedApps()]);
  if (current !== session) return;
  store.animation = animation.status === "fulfilled" ? animation.value : null;
  store.returnedCheckFailed = returned.status === "rejected";
  if (returned.status === "fulfilled") store.returned = returned.value;
}

/** Returns an error text, or an empty string when it worked. */
export async function saveConnection(host: string, port: number, adbPath: string) {
  try {
    store.settings = await api.saveConnection(host, port, adbPath);
  } catch (error) {
    return s.errors[errorKind(error)];
  }
  store.status = null;
  store.apps = null;
  store.memory = null;
  store.animation = null;
  store.returned = [];
  store.returnedCheckFailed = false;
  void connect();
  return "";
}

export async function refreshStatus() {
  if (store.statusBusy || store.running) return;
  const current = session;
  store.statusBusy = true;
  store.error = "";
  try {
    const status = await api.readStatus();
    if (current === session) store.status = status;
  } catch (error) {
    if (current === session) report(error);
  } finally {
    store.statusBusy = false;
  }
}

export async function refreshApps() {
  if (store.appsBusy || store.memoryBusy || store.running) return;
  const current = session;
  store.appsBusy = true;
  store.error = "";
  try {
    const list = await api.readApps();
    if (current !== session) return;
    store.apps = list.apps;
    store.appsReadAtMs = list.readAtMs;
  } catch (error) {
    if (current === session) report(error);
    return;
  } finally {
    store.appsBusy = false;
  }
  await refreshMemory(current);
}

/** Slow on the box, so the list is shown first and RAM is filled in later. */
async function refreshMemory(current: number) {
  store.memoryBusy = true;
  store.memory = null;
  try {
    const memory = await api.readAppMemory();
    if (current === session) store.memory = memory;
  } catch (error) {
    // A slow or failed RAM read leaves "unknown" in the list.
    if (current === session && errorKind(error) === "disconnected") report(error);
  } finally {
    store.memoryBusy = false;
  }
}

export async function setInUse(app: App, inUse: boolean) {
  const before = app.inUse;
  app.inUse = inUse;
  try {
    await api.setInUse(app.package, inUse);
  } catch (error) {
    app.inUse = before;
    store.error = s.errors[errorKind(error)];
  }
}

export async function setLanguage(language: Language) {
  try {
    store.settings = await api.setLanguage(language);
    applyLanguage(language);
    // These are finished sentences in the old language.
    store.notice = null;
    store.error = "";
  } catch (error) {
    store.error = s.errors[errorKind(error)];
  }
}

export async function setTheme(theme: Theme) {
  try {
    store.settings = await api.setTheme(theme);
    applyTheme(theme);
  } catch (error) {
    store.error = s.errors[errorKind(error)];
  }
}

export async function refreshHistory() {
  try {
    store.history = await api.readHistory();
  } catch (error) {
    store.error = s.errors[errorKind(error)];
  }
}

export function describe(record: HistoryRecord): string {
  const texts =
    record.finished?.outcome === "success" ? s.history.actions : s.history.attempts;
  return texts[record.action.kind](record.appName ?? "");
}

export function resultNotice(record: HistoryRecord) {
  const { finished, before, action } = record;
  const parts = [`${describe(record)}.`];
  if (finished?.outcome === "success") {
    const was = before.freeStorageBytes;
    const is = finished.after.freeStorageBytes;
    if ((action.kind === "clearCaches" || action.kind === "uninstall") && was !== null && is !== null) {
      const freed = is - was;
      if (freed >= NOTICEABLE_BYTES) parts.push(s.history.freed(formatBytes(freed)));
      else if (action.kind === "clearCaches") parts.push(s.history.nothingFreed);
    }
    return { text: parts.join(" "), good: true };
  }
  parts.push(finished?.outcome === "failed" ? s.history.failedText : s.history.unconfirmedText);
  return { text: parts.join(" "), good: false };
}

/** Shows a confirmed change at once. The full refresh takes a while. */
function applyToList({ action, finished }: HistoryRecord) {
  if (!store.apps || finished?.outcome !== "success") return;
  if (action.kind === "uninstall") {
    store.apps = store.apps.filter((app) => app.package !== action.package);
  } else if (action.kind === "disableApp" || action.kind === "enableApp") {
    const app = store.apps.find((app) => app.package === action.package);
    if (app) app.enabled = action.kind === "enableApp";
  }
}

/** Returns the finished record, or `null` when the action was refused. */
async function change(kind: Action["kind"], work: () => Promise<HistoryRecord>) {
  if (store.running) return null;
  let record: HistoryRecord | null = null;
  store.running = kind;
  store.error = "";
  store.notice = null;
  try {
    record = await work();
    applyToList(record);
    store.notice = resultNotice(record);
  } catch (error) {
    report(error);
  } finally {
    store.running = null;
  }
  // A refresh would wipe the reason of a refusal, and nothing changed anyway.
  if (record) void refreshAfter(kind);
  return record;
}

async function refreshAfter(kind: Action["kind"]) {
  void refreshHistory();
  // The connection was replaced by a reboot, so check it again.
  if (kind === "reboot") await connect();
  else if (store.link === "connected") await Promise.all([refreshStatus(), refreshDetails()]);
  if (store.apps && store.link === "connected") await refreshApps();
}

export function runAction(action: Action, confirmation: Confirmation | null = null) {
  return change(action.kind, () => api.runAction(action, confirmation));
}

export function undo(record: HistoryRecord) {
  return change(record.action.kind, () => api.undoAction(record.id));
}
