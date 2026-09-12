import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { join } from "@tauri-apps/api/path";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import { DownloadsComposer } from "./DownloadsComposer";
import {
  asFileFilter,
  asMediaAudioFormat,
  asMediaContainer,
  asMediaQuality,
  asMediaSubtitles,
  asMediaType,
  detectAddKind,
  isSampleFile,
  mediaHostLabel,
  mediaOptionsSummary,
  persistMediaOptions,
  persistMode,
  persistTorrentOptions,
  readStoredMediaOptions,
  readStoredMode,
  readStoredTorrentOptions,
  selectTorrentFiles,
} from "./downloadOptions";
import { formatBytes, formatEta, formatSpeed } from "./format";
import { IconDownload, IconPause, IconPlay } from "./icons";
import type {
  DownloadAddKind,
  DownloadFile,
  DownloadItem,
  DownloadsSnapshot,
  MediaDownloadOptions,
  TorrentDownloadOptions,
  TorrentFileFilter,
} from "./types";

interface Props {
  active: boolean;
}

const STATUS_LABEL: Record<string, string> = {
  checking: "Comprobando",
  queued: "En cola",
  downloading: "Descargando",
  seeding: "Compartiendo",
  paused: "Pausado",
  done: "Completado",
  error: "Error",
};

type QueueFilter = "all" | DownloadAddKind;

type PendingTorrentFilter = {
  engineId: number;
  fileFilter: TorrentFileFilter;
  skipSamples: boolean;
  autoStart: boolean;
};

function statusTone(status: string) {
  if (status === "error") return "text-danger";
  if (status === "done" || status === "seeding") return "text-ok";
  if (status === "paused" || status === "checking") return "text-mute";
  return "text-accent";
}

function isTorrentPath(path: string) {
  return path.toLowerCase().endsWith(".torrent");
}

function normalizeMedia(raw: MediaDownloadOptions): MediaDownloadOptions {
  return {
    quality: asMediaQuality(raw.quality),
    kind: asMediaType(raw.kind),
    container: asMediaContainer(raw.container),
    audioFormat: asMediaAudioFormat(raw.audioFormat),
    subtitles: asMediaSubtitles(raw.subtitles),
    playlist: Boolean(raw.playlist),
    embedThumbnail: Boolean(raw.embedThumbnail),
  };
}

function normalizeTorrent(raw: TorrentDownloadOptions): TorrentDownloadOptions {
  return {
    startPaused: Boolean(raw.startPaused),
    skipSamples: Boolean(raw.skipSamples),
    fileFilter: asFileFilter(raw.fileFilter),
    subFolder: raw.subFolder ?? "",
  };
}

function itemKindLabel(item: DownloadItem) {
  if (item.kind === "media") return mediaHostLabel(item.source);
  return "Torrent";
}

