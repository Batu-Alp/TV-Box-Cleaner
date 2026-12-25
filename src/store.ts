import { reactive } from "vue";
import {
  api,
  type App,
  type AppMemory,
  type Connection,
  type ErrorKind,
  type Settings,
  type Status,
  type Theme,
} from "./api";
import { s } from "./strings";

export type LinkState = Connection["state"] | "idle" | "connecting" | "lost";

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
  error: "",
});

let pollTimer: number | undefined;
/** Grows with every new connection, so late answers from an old one are dropped. */
let session = 0;

function errorKind(error: unknown): ErrorKind {
  return typeof error === "string" && error in s.errors ? (error as ErrorKind) : "failed";
}

function applyTheme(theme: Theme) {
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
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
  if (store.link === "connected") await refreshStatus();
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
  void connect();
  return "";
}

export async function refreshStatus() {
  if (store.statusBusy) return;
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
  if (store.appsBusy || store.memoryBusy) return;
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

export async function setTheme(theme: Theme) {
  try {
    store.settings = await api.setTheme(theme);
    applyTheme(theme);
  } catch (error) {
    store.error = s.errors[errorKind(error)];
  }
}
