import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import {
  IconChevronDown,
  IconFiles,
  IconFilm,
  IconFolder,
  IconGlobe,
  IconMagnet,
  IconMusic,
  IconPlay,
  IconPlus,
  IconSliders,
  IconSparkle,
  IconSubtitles,
} from "./icons";
import {
  DEFAULT_MEDIA_OPTIONS,
  DEFAULT_TORRENT_OPTIONS,
  EXTRACT_QUALITY_LABEL,
  FILE_FILTER_LABEL,
  MEDIA_AUDIO_OPTIONS,
  MEDIA_AUDIO_QUALITY_OPTIONS,
  MEDIA_CONTAINER_OPTIONS,
  MEDIA_QUALITY_OPTIONS,
  MEDIA_SUBTITLE_FILE_OPTIONS,
  SUB_LANGUAGES,
  TORRENT_AUDIO_EXTRACT_OPTIONS,
  TORRENT_SUB_EXTRACT_OPTIONS,
  detectAddKind,
  encodeSubLangs,
  extractModeLabel,
  isLosslessAudio,
  mediaExtrasLabels,
  mediaFormatLabel,
  mediaHostLabel,
  mediaSubtitlesLabel,
  parseSubLangs,
  subLangsLabel,
} from "./downloadOptions";
import { FieldLabel, OptionGroup, Segmented, Switch, selectClass } from "./ui";
import type {
  DownloadAddKind,
  MediaDownloadOptions,
  MediaSubtitles,
  Quality,
  TorrentAudioExtract,
  TorrentDownloadOptions,
  TorrentSubExtract,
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
  error: string | null;
  onBrowseFolder: () => void;
  onBrowseTorrent: () => void;
  onSubmit: () => void;
}

