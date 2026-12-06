import { useEffect, useMemo, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { join } from "@tauri-apps/api/path";
import { isSampleFile, isSubtitleFile, mediaOptionsSummary, torrentExtractSummary } from "./downloadOptions";
import {
  statusLabel,
  displayStatus,
  itemKindLabel,
  magnetFor,
  remainingBytes,
  shareRatio,
  shownPercent,
  statusTone,
} from "./downloadItems";
import { formatBytes, formatEta, formatSpeed } from "./format";
import { useI18n } from "./i18n";
import type { Messages } from "./i18n/es";
import { IconCopy, IconFolder, IconX } from "./icons";
import { FieldLabel, Tabs, buttonClass, selectClass } from "./ui";
import type {
  DownloadFile,
  DownloadItem,
  MediaStreamInfo,
  OcrPackOffer,
  Quality,
  TorrentAudioExtract,
  TorrentFileFilter,
  TorrentSubExtract,
} from "./types";
import { IntegritySection } from "./DownloadIntegrity";

export type DetailsTab = "general" | "files" | "tracks";

export interface ExtractChoice {
  extractAudio: TorrentAudioExtract;
  extractSubtitles: TorrentSubExtract;
  extractAudioQuality: Quality;
}

interface Props {
  item: DownloadItem;
  tab: DetailsTab;
  onTab: (tab: DetailsTab) => void;
  onClose: () => void;
  selectionCount: number;
  onToggleFile: (item: DownloadItem, index: number, included: boolean) => void;
  onApplyFiles: (item: DownloadItem, filter: TorrentFileFilter, skipSamples: boolean) => void;
  onOpenFolder: (item: DownloadItem) => void;
  onReveal: (item: DownloadItem, file: DownloadFile) => void;
  onCopy: (text: string, what: string) => void;
  /** `waiting`: la extracción está parada esperando la decisión sobre el OCR. */
  onInstallOcr: (item: DownloadItem, offers: OcrPackOffer[], waiting: boolean) => void;
}

export function DownloadDetails(props: Props) {
  const { item, tab, onTab, onClose, selectionCount } = props;
  const { t } = useI18n();
  const active = tab;
  const pickedFiles = item.files.filter((file) => file.included).length;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-9 shrink-0 items-stretch gap-4 border-b border-line bg-header pl-4 pr-2">
        <Tabs
          value={active}
          onChange={onTab}
          options={[
            { value: "general", label: t.downloads.details.general },
            {
              value: "files",
              label: `${t.downloads.fields.files}${item.files.length ? ` (${item.kind === "torrent" ? `${pickedFiles}/` : ""}${item.files.length})` : ""}`,
            },
            { value: "tracks" as const, label: t.downloads.fields.tracks },
          ]}
        />
        <p className="flex min-w-0 flex-1 items-center gap-2 text-xs text-mute" title={item.name}>
          <span className="truncate">{item.name}</span>
          {selectionCount > 1 ? <span className="shrink-0 text-faint">· {t.downloads.selected(selectionCount)}</span> : null}
        </p>
        <button
          type="button"
          onClick={onClose}
          title={t.downloads.hideDetails}
          aria-label={t.downloads.hideDetails}
          className={`${buttonClass("ghost")} w-7 self-center px-0`}
        >
          <IconX className="h-3.5 w-3.5" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
        {active === "general" ? <GeneralTab {...props} /> : null}
        {active === "files" ? <FilesTab {...props} /> : null}
        {active === "tracks" ? <TracksTab key={item.id} item={item} /> : null}
      </div>
    </div>
  );
}

function Stat({ label, children, tone }: { label: string; children: ReactNode; tone?: string }) {
  return (
    <div className="min-w-0">
      <FieldLabel>{label}</FieldLabel>
      <p className={`truncate text-xs tabular-nums ${tone ?? "text-ink"}`}>{children}</p>
    </div>
  );
}

