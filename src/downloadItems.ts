import { extractModeLabel, mediaHostLabel } from "./downloadOptions";
import type { DownloadItem } from "./types";

export const STATUS_LABEL: Record<string, string> = {
  checking: "Comprobando",
  queued: "En cola",
  downloading: "Descargando",
  seeding: "Compartiendo",
  paused: "Pausado",
  done: "Completado",
  error: "Error",
};

export type StatusFilter = "all" | "active" | "downloading" | "seeding" | "done" | "paused" | "error";

export const STATUS_FILTERS: { id: StatusFilter; label: string }[] = [
  { id: "all", label: "Todas" },
  { id: "active", label: "Activas" },
  { id: "downloading", label: "Descargando" },
  { id: "seeding", label: "Compartiendo" },
  { id: "done", label: "Completadas" },
  { id: "paused", label: "Pausadas" },
  { id: "error", label: "Con error" },
];

export function matchesStatus(item: DownloadItem, filter: StatusFilter) {
  switch (filter) {
    case "all":
      return true;
    case "active":
      return item.downSpeed > 0 || item.upSpeed > 0 || item.status === "downloading" || item.status === "checking";
    case "downloading":
      return item.status === "downloading" || item.status === "queued" || item.status === "checking";
    case "seeding":
      return item.status === "seeding";
    case "done":
      return isFinished(item);
    case "paused":
      return item.status === "paused";
    case "error":
      return item.status === "error" || Boolean(item.error);
  }
}

export function isFinished(item: DownloadItem) {
  return item.status === "done" || item.status === "seeding" || (item.status === "paused" && item.percent >= 99.9);
}

export function statusTone(status: string) {
  if (status === "error") return "text-danger";
  if (status === "done" || status === "seeding") return "text-ok";
  if (status === "paused" || status === "checking" || status === "queued") return "text-mute";
  return "text-accent";
}

export function statusDot(status: string) {
  if (status === "error") return "bg-danger";
  if (status === "done" || status === "seeding") return "bg-ok";
  if (status === "paused" || status === "checking" || status === "queued") return "bg-faint";
  return "bg-accent";
}

export function shownPercent(item: DownloadItem) {
  if (item.status === "done" || item.status === "seeding") return 100;
  return Math.max(0, Math.min(99.9, item.percent));
}

export function itemKindLabel(item: DownloadItem) {
  if (item.kind === "media") return mediaHostLabel(item.source);
  return "Torrent";
}

export function canResume(item: DownloadItem) {
  if (item.kind === "media") return item.status === "paused" || item.status === "error";
  return item.status === "paused" || item.status === "error" || item.status === "done";
}

export function canPause(item: DownloadItem) {
  return (
    item.status === "downloading" ||
    item.status === "seeding" ||
    item.status === "queued" ||
    item.status === "checking"
  );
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
  if (audio) bits.push(audio === "original" ? "Audio orig." : `Audio ${audio}`);
  if (subs) bits.push(subs === "original" ? "Subs orig." : `Subs ${subs}`);
  return bits.length ? bits.join(" · ") : null;
}

export function magnetFor(item: DownloadItem) {
  if (item.source.toLowerCase().startsWith("magnet:")) return item.source;
  if (item.infoHash) {
    return `magnet:?xt=urn:btih:${item.infoHash}&dn=${encodeURIComponent(item.name)}`;
  }
  return item.source;
}
