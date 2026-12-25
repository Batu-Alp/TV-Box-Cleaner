import { invoke } from "@tauri-apps/api/core";

export type Theme = "system" | "light" | "dark";

export interface Settings {
  host: string;
  port: number;
  adbPath: string;
  theme: Theme;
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
}

export interface AppList {
  apps: App[];
  readAtMs: number;
}

export interface AppMemory {
  bytes: Record<string, number>;
  readAtMs: number;
}

export type ErrorKind =
  | "invalidAddress"
  | "invalidPackage"
  | "settingsNotSaved"
  | "adbMissing"
  | "timeout"
  | "unauthorized"
  | "disconnected"
  | "failed";

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveConnection: (host: string, port: number, adbPath: string) =>
    invoke<Settings>("save_connection", { host, port, adbPath }),
  setTheme: (theme: Theme) => invoke<Settings>("set_theme", { theme }),
  setInUse: (pkg: string, inUse: boolean) =>
    invoke<Settings>("set_in_use", { package: pkg, inUse }),
  connect: () => invoke<Connection>("connect"),
  readStatus: () => invoke<Status>("read_status"),
  readApps: () => invoke<AppList>("read_apps"),
  readAppMemory: () => invoke<AppMemory>("read_app_memory"),
};
