import { s } from "./strings";

function decimal(value: number, digits: number): string {
  return value.toLocaleString(s.locale, { maximumFractionDigits: digits });
}

export function formatBytes(bytes: number): string {
  const mb = bytes / 1024 ** 2;
  if (mb >= 1000) return `${decimal(mb / 1024, 1)} GB`;
  return `${decimal(mb, mb < 10 ? 1 : 0)} MB`;
}

export function formatTime(ms: number): string {
  return new Date(ms).toLocaleTimeString(s.locale);
}

export function formatDateTime(ms: number): string {
  return new Date(ms).toLocaleString(s.locale, { dateStyle: "medium", timeStyle: "short" });
}