const MODES = [
  {
    id: "media" as const,
    label: "YouTube y webs",
    hint: "Vídeo o audio con yt-dlp",
    icon: IconGlobe,
  },
  {
    id: "torrent" as const,
    label: "Torrent",
    hint: "Magnet, infohash o .torrent",
    icon: IconMagnet,
  },
];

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
  error,
  onBrowseFolder,
  onBrowseTorrent,
  onSubmit,
}: Props) {
  const isMedia = mode === "media";
  const [open, setOpen] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);
  const detected = detectAddKind(source);

  useEffect(() => {
    if (!open) return;
    const onDown = (event: MouseEvent) => {
      if (formRef.current && !formRef.current.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);
  const detectedLabel = !source.trim()
    ? null
    : detected === "torrent"
      ? source.trim().toLowerCase().startsWith("magnet:")
        ? "Magnet"
        : "Torrent"
      : detected === "media"
        ? mediaHostLabel(source)
        : null;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    onSubmit();
  };

  return (
    <form
      ref={formRef}
      className="@container relative z-20 flex shrink-0 flex-col rounded-2xl border border-line bg-card"
      onSubmit={submit}
    >
      <div className="flex flex-col gap-3 p-3">
        <div className="flex flex-wrap items-stretch gap-2">
          <div className="flex shrink-0 rounded-xl bg-raised p-1 ring-1 ring-line" role="tablist">
            {MODES.map(({ id, label, hint, icon: Icon }) => {
              const active = mode === id;
              return (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => onMode(id)}
                  title={hint}
                  className={`inline-flex items-center gap-2 rounded-lg px-3 text-sm transition ${
                    active ? "bg-accent font-semibold text-on-accent shadow-sm" : "text-mute hover:text-ink"
                  }`}
                >
                  <Icon className="h-4 w-4" />
                  {label}
                </button>
              );
            })}
          </div>

          <div className="relative flex min-w-[240px] flex-1 items-center">
            <span className="pointer-events-none absolute left-3 text-faint">
              {isMedia ? <IconPlay className="h-4 w-4" /> : <IconMagnet className="h-4 w-4" />}
            </span>
            <input
              value={source}
              onChange={(e) => onSource(e.target.value)}
              onPaste={(e) => {
                const text = e.clipboardData.getData("text");
                const kind = detectAddKind(text);
                if (kind && kind !== mode) onMode(kind);
              }}
              placeholder={
                isMedia ? "Enlace de YouTube, TikTok, Vimeo, Twitch, X…" : "Magnet, infohash o URL de un .torrent"
              }
              spellCheck={false}
              className="h-10 w-full rounded-xl border border-line bg-raised pl-9 pr-24 text-sm text-ink outline-none placeholder:text-faint focus:border-accent"
            />
            {detectedLabel ? (
              <span
                className="pointer-events-none absolute right-2 rounded-md bg-accent/15 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-accent"
              >
                {detectedLabel}
              </span>
            ) : null}
          </div>

          {isMedia ? null : (
            <button
              type="button"
              onClick={onBrowseTorrent}
              className="inline-flex h-10 items-center gap-1.5 rounded-xl border border-line bg-raised px-3 text-sm text-ink hover:bg-hover"
            >
              <IconFiles className="h-4 w-4 text-mute" />
              .torrent
            </button>
          )}
          <button
            type="submit"
            disabled={busy || !ready}
            className="inline-flex h-10 items-center gap-1.5 rounded-xl bg-accent px-4 text-sm font-semibold text-on-accent hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
          >
            <IconPlus className="h-4 w-4" />
            {busy ? "Añadiendo…" : isMedia ? "Descargar" : "Añadir"}
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {isMedia ? (
            <>
              <Segmented
                value={media.kind}
                onChange={(kind) => onMedia({ ...media, kind })}
                options={[
                  {
                    value: "video",
                    label: (
                      <span className="inline-flex items-center gap-1">
                        <IconFilm className="h-3.5 w-3.5" /> Vídeo
                      </span>
                    ),
                  },
                  {
                    value: "audio",
                    label: (
                      <span className="inline-flex items-center gap-1">
                        <IconMusic className="h-3.5 w-3.5" /> Sólo audio
                      </span>
                    ),
                  },
                ]}
              />
              <Chip onClick={() => setOpen(true)}>{mediaFormatLabel(media)}</Chip>
              {media.kind === "video" ? (
                <Chip onClick={() => setOpen(true)} off={media.subtitles === "none"}>
                  {mediaSubtitlesLabel(media) ?? "Sin subtítulos"}
                </Chip>
              ) : null}
              {mediaExtrasLabels(media).map((label) => (
                <Chip key={label} onClick={() => setOpen(true)}>
                  {label}
                </Chip>
              ))}
            </>
          ) : (
            <>
              <Chip onClick={() => setOpen(true)}>
                {torrent.fileFilter === "all" ? "Todos" : FILE_FILTER_LABEL[torrent.fileFilter]}
                {torrent.skipSamples ? " · sin samples" : ""}
              </Chip>
              <Chip onClick={() => setOpen(true)}>{torrent.startPaused ? "En pausa" : "Empieza ya"}</Chip>
              <Chip onClick={() => setOpen(true)} off={torrent.extractAudio === "none"}>
                {torrent.extractAudio === "none"
                  ? "Sin extraer audio"
                  : `Audio ${extractModeLabel(torrent.extractAudio)}${
                      torrent.extractAudio === "original" ? "" : ` ${EXTRACT_QUALITY_LABEL[torrent.extractAudioQuality].toLowerCase()}`
                    }`}
              </Chip>
              <Chip onClick={() => setOpen(true)} off={torrent.extractSubtitles === "none"}>
                {torrent.extractSubtitles === "none"
                  ? "Sin extraer subs"
                  : `Subs ${extractModeLabel(torrent.extractSubtitles)}`}
              </Chip>
            </>
          )}

          <div className="ml-auto flex items-center gap-1.5">
            <button
              type="button"
              onClick={onBrowseFolder}
              title={downloadDir ? `Guardar en ${downloadDir}` : "Elegir carpeta de descargas"}
              className="inline-flex max-w-[260px] items-center gap-1.5 rounded-lg px-2 py-1 text-xs text-mute hover:bg-hover hover:text-ink"
            >
              <IconFolder className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{downloadDir || "Elige carpeta"}</span>
            </button>
            <button
              type="button"
              onClick={() => setOpen(!open)}
              aria-expanded={open}
              className={`inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium ring-1 transition ${
                open ? "bg-accent/15 text-accent ring-accent/40" : "bg-raised text-ink ring-line hover:bg-hover"
              }`}
            >
              <IconSliders className="h-3.5 w-3.5" />
              Opciones
              <IconChevronDown className={`h-3.5 w-3.5 transition-transform ${open ? "rotate-180" : ""}`} />
            </button>
          </div>
        </div>

        {error ? (
          <p className="text-xs text-danger">{error}</p>
        ) : notice ? (
          <p className="text-xs text-accent">{notice}</p>
        ) : null}
      </div>

      {open ? (
        <div className="absolute inset-x-0 top-full mt-2 flex max-h-[min(62vh,480px)] flex-col overflow-hidden rounded-2xl border border-line bg-card shadow-2xl ring-1 ring-black/5">
          <div className="min-h-0 flex-1 overflow-y-auto p-3">
            {isMedia ? (
              <MediaOptionsPanel media={media} onMedia={onMedia} />
            ) : (
              <TorrentOptionsPanel torrent={torrent} onTorrent={onTorrent} />
            )}
          </div>
          <div className="flex items-center gap-2 border-t border-line bg-raised/40 px-3 py-2">
            <p className="min-w-0 flex-1 truncate text-[11px] text-faint">
              {isMedia
                ? "Se aplican a los próximos enlaces que añadas. Se recuerdan entre sesiones."
                : "Son los valores por defecto del selector de archivos. Las pistas se extraen al terminar."}
            </p>
            <button
              type="button"
              onClick={() =>
                isMedia
                  ? onMedia({ ...DEFAULT_MEDIA_OPTIONS, kind: media.kind })
                  : onTorrent({ ...DEFAULT_TORRENT_OPTIONS })
              }
              className="rounded-lg px-2.5 py-1 text-xs text-mute hover:bg-hover hover:text-ink"
            >
              Restablecer
            </button>
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="rounded-lg bg-accent px-3 py-1 text-xs font-semibold text-on-accent hover:brightness-110"
            >
              Listo
            </button>
          </div>
        </div>
      ) : null}
    </form>
  );
}