function GeneralTab({ item, onOpenFolder, onCopy, onInstallOcr }: Props) {
  const { t } = useI18n();
  const f = t.downloads.fields;
  const d = t.downloads.details;
  const ratio = shareRatio(item);
  const pct = shownPercent(item);
  const isTorrent = item.kind === "torrent";
  const origin = isTorrent ? magnetFor(item) : item.source;
  return (
    <div className="flex flex-col gap-3">
      {item.error ? (
        <Callout tone={item.status === "done" || item.status === "seeding" ? "info" : "error"}>{item.error}</Callout>
      ) : null}
      <div className="grid grid-cols-2 gap-x-8 gap-y-3 sm:grid-cols-4">
        <Stat label={f.status} tone={statusTone(displayStatus(item))}>
          {statusLabel(displayStatus(item))}
        </Stat>
        <Stat label={f.progress}>{pct >= 100 ? "100%" : `${pct.toFixed(1)}%`}</Stat>
        <Stat label={f.size}>{item.totalBytes > 0 ? formatBytes(item.totalBytes) : "—"}</Stat>
        <Stat label={f.downloaded}>
          {formatBytes(item.downloadedBytes)}
          {item.totalBytes > 0 && remainingBytes(item) > 0 ? (
            <span className="text-faint"> · {d.left(formatBytes(remainingBytes(item)))}</span>
          ) : null}
        </Stat>
        <Stat label={f.down}>{item.downSpeed > 0 ? formatSpeed(item.downSpeed) : "—"}</Stat>
        {isTorrent ? (
          <Stat label={f.up}>{item.upSpeed > 0 ? formatSpeed(item.upSpeed) : "—"}</Stat>
        ) : (
          <Stat label={f.source}>{itemKindLabel(item)}</Stat>
        )}
        <Stat label={f.timeLeft}>
          {(item.status === "downloading" || item.status === "transcribing") && item.etaSecs != null ? formatEta(item.etaSecs) : "—"}
        </Stat>
        {isTorrent ? (
          <Stat label={f.peers}>
            {item.peersLive ?? 0}
            <span className="text-faint">
              {(item.peersConnecting ?? 0) > 0 ? ` · ${d.connecting(item.peersConnecting ?? 0)}` : ""} · {d.seen(item.peersSeen ?? 0)}
            </span>
          </Stat>
        ) : (
          <Stat label={f.format}>{mediaOptionsSummary(item.mediaOptions)}</Stat>
        )}
        {isTorrent ? (
          <>
            <Stat label={f.uploaded}>{formatBytes(item.uploadedBytes)}</Stat>
            <Stat label={f.ratio} tone={ratio != null && ratio >= 1 ? "text-ok" : undefined}>
              {ratio == null ? "—" : Number.isFinite(ratio) ? ratio.toFixed(2) : "∞"}
            </Stat>
          </>
        ) : null}
      </div>
      {isTorrent ? (
        <div className="min-w-0">
          <FieldLabel>{f.tracks}</FieldLabel>
          <p className="text-xs text-ink">{torrentExtractSummary(item) ?? d.noExtract}</p>
        </div>
      ) : null}
      {isTorrent ? <ExtractMessages item={item} onInstallOcr={onInstallOcr} /> : null}
      <IntegritySection key={item.id} item={item} />
      <div className="flex flex-col gap-1 border-t border-line pt-3">
        <DetailLine label={f.folder} value={item.outputDir}>
          <button
            type="button"
            onClick={() => onOpenFolder(item)}
            className={buttonClass("ghost")}
          >
            <IconFolder className="h-3.5 w-3.5" /> {d.open}
          </button>
        </DetailLine>
        <DetailLine label={isTorrent ? f.magnet : f.link} value={origin}>
          <button
            type="button"
            onClick={() => onCopy(origin, isTorrent ? f.magnet : f.link)}
            className={buttonClass("ghost")}
          >
            <IconCopy className="h-3.5 w-3.5" /> {d.copy}
          </button>
        </DetailLine>
        {isTorrent && item.infoHash ? <DetailLine label={f.infohash} value={item.infoHash} /> : null}
      </div>
    </div>
  );
}

