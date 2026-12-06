import type {
  DownloadAddKind,
  DownloadFile,
  MediaAudioFormat,
  MediaAudioQuality,
  MediaContainer,
  MediaDownloadOptions,
  MediaQuality,
  MediaSubtitles,
  MediaType,
  TranscribeQuality,
  SpeakerCount,
  SpeakerMarks,
  Quality,
  TorrentAudioExtract,
  TorrentDownloadOptions,
  TorrentFileFilter,
  TorrentSubExtract,
} from "./types";
import { AUDIO_FORMATS, SUB_FORMATS } from "./types";
import { msg } from "./i18n";

/** Textos de las opciones en el idioma activo; las etiquetas se leen al pintar (getters). */
const text = () => msg().composer.options;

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
const SUB_EXTS = [".srt", ".vtt", ".ass", ".ssa", ".sub", ".idx", ".sup", ".ttml", ".lrc", ".sbv"];

export const DEFAULT_MEDIA_OPTIONS: MediaDownloadOptions = {
  quality: "1080",
  kind: "video",
  container: "mp4",
  audioFormat: "mp3",
  subtitles: "none",
  subLangs: "es.*,en.*",
  autoSubs: true,
  subSource: "download",
  transcribeQuality: "precise",
  speakerMarks: "off",
  speakerCount: "auto",
  audioQuality: "0",
  playlist: false,
  embedThumbnail: false,
  embedChapters: false,
  sponsorblock: false,
};

export const DEFAULT_TORRENT_OPTIONS: TorrentDownloadOptions = {
  startPaused: true,
  skipSamples: true,
  fileFilter: "all",
  subFolder: "",
  extractAudio: "none",
  extractSubtitles: "none",
  extractAudioQuality: "alta",
};

export const MEDIA_QUALITY_OPTIONS: { value: MediaQuality; label: string; hint: string }[] = [
  {
    value: "best",
    get label() {
      return text().qualityBest;
    },
    get hint() {
      return text().qualityBestHint;
    },
  },
  { value: "2160", label: "4K", hint: "2160p" },
  { value: "1440", label: "1440p", hint: "QHD" },
  { value: "1080", label: "1080p", hint: "Full HD" },
  { value: "720", label: "720p", hint: "HD" },
  { value: "480", label: "480p", hint: "SD" },
  {
    value: "360",
    label: "360p",
    get hint() {
      return text().qualityLow;
    },
  },
];

export const MEDIA_CONTAINER_OPTIONS: { value: MediaContainer; label: string }[] = [
  { value: "mp4", label: "MP4" },
  { value: "mkv", label: "MKV" },
  { value: "webm", label: "WebM" },
  {
    value: "original",
    get label() {
      return text().original;
    },
  },
];

export const MEDIA_AUDIO_OPTIONS: { value: MediaAudioFormat; label: string }[] = [
  { value: "mp3", label: "MP3" },
  { value: "m4a", label: "M4A" },
  { value: "opus", label: "Opus" },
  { value: "flac", label: "FLAC" },
  { value: "wav", label: "WAV" },
  { value: "ogg", label: "OGG" },
];

export const MEDIA_AUDIO_QUALITY_OPTIONS: { value: MediaAudioQuality; label: string }[] = [
  {
    value: "0",
    get label() {
      return text().audioQualityMax;
    },
  },
  { value: "320K", label: "320 kbps" },
  { value: "192K", label: "192 kbps" },
  { value: "128K", label: "128 kbps" },
];

export const TRANSCRIBE_QUALITY_OPTIONS: {
  value: TranscribeQuality;
  label: string;
  /** Texto del desplegable: se compara una opción con otra sin abrir más. */
  menu: string;
  /** Qué significa la opción elegida, debajo del desplegable. */
  detail: string;
}[] = (["fast", "balanced", "precise"] as const).map((value) => ({
  value,
  get label() {
    return text().transcribe[value].label;
  },
  get menu() {
    return text().transcribe[value].menu;
  },
  get detail() {
    return text().transcribe[value].detail;
  },
}));

export const SPEAKER_MARK_OPTIONS: {
  value: SpeakerMarks;
  label: string;
  /** Al pasar por encima de la opción. */
  title: string;
  /** Ejemplo y alcance de la opción elegida, debajo del selector. */
  detail: string;
}[] = (["off", "label", "dash"] as const).map((value) => ({
  value,
  get label() {
    return text().speakerMarks[value].label;
  },
  get title() {
    return text().speakerMarks[value].title;
  },
  get detail() {
    return text().speakerMarks[value].detail;
  },
}));

