const number = new Intl.NumberFormat("tr-TR", { maximumFractionDigits: 1 });
const whole = new Intl.NumberFormat("tr-TR", { maximumFractionDigits: 0 });

export function formatBytes(bytes: number): string {
  const mb = bytes / 1024 ** 2;
  if (mb >= 1000) return `${number.format(mb / 1024)} GB`;
  return `${mb < 10 ? number.format(mb) : whole.format(mb)} MB`;
}

export function formatTime(ms: number): string {
  return new Date(ms).toLocaleTimeString("tr-TR");
}

export function formatDateTime(ms: number): string {
  return new Date(ms).toLocaleString("tr-TR", { dateStyle: "medium", timeStyle: "short" });
}
