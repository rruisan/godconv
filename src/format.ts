import { msg } from "./i18n";

export function formatBytes(bytes: number, digits = 1) {
  const n = Math.max(0, Number.isFinite(bytes) ? bytes : 0);
  if (n < 1024) return `${Math.round(n)} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = n / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const rounded = value >= 10 || digits === 0 ? value.toFixed(0) : value.toFixed(digits);
  return `${rounded} ${units[unit]}`;
}

export function formatSpeed(bytesPerSec: number) {
  return `${formatBytes(bytesPerSec)}/s`;
}

function pad(n: number) {
  return n.toString().padStart(2, "0");
}

export function formatClock(seconds: number) {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  if (h > 0) return `${h}:${pad(m)}:${pad(sec)}`;
  return `${m}:${pad(sec)}`;
}

export function formatEta(seconds: number) {
  const s = Math.max(0, Math.round(seconds));
  if (s <= 0) return msg().format.almostDone;
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${s % 60}s`;
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return `${h}h ${m}m`;
}
