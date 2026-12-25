import { Channel, invoke } from "@tauri-apps/api/core";

export type Theme = "light" | "dark";

export type Language = "tr" | "en";

export interface Settings {
  host: string;
  port: number;
  adbPath: string;
  theme: Theme;
  language: Language;
}

export type Connection =
  | { state: "adbMissing" | "unreachable" | "unauthorized" | "offline" }
  | { state: "connected"; model: string; androidVersion: string | null; expectedModel: boolean };

export interface Usage {
  totalBytes: number;
  usedBytes: number;
  freeBytes: number;
}

export interface Status {
  ram: Usage | null;
  swap: Usage | null;
  storage: Usage | null;
  readAtMs: number;
}

export interface App {
  package: string;
  name: string;
  system: boolean;
  enabled: boolean | null;
  storage: { appBytes: number; dataBytes: number; cacheBytes: number } | null;
  inUse: boolean;
  /** Why the box rules forbid it, apart from being in use. */
  disableBlock: Block | null;
  uninstallBlock: Block | null;
}

export type Block =
  | "protected"
  | "unknownSystem"
  | "activeRole"
  | "unverified"
  | "notInstalled"
  | "notUserInstalled";

/** Window, transition and animator scale. `null` was never set. */
export type AnimationValues = [number | null, number | null, number | null];

export type Action =
  | { kind: "clearCaches" }
  | { kind: "disableApp"; package: string }
  | { kind: "enableApp"; package: string }
  | { kind: "keepEnabled"; package: string }
  | { kind: "setAnimation"; values: AnimationValues }
  | { kind: "reboot" }
  | { kind: "uninstall"; package: string };

export type Confirmation = { kind: "reboot" } | { kind: "uninstallAndLoseData"; package: string };

export type Outcome = "success" | "failed" | "unconfirmed";

export interface Snapshot {
  freeStorageBytes: number | null;
  freeRamBytes: number | null;
}

export interface HistoryRecord {
  id: number;
  atMs: number;
  action: Action;
  before: Snapshot;
  undoOf?: number;
  finished: { atMs: number; outcome: Outcome; after: Snapshot } | null;
  appName: string | null;
  canUndo: boolean;
}

export interface HistoryList {
  records: HistoryRecord[];
  unreadableLines: number;
}

export interface ReturnedApp {
  package: string;
  name: string;
}

export interface AppList {
  apps: App[];
  readAtMs: number;
}

export interface AppMemory {
  bytes: Record<string, number>;
  readAtMs: number;
}

export interface Proposal {
  action: Action;
  appName: string | null;
  reason: string;
  expectedEffect: string;
  risk: "low" | "medium" | "high";
  riskNote: string;
}

export type ToolName =
  | "get_status"
  | "list_apps"
  | "get_app_details"
  | "get_history"
  | "propose_action";

export type AssistantEvent =
  | { type: "tool"; name: ToolName }
  | { type: "text"; text: string }
  | { type: "proposal"; id: string; proposal: Proposal };

export type ErrorKind =
  | "invalidAddress"
  | "invalidPackage"
  | "settingsNotSaved"
  | "adbMissing"
  | "timeout"
  | "unauthorized"
  | "disconnected"
  | "failed"
  | "busy"
  | "inUse"
  | "wrongDevice"
  | "confirmationMissing"
  | "alreadyDone"
  | "invalidValue"
  | "stateUnknown"
  | "cannotUndo"
  | "historyFailed"
  | "claudeMissing"
  | "signedOut"
  | "limitReached"
  | "toolsUnavailable"
  | "invalidMessage"
  | "conversationLost"
  | "stopped"
  | "assistantFailed"
  | Block;

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveConnection: (host: string, port: number, adbPath: string) =>
    invoke<Settings>("save_connection", { host, port, adbPath }),
  setTheme: (theme: Theme) => invoke<Settings>("set_theme", { theme }),
  setLanguage: (language: Language) => invoke<Settings>("set_language", { language }),
  setInUse: (pkg: string, inUse: boolean) =>
    invoke<Settings>("set_in_use", { package: pkg, inUse }),
  connect: () => invoke<Connection>("connect"),
  readStatus: () => invoke<Status>("read_status"),
  readApps: () => invoke<AppList>("read_apps"),
  readAppMemory: () => invoke<AppMemory>("read_app_memory"),
  runAction: (action: Action, confirmation: Confirmation | null) =>
    invoke<HistoryRecord>("run_action", { action, confirmation }),
  undoAction: (id: number) => invoke<HistoryRecord>("undo_action", { id }),
  readAnimation: () => invoke<AnimationValues>("read_animation"),
  readReturnedApps: () => invoke<ReturnedApp[]>("read_returned_apps"),
  assistantReady: () => invoke<void>("assistant_ready"),
  /** Without a message the assistant inspects the box. */
  assistantSend: (message: string | null, onEvent: (event: AssistantEvent) => void) =>
    invoke<void>("assistant_send", { message, onEvent: new Channel<AssistantEvent>(onEvent) }),
  assistantStop: () => invoke<void>("assistant_stop"),
  assistantReset: () => invoke<void>("assistant_reset"),
  readHistory: () => invoke<HistoryList>("read_history"),
};