function ExtractMessages({ item, onInstallOcr }: { item: DownloadItem; onInstallOcr: Props["onInstallOcr"] }) {
  const { t } = useI18n();
  const d = t.downloads.details;
  const notes = item.extractNotes ?? [];
  const error = item.extractStatus === "error" || item.extractStatus === "done" ? item.extractError : null;
  const waiting = item.extractStatus === "needs_ocr" ? (item.extractOcrOffer ?? []) : [];
  const suggest =
    item.extractStatus === "done" || item.extractStatus === "error" ? (item.extractOcrSuggest ?? []) : [];
  if (!error && notes.length === 0 && waiting.length === 0) return null;
  const langs = (offers: OcrPackOffer[]) => offers.map((offer) => offer.label).join(", ");
  return (
    <div className="flex flex-col gap-1.5">
      {waiting.length > 0 ? (
        <Callout
          tone="info"
          action={
            <button type="button" onClick={() => onInstallOcr(item, waiting, true)} className={buttonClass("primary")}>
              {d.decide}
            </button>
          }
        >
          {d.ocrMissing(langs(waiting))}
        </Callout>
      ) : null}
      {error ? (
        <Callout tone="error">{error}</Callout>
      ) : null}
      {notes.length > 0 ? (
        <Callout
          tone="info"
          action={
            suggest.length > 0 ? (
              <button type="button" onClick={() => onInstallOcr(item, suggest, false)} className={buttonClass("secondary")}>
                {d.installOcr(langs(suggest))}
              </button>
            ) : null
          }
        >
          <ul className="space-y-1">
            {notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        </Callout>
      ) : null}
    </div>
  );
}

function DetailLine({ label, value, children }: { label: string; value: string; children?: ReactNode }) {
  return (
    <div className="flex min-w-0 items-center gap-2 text-xs">
      <span className="w-20 shrink-0 text-[11px] text-mute">{label}</span>
      <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-mute" title={value}>
        {value || "—"}
      </span>
      <span className="flex w-20 shrink-0 justify-end">{children}</span>
    </div>
  );
}

function FilesTab({ item, onToggleFile, onApplyFiles, onReveal }: Props) {
  const { t } = useI18n();
  const f = t.downloads.fields;
  const d = t.downloads.details;
  const isTorrent = item.kind === "torrent";
  if (item.files.length === 0) {
    return (
      <p className="text-xs text-faint">{isTorrent ? d.resolvingMetadata : d.noOutputYet}</p>
    );
  }
  return (
    <div className="flex flex-col gap-2">
      {isTorrent ? (
        <div className="-ml-2 flex flex-wrap items-center gap-0.5">
          <span className="ml-2 mr-1 text-[11px] text-mute">{d.mark}</span>
          {(
            [
              [d.markAll, "all", false],
              [d.onlyVideo, "video", true],
              [d.onlyAudio, "audio", false],
              [d.noSamples, "all", true],
            ] as const
          ).map(([label, filter, skip]) => (
            <button
              key={`${filter}-${skip}`}
              type="button"
              onClick={() => onApplyFiles(item, filter, skip)}
              className={buttonClass("ghost")}
            >
              {label}
            </button>
          ))}
        </div>
      ) : null}
      <table className="w-full table-fixed border-separate border-spacing-0 text-xs tabular-nums">
        <colgroup>
          <col />
          <col style={{ width: 84 }} />
          {isTorrent ? <col style={{ width: 130 }} /> : null}
          <col style={{ width: 64 }} />
        </colgroup>
        <thead>
          <tr className="text-[11px] text-mute">
            <th className="border-b border-line pb-1 text-left font-medium">{f.file}</th>
            <th className="border-b border-line pb-1 text-right font-medium">{f.size}</th>
            {isTorrent ? <th className="border-b border-line pb-1 pl-3 text-left font-medium">{f.progress}</th> : null}
            <th className="border-b border-line pb-1" />
          </tr>
        </thead>
        <tbody>
          {item.files.map((file) => {
            const parts = file.name.split(/[\\/]+/);
            const base = parts.pop() ?? file.name;
            const dir = parts.join("/");
            const downloaded = file.downloaded ?? 0;
            const pct = file.length > 0 ? Math.min(100, (downloaded / file.length) * 100) : 0;
            const faint = isSampleFile(file.name) || !file.included;
            return (
              <tr key={file.index} className="hover:bg-hover">
                <td className="py-1 pr-2">
                  <label className="flex min-w-0 items-center gap-2">
                    {isTorrent ? (
                      <input
                        type="checkbox"
                        checked={file.included}
                        onChange={(e) => onToggleFile(item, file.index, e.target.checked)}
                        className="shrink-0 accent-accent"
                      />
                    ) : null}
                    <span className="min-w-0 truncate" title={file.name}>
                      <span className={faint ? "text-faint" : isSubtitleFile(file.name) ? "text-info" : "text-ink"}>
                        {base}
                      </span>
                      {dir ? <span className="ml-1.5 text-[10px] text-faint">{dir}</span> : null}
                    </span>
                  </label>
                </td>
                <td className="py-1 text-right text-mute">{file.length > 0 ? formatBytes(file.length) : "—"}</td>
                {isTorrent ? (
                  <td className="py-1 pl-3">
                    <span className="flex items-center gap-1.5">
                      <span className="h-1 min-w-0 flex-1 overflow-hidden rounded-full bg-raised">
                        <span
                          className={`block h-full rounded-full ${pct >= 100 ? "bg-ok" : "bg-accent"}`}
                          style={{ width: `${file.included ? pct : 0}%` }}
                        />
                      </span>
                      <span className="w-9 text-right text-[10px] text-faint">
                        {file.included ? `${Math.floor(pct)}%` : "—"}
                      </span>
                    </span>
                  </td>
                ) : null}
                <td className="py-1 text-right">
                  <button
                    type="button"
                    onClick={() => onReveal(item, file)}
                    className={`${buttonClass("ghost")} h-6`}
                    title={d.showInFolder}
                  >
                    {t.common.show}
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

type SourceKind = "video" | "audio" | "subtitle";

const VIDEO_EXT: Record<string, string> = {
  mkv: "MKV",
  mp4: "MP4",
  m4v: "M4V",
  avi: "AVI",
  mov: "MOV",
  webm: "WebM",
  ts: "TS",
  m2ts: "M2TS",
  wmv: "WMV",
  flv: "FLV",
  mpeg: "MPEG",
  mpg: "MPEG",
};
const AUDIO_EXT: Record<string, string> = {
  mp3: "MP3",
  flac: "FLAC",
  m4a: "M4A",
  aac: "AAC",
  ogg: "OGG",
  opus: "Opus",
  wav: "WAV",
  wma: "WMA",
  ac3: "AC3",
  eac3: "E-AC3",
  dts: "DTS",
  mka: "MKA",
};
const SUB_EXT: Record<string, string> = {
  srt: "SRT",
  vtt: "VTT",
  ass: "ASS",
  ssa: "ASS",
  sub: "VobSub",
  idx: "VobSub",
  sup: "PGS",
  ttml: "TTML",
};

function fileExt(name: string) {
  const base = name.split(/[\\/]+/).pop() ?? name;
  const dot = base.lastIndexOf(".");
  return dot >= 0 ? base.slice(dot + 1).toLowerCase() : "";
}

function fileKind(name: string): SourceKind | null {
  const ext = fileExt(name);
  if (ext in VIDEO_EXT) return "video";
  if (ext in AUDIO_EXT) return "audio";
  if (ext in SUB_EXT) return "subtitle";
  return null;
}

function containerLabel(name: string) {
  const ext = fileExt(name);
  return VIDEO_EXT[ext] ?? AUDIO_EXT[ext] ?? SUB_EXT[ext] ?? ext.toUpperCase();
}

/** Aviso bajo el selector de archivo: mientras se leen las pistas, si no hay o un error del backend. */
type TracksNote = { kind: "reading" } | { kind: "empty" } | { kind: "error"; text: string };

function TracksTab({ item }: { item: DownloadItem }) {
  const { t } = useI18n();
  const d = t.downloads.details;
  const files = useMemo(
    () => item.files.filter((file) => fileKind(file.name) != null && !isSampleFile(file.name)),
    [item.files],
  );
  const [picked, setPicked] = useState<number | null>(null);
  const file = files.find((entry) => entry.index === picked) ?? files.find((entry) => entry.included) ?? files[0] ?? null;
  const fileKey = file ? `${item.id}:${file.index}:${file.name}` : "";
  const [streams, setStreams] = useState<MediaStreamInfo[] | null>(null);
  const [note, setNote] = useState<TracksNote | null>(null);

  useEffect(() => {
    if (!file || !containerNeedsProbe(file.name)) {
      setStreams(null);
      setNote(null);
      return;
    }
    let alive = true;
    setStreams(null);
    setNote({ kind: "reading" });
    void (async () => {
      try {
        const segments = file.name.split(/[\\/]+/).filter(Boolean);
        const path = await join(item.outputDir, ...segments);
        const next = await invoke<MediaStreamInfo[]>("download_file_tracks", {
          kind: item.kind,
          engineId: item.engineId,
          fileIndex: file.index,
          path,
        });
        if (!alive) return;
        setStreams(next);
        setNote(next.length === 0 ? { kind: "empty" } : null);
      } catch (err) {
        if (!alive) return;
        setStreams([]);
        setNote({ kind: "error", text: String(err) });
      }
    })();
    return () => {
      alive = false;
    };
    // fileKey identifica el archivo; el objeto cambia en cada refresco de la cola.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fileKey, item.outputDir, item.kind, item.engineId]);

  if (item.files.length === 0) {
    return <p className="text-xs text-faint">{d.resolvingFiles}</p>;
  }
  if (!file) {
    return <p className="text-xs text-faint">{d.noMedia}</p>;
  }

  const sections = trackSections(file, streams, t);
  const noteText =
    note?.kind === "reading"
      ? item.kind === "torrent"
        ? d.readingTorrent
        : d.reading
      : note?.kind === "empty"
        ? d.noTracks
        : (note?.text ?? null);

  return (
    <div className="flex min-h-0 flex-col gap-2">
      {files.length > 1 ? (
        <select
          value={file.index}
          onChange={(event) => setPicked(Number(event.target.value))}
          className={`${selectClass} max-w-lg`}
          title={d.pickFile}
        >
          {files.map((entry) => (
            <option key={entry.index} value={entry.index}>
              {entry.name.split(/[\\/]+/).pop()}
            </option>
          ))}
        </select>
      ) : (
        <p className="truncate text-xs text-mute" title={file.name}>
          {file.name.split(/[\\/]+/).pop()}
        </p>
      )}
      {noteText ? <p className="text-[11px] leading-snug text-faint">{noteText}</p> : null}
      {containerNeedsProbe(file.name) && streams == null ? null : (
      <div className="grid gap-3 sm:grid-cols-3">
        {sections.map((section) => (
          <div key={section.kind} className="min-w-0">
            <FieldLabel>
              {section.label}
              {section.lines.length > 0 ? ` · ${section.lines.length}` : ""}
            </FieldLabel>
            {section.lines.length === 0 ? (
              <p className="mt-1 text-[11px] text-faint">{d.none}</p>
            ) : (
              <ul className="mt-1 space-y-1">
                {section.lines.map((line, index) => (
                  <li key={`${section.kind}-${index}`} className="text-xs leading-snug text-ink">
                    {line}
                  </li>
                ))}
              </ul>
            )}
          </div>
        ))}
      </div>
      )}
      <ExtractedFiles item={item} />
    </div>
  );
}

function ExtractedFiles({ item }: { item: DownloadItem }) {
  const { t } = useI18n();
  const files = item.extractedFiles ?? [];
  if (item.kind !== "torrent" || files.length === 0) return null;
  return (
    <div className="min-w-0 border-t border-line pt-3">
      <FieldLabel>
        {t.downloads.details.extracted} · {files.length}
      </FieldLabel>
      <ul className="mt-1 space-y-0.5">
        {files.map((path) => (
          <li key={path} className="truncate font-mono text-[11px] text-mute" title={path}>
            {path.split(/[\\/]+/).pop()}
          </li>
        ))}
      </ul>
    </div>
  );
}

function containerNeedsProbe(name: string) {
  const ext = fileExt(name);
  return ext in VIDEO_EXT || ext === "mka" || ext === "m4a" || ext === "mp4";
}

function trackSections(file: DownloadFile, streams: MediaStreamInfo[] | null, t: Messages) {
  const d = t.downloads.details;
  const sections: { kind: SourceKind; label: string; lines: string[] }[] = [
    { kind: "video", label: d.video, lines: [] },
    { kind: "audio", label: d.audio, lines: [] },
    { kind: "subtitle", label: d.subtitles, lines: [] },
  ];
  if (containerNeedsProbe(file.name)) {
    if (!streams) return sections;
    for (const stream of streams) {
      if (stream.attachedPic) continue;
      const section = sections.find((entry) => entry.kind === stream.kind);
      if (section) section.lines.push(streamLine(stream, t));
    }
    return sections;
  }
  const kind = fileKind(file.name);
  if (kind === "audio") sections[1]!.lines.push(containerLabel(file.name));
  if (kind === "subtitle") sections[2]!.lines.push(containerLabel(file.name));
  return sections;
}

function streamLine(stream: MediaStreamInfo, t: Messages) {
  const bits: string[] = [codecLabel(stream.codec)];
  if (stream.kind === "video" && stream.width && stream.height) bits.push(`${stream.width}×${stream.height}`);
  if (stream.kind === "video" && stream.profile) bits.push(stream.profile);
  const lang = languageLabel(stream.language, t);
  if (lang) bits.push(lang);
  if (stream.kind === "audio") {
    const channels = channelLabel(stream, t);
    if (channels) bits.push(channels);
  }
  if (stream.title) bits.push(stream.title);
  return bits.join(" · ");
}

function codecLabel(codec: string) {
  const known: Record<string, string> = {
    hevc: "HEVC",
    h265: "HEVC",
    h264: "H.264",
    av1: "AV1",
    aac: "AAC",
    ac3: "AC3",
    eac3: "E-AC3",
    truehd: "TrueHD",
    dts: "DTS",
    flac: "FLAC",
    opus: "Opus",
    mp3: "MP3",
    subrip: "SRT",
    ass: "ASS",
    ssa: "ASS",
    webvtt: "VTT",
    hdmv_pgs_subtitle: "PGS",
    dvd_subtitle: "VobSub",
  };
  return known[codec] ?? codec.replace(/_/g, " ").toUpperCase();
}

/** Códigos de idioma que traen los contenedores, a la clave del catálogo. */
const LANGUAGE_CODES: Record<string, keyof Messages["downloads"]["details"]["languages"]> = {
  spa: "spa",
  es: "spa",
  eng: "eng",
  en: "eng",
  fra: "fra",
  fre: "fra",
  deu: "deu",
  ger: "deu",
  ita: "ita",
  por: "por",
  jpn: "jpn",
  cat: "cat",
};

function languageLabel(code: string | null | undefined, t: Messages) {
  if (!code) return null;
  const key = code.trim().toLowerCase();
  if (!key || key === "und" || key === "unk") return null;
  const known = LANGUAGE_CODES[key];
  return known ? t.downloads.details.languages[known] : code.toUpperCase();
}

function channelLabel(stream: MediaStreamInfo, t: Messages) {
  const d = t.downloads.details;
  const raw = stream.channelLayout?.replace(/\(.*?\)/g, "").trim();
  if (raw === "mono") return d.mono;
  if (raw === "stereo") return d.stereo;
  if (raw) return raw;
  if (stream.channels === 1) return d.mono;
  if (stream.channels === 2) return d.stereo;
  if (stream.channels === 6) return "5.1";
  if (stream.channels === 8) return "7.1";
  return null;
}

function Callout({
  tone,
  action,
  children,
}: {
  tone: "error" | "info";
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div
      className={`flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md border-l-2 px-3 py-2 text-xs leading-snug ${
        tone === "error" ? "border-danger bg-danger/10 text-danger" : "border-accent bg-accent/10 text-ink"
      }`}
    >
      <div className="min-w-0 flex-1">{children}</div>
      {action}
    </div>
  );
}
