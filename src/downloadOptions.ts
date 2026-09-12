import type {
  DownloadAddKind,
  DownloadFile,
  MediaAudioFormat,
  MediaContainer,
  MediaDownloadOptions,
  MediaQuality,
  MediaSubtitles,
  MediaType,
  TorrentDownloadOptions,
  TorrentFileFilter,
} from "./types";

export const MEDIA_OPTS_KEY = "godconv-media-opts";
export const TORRENT_OPTS_KEY = "godconv-torrent-opts";
export const DOWNLOAD_MODE_KEY = "godconv-download-mode";

const MEDIA_HINTS = [
  "youtube.com",
  "youtu.be",
  "youtube-nocookie.com",
  "music.youtube.com",
  "twitch.tv",
  "vimeo.com",
  "tiktok.com",
  "instagram.com",
  "facebook.com",
  "fb.watch",
  "x.com/",
  "twitter.com",
  "soundcloud.com",
  "dailymotion.com",
  "reddit.com",
  "bilibili.com",
  "rumble.com",
  "kick.com",
  "streamable.com",
  "bandcamp.com",
  "mixcloud.com",
];

const VIDEO_EXTS = [".mkv", ".mp4", ".avi", ".m4v", ".mov", ".webm", ".ts", ".m2ts", ".wmv", ".flv"];
const AUDIO_EXTS = [".mp3", ".flac", ".m4a", ".aac", ".ogg", ".opus", ".wav", ".wma"];

export const DEFAULT_MEDIA_OPTIONS: MediaDownloadOptions = {
  quality: "1080",
  kind: "video",
  container: "mp4",
  audioFormat: "mp3",
  subtitles: "none",
  playlist: false,
  embedThumbnail: false,
};

export const DEFAULT_TORRENT_OPTIONS: TorrentDownloadOptions = {
  startPaused: true,
  skipSamples: true,
  fileFilter: "all",
  subFolder: "",
};

export const MEDIA_QUALITY_OPTIONS: { value: MediaQuality; label: string; hint: string }[] = [
  { value: "best", label: "Mejor", hint: "La más alta que ofrezca la web" },
  { value: "2160", label: "4K", hint: "2160p" },
  { value: "1440", label: "1440p", hint: "QHD" },
  { value: "1080", label: "1080p", hint: "Full HD" },
  { value: "720", label: "720p", hint: "HD" },
  { value: "480", label: "480p", hint: "SD" },
  { value: "360", label: "360p", hint: "Baja" },
];

export const MEDIA_CONTAINER_OPTIONS: { value: MediaContainer; label: string }[] = [
  { value: "mp4", label: "MP4" },
  { value: "mkv", label: "MKV" },
  { value: "webm", label: "WebM" },
  { value: "original", label: "Original" },
];

export const MEDIA_AUDIO_OPTIONS: { value: MediaAudioFormat; label: string }[] = [
  { value: "mp3", label: "MP3" },
  { value: "m4a", label: "M4A" },
  { value: "opus", label: "Opus" },
  { value: "flac", label: "FLAC" },
  { value: "wav", label: "WAV" },
];

export const MEDIA_SUBTITLE_OPTIONS: { value: MediaSubtitles; label: string }[] = [
  { value: "none", label: "Sin subtítulos" },
  { value: "embed", label: "Incrustar si hay" },
  { value: "srt", label: "Descargar SRT" },
];

export function readStoredMode(): DownloadAddKind {
  try {
    const stored =
      localStorage.getItem(DOWNLOAD_MODE_KEY) ?? localStorage.getItem("god-converter-download-mode");
    if (stored === "media" || stored === "torrent") return stored;
  } catch {
    /* ignore */
  }
  return "media";
}

export function persistMode(mode: DownloadAddKind) {
  try {
    localStorage.setItem(DOWNLOAD_MODE_KEY, mode);
  } catch {
    /* ignore */
  }
}

export function readStoredMediaOptions(): MediaDownloadOptions {
  return {
    ...DEFAULT_MEDIA_OPTIONS,
    ...readJson("god-converter-media-opts"),
    ...readJson(MEDIA_OPTS_KEY),
  };
}

export function readStoredTorrentOptions(): TorrentDownloadOptions {
  return {
    ...DEFAULT_TORRENT_OPTIONS,
    ...readJson("god-converter-torrent-opts"),
    ...readJson(TORRENT_OPTS_KEY),
  };
}

export function persistMediaOptions(opts: MediaDownloadOptions) {
  writeJson(MEDIA_OPTS_KEY, opts);
}

export function persistTorrentOptions(opts: TorrentDownloadOptions) {
  writeJson(TORRENT_OPTS_KEY, opts);
}

