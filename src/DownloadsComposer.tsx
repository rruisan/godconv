import type { FormEvent } from "react";
import { IconFolder, IconGlobe, IconMagnet, IconPlus } from "./icons";
import {
  MEDIA_AUDIO_OPTIONS,
  MEDIA_CONTAINER_OPTIONS,
  MEDIA_QUALITY_OPTIONS,
  MEDIA_SUBTITLE_OPTIONS,
  detectAddKind,
} from "./downloadOptions";
import type {
  DownloadAddKind,
  MediaAudioFormat,
  MediaContainer,
  MediaDownloadOptions,
  MediaQuality,
  MediaSubtitles,
  TorrentDownloadOptions,
  TorrentFileFilter,
} from "./types";

interface Props {
  mode: DownloadAddKind;
  onMode: (mode: DownloadAddKind) => void;
  source: string;
  onSource: (value: string) => void;
  busy: boolean;
  ready: boolean;
  downloadDir: string;
  media: MediaDownloadOptions;
  onMedia: (next: MediaDownloadOptions) => void;
  torrent: TorrentDownloadOptions;
  onTorrent: (next: TorrentDownloadOptions) => void;
  notice: string | null;
  onBrowseFolder: () => void;
  onBrowseTorrent: () => void;
  onSubmit: () => void;
}

const fieldClass =
  "h-10 w-full rounded-xl border border-line bg-raised px-3 text-sm text-ink outline-none focus:border-accent";
const labelClass = "text-[11px] font-medium uppercase tracking-wide text-mute";