export const SPEAKER_COUNT_OPTIONS: { value: SpeakerCount; label: string }[] = (
  ["auto", "2", "3", "4", "5", "6"] as const
).map((value) => ({
  value,
  get label() {
    return value === "auto" ? text().speakerCountAuto : text().speakerCount(Number(value));
  },
}));

export const MEDIA_SUBTITLE_FILE_OPTIONS: { value: MediaSubtitles; label: string }[] = [
  { value: "srt", label: "SRT" },
  { value: "vtt", label: "VTT" },
  { value: "ass", label: "ASS" },
  {
    value: "original",
    get label() {
      return text().original;
    },
  },
];

export const SUB_LANGUAGES: { code: string; label: string }[] = (
  ["es", "en", "fr", "de", "it", "pt", "ja", "ko"] as const
).map((code) => ({
  code,
  get label() {
    return text().languages[code];
  },
}));

export function parseSubLangs(raw: string | null | undefined): string[] | "all" {
  const parts = (raw ?? "")
    .split(",")
    .map((part) => part.trim().replace(/\.\*$/, "").toLowerCase())
    .filter(Boolean);
  if (parts.includes("all")) return "all";
  return [...new Set(parts)];
}

export function encodeSubLangs(langs: string[] | "all") {
  if (langs === "all") return "all";
  return langs.map((code) => `${code}.*`).join(",");
}

export function isLosslessAudio(format: MediaAudioFormat) {
  return format === "flac" || format === "wav";
}

export const TORRENT_AUDIO_EXTRACT_OPTIONS: { value: TorrentAudioExtract; label: string }[] = [
  {
    value: "none",
    get label() {
      return text().extractNone;
    },
  },
  {
    value: "original",
    get label() {
      return text().extractCopy;
    },
  },
  ...AUDIO_FORMATS.map((value) => ({ value, label: value.toUpperCase() })),
];

export const TORRENT_SUB_EXTRACT_OPTIONS: { value: TorrentSubExtract; label: string }[] = [
  {
    value: "none",
    get label() {
      return text().extractNone;
    },
  },
  {
    value: "original",
    get label() {
      return text().extractCopy;
    },
  },
  ...SUB_FORMATS.map((value) => ({ value, label: value.toUpperCase() })),
];

const MEDIA_SUBTITLE_VALUES: MediaSubtitles[] = ["none", "embed", "srt", "vtt", "ass", "original"];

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
    return text().webAudio;
  }
  if (lower.includes("reddit")) return "Reddit";
  if (lower.includes("bilibili")) return "Bilibili";
  if (lower.includes("rumble") || lower.includes("kick.com") || lower.includes("dailymotion")) {
    return text().webVideo;
  }
  return "Web";
}

export function mediaQualityLabel(quality: string) {
  return MEDIA_QUALITY_OPTIONS.find((item) => item.value === quality)?.label ?? quality;
}

export function mediaFormatLabel(opts: MediaDownloadOptions | null | undefined) {
  if (!opts) return text().video;
  if (opts.kind === "audio") {
    const format = (opts.audioFormat ?? "mp3").toUpperCase();
    if (isLosslessAudio(opts.audioFormat)) return text().audioFormat(format);
    const quality = MEDIA_AUDIO_QUALITY_OPTIONS.find((item) => item.value === opts.audioQuality);
    return `${text().audioFormat(format)}${quality && quality.value !== "0" ? ` ${quality.label}` : ""}`;
  }
  const quality = mediaQualityLabel(opts.quality);
  const container = opts.container === "original" ? text().originalContainer : opts.container.toUpperCase();
  return `${quality} ${container}`;
}

export function subLangsLabel(raw: string | null | undefined) {
  const langs = parseSubLangs(raw);
  if (langs === "all") return text().allLanguages;
  if (langs.length === 0) return "es, en";
  return langs.join(", ");
}

export function transcribeQualityLabel(value: string | null | undefined) {
  return TRANSCRIBE_QUALITY_OPTIONS.find((item) => item.value === value)?.label ?? text().transcribe.precise.label;
}

export function mediaSubtitlesLabel(opts: MediaDownloadOptions | null | undefined) {
  if (!opts || opts.subtitles === "none") return null;
  const mode = opts.kind === "audio" && opts.subtitles === "embed" ? "srt" : opts.subtitles;
  const where =
    mode === "embed" ? text().subsEmbedded : mode === "original" ? text().subsFile : mode.toUpperCase();
  const base = text().subs(where, subLangsLabel(opts.subLangs));
  if (opts.subSource !== "local" && opts.subSource !== "fallback") return base;
  const quality = transcribeQualityLabel(opts.transcribeQuality).toLowerCase();
  const voices = asSpeakerMarks(opts.speakerMarks) !== "off";
  return text().aiSubs(base, quality, voices, opts.subSource === "fallback");
}