export function DownloadsView({ active }: Props) {
  const [snapshot, setSnapshot] = useState<DownloadsSnapshot | null>(null);
  const [mode, setMode] = useState<DownloadAddKind>(() => readStoredMode());
  const [source, setSource] = useState("");
  const [mediaOpts, setMediaOpts] = useState<MediaDownloadOptions>(() =>
    normalizeMedia(readStoredMediaOptions()),
  );
  const [torrentOpts, setTorrentOpts] = useState<TorrentDownloadOptions>(() =>
    normalizeTorrent(readStoredTorrentOptions()),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [queueFilter, setQueueFilter] = useState<QueueFilter>("all");
  const pendingFilters = useRef<PendingTorrentFilter[]>([]);

  const refresh = useCallback(async () => {
    try {
      const next = await invoke<DownloadsSnapshot>("downloads_snapshot");
      setSnapshot(next);
      if (next.session.error) setError(next.session.error);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => {
      void refresh();
    }, 1000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  useEffect(() => {
    persistMode(mode);
  }, [mode]);

  useEffect(() => {
    persistMediaOptions(mediaOpts);
  }, [mediaOpts]);

  useEffect(() => {
    persistTorrentOptions(torrentOpts);
  }, [torrentOpts]);

  const changeMode = (next: DownloadAddKind) => {
    if (next === mode) return;
    setMode(next);
    setNotice(
      next === "media"
        ? "Modo web: elige calidad, formato y subtítulos antes de añadir."
        : "Modo torrent: elige archivos y si quieres pausar antes de bajar.",
    );
  };

  const addSource = useCallback(
    async (raw: string, forcedKind?: DownloadAddKind) => {
      const trimmed = raw.trim();
      if (!trimmed) {
        setError(
          mode === "torrent"
            ? "Pega un magnet o elige un archivo .torrent."
            : "Pega un enlace de vídeo.",
        );
        return;
      }
      const detected = detectAddKind(trimmed);
      const kind = forcedKind ?? mode;
      if (detected && detected !== kind) {
        setMode(detected);
        setNotice(
          detected === "media"
            ? "Es un enlace de vídeo. Revisa calidad y formato, y pulsa Añadir."
            : "Es un torrent. Revisa los archivos y pulsa Añadir.",
        );
        setSource(trimmed);
        setError(null);
        return;
      }

      const needsFilter =
        kind === "torrent" && (torrentOpts.fileFilter !== "all" || torrentOpts.skipSamples);
      const startPaused = kind === "torrent" && (torrentOpts.startPaused || needsFilter);
      const autoStart = kind === "torrent" && !torrentOpts.startPaused && needsFilter;

      setBusy(true);
      setError(null);
      try {
        const item = await invoke<DownloadItem>("downloads_add", {
          req: {
            source: trimmed,
            outputDir: snapshot?.session.downloadDir ?? null,
            kind,
            media: kind === "media" ? mediaOpts : null,
            torrent:
              kind === "torrent"
                ? {
                    startPaused,
                    skipSamples: torrentOpts.skipSamples,
                    fileFilter: torrentOpts.fileFilter,
                    subFolder: torrentOpts.subFolder?.trim() || null,
                  }
                : null,
          },
        });
        setSource("");
        setSelectedId(item.id);
        setQueueFilter((prev) => (prev === "all" || prev === item.kind ? prev : item.kind));
        if (item.kind === "torrent" && needsFilter) {
          pendingFilters.current.push({
            engineId: item.engineId,
            fileFilter: torrentOpts.fileFilter,
            skipSamples: torrentOpts.skipSamples,
            autoStart,
          });
        }
        setNotice(
          item.kind === "media"
            ? `Añadido como ${mediaHostLabel(item.source)} · ${mediaOptionsSummary(mediaOpts)}.`
            : startPaused && !autoStart
              ? "Torrent en pausa. Marca los archivos y pulsa Reanudar."
              : "Torrent añadido.",
        );
        await refresh();
      } catch (err) {
        setError(String(err));
      } finally {
        setBusy(false);
      }
    },
    [mediaOpts, mode, refresh, snapshot?.session.downloadDir, torrentOpts],
  );

  useEffect(() => {
    if (!active) return;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type !== "drop") return;
        const torrents = event.payload.paths.filter(isTorrentPath);
        if (torrents.length === 0) {
          setError("Arrastra un archivo .torrent o pega un enlace.");
          return;
        }
        setMode("torrent");
        void (async () => {
          for (const path of torrents) await addSource(path, "torrent");
        })();
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => unlisten?.();
  }, [active, addSource]);

  const browseTorrent = async () => {
    const selected = await open({
      multiple: true,
      title: "Elegir archivos .torrent",
      filters: [{ name: "Torrent", extensions: ["torrent"] }],
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    setMode("torrent");
    for (const path of paths) await addSource(path, "torrent");
  };

  const browseFolder = async () => {
    const selected = await open({ directory: true, title: "Carpeta de descargas" });
    if (typeof selected !== "string" || !selected) return;
    try {
      await invoke("downloads_set_dir", { dir: selected });
      await refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const items = snapshot?.items ?? [];
  const visibleItems = useMemo(
    () => (queueFilter === "all" ? items : items.filter((item) => item.kind === queueFilter)),
    [items, queueFilter],
  );
  const selected = useMemo(
    () => visibleItems.find((item) => item.id === selectedId) ?? visibleItems[0] ?? null,
    [visibleItems, selectedId],
  );

  useEffect(() => {
    if (selected && selected.id !== selectedId) setSelectedId(selected.id);
  }, [selected, selectedId]);

  useEffect(() => {
    const pending = pendingFilters.current;
    if (pending.length === 0) return;
    const still: PendingTorrentFilter[] = [];
    for (const entry of pending) {
      const item = items.find((it) => it.kind === "torrent" && it.engineId === entry.engineId);
      if (!item) continue;
      if (item.files.length === 0) {
        still.push(entry);
        continue;
      }
      void (async () => {
        const ids = selectTorrentFiles(item.files, entry.fileFilter, entry.skipSamples);
        if (ids.length === 0) {
          setError("El filtro no dejó ningún archivo. Marca alguno a mano y reanuda.");
          return;
        }
        const needsChange = item.files.some(
          (file) => file.included !== ids.includes(file.index),
        );
        try {
          if (needsChange) {
            await invoke("torrent_set_files", { id: item.engineId, onlyFiles: ids });
          }
          if (entry.autoStart) {
            await invoke("torrent_start", { id: item.engineId });
          }
          await refresh();
        } catch (err) {
          setError(String(err));
        }
      })();
    }
    pendingFilters.current = still;
  }, [items, refresh]);

  const runAction = async (action: "start" | "pause" | "forget" | "delete", item: DownloadItem) => {
    setError(null);
    try {
      const cmd = item.kind === "media" ? `media_${action}` : `torrent_${action}`;
      await invoke(cmd, { id: item.engineId });
      if (action === "forget" || action === "delete") {
        setSelectedId((prev) => (prev === item.id ? null : prev));
      }
      await refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const toggleFile = async (item: DownloadItem, index: number, included: boolean) => {
    const next = item.files
      .filter((file) => (file.index === index ? included : file.included))
      .map((file) => file.index);
    if (next.length === 0) {
      setError("Deja al menos un archivo marcado.");
      return;
    }
    setError(null);
    try {
      await invoke("torrent_set_files", { id: item.engineId, onlyFiles: next });
      await refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const applyFileSelection = async (
    item: DownloadItem,
    filter: TorrentFileFilter,
    skipSamples: boolean,
  ) => {
    const ids = selectTorrentFiles(item.files, filter, skipSamples);
    if (ids.length === 0) {
      setError("Ese filtro no deja ningún archivo.");
      return;
    }
    setError(null);
    try {
      await invoke("torrent_set_files", { id: item.engineId, onlyFiles: ids });
      await refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const openFolder = async (item: DownloadItem) => {
    try {
      const file = item.files.find((entry) => entry.included) ?? item.files[0];
      if (file?.name) {
        try {
          const segments = file.name.split(/[\\/]+/).filter(Boolean);
          await revealItemInDir(await join(item.outputDir, ...segments));
          return;
        } catch {
          // El fichero puede no existir todavía; abre la carpeta.
        }
      }
      await openPath(item.outputDir);
    } catch (err) {
      setError(String(err));
    }
  };

  const session = snapshot?.session;
  const liveCount = items.filter((item) => item.status === "downloading" || item.status === "seeding").length;
  const canResume =
    selected != null &&
    (selected.kind === "media"
      ? selected.status === "paused" || selected.status === "error"
      : selected.status === "paused" || selected.status === "error" || selected.status === "done");
  const canPause =
    selected != null &&
    (selected.status === "downloading" ||
      selected.status === "seeding" ||
      selected.status === "queued" ||
      selected.status === "checking");
  const mediaCount = items.filter((item) => item.kind === "media").length;
  const torrentCount = items.filter((item) => item.kind === "torrent").length;

  return (
    <div className="flex h-full min-w-0 flex-1 flex-col bg-canvas">
      <header className="flex items-center justify-between gap-4 border-b border-line bg-header px-6 py-4">
        <div>
          <p className="text-[11px] font-semibold uppercase tracking-[0.2em] text-accent">Descargas</p>
          <h1 className="text-lg font-semibold tracking-tight text-ink">Web, YouTube y torrents</h1>
        </div>
        <div className="flex flex-wrap items-center gap-2 text-xs tabular-nums">
          <span className="rounded-full bg-raised px-2.5 py-1 text-mute ring-1 ring-line">
            ↓ {formatSpeed(session?.downSpeed ?? 0)}
          </span>
          <span className="rounded-full bg-raised px-2.5 py-1 text-mute ring-1 ring-line">
            ↑ {formatSpeed(session?.upSpeed ?? 0)}
          </span>
          <span className="rounded-full bg-raised px-2.5 py-1 text-mute ring-1 ring-line">
            {liveCount} activos · {items.length} en lista
          </span>
        </div>
      </header>

      <div className="flex min-h-0 flex-1 flex-col gap-4 px-6 py-5">
        <DownloadsComposer
          mode={mode}
          onMode={changeMode}
          source={source}
          onSource={setSource}
          busy={busy}
          ready={Boolean(session?.ready)}
          downloadDir={session?.downloadDir ?? ""}
          media={mediaOpts}
          onMedia={setMediaOpts}
          torrent={torrentOpts}
          onTorrent={setTorrentOpts}
          notice={notice}
          onBrowseFolder={() => void browseFolder()}
          onBrowseTorrent={() => void browseTorrent()}
          onSubmit={() => void addSource(source)}
        />

        {error ? <p className="text-sm text-danger">{error}</p> : null}
        {session && !session.ready && !session.error ? (
          <p className="text-sm text-mute">Arrancando motor BitTorrent…</p>
        ) : null}

        <div className="flex min-h-0 flex-1 gap-4">
          <section className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-2xl border border-line bg-card">
            <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-2.5">
              <p className="text-xs font-medium uppercase tracking-wide text-mute">Cola</p>
              <div className="flex rounded-full bg-raised p-0.5 ring-1 ring-line">
                {(
                  [
                    { id: "all" as const, label: `Todas (${items.length})` },
                    { id: "media" as const, label: `Web (${mediaCount})` },
                    { id: "torrent" as const, label: `Torrents (${torrentCount})` },
                  ] as const
                ).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => setQueueFilter(item.id)}
                    className={`rounded-full px-2.5 py-1 text-[11px] transition ${
                      queueFilter === item.id ? "bg-accent font-medium text-on-accent" : "text-mute hover:text-ink"
                    }`}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto">
              {visibleItems.length === 0 ? (
                <div className="flex h-full min-h-[180px] flex-col items-center justify-center gap-2 px-6 text-center">
                  <span className="flex h-11 w-11 items-center justify-center rounded-2xl bg-raised text-accent">
                    <IconDownload className="h-5 w-5" />
                  </span>
                  <p className="text-sm text-ink">
                    {items.length === 0 ? "Todavía no hay descargas" : "Nada en este filtro"}
                  </p>
                  <p className="max-w-sm text-sm text-faint">
                    {mode === "media"
                      ? "Pega un enlace, elige calidad y formato, y pulsa Añadir."
                      : "Pega un magnet o arrastra un .torrent. Puedes pausar para elegir archivos."}
                  </p>
                </div>
              ) : (
                <ul className="divide-y divide-line">
                  {visibleItems.map((item) => {
                    const shown =
                      item.status === "done" || item.status === "seeding" ? 100 : Math.min(99, item.percent);
                    return (
                      <li key={item.id}>
                        <button
                          type="button"
                          onClick={() => setSelectedId(item.id)}
                          className={`w-full px-4 py-3 text-left transition ${
                            selected?.id === item.id ? "bg-raised" : "hover:bg-hover"
                          }`}
                        >
                          <div className="flex items-start justify-between gap-3">
                            <div className="min-w-0">
                              <p className="truncate text-sm text-ink">{item.name}</p>
                              <p className="mt-0.5 text-xs tabular-nums text-mute">
                                {itemKindLabel(item)}
                                {" · "}
                                {item.kind === "media"
                                  ? mediaOptionsSummary(item.mediaOptions)
                                  : `${item.files.filter((file) => file.included).length || item.files.length} archivos`}
                                {" · "}
                                {STATUS_LABEL[item.status] ?? item.status}
                                {" · "}
                                {formatBytes(item.downloadedBytes)} / {formatBytes(item.totalBytes)}
                                {item.downSpeed > 0 ? ` · ↓ ${formatSpeed(item.downSpeed)}` : ""}
                                {item.upSpeed > 0 ? ` · ↑ ${formatSpeed(item.upSpeed)}` : ""}
                                {item.etaSecs != null ? ` · ${formatEta(item.etaSecs)}` : ""}
                              </p>
                            </div>
                            <span className={`shrink-0 text-sm font-semibold tabular-nums ${statusTone(item.status)}`}>
                              {item.status === "error" ? "Error" : `${Math.round(shown)}%`}
                            </span>
                          </div>
                          <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-canvas">
                            <div
                              className={`h-full rounded-full ${item.status === "error" ? "bg-danger" : "bg-accent"}`}
                              style={{
                                width: `${Math.min(100, Math.max(item.percent, item.status === "checking" ? 8 : 0))}%`,
                              }}
                            />
                          </div>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          </section>

          <aside className="flex w-[340px] shrink-0 flex-col gap-3 overflow-y-auto rounded-2xl border border-line bg-card p-4">
            <p className="text-xs font-medium uppercase tracking-wide text-mute">
              {selected?.kind === "torrent" ? "Torrent" : selected?.kind === "media" ? "Vídeo / web" : "Detalles"}
            </p>
            {selected ? (
              <>
                <div>
                  <p className="text-sm font-medium text-ink">{selected.name}</p>
                  <p className="mt-1 break-all text-[11px] text-faint">
                    {selected.kind === "media" ? selected.source : selected.infoHash}
                  </p>
                </div>
                <p className="text-xs tabular-nums text-mute">
                  {STATUS_LABEL[selected.status] ?? selected.status}
                  {" · "}
                  {formatBytes(selected.downloadedBytes)} de {formatBytes(selected.totalBytes)}
                  {selected.uploadedBytes > 0 ? ` · subido ${formatBytes(selected.uploadedBytes)}` : ""}
                  {selected.kind === "torrent" && (selected.peersLive ?? 0) + (selected.peersSeen ?? 0) > 0
                    ? ` · ${selected.peersLive ?? 0} peers (${selected.peersSeen ?? 0} vistos)`
                    : ""}
                </p>
                {selected.kind === "media" ? (
                  <p className="text-xs text-mute">{mediaOptionsSummary(selected.mediaOptions)}</p>
                ) : null}
                {selected.error ? <p className="text-xs text-danger">{selected.error}</p> : null}

                <div className="flex flex-wrap gap-2">
                  {canResume ? (
                    <button
                      type="button"
                      onClick={() => void runAction("start", selected)}
                      className="inline-flex items-center gap-1 rounded-lg bg-accent px-3 py-1.5 text-xs font-semibold text-on-accent"
                    >
                      <IconPlay className="h-3.5 w-3.5" />
                      Reanudar
                    </button>
                  ) : canPause ? (
                    <button
                      type="button"
                      onClick={() => void runAction("pause", selected)}
                      className="inline-flex items-center gap-1 rounded-lg border border-line bg-raised px-3 py-1.5 text-xs text-ink hover:bg-hover"
                    >
                      <IconPause className="h-3.5 w-3.5" />
                      Pausar
                    </button>
                  ) : null}
                  <button
                    type="button"
                    onClick={() => void openFolder(selected)}
                    className="rounded-lg border border-line bg-raised px-3 py-1.5 text-xs text-ink hover:bg-hover"
                  >
                    Abrir carpeta
                  </button>
                  <button
                    type="button"
                    onClick={() => void runAction("forget", selected)}
                    className="rounded-lg border border-line bg-raised px-3 py-1.5 text-xs text-ink hover:bg-hover"
                  >
                    Quitar de la lista
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      if (window.confirm("¿Eliminar la descarga y los archivos?")) {
                        void runAction("delete", selected);
                      }
                    }}
                    className="rounded-lg border border-danger/30 px-3 py-1.5 text-xs text-danger hover:bg-hover"
                  >
                    Borrar datos
                  </button>
                </div>

                <div className="min-h-0 flex-1 overflow-y-auto">
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <p className="text-[11px] font-medium uppercase tracking-wide text-mute">
                      {selected.kind === "media" ? "Archivos" : "Archivos a descargar"}
                    </p>
                    {selected.kind === "torrent" && selected.files.length > 0 ? (
                      <div className="flex flex-wrap justify-end gap-1">
                        <button
                          type="button"
                          className="text-[11px] text-mute hover:text-ink"
                          onClick={() => void applyFileSelection(selected, "all", false)}
                        >
                          Todos
                        </button>
                        <button
                          type="button"
                          className="text-[11px] text-mute hover:text-ink"
                          onClick={() => void applyFileSelection(selected, "video", true)}
                        >
                          Vídeo
                        </button>
                        <button
                          type="button"
                          className="text-[11px] text-mute hover:text-ink"
                          onClick={() => void applyFileSelection(selected, "audio", false)}
                        >
                          Audio
                        </button>
                        <button
                          type="button"
                          className="text-[11px] text-mute hover:text-ink"
                          onClick={() => void applyFileSelection(selected, "all", true)}
                        >
                          Sin samples
                        </button>
                      </div>
                    ) : null}
                  </div>
                  {selected.files.length === 0 ? (
                    <p className="text-xs text-faint">
                      {selected.kind === "media" ? "Aún no hay fichero de salida." : "Resolviendo metadatos…"}
                    </p>
                  ) : (
                    <ul className="space-y-1.5">
                      {selected.files.map((file) => (
                        <li key={file.index}>
                          {selected.kind === "media" ? (
                            <MediaFileRow file={file} />
                          ) : (
                            <label className="flex items-start gap-2 text-xs text-ink">
                              <input
                                type="checkbox"
                                checked={file.included}
                                onChange={(e) => void toggleFile(selected, file.index, e.target.checked)}
                                className="mt-0.5 accent-amber-500"
                              />
                              <TorrentFileRow file={file} />
                            </label>
                          )}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              </>
            ) : (
              <p className="text-sm text-faint">
                Elige un tipo arriba. Cada uno tiene su propio menú: calidad en webs, archivos en torrents.
              </p>
            )}
          </aside>
        </div>
      </div>
    </div>
  );
}

function MediaFileRow({ file }: { file: DownloadFile }) {
  return (
    <span className="flex items-start gap-2 text-xs text-ink">
      <span className="min-w-0">
        <span className="block truncate">{file.name}</span>
        {file.length > 0 ? <span className="text-faint">{formatBytes(file.length)}</span> : null}
      </span>
    </span>
  );
}

function TorrentFileRow({ file }: { file: DownloadFile }) {
  const downloaded = file.downloaded ?? 0;
  const pct = file.length > 0 ? Math.min(100, (downloaded / file.length) * 100) : 0;
  return (
    <span className="min-w-0 flex-1">
      <span className="flex items-center justify-between gap-2">
        <span className={`block truncate ${isSampleFile(file.name) ? "text-faint" : ""}`}>{file.name}</span>
        <span className="shrink-0 tabular-nums text-faint">
          {downloaded > 0 && file.length > 0
            ? `${formatBytes(downloaded)} / ${formatBytes(file.length)}`
            : formatBytes(file.length)}
        </span>
      </span>
      {file.length > 0 ? (
        <span className="mt-1 block h-1 overflow-hidden rounded-full bg-canvas">
          <span className="block h-full rounded-full bg-accent" style={{ width: `${pct}%` }} />
        </span>
      ) : null}
    </span>
  );
}