export function DownloadsComposer({
  mode,
  onMode,
  source,
  onSource,
  busy,
  ready,
  downloadDir,
  media,
  onMedia,
  torrent,
  onTorrent,
  notice,
  onBrowseFolder,
  onBrowseTorrent,
  onSubmit,
}: Props) {
  const isMedia = mode === "media";

  const submit = (event: FormEvent) => {
    event.preventDefault();
    onSubmit();
  };

  return (
    <form className="flex flex-col gap-3 rounded-2xl border border-line bg-card p-4" onSubmit={submit}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex rounded-full bg-raised p-1 ring-1 ring-line">
          {(
            [
              { id: "media" as const, label: "Web y vídeo", icon: IconGlobe },
              { id: "torrent" as const, label: "Torrent", icon: IconMagnet },
            ] as const
          ).map(({ id, label, icon: Icon }) => {
            const active = mode === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => onMode(id)}
                className={`inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-sm transition ${
                  active ? "bg-accent font-medium text-on-accent" : "text-mute hover:text-ink"
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {label}
              </button>
            );
          })}
        </div>
        <button
          type="button"
          onClick={onBrowseFolder}
          className="flex max-w-[55%] items-center gap-1.5 truncate text-xs text-mute hover:text-ink"
          title={downloadDir}
        >
          <IconFolder className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{downloadDir || "Elige carpeta de descargas"}</span>
        </button>
      </div>

      <div className="flex flex-col gap-2 sm:flex-row">
        <input
          value={source}
          onChange={(e) => onSource(e.target.value)}
          onPaste={(e) => {
            const text = e.clipboardData.getData("text");
            const detected = detectAddKind(text);
            if (detected && detected !== mode) onMode(detected);
          }}
          placeholder={
            isMedia
              ? "Pega un enlace de YouTube, TikTok, Vimeo, Twitch…"
              : "Pega un magnet, un infohash o una URL al .torrent"
          }
          className="h-11 min-w-0 flex-1 rounded-xl border border-line bg-raised px-3 text-sm text-ink outline-none placeholder:text-faint focus:border-accent"
        />
        <div className="flex gap-2">
          {isMedia ? null : (
            <button
              type="button"
              onClick={onBrowseTorrent}
              className="h-11 rounded-xl border border-line bg-raised px-3 text-sm text-ink hover:bg-hover"
            >
              Archivo .torrent
            </button>
          )}
          <button
            type="submit"
            disabled={busy || !ready}
            className="inline-flex h-11 items-center gap-1.5 rounded-xl bg-accent px-4 text-sm font-semibold text-on-accent hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
          >
            <IconPlus className="h-4 w-4" />
            {busy ? "Añadiendo…" : "Añadir"}
          </button>
        </div>
      </div>

      {isMedia ? (
        <div className="grid grid-cols-2 gap-2 lg:grid-cols-4">
          <label className="flex flex-col gap-1.5">
            <span className={labelClass}>Tipo</span>
            <select
              value={media.kind}
              onChange={(e) => onMedia({ ...media, kind: e.target.value as MediaDownloadOptions["kind"] })}
              className={fieldClass}
            >
              <option value="video">Vídeo</option>
              <option value="audio">Solo audio</option>
            </select>
          </label>
          {media.kind === "video" ? (
            <>
              <label className="flex flex-col gap-1.5">
                <span className={labelClass}>Calidad</span>
                <select
                  value={media.quality}
                  onChange={(e) => onMedia({ ...media, quality: e.target.value as MediaQuality })}
                  className={fieldClass}
                >
                  {MEDIA_QUALITY_OPTIONS.map((item) => (
                    <option key={item.value} value={item.value}>
                      {item.label}
                      {item.hint ? ` · ${item.hint}` : ""}
                    </option>
                  ))}
                </select>
              </label>
              <label className="flex flex-col gap-1.5">
                <span className={labelClass}>Contenedor</span>
                <select
                  value={media.container}
                  onChange={(e) => onMedia({ ...media, container: e.target.value as MediaContainer })}
                  className={fieldClass}
                >
                  {MEDIA_CONTAINER_OPTIONS.map((item) => (
                    <option key={item.value} value={item.value}>
                      {item.label}
                    </option>
                  ))}
                </select>
              </label>
              <label className="flex flex-col gap-1.5">
                <span className={labelClass}>Subtítulos</span>
                <select
                  value={media.subtitles}
                  onChange={(e) => onMedia({ ...media, subtitles: e.target.value as MediaSubtitles })}
                  className={fieldClass}
                >
                  {MEDIA_SUBTITLE_OPTIONS.map((item) => (
                    <option key={item.value} value={item.value}>
                      {item.label}
                    </option>
                  ))}
                </select>
              </label>
            </>
          ) : (
            <label className="flex flex-col gap-1.5">
              <span className={labelClass}>Formato de audio</span>
              <select
                value={media.audioFormat}
                onChange={(e) => onMedia({ ...media, audioFormat: e.target.value as MediaAudioFormat })}
                className={fieldClass}
              >
                {MEDIA_AUDIO_OPTIONS.map((item) => (
                  <option key={item.value} value={item.value}>
                    {item.label}
                  </option>
                ))}
              </select>
            </label>
          )}
          <label className="col-span-2 flex items-center gap-2 rounded-xl border border-line bg-raised px-3 py-2 text-sm text-ink lg:col-span-2">
            <input
              type="checkbox"
              checked={media.playlist}
              onChange={(e) => onMedia({ ...media, playlist: e.target.checked })}
              className="accent-amber-500"
            />
            <span>
              Descargar la lista completa
              <span className="block text-xs text-faint">Si el enlace es un vídeo suelto, déjalo apagado.</span>
            </span>
          </label>
          {media.kind === "video" ? (
            <label className="col-span-2 flex items-center gap-2 rounded-xl border border-line bg-raised px-3 py-2 text-sm text-ink lg:col-span-2">
              <input
                type="checkbox"
                checked={media.embedThumbnail}
                onChange={(e) => onMedia({ ...media, embedThumbnail: e.target.checked })}
                className="accent-amber-500"
              />
              <span>
                Incrustar miniatura
                <span className="block text-xs text-faint">Útil en MP4/M4A. Puede fallar en algunos sitios.</span>
              </span>
            </label>
          ) : null}
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-2 lg:grid-cols-4">
          <label className="flex flex-col gap-1.5">
            <span className={labelClass}>Inicio</span>
            <select
              value={torrent.startPaused ? "paused" : "now"}
              onChange={(e) => onTorrent({ ...torrent, startPaused: e.target.value === "paused" })}
              className={fieldClass}
            >
              <option value="paused">Pausar y elegir archivos</option>
              <option value="now">Descargar ahora</option>
            </select>
          </label>
          <label className="flex flex-col gap-1.5">
            <span className={labelClass}>Archivos</span>
            <select
              value={torrent.fileFilter}
              onChange={(e) => onTorrent({ ...torrent, fileFilter: e.target.value as TorrentFileFilter })}
              className={fieldClass}
            >
              <option value="all">Todos</option>
              <option value="video">Sólo vídeo</option>
              <option value="audio">Sólo audio</option>
            </select>
          </label>
          <label className="col-span-2 flex flex-col gap-1.5 lg:col-span-2">
            <span className={labelClass}>Subcarpeta (opcional)</span>
            <input
              value={torrent.subFolder ?? ""}
              onChange={(e) => onTorrent({ ...torrent, subFolder: e.target.value })}
              placeholder="Nombre dentro de la carpeta de descargas"
              className={fieldClass}
            />
          </label>
          <label className="col-span-2 flex items-center gap-2 rounded-xl border border-line bg-raised px-3 py-2 text-sm text-ink lg:col-span-2">
            <input
              type="checkbox"
              checked={torrent.skipSamples}
              onChange={(e) => onTorrent({ ...torrent, skipSamples: e.target.checked })}
              className="accent-amber-500"
            />
            <span>
              Omitir samples y proofs
              <span className="block text-xs text-faint">No marca carpetas Sample/ ni ficheros *sample*.</span>
            </span>
          </label>
        </div>
      )}

      {notice ? <p className="text-xs text-accent">{notice}</p> : null}
      <p className="text-xs text-faint">
        {isMedia
          ? "YouTube, Vimeo, TikTok, Instagram, Twitter/X, Twitch y otras webs que sepa leer yt-dlp. La calidad y el formato se aplican al añadir."
          : "Magnet, infohash, URL a un .torrent o un archivo local. Arrástralo a esta ventana. Si pausas, eliges ficheros y luego reanudas."}
      </p>
    </form>
  );
}