export function mediaOptionsSummary(opts: MediaDownloadOptions | null | undefined) {
  if (!opts) return text().video;
  const bits = [mediaFormatLabel(opts)];
  const subs = mediaSubtitlesLabel(opts);
  if (subs) bits.push(subs);
  if (opts.playlist) bits.push(text().playlistShort);
  return bits.join(" · ");
}

export function mediaExtrasLabels(opts: MediaDownloadOptions) {
  const bits: string[] = [];
  const extras = text().extras;
  if (opts.playlist) bits.push(extras.playlist);
  if (opts.embedThumbnail) bits.push(extras.thumbnail);
  if (opts.embedChapters && opts.kind === "video") bits.push(extras.chapters);
  if (opts.sponsorblock) bits.push(extras.sponsors);
  return bits;
}

export function normalizeMediaOptions(raw: Partial<MediaDownloadOptions>): MediaDownloadOptions {
  return {
    quality: asMediaQuality(String(raw.quality ?? "")),
    kind: asMediaType(String(raw.kind ?? "")),
    container: asMediaContainer(String(raw.container ?? "")),
    audioFormat: asMediaAudioFormat(String(raw.audioFormat ?? "")),
    subtitles: asMediaSubtitles(String(raw.subtitles ?? "")),
    subLangs: typeof raw.subLangs === "string" && raw.subLangs.trim() ? raw.subLangs : DEFAULT_MEDIA_OPTIONS.subLangs,
    autoSubs: raw.autoSubs == null ? true : Boolean(raw.autoSubs),
    subSource: raw.subSource === "fallback" || raw.subSource === "local" ? raw.subSource : "download",
    transcribeQuality: asTranscribeQuality(raw.transcribeQuality),
    speakerMarks: asSpeakerMarks(raw.speakerMarks),
    speakerCount: asSpeakerCount(raw.speakerCount),
    audioQuality: asMediaAudioQuality(raw.audioQuality),
    playlist: Boolean(raw.playlist),
    embedThumbnail: Boolean(raw.embedThumbnail),
    embedChapters: Boolean(raw.embedChapters),
    sponsorblock: Boolean(raw.sponsorblock),
  };
}

export function normalizeTorrentOptions(raw: Partial<TorrentDownloadOptions>): TorrentDownloadOptions {
  return {
    startPaused: Boolean(raw.startPaused),
    skipSamples: Boolean(raw.skipSamples),
    fileFilter: asFileFilter(String(raw.fileFilter ?? "")),
    subFolder: raw.subFolder ?? "",
    extractAudio: asTorrentAudioExtract(raw.extractAudio),
    extractSubtitles: asTorrentSubExtract(raw.extractSubtitles),
    extractAudioQuality: asQuality(raw.extractAudioQuality),
  };
}

export const FILE_FILTER_LABEL: Record<TorrentFileFilter, string> = {
  get all() {
    return text().fileFilter.all;
  },
  get video() {
    return text().fileFilter.video;
  },
  get audio() {
    return text().fileFilter.audio;
  },
};

export const EXTRACT_QUALITY_LABEL: Record<Quality, string> = {
  get alta() {
    return text().extractQuality.alta;
  },
  get media() {
    return text().extractQuality.media;
  },
  get original() {
    return text().extractQuality.original;
  },
};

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

export function isSubtitleFile(name: string) {
  const lower = name.toLowerCase();
  return SUB_EXTS.some((ext) => lower.endsWith(ext));
}

export function matchesFileFilter(name: string, filter: TorrentFileFilter) {
  const lower = name.toLowerCase();
  if (filter === "video") {
    return VIDEO_EXTS.some((ext) => lower.endsWith(ext)) || isVideoArchiveName(lower);
  }
  if (filter === "audio") return AUDIO_EXTS.some((ext) => lower.endsWith(ext));
  return true;
}

function isVideoArchiveName(lower: string) {
  return (
    lower.endsWith(".zip") ||
    lower.endsWith(".rar") ||
    lower.endsWith(".rar5") ||
    lower.endsWith(".7z") ||
    lower.endsWith(".rev") ||
    lower.endsWith(".cbr") ||
    lower.endsWith(".cb7") ||
    /\.7z\.\d+$/.test(lower) ||
    /\.r\d{2}$/.test(lower)
  );
}