function readJson(key: string): Record<string, unknown> {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    return parsed && typeof parsed === "object" ? (parsed as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

function writeJson(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* ignore */
  }
}

export function detectAddKind(raw: string): DownloadAddKind | null {
  const s = raw.trim();
  if (!s) return null;
  const lower = s.toLowerCase();
  if (lower.startsWith("magnet:")) return "torrent";
  if (isInfohash(s)) return "torrent";
  if (lower.endsWith(".torrent")) return "torrent";
  const noQuery = lower.split(/[?#]/)[0] ?? lower;
  if (noQuery.endsWith(".torrent")) return "torrent";
  if (MEDIA_HINTS.some((hint) => lower.includes(hint))) return "media";
  if (lower.startsWith("http://") || lower.startsWith("https://") || lower.startsWith("www.")) {
    return "media";
  }
  return null;
}

function isInfohash(s: string) {
  const hex = s.length === 40 && /^[a-f0-9]+$/i.test(s);
  const b32 = s.length === 32 && /^[a-z2-7]+$/i.test(s);
  return hex || b32;
}

export function mediaHostLabel(url: string) {
  const lower = url.toLowerCase();
  if (lower.includes("youtu")) return "YouTube";
  if (lower.includes("tiktok")) return "TikTok";
  if (lower.includes("vimeo")) return "Vimeo";
  if (lower.includes("twitch")) return "Twitch";
  if (lower.includes("instagram") || lower.includes("facebook") || lower.includes("fb.watch")) {
    return "Meta";
  }
  if (lower.includes("x.com") || lower.includes("twitter")) return "X";
  if (lower.includes("soundcloud") || lower.includes("bandcamp") || lower.includes("mixcloud")) {
    return "Audio web";
  }
  if (lower.includes("reddit")) return "Reddit";
  if (lower.includes("bilibili")) return "Bilibili";
  if (lower.includes("rumble") || lower.includes("kick.com") || lower.includes("dailymotion")) {
    return "Vídeo web";
  }
  return "Web";
}

export function mediaQualityLabel(quality: string) {
  return MEDIA_QUALITY_OPTIONS.find((item) => item.value === quality)?.label ?? quality;
}

export function mediaOptionsSummary(opts: MediaDownloadOptions | null | undefined) {
  if (!opts) return "Vídeo";
  if (opts.kind === "audio") {
    return `Audio · ${opts.audioFormat.toUpperCase()}`;
  }
  const quality = mediaQualityLabel(opts.quality);
  const container = opts.container === "original" ? "original" : opts.container.toUpperCase();
  const bits = [`${quality}`, container];
  if (opts.subtitles === "embed") bits.push("subs incrustados");
  if (opts.subtitles === "srt") bits.push("SRT");
  if (opts.playlist) bits.push("lista");
  return bits.join(" · ");
}

export function isSampleFile(name: string) {
  const lower = name.toLowerCase().replace(/\\/g, "/");
  if (lower.includes("/sample/") || lower.includes("/samples/") || lower.includes("/proof/")) {
    return true;
  }
  const file = lower.split("/").pop() ?? lower;
  return (
    file.startsWith("sample.") ||
    file.includes(".sample.") ||
    file.includes("-sample.") ||
    file.includes("_sample.") ||
    file.includes(" sample.")
  );
}

export function matchesFileFilter(name: string, filter: TorrentFileFilter) {
  const lower = name.toLowerCase();
  if (filter === "video") return VIDEO_EXTS.some((ext) => lower.endsWith(ext));
  if (filter === "audio") return AUDIO_EXTS.some((ext) => lower.endsWith(ext));
  return true;
}

export function selectTorrentFiles(
  files: DownloadFile[],
  filter: TorrentFileFilter,
  skipSamples: boolean,
) {
  return files
    .filter((file) => matchesFileFilter(file.name, filter) && (!skipSamples || !isSampleFile(file.name)))
    .map((file) => file.index);
}

export function asMediaType(value: string): MediaType {
  return value === "audio" ? "audio" : "video";
}

export function asMediaQuality(value: string): MediaQuality {
  return MEDIA_QUALITY_OPTIONS.some((item) => item.value === value) ? (value as MediaQuality) : "1080";
}

export function asMediaContainer(value: string): MediaContainer {
  return MEDIA_CONTAINER_OPTIONS.some((item) => item.value === value)
    ? (value as MediaContainer)
    : "mp4";
}

export function asMediaAudioFormat(value: string): MediaAudioFormat {
  return MEDIA_AUDIO_OPTIONS.some((item) => item.value === value) ? (value as MediaAudioFormat) : "mp3";
}

export function asMediaSubtitles(value: string): MediaSubtitles {
  return MEDIA_SUBTITLE_OPTIONS.some((item) => item.value === value) ? (value as MediaSubtitles) : "none";
}

export function asFileFilter(value: string): TorrentFileFilter {
  if (value === "video" || value === "audio") return value;
  return "all";
}
