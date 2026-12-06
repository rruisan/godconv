import { extractModeLabel, mediaHostLabel } from "./downloadOptions";
import { en } from "./i18n/en";
import { es } from "./i18n/es";
import { msg } from "./i18n";
import type { DownloadItem } from "./types";

/** Nombre del estado en el idioma activo (el propio estado si no tiene). */
export function statusLabel(status: string): string {
  return msg().downloadStatus.labels[status] ?? status;
}

// La etapa la escribe el backend en el idioma que tuviera al ponerla.
const QUEUED_STAGES = new Set([es.downloadStatus.queuedStage, en.downloadStatus.queuedStage]);

/** Un torrent con extracción pedida no está completo hasta que esa extracción termina. */
export function extractionPending(item: DownloadItem) {
  if (item.kind !== "torrent") return false;
  if (item.status !== "done" && item.status !== "seeding") return false;
  return item.extractStatus === "pending" || item.extractStatus === "extracting" || item.extractStatus === "needs_ocr";
}

/** Estado que se muestra: la extracción pendiente cuenta como parte de la descarga. */
export function displayStatus(item: DownloadItem): string {
  if (!extractionPending(item)) return item.status;
  const running = item.extractStatus === "extracting" && item.extractStage && !QUEUED_STAGES.has(item.extractStage);
  return running || item.extractStatus === "needs_ocr" ? "extracting" : "extractQueued";
}

export type StatusFilter = "all" | "active" | "downloading" | "seeding" | "done" | "paused" | "error";

export const STATUS_FILTER_IDS: StatusFilter[] = ["all", "active", "downloading", "seeding", "done", "paused", "error"];

export function statusFilters(): { id: StatusFilter; label: string }[] {
  return STATUS_FILTER_IDS.map((id) => ({ id, label: msg().downloadStatus.filters[id] }));
}

export function matchesStatus(item: DownloadItem, filter: StatusFilter) {
  switch (filter) {
    case "all":
      return true;
    case "active":
      return (
        item.downSpeed > 0 ||
        item.upSpeed > 0 ||
        item.status === "downloading" ||
        item.status === "transcribing" ||
        item.status === "checking" ||
        extractionPending(item)
      );
    case "downloading":
      return (
        item.status === "downloading" ||
        item.status === "transcribing" ||
        item.status === "queued" ||
        item.status === "checking"
      );
    case "seeding":
      return item.status === "seeding" && !extractionPending(item);
    case "done":
      return isFinished(item);
    case "paused":
      return item.status === "paused";
    case "error":
      return item.status === "error" || item.status === "missing" || Boolean(item.error);
  }
}

export function isFinished(item: DownloadItem) {
  if (extractionPending(item)) return false;
  return item.status === "done" || item.status === "seeding" || (item.status === "paused" && item.percent >= 99.9);
}

export function statusTone(status: string) {
  if (status === "error" || status === "missing") return "text-danger";
  if (status === "extracting" || status === "extractQueued" || status === "transcribing") return "text-accent-ink";
  if (status === "done" || status === "seeding") return "text-ok";
  if (status === "paused" || status === "checking" || status === "queued") return "text-mute";
  return "text-ink";
}

export function statusDot(status: string) {
  if (status === "error" || status === "missing") return "bg-danger";
  if (status === "extracting" || status === "extractQueued" || status === "transcribing") return "bg-accent";
  if (status === "done" || status === "seeding") return "bg-ok";
  if (status === "paused" || status === "checking" || status === "queued") return "bg-faint";
  return "bg-accent";
}

/** Máximo mostrado por extracción en curso: cada paso empieza en 0 y la barra no debe retroceder. */
const extractShown = new Map<string, number>();

/** Avance de la extracción: vídeos terminados más lo que lleve el paso en curso del actual. */
export function extractPercent(item: DownloadItem) {
  const prev = extractShown.get(item.id) ?? 0;
  // En cola o esperando el OCR: se queda donde iba.
  if (item.extractStatus !== "extracting") return prev;
  const total = Math.max(1, item.extractVideos ?? 1);
  const current = Math.min(total, Math.max(1, item.extractVideo ?? 1));
  const step = Math.min(100, Math.max(0, item.extractStepPercent ?? 0));
  const percent = Math.max(prev, Math.min(99, ((current - 1 + step / 100) / total) * 100));
  extractShown.set(item.id, percent);
  return percent;
}

export function shownPercent(item: DownloadItem) {
  if (extractionPending(item)) return extractPercent(item);
  extractShown.delete(item.id);
  if (item.status === "done" || item.status === "seeding") return 100;
  return Math.max(0, Math.min(99.9, item.percent));
}

export function itemKindLabel(item: DownloadItem) {
  if (item.kind === "media") return mediaHostLabel(item.source);
  return msg().downloadStatus.torrent;
}

export function canResume(item: DownloadItem) {
  if (item.kind === "media") return item.status === "paused" || item.status === "error";
  return item.status === "paused" || item.status === "error" || item.status === "done" || item.status === "missing";
}

export function canPause(item: DownloadItem) {
  return (
    item.status === "downloading" ||
    item.status === "seeding" ||
    item.status === "queued" ||
    item.status === "transcribing" ||
    item.status === "checking"
  );
}

export function isMissing(item: DownloadItem) {
  return item.kind === "torrent" && item.status === "missing";
}

export function canExtract(item: DownloadItem) {
  return item.kind === "torrent" && (item.status === "done" || item.status === "seeding") && item.percent >= 99.5;
}

export function shareRatio(item: DownloadItem) {
  if (item.kind !== "torrent") return null;
  if (item.downloadedBytes <= 0) return item.uploadedBytes > 0 ? Infinity : 0;
  return item.uploadedBytes / item.downloadedBytes;
}

export function remainingBytes(item: DownloadItem) {
  return Math.max(0, item.totalBytes - item.downloadedBytes);
}

export function torrentExtractPlan(item: DownloadItem) {
  if (item.kind !== "torrent") return null;
  const bits: string[] = [];
  const audio = extractModeLabel(item.extractAudio);
  const subs = extractModeLabel(item.extractSubtitles);
  const text = msg().downloadStatus;
  if (audio) bits.push(audio === "original" ? text.audioOriginal : text.audio(audio));
  if (subs) bits.push(subs === "original" ? text.subsOriginal : text.subs(subs));
  return bits.length ? bits.join(" · ") : null;
}

export function magnetFor(item: DownloadItem) {
  if (item.source.toLowerCase().startsWith("magnet:")) return item.source;
  if (item.infoHash) {
    return `magnet:?xt=urn:btih:${item.infoHash}&dn=${encodeURIComponent(item.name)}`;
  }
  return item.source;
}