export function selectTorrentFiles(
  files: DownloadFile[],
  filter: TorrentFileFilter,
  skipSamples: boolean,
  includeSidecarSubs = false,
) {
  return files
    .filter((file) => {
      if (skipSamples && isSampleFile(file.name)) return false;
      if (includeSidecarSubs && isSubtitleFile(file.name)) return true;
      return matchesFileFilter(file.name, filter);
    })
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
  return (MEDIA_SUBTITLE_VALUES as string[]).includes(value) ? (value as MediaSubtitles) : "none";
}

export function asMediaAudioQuality(value: unknown): MediaAudioQuality {
  return MEDIA_AUDIO_QUALITY_OPTIONS.some((item) => item.value === value) ? (value as MediaAudioQuality) : "0";
}

export function asTranscribeQuality(value: unknown): TranscribeQuality {
  return TRANSCRIBE_QUALITY_OPTIONS.some((item) => item.value === value) ? (value as TranscribeQuality) : "precise";
}

export function asSpeakerMarks(value: unknown): SpeakerMarks {
  return SPEAKER_MARK_OPTIONS.some((item) => item.value === value) ? (value as SpeakerMarks) : "off";
}

export function asSpeakerCount(value: unknown): SpeakerCount {
  return SPEAKER_COUNT_OPTIONS.some((item) => item.value === value) ? (value as SpeakerCount) : "auto";
}

export function asQuality(value: unknown): Quality {
  return value === "media" || value === "original" ? value : "alta";
}

export function asTorrentAudioExtract(value: unknown): TorrentAudioExtract {
  if (value === true) return "original";
  if (value === false || value == null) return "none";
  const s = String(value).trim().toLowerCase();
  if (s === "" || s === "none" || s === "false") return "none";
  if (s === "original" || s === "true" || s === "copy") return "original";
  if ((AUDIO_FORMATS as readonly string[]).includes(s)) return s as TorrentAudioExtract;
  return "none";
}

export function asTorrentSubExtract(value: unknown): TorrentSubExtract {
  if (value === true) return "original";
  if (value === false || value == null) return "none";
  const s = String(value).trim().toLowerCase();
  if (s === "" || s === "none" || s === "false") return "none";
  if (s === "original" || s === "true" || s === "copy") return "original";
  if ((SUB_FORMATS as readonly string[]).includes(s)) return s as TorrentSubExtract;
  return "none";
}

export function wantsExtract(mode: unknown) {
  if (mode === true) return true;
  if (mode === false || mode == null) return false;
  const s = String(mode).trim().toLowerCase();
  return s !== "" && s !== "none" && s !== "false";
}

export function extractModeLabel(mode: unknown) {
  if (mode === true) return "original";
  if (mode === false || mode == null) return null;
  const s = String(mode).trim().toLowerCase();
  if (s === "" || s === "none" || s === "false") return null;
  if (s === "original" || s === "true" || s === "copy") return "original";
  return s.toUpperCase();
}

export function torrentExtractSummary(item: {
  status?: string;
  percent?: number;
  extractAudio?: string | boolean;
  extractSubtitles?: string | boolean;
  extractStatus?: string | null;
  extractedFiles?: string[];
  extractStage?: string | null;
  extractVideo?: number | null;
  extractVideos?: number | null;
  extractNotes?: string[];
}) {
  const t = text().extract;
  const bits: string[] = [];
  const audio = extractModeLabel(item.extractAudio);
  const subs = extractModeLabel(item.extractSubtitles);
  if (audio) bits.push(audio === "original" ? t.audioOriginal : t.audio(audio));
  if (subs) bits.push(subs === "original" ? t.subsOriginal : t.subs(subs));
  if (bits.length === 0) return null;
  const what = t.join(bits);
  if (item.extractStatus === "extracting") {
    const total = item.extractVideos ?? 0;
    const count = total > 1 ? ` ${item.extractVideo ?? 1}/${total}` : "";
    const stage = item.extractStage?.replace(/^\d+\/\d+ · /, "");
    return t.extracting(count, stage, what);
  }
  if (item.extractStatus === "needs_ocr") return t.needsOcr;
  const finished =
    (item.status === "done" || item.status === "seeding") && (item.percent ?? 0) >= 99.5;
  if (!finished) return t.willExtract(what);
  if (item.extractStatus === "done") {
    const n = item.extractedFiles?.length ?? 0;
    const notes = item.extractNotes?.length ?? 0;
    const base = n > 0 ? t.tracksExtracted(n) : t.extracted(what);
    return notes > 0 ? `${base} · ${t.notes(notes)}` : base;
  }
  if (item.extractStatus === "error") return t.error;
  return t.willExtract(what);
}

export function asFileFilter(value: string): TorrentFileFilter {
  if (value === "video" || value === "audio") return value;
  return "all";
}
