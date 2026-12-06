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
  /** Verificación del archivo resultante. */
  integrity?: IntegrityReport | null;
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
  integrity?: IntegrityReport | null;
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
  | "transcribing"
  | "seeding"
  | "paused"
  | "done"
  | "error";

export type MediaQuality = "best" | "2160" | "1440" | "1080" | "720" | "480" | "360";
export type MediaType = "video" | "audio";
export type MediaContainer = "mp4" | "mkv" | "webm" | "original";
export type MediaAudioFormat = "mp3" | "m4a" | "opus" | "flac" | "wav" | "ogg";
export type MediaAudioQuality = "0" | "320K" | "192K" | "128K";
export type MediaSubSource = "download" | "fallback" | "local";
/** Qué tan a fondo busca Whisper cada frase: más calidad, más lenta. */
export type TranscribeQuality = "fast" | "balanced" | "precise";
/** Cómo se marca quién habla en los subtítulos que genera la IA. */
export type SpeakerMarks = "off" | "label" | "dash";
/** Cuántas personas hablan, o `auto` para que lo decida la IA. */
export type SpeakerCount = "auto" | "2" | "3" | "4" | "5" | "6";
export type MediaSubtitles = "none" | "embed" | "srt" | "vtt" | "ass" | "original";
export type TorrentFileFilter = "all" | "video" | "audio";
export type TorrentAudioExtract = "none" | "original" | (typeof AUDIO_FORMATS)[number];
export type TorrentSubExtract = "none" | "original" | (typeof SUB_FORMATS)[number];

export interface MediaDownloadOptions {
  quality: MediaQuality;
  kind: MediaType;
  container: MediaContainer;
  audioFormat: MediaAudioFormat;
  subtitles: MediaSubtitles;
  subLangs: string;
  autoSubs: boolean;
  subSource: MediaSubSource;
  /** Solo se usa si el origen es `fallback` o `local`. */
  transcribeQuality: TranscribeQuality;
  /** Solo se usa si el origen es `fallback` o `local`. */
  speakerMarks: SpeakerMarks;
  /** Solo se usa si `speakerMarks` no es `off`. */
  speakerCount: SpeakerCount;
  audioQuality: MediaAudioQuality;
  playlist: boolean;
  embedThumbnail: boolean;
  embedChapters: boolean;
  sponsorblock: boolean;
}

export interface TorrentDownloadOptions {
  startPaused: boolean;
  autoStart?: boolean;
  skipSamples: boolean;
  fileFilter: TorrentFileFilter;
  subFolder?: string | null;
  extractAudio: TorrentAudioExtract;
  extractSubtitles: TorrentSubExtract;
  extractAudioQuality: Quality;
}

export interface MediaStreamInfo {
  index: number;
  kind: "video" | "audio" | "subtitle" | string;
  codec: string;
  profile?: string | null;
  language?: string | null;
  title?: string | null;
  channels?: number | null;
  channelLayout?: string | null;
  sampleRate?: number | null;
  width?: number | null;
  height?: number | null;
  bitRate?: number | null;
  frameRate?: string | null;
  attachedPic?: boolean;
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
  peersConnecting?: number;
  peersSeen?: number;
  mediaOptions?: MediaDownloadOptions | null;
  extractAudio?: string;
  extractSubtitles?: string;
  extractAudioQuality?: string;
  extractStatus?: string | null;
  extractError?: string | null;
  extractedFiles?: string[];
  extractStage?: string | null;
  extractVideo?: number | null;
  extractVideos?: number | null;
  /** Avance (0-100) del paso de extracción en curso. */
  extractStepPercent?: number | null;
  extractNotes?: string[];
  /** Paquetes OCR que faltan; la extracción espera (`needs_ocr`) a que el usuario decida. */
  extractOcrOffer?: OcrPackOffer[];
  /** Paquetes que habrían dado texto exacto en la última extracción. */
  extractOcrSuggest?: OcrPackOffer[];
  integrity?: DownloadIntegrity | null;
}

/** Del mejor al peor. */
export type Verdict = "ok" | "warning" | "damaged" | "unreadable";
export type IntegrityDepth = "quick" | "standard" | "thorough";

export interface IntegrityIssue {
  kind: string;
  severity: Verdict;
  stream: string | null;
  atSecs: number | null;
  endSecs: number | null;
  count: number;
  detail: string;
}

export interface IntegrityReport {
  path: string;
  name: string;
  kind: "video" | "audio" | "subtitle" | "other";
  verdict: Verdict;
  depth: IntegrityDepth;
  durationSecs: number | null;
  size: number;
  issues: IntegrityIssue[];
  summary: string;
  checkedAt: number;
  elapsedMs: number;
}

export interface PieceSummary {
  checked: number;
  bad: number;
  unverifiable: number;
  /** Archivo y número de piezas malas. */
  badFiles: [string, number][];
}

export interface DownloadIntegrity {
  key: string;
  status: "idle" | "pending" | "checking" | "repairing" | "done" | "error" | string;
  depth: IntegrityDepth;
  verdict: Verdict | null;
  summary: string | null;
  phase?: "pieces" | "media" | string | null;
  stage?: string | null;
  percent?: number | null;
  current?: number | null;
  total?: number | null;
  pieces: PieceSummary | null;
  repairs: number;
  files: IntegrityReport[];
  checkedAt: number | null;
  error: string | null;
  force: boolean;
}

export interface OcrPackOffer {
  capability: string;
  language: string;
  label: string;
}

export interface OcrInstallStatus {
  running: boolean;
  finished: boolean;
  total: number;
  done: number;
  current: string | null;
  installed: string[];
  failed: string[];
  errors: string[];
  denied: boolean;
  restartNeeded: boolean;
  percent: number | null;
  bytesDone: number | null;
  bytesTotal: number | null;
  elapsedSecs: number;
  stalled: boolean;
  cancelled: boolean;
  rebootPending: boolean;
}

export type AutoVerify = "off" | IntegrityDepth;

export interface DownloadSessionInfo {
  ready: boolean;
  error: string | null;
  downloadDir: string;
  /** Nivel de la verificación al terminar cada descarga. */
  autoVerify?: AutoVerify;
  downSpeed: number;
  upSpeed: number;
  torrentCount: number;
}

export interface DownloadsSnapshot {
  session: DownloadSessionInfo;
  items: DownloadItem[];
}
