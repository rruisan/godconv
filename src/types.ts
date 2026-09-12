export type Mode = "audio" | "subtitles";
export type Quality = "alta" | "media" | "original";

export interface ProbeResult {
  path: string;
  name: string;
  kind: string;
  formatName: string;
  durationMs: number | null;
  warning: string | null;
  hasAudio: boolean;
  hasTextSubs: boolean;
  hasBitmapSubs: boolean;
}

export interface JobStarted {
  id: string;
  input: string;
  output: string;
}

export interface JobProgress {
  id: string;
  percent: number;
  etaSecs: number | null;
  encodedMs: number;
  elapsedSecs: number;
  stage: string | null;
}

export interface JobDone {
  id: string;
  ok: boolean;
  error: string | null;
  outputPath: string | null;
}

export type JobStatus = "queued" | "running" | "done" | "error" | "cancelled";

export interface UiJob {
  id: string;
  input: string;
  output: string;
  name: string;
  mode: Mode;
  status: JobStatus;
  percent: number;
  etaSecs: number | null;
  encodedMs: number;
  elapsedSecs: number;
  progressAt: number | null;
  startedAt: number | null;
  error: string | null;
  stage: string | null;
}

export const AUDIO_FORMATS = [
  "mp3",
  "wav",
  "flac",
  "aac",
  "m4a",
  "ogg",
  "opus",
  "aiff",
  "alac",
  "wma",
  "ac3",
  "eac3",
  "amr",
  "caf",
  "mka",
  "mp2",
] as const;

export const SUB_FORMATS = ["srt", "vtt", "ass", "ssa", "sub", "lrc", "sbv", "ttml", "txt"] as const;

export type AppSection = "downloads" | "convert";

export type DownloadKind = "torrent" | "media";
export type DownloadAddKind = DownloadKind;

export type DownloadStatus =
  | "checking"
  | "queued"
  | "downloading"
  | "seeding"
  | "paused"
  | "done"
  | "error";

export type MediaQuality = "best" | "2160" | "1440" | "1080" | "720" | "480" | "360";
export type MediaType = "video" | "audio";
export type MediaContainer = "mp4" | "mkv" | "webm" | "original";
export type MediaAudioFormat = "mp3" | "m4a" | "opus" | "flac" | "wav";
export type MediaSubtitles = "none" | "embed" | "srt";
export type TorrentFileFilter = "all" | "video" | "audio";

export interface MediaDownloadOptions {
  quality: MediaQuality;
  kind: MediaType;
  container: MediaContainer;
  audioFormat: MediaAudioFormat;
  subtitles: MediaSubtitles;
  playlist: boolean;
  embedThumbnail: boolean;
}

export interface TorrentDownloadOptions {
  startPaused: boolean;
  skipSamples: boolean;
  fileFilter: TorrentFileFilter;
  subFolder?: string | null;
}

export interface DownloadFile {
  index: number;
  name: string;
  length: number;
  included: boolean;
  downloaded?: number;
}

export interface DownloadItem {
  id: string;
  kind: DownloadKind;
  engineId: number;
  name: string;
  infoHash: string;
  source: string;
  status: DownloadStatus | string;
  percent: number;
  downloadedBytes: number;
  totalBytes: number;
  uploadedBytes: number;
  downSpeed: number;
  upSpeed: number;
  etaSecs: number | null;
  error: string | null;
  outputDir: string;
  files: DownloadFile[];
  peersLive?: number;
  peersSeen?: number;
  mediaOptions?: MediaDownloadOptions | null;
}

export interface DownloadSessionInfo {
  ready: boolean;
  error: string | null;
  downloadDir: string;
  downSpeed: number;
  upSpeed: number;
  torrentCount: number;
}

export interface DownloadsSnapshot {
  session: DownloadSessionInfo;
  items: DownloadItem[];
}