function Chip({ children, onClick, off = false }: { children: ReactNode; onClick: () => void; off?: boolean }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`rounded-lg px-2 py-1 text-[11px] ring-1 transition hover:ring-accent/50 ${
        off ? "text-faint ring-line" : "bg-raised text-ink ring-line"
      }`}
    >
      {children}
    </button>
  );
}

function MediaOptionsPanel({
  media,
  onMedia,
}: {
  media: MediaDownloadOptions;
  onMedia: (next: MediaDownloadOptions) => void;
}) {
  const lastSubMode = useRef<MediaSubtitles>(media.subtitles === "none" ? "embed" : media.subtitles);
  if (media.subtitles !== "none") lastSubMode.current = media.subtitles;
  const langs = parseSubLangs(media.subLangs);
  const isVideo = media.kind === "video";
  const lossless = isLosslessAudio(media.audioFormat);

  const toggleLang = (code: string) => {
    const current = langs === "all" ? [] : langs;
    const next = current.includes(code) ? current.filter((c) => c !== code) : [...current, code];
    onMedia({ ...media, subLangs: encodeSubLangs(next.length ? next : ["es"]) });
  };

  return (
    <div className={`grid gap-3 ${isVideo ? "@2xl:grid-cols-3" : "@2xl:grid-cols-2"}`}>
      {isVideo ? (
        <OptionGroup icon={<IconFilm className="h-3.5 w-3.5" />} title="Vídeo">
          <label className="flex flex-col gap-1">
            <FieldLabel>Calidad máxima</FieldLabel>
            <select
              value={media.quality}
              onChange={(e) => onMedia({ ...media, quality: e.target.value as MediaDownloadOptions["quality"] })}
              className={selectClass}
            >
              {MEDIA_QUALITY_OPTIONS.map((item) => (
                <option key={item.value} value={item.value}>
                  {item.label} · {item.hint}
                </option>
              ))}
            </select>
          </label>
          <div className="flex flex-col gap-1">
            <FieldLabel>Contenedor</FieldLabel>
            <Segmented
              size="xs"
              value={media.container}
              onChange={(container) => onMedia({ ...media, container })}
              options={MEDIA_CONTAINER_OPTIONS.map((item) => ({ value: item.value, label: item.label }))}
            />
          </div>
        </OptionGroup>
      ) : (
        <OptionGroup icon={<IconMusic className="h-3.5 w-3.5" />} title="Audio">
          <div className="flex flex-col gap-1">
            <FieldLabel>Formato</FieldLabel>
            <Segmented
              size="xs"
              value={media.audioFormat}
              onChange={(audioFormat) => onMedia({ ...media, audioFormat })}
              options={MEDIA_AUDIO_OPTIONS.map((item) => ({ value: item.value, label: item.label }))}
            />
          </div>
          <div className="flex flex-col gap-1">
            <FieldLabel>Calidad {lossless ? "· sin pérdida" : ""}</FieldLabel>
            <Segmented
              size="xs"
              disabled={lossless}
              value={media.audioQuality}
              onChange={(audioQuality) => onMedia({ ...media, audioQuality })}
              options={MEDIA_AUDIO_QUALITY_OPTIONS.map((item) => ({ value: item.value, label: item.label }))}
            />
          </div>
        </OptionGroup>
      )}

      {isVideo ? (
        <OptionGroup
          icon={<IconSubtitles className="h-3.5 w-3.5" />}
          title="Subtítulos"
          enabled={media.subtitles !== "none"}
          onToggle={(on) => onMedia({ ...media, subtitles: on ? lastSubMode.current : "none" })}
          off="Actívalo para bajar los subtítulos del vídeo, dentro del archivo o aparte."
        >
          <div className="flex flex-col gap-1">
            <FieldLabel>Guardar como</FieldLabel>
            <Segmented
              size="xs"
              value={media.subtitles}
              onChange={(subtitles) => onMedia({ ...media, subtitles })}
              options={[
                { value: "embed" as const, label: "En el vídeo", title: "Incrustados como pista del vídeo" },
                ...MEDIA_SUBTITLE_FILE_OPTIONS.map((item) => ({
                  value: item.value,
                  label: item.label,
                  title: item.value === "original" ? "Archivo aparte en el formato que dé la web" : `Archivo .${item.value} aparte`,
                })),
              ]}
            />
          </div>
          <div className="flex flex-col gap-1">
            <FieldLabel>Idiomas · {subLangsLabel(media.subLangs)}</FieldLabel>
            <div className="flex flex-wrap gap-1">
              <LangChip
                active={langs === "all"}
                onClick={() => onMedia({ ...media, subLangs: langs === "all" ? "es.*,en.*" : "all" })}
              >
                Todos
              </LangChip>
              {SUB_LANGUAGES.map((lang) => (
                <LangChip
                  key={lang.code}
                  title={lang.label}
                  active={langs !== "all" && langs.includes(lang.code)}
                  onClick={() => toggleLang(lang.code)}
                >
                  {lang.code.toUpperCase()}
                </LangChip>
              ))}
            </div>
          </div>
          <Switch
            checked={media.autoSubs}
            onChange={(autoSubs) => onMedia({ ...media, autoSubs })}
            label="Incluir generados automáticamente"
          />
        </OptionGroup>
      ) : null}

      <OptionGroup icon={<IconSparkle className="h-3.5 w-3.5" />} title="Extras">
        <Switch
          checked={media.playlist}
          onChange={(playlist) => onMedia({ ...media, playlist })}
          label="Lista completa"
          hint="Si el enlace es de una lista"
        />
        <Switch
          checked={media.embedThumbnail}
          onChange={(embedThumbnail) => onMedia({ ...media, embedThumbnail })}
          label={isVideo ? "Incrustar miniatura" : "Incrustar carátula"}
        />
        {isVideo ? (
          <Switch
            checked={media.embedChapters}
            onChange={(embedChapters) => onMedia({ ...media, embedChapters })}
            label="Incrustar capítulos"
          />
        ) : null}
        <Switch
          checked={media.sponsorblock}
          onChange={(sponsorblock) => onMedia({ ...media, sponsorblock })}
          label="Quitar patrocinios"
          hint="SponsorBlock · YouTube"
        />
      </OptionGroup>
    </div>
  );
}

function LangChip({
  active,
  onClick,
  title,
  children,
}: {
  active: boolean;
  onClick: () => void;
  title?: string;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className={`rounded-md px-1.5 py-0.5 text-[11px] ring-1 transition ${
        active ? "bg-accent/15 font-semibold text-accent ring-accent/50" : "text-mute ring-line hover:text-ink"
      }`}
    >
      {children}
    </button>
  );
}

function TorrentOptionsPanel({
  torrent,
  onTorrent,
}: {
  torrent: TorrentDownloadOptions;
  onTorrent: (next: TorrentDownloadOptions) => void;
}) {
  const lastAudio = useRef<TorrentAudioExtract>(torrent.extractAudio === "none" ? "original" : torrent.extractAudio);
  const lastSubs = useRef<TorrentSubExtract>(torrent.extractSubtitles === "none" ? "srt" : torrent.extractSubtitles);
  if (torrent.extractAudio !== "none") lastAudio.current = torrent.extractAudio;
  if (torrent.extractSubtitles !== "none") lastSubs.current = torrent.extractSubtitles;

  return (
    <div className="grid gap-3 @xl:grid-cols-2 @3xl:grid-cols-4">
      <OptionGroup icon={<IconFiles className="h-3.5 w-3.5" />} title="Archivos">
        <div className="flex flex-col gap-1">
          <FieldLabel>Marcar al abrir</FieldLabel>
          <Segmented
            size="xs"
            value={torrent.fileFilter}
            onChange={(fileFilter) => onTorrent({ ...torrent, fileFilter })}
            options={[
              { value: "all", label: "Todos" },
              { value: "video", label: "Vídeo" },
              { value: "audio", label: "Audio" },
            ]}
          />
        </div>
        <Switch
          checked={torrent.skipSamples}
          onChange={(skipSamples) => onTorrent({ ...torrent, skipSamples })}
          label="Omitir samples y proofs"
          hint="Desmarca Sample/, Proof/ y *sample*."
        />
      </OptionGroup>

      <OptionGroup icon={<IconFolder className="h-3.5 w-3.5" />} title="Descarga">
        <div className="flex flex-col gap-1">
          <FieldLabel>Al confirmar</FieldLabel>
          <Segmented
            size="xs"
            value={torrent.startPaused ? "paused" : "now"}
            onChange={(value) => onTorrent({ ...torrent, startPaused: value === "paused" })}
            options={[
              { value: "now", label: "Empezar ya" },
              { value: "paused", label: "En pausa" },
            ]}
          />
        </div>
        <label className="flex flex-col gap-1">
          <FieldLabel>Subcarpeta</FieldLabel>
          <input
            value={torrent.subFolder ?? ""}
            onChange={(e) => onTorrent({ ...torrent, subFolder: e.target.value })}
            placeholder="Nombre del torrent"
            className={`${selectClass} placeholder:text-faint`}
          />
        </label>
      </OptionGroup>

      <OptionGroup
        icon={<IconMusic className="h-3.5 w-3.5" />}
        title="Extraer audio"
        enabled={torrent.extractAudio !== "none"}
        onToggle={(on) => onTorrent({ ...torrent, extractAudio: on ? lastAudio.current : "none" })}
        off="Al terminar, saca las pistas de audio de cada vídeo a archivos sueltos."
      >
        <label className="flex flex-col gap-1">
          <FieldLabel>Formato</FieldLabel>
          <select
            value={torrent.extractAudio}
            onChange={(e) => onTorrent({ ...torrent, extractAudio: e.target.value as TorrentAudioExtract })}
            className={selectClass}
          >
            {TORRENT_AUDIO_EXTRACT_OPTIONS.filter((item) => item.value !== "none").map((item) => (
              <option key={item.value} value={item.value}>
                {item.label}
              </option>
            ))}
          </select>
        </label>
        {torrent.extractAudio !== "original" ? (
          <div className="flex flex-col gap-1">
            <FieldLabel>Calidad</FieldLabel>
            <Segmented
              size="xs"
              value={torrent.extractAudioQuality}
              onChange={(extractAudioQuality: Quality) => onTorrent({ ...torrent, extractAudioQuality })}
              options={(["alta", "media", "original"] as const).map((value) => ({
                value,
                label: EXTRACT_QUALITY_LABEL[value],
              }))}
            />
          </div>
        ) : (
          <p className="text-[11px] text-faint">Copia la pista tal cual, sin recodificar.</p>
        )}
      </OptionGroup>

      <OptionGroup
        icon={<IconSubtitles className="h-3.5 w-3.5" />}
        title="Extraer subtítulos"
        enabled={torrent.extractSubtitles !== "none"}
        onToggle={(on) => onTorrent({ ...torrent, extractSubtitles: on ? lastSubs.current : "none" })}
        off="Al terminar, saca los subtítulos de texto de cada vídeo. Los de imagen (PGS) se omiten."
      >
        <label className="flex flex-col gap-1">
          <FieldLabel>Formato</FieldLabel>
          <select
            value={torrent.extractSubtitles}
            onChange={(e) => onTorrent({ ...torrent, extractSubtitles: e.target.value as TorrentSubExtract })}
            className={selectClass}
          >
            {TORRENT_SUB_EXTRACT_OPTIONS.filter((item) => item.value !== "none").map((item) => (
              <option key={item.value} value={item.value}>
                {item.label}
              </option>
            ))}
          </select>
        </label>
        <p className="text-[11px] text-faint">También marca los subtítulos sueltos que traiga el torrent.</p>
      </OptionGroup>
    </div>
  );
}
