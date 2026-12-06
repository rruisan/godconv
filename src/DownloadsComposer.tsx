import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import {
  IconChevronDown,
  IconFiles,
  IconFilm,
  IconGlobe,
  IconMagnet,
  IconMusic,
  IconPlay,
  IconPlus,
  IconSliders,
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
  TRANSCRIBE_QUALITY_OPTIONS,
  SPEAKER_COUNT_OPTIONS,
  SPEAKER_MARK_OPTIONS,
  SUB_LANGUAGES,
  TORRENT_AUDIO_EXTRACT_OPTIONS,
  TORRENT_SUB_EXTRACT_OPTIONS,
  asSpeakerCount,
  asSpeakerMarks,
  asTranscribeQuality,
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
import {
  CommandBar,
  FieldLabel,
  FolderButton,
  OptionSection,
  Segmented,
  Switch,
  buttonClass,
  fieldClass,
  selectClass,
} from "./ui";
import { DEPTH_OPTIONS } from "./integrity";
import type {
  AutoVerify,
  DownloadAddKind,
  IntegrityDepth,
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
  autoVerify: AutoVerify;
  onAutoVerify: (next: AutoVerify) => void;
  onBrowseFolder: () => void;
  onBrowseTorrent: () => void;
  onSubmit: () => void;
}

function torrentSummary(torrent: TorrentDownloadOptions) {
  const bits = [
    `${FILE_FILTER_LABEL[torrent.fileFilter]}${torrent.skipSamples ? " sin samples" : ""}`,
    torrent.startPaused ? "en pausa" : "empieza al añadir",
  ];
  const audio = extractModeLabel(torrent.extractAudio);
  if (audio) {
    bits.push(
      audio === "original"
        ? "extrae audio original"
        : `extrae audio ${audio} ${EXTRACT_QUALITY_LABEL[torrent.extractAudioQuality].toLowerCase()}`,
    );
  }
  const subs = extractModeLabel(torrent.extractSubtitles);
  if (subs) bits.push(subs === "original" ? "extrae subs originales" : `extrae subs ${subs}`);
  return bits.join(" · ");
}

function mediaSummary(media: MediaDownloadOptions) {
  return [mediaFormatLabel(media), mediaSubtitlesLabel(media), ...mediaExtrasLabels(media).map((s) => s.toLowerCase())]
    .filter(Boolean)
    .join(" · ");
}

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
  autoVerify,
  onAutoVerify,
  onBrowseFolder,
  onBrowseTorrent,
  onSubmit,
}: Props) {
  const isMedia = mode === "media";
  const [open, setOpen] = useState(false);
  const detected = detectAddKind(source);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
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

  const main = (
    <>
      <Segmented
        size="md"
        label="Tipo de descarga"
        value={mode}
        onChange={onMode}
        options={[
          {
            value: "media",
            title: "Vídeo o audio de YouTube y otras webs",
            label: (
              <>
                <IconGlobe className="h-4 w-4" /> YouTube y webs
              </>
            ),
          },
          {
            value: "torrent",
            title: "Magnet, infohash o archivo .torrent",
            label: (
              <>
                <IconMagnet className="h-4 w-4" /> Torrent
              </>
            ),
          },
        ]}
      />

      <div className="relative flex min-w-0 flex-1 items-center">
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
          placeholder={isMedia ? "Pega un enlace de YouTube, TikTok, Vimeo, Twitch, X…" : "Pega un magnet, un infohash o la URL de un .torrent"}
          spellCheck={false}
          aria-label={isMedia ? "Enlace de vídeo" : "Magnet o torrent"}
          className={`${fieldClass} w-full pl-9 pr-24`}
        />
        {detectedLabel ? (
          <span className="pointer-events-none absolute right-2 rounded bg-raised px-1.5 py-0.5 text-[11px] font-medium text-mute">
            {detectedLabel}
          </span>
        ) : null}
      </div>

      {isMedia ? null : (
        <button type="button" onClick={onBrowseTorrent} className={buttonClass("secondary", "md")}>
          <IconFiles className="h-4 w-4 text-mute" />
          Abrir .torrent…
        </button>
      )}
      <button type="submit" disabled={busy || !ready} className={`${buttonClass("primary", "md")} min-w-[112px]`}>
        <IconPlus className="h-4 w-4" />
        {busy ? "Añadiendo…" : isMedia ? "Descargar" : "Añadir"}
      </button>
    </>
  );

  const meta = (
    <>
      {isMedia ? (
        <span className="mr-1 pl-1.5">
          <Segmented
            label="Qué descargar"
            value={media.kind}
            onChange={(kind) => onMedia({ ...media, kind })}
            options={[
              {
                value: "video",
                label: (
                  <>
                    <IconFilm className="h-3.5 w-3.5" /> Vídeo
                  </>
                ),
              },
              {
                value: "audio",
                label: (
                  <>
                    <IconMusic className="h-3.5 w-3.5" /> Sólo audio
                  </>
                ),
              },
            ]}
          />
        </span>
      ) : null}
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        title={open ? "Ocultar opciones" : "Cambiar opciones de descarga"}
        className={`${buttonClass("ghost")} min-w-0 ${open ? "bg-hover text-ink" : ""}`}
      >
        <IconSliders className="h-3.5 w-3.5 shrink-0" />
        <span className="shrink-0 text-ink">Opciones</span>
        <span className="min-w-0 truncate text-faint">{isMedia ? mediaSummary(media) : torrentSummary(torrent)}</span>
        <IconChevronDown className={`h-3.5 w-3.5 shrink-0 transition-transform ${open ? "rotate-180" : ""}`} />
      </button>
      <FolderButton path={downloadDir} onClick={onBrowseFolder} />
    </>
  );

  const panel = open ? (
    <div className="border-t border-line">
      <div className="max-h-[min(50vh,420px)] overflow-y-auto px-4 py-4">
        {isMedia ? (
          <MediaOptionsPanel media={media} onMedia={onMedia} autoVerify={autoVerify} onAutoVerify={onAutoVerify} />
        ) : (
          <TorrentOptionsPanel
            torrent={torrent}
            onTorrent={onTorrent}
            autoVerify={autoVerify}
            onAutoVerify={onAutoVerify}
          />
        )}
      </div>
      <div className="flex items-center gap-3 px-4 pb-3">
        <p className="min-w-0 flex-1 truncate text-[11px] text-faint">
          {isMedia
            ? "Se aplican a los próximos enlaces y se recuerdan entre sesiones."
            : "Son los valores por defecto al añadir un torrent. Las pistas se extraen cuando termina."}
        </p>
        <button
          type="button"
          onClick={() =>
            isMedia ? onMedia({ ...DEFAULT_MEDIA_OPTIONS, kind: media.kind }) : onTorrent({ ...DEFAULT_TORRENT_OPTIONS })
          }
          className={buttonClass("ghost")}
        >
          Restablecer
        </button>
      </div>
    </div>
  ) : null;

  return (
    <form onSubmit={submit} className="shrink-0">
      <CommandBar main={main} meta={meta} panel={panel} />
    </form>
  );
}

function Field({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="flex flex-col items-start gap-1.5">
      <FieldLabel>{label}</FieldLabel>
      {children}
    </div>
  );
}

interface AutoVerifyProps {
  autoVerify: AutoVerify;
  onAutoVerify: (next: AutoVerify) => void;
}

const AUTO_VERIFY_HINT: Record<IntegrityDepth, string> = {
  quick: "Revisa las marcas de tiempo de todo el archivo y decodifica muestras: unos segundos por archivo.",
  standard: "Decodifica el vídeo y el audio enteros: uno o dos minutos por episodio.",
  thorough: "Decodifica cada fotograma y comprueba los CRC del audio: lo más lento.",
};

/** Comprobación al terminar cada descarga. Es un ajuste general: vale para torrents y webs. */
function AutoVerifySection({ autoVerify, onAutoVerify, torrent }: AutoVerifyProps & { torrent: boolean }) {
  const lastLevel = useRef<IntegrityDepth>(autoVerify === "off" ? "standard" : autoVerify);
  if (autoVerify !== "off") lastLevel.current = autoVerify;
  return (
    <OptionSection
      title="Verificar"
      enabled={autoVerify !== "off"}
      onToggle={(on) => onAutoVerify(on ? lastLevel.current : "off")}
      off={
        torrent
          ? "Al terminar, comprueba que cada pieza coincide con el torrent (y repara las que no) y que los vídeos se reproducen enteros."
          : "Al terminar, comprueba que cada vídeo y audio se reproduce entero, sin saltos, trozos repetidos ni cortes."
      }
    >
      {autoVerify !== "off" ? (
        <Field label="Nivel">
          <Segmented
            value={autoVerify}
            onChange={onAutoVerify}
            options={DEPTH_OPTIONS.map(({ value, label, title }) => ({ value, label, title }))}
          />
          <p className="mt-1.5 text-[11px] leading-snug text-faint">
            {torrent ? "Comprueba todas las piezas del torrent. " : ""}
            {AUTO_VERIFY_HINT[autoVerify]}
          </p>
        </Field>
      ) : null}
    </OptionSection>
  );
}

function MediaOptionsPanel({
  media,
  onMedia,
  autoVerify,
  onAutoVerify,
}: {
  media: MediaDownloadOptions;
  onMedia: (next: MediaDownloadOptions) => void;
} & AutoVerifyProps) {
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

  const subMode: MediaSubtitles = !isVideo && media.subtitles === "embed" ? "srt" : media.subtitles;
  const speakerMarks = asSpeakerMarks(media.speakerMarks);
  const restoreSubs = !isVideo && lastSubMode.current === "embed" ? "srt" : lastSubMode.current;

  return (
    <div className="grid gap-x-10 gap-y-6 @2xl:grid-cols-2 @5xl:grid-cols-4">
      {isVideo ? (
        <OptionSection title="Vídeo">
          <Field label="Calidad máxima">
            <select
              value={media.quality}
              onChange={(e) => onMedia({ ...media, quality: e.target.value as MediaDownloadOptions["quality"] })}
              className={`${selectClass} max-w-[280px]`}
            >
              {MEDIA_QUALITY_OPTIONS.map((item) => (
                <option key={item.value} value={item.value}>
                  {item.label} · {item.hint}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Contenedor">
            <Segmented
              value={media.container}
              onChange={(container) => onMedia({ ...media, container })}
              options={MEDIA_CONTAINER_OPTIONS.map((item) => ({ value: item.value, label: item.label }))}
            />
          </Field>
        </OptionSection>
      ) : (
        <OptionSection title="Audio">
          <Field label="Formato">
            <Segmented
              value={media.audioFormat}
              onChange={(audioFormat) => onMedia({ ...media, audioFormat })}
              options={MEDIA_AUDIO_OPTIONS.map((item) => ({ value: item.value, label: item.label }))}
            />
          </Field>
          <Field label={lossless ? "Calidad · sin pérdida" : "Calidad"}>
            <Segmented
              disabled={lossless}
              value={media.audioQuality}
              onChange={(audioQuality) => onMedia({ ...media, audioQuality })}
              options={MEDIA_AUDIO_QUALITY_OPTIONS.map((item) => ({ value: item.value, label: item.label }))}
            />
          </Field>
        </OptionSection>
      )}

      <OptionSection
        title="Subtítulos"
        enabled={media.subtitles !== "none"}
        onToggle={(on) => onMedia({ ...media, subtitles: on ? restoreSubs : "none" })}
        off={
          isVideo
            ? "Actívalo para bajar los subtítulos del vídeo, dentro del archivo o aparte."
            : "Actívalo para bajar los subtítulos junto al audio."
        }
      >
        <Field label="Guardar como">
          <Segmented
            value={subMode}
            onChange={(subtitles) => onMedia({ ...media, subtitles })}
            options={[
              ...(isVideo
                ? [{ value: "embed" as const, label: "En el vídeo", title: "Incrustados como pista del vídeo" }]
                : []),
              ...MEDIA_SUBTITLE_FILE_OPTIONS.map((item) => ({
                value: item.value,
                label: item.label,
                title:
                  item.value === "original"
                    ? "Archivo aparte en el formato que dé la web"
                    : `Archivo .${item.value} aparte`,
              })),
            ]}
          />
        </Field>
        <Field label={`Idiomas · ${subLangsLabel(media.subLangs)}`}>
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
        </Field>
        {media.subSource !== "local" ? (
          <Switch
            checked={media.autoSubs}
            onChange={(autoSubs) => onMedia({ ...media, autoSubs })}
            label="Incluir generados automáticamente"
          />
        ) : null}
        <Field label="Origen">
          <Segmented
            value={media.subSource}
            onChange={(subSource) => onMedia({ ...media, subSource })}
            options={[
              {
                value: "download" as const,
                label: "Descargar",
                title: isVideo
                  ? "Los de la web; si YouTube los rechaza, el vídeo se queda sin ellos"
                  : "Los de la web; si YouTube los rechaza, el audio se queda sin ellos",
              },
              { value: "fallback" as const, label: "Descargar + IA", title: "Los de la web y, si faltan, se generan en este equipo con Whisper" },
              { value: "local" as const, label: "Solo IA", title: "Se generan en este equipo con Whisper, sin pedirlos a la web" },
            ]}
          />
          {media.subSource !== "download" ? (
            <span className="mt-1 block text-[11px] leading-snug text-faint">
              Whisper local · descarga 1,3 GB la primera vez
              {speakerMarks !== "off" ? " (+57 MB para separar hablantes)" : ""}
            </span>
          ) : null}
        </Field>
        {media.subSource !== "download" ? (
          <Field label="Calidad de la transcripción">
            <select
              value={asTranscribeQuality(media.transcribeQuality)}
              onChange={(e) =>
                onMedia({
                  ...media,
                  transcribeQuality: asTranscribeQuality(e.target.value),
                })
              }
              className={`${selectClass} w-full`}
            >
              {TRANSCRIBE_QUALITY_OPTIONS.map((item) => (
                <option key={item.value} value={item.value}>
                  {item.menu}
                </option>
              ))}
            </select>
            <p className="text-[11px] leading-snug text-faint">
              {
                TRANSCRIBE_QUALITY_OPTIONS.find(
                  (item) => item.value === asTranscribeQuality(media.transcribeQuality),
                )?.detail
              }
            </p>
          </Field>
        ) : null}
        {media.subSource !== "download" ? (
          <Field label="Hablantes">
            <Segmented
              value={speakerMarks}
              onChange={(next) => onMedia({ ...media, speakerMarks: next })}
              options={SPEAKER_MARK_OPTIONS.map((item) => ({
                value: item.value,
                label: item.label,
                title: item.title,
              }))}
            />
            {speakerMarks !== "off" ? (
              <>
                <select
                  value={asSpeakerCount(media.speakerCount)}
                  onChange={(e) => onMedia({ ...media, speakerCount: asSpeakerCount(e.target.value) })}
                  className={`${selectClass} w-full`}
                  title="Si sabes cuántas personas hablan, la separación acierta mucho más"
                >
                  {SPEAKER_COUNT_OPTIONS.map((item) => (
                    <option key={item.value} value={item.value}>
                      {item.label}
                    </option>
                  ))}
                </select>
                <p className="text-[11px] leading-snug text-faint">
                  {SPEAKER_MARK_OPTIONS.find((item) => item.value === speakerMarks)?.detail}
                  {media.subSource === "fallback" ? " Solo en los subtítulos que genera la IA." : ""}
                </p>
              </>
            ) : null}
          </Field>
        ) : null}
      </OptionSection>

      <OptionSection title="Extras">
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
      </OptionSection>

      <AutoVerifySection autoVerify={autoVerify} onAutoVerify={onAutoVerify} torrent={false} />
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
      aria-pressed={active}
      onClick={onClick}
      className={`h-6 rounded border px-1.5 text-[11px] transition-colors ${
        active
          ? "border-accent/50 bg-accent/15 font-medium text-accent-ink"
          : "border-line-strong text-mute hover:bg-hover hover:text-ink"
      }`}
    >
      {children}
    </button>
  );
}

function TorrentOptionsPanel({
  torrent,
  onTorrent,
  autoVerify,
  onAutoVerify,
}: {
  torrent: TorrentDownloadOptions;
  onTorrent: (next: TorrentDownloadOptions) => void;
} & AutoVerifyProps) {
  const lastAudio = useRef<TorrentAudioExtract>(torrent.extractAudio === "none" ? "original" : torrent.extractAudio);
  const lastSubs = useRef<TorrentSubExtract>(torrent.extractSubtitles === "none" ? "srt" : torrent.extractSubtitles);
  if (torrent.extractAudio !== "none") lastAudio.current = torrent.extractAudio;
  if (torrent.extractSubtitles !== "none") lastSubs.current = torrent.extractSubtitles;

  return (
    <div className="grid gap-x-10 gap-y-6 @xl:grid-cols-2 @4xl:grid-cols-3 @6xl:grid-cols-5">
      <OptionSection title="Archivos">
        <Field label="Marcar al abrir">
          <Segmented
            value={torrent.fileFilter}
            onChange={(fileFilter) => onTorrent({ ...torrent, fileFilter })}
            options={[
              { value: "all", label: "Todos" },
              { value: "video", label: "Vídeo" },
              { value: "audio", label: "Audio" },
            ]}
          />
        </Field>
        <Switch
          checked={torrent.skipSamples}
          onChange={(skipSamples) => onTorrent({ ...torrent, skipSamples })}
          label="Omitir samples y proofs"
          hint="Desmarca Sample/, Proof/ y *sample*."
        />
      </OptionSection>

      <OptionSection title="Descarga">
        <Field label="Al añadir">
          <Segmented
            value={torrent.startPaused ? "paused" : "now"}
            onChange={(value) => onTorrent({ ...torrent, startPaused: value === "paused" })}
            options={[
              { value: "now", label: "Empezar ya" },
              { value: "paused", label: "En pausa" },
            ]}
          />
        </Field>
        <label className="flex flex-col gap-1.5">
          <FieldLabel>Subcarpeta</FieldLabel>
          <input
            value={torrent.subFolder ?? ""}
            onChange={(e) => onTorrent({ ...torrent, subFolder: e.target.value })}
            placeholder="Nombre del torrent"
            className={`${selectClass} max-w-[280px] placeholder:text-faint`}
          />
        </label>
      </OptionSection>

      <OptionSection
        title="Extraer audio"
        enabled={torrent.extractAudio !== "none"}
        onToggle={(on) => onTorrent({ ...torrent, extractAudio: on ? lastAudio.current : "none" })}
        off="Al terminar, saca las pistas de audio de cada vídeo a archivos sueltos."
      >
        <label className="flex flex-col gap-1.5">
          <FieldLabel>Formato</FieldLabel>
          <select
            value={torrent.extractAudio}
            onChange={(e) => onTorrent({ ...torrent, extractAudio: e.target.value as TorrentAudioExtract })}
            className={`${selectClass} max-w-[280px]`}
          >
            {TORRENT_AUDIO_EXTRACT_OPTIONS.filter((item) => item.value !== "none").map((item) => (
              <option key={item.value} value={item.value}>
                {item.label}
              </option>
            ))}
          </select>
        </label>
        {torrent.extractAudio !== "original" ? (
          <Field label="Calidad">
            <Segmented
              value={torrent.extractAudioQuality}
              onChange={(extractAudioQuality: Quality) => onTorrent({ ...torrent, extractAudioQuality })}
              options={(["alta", "media", "original"] as const).map((value) => ({
                value,
                label: EXTRACT_QUALITY_LABEL[value],
              }))}
            />
            {torrent.extractAudioQuality === "original" && (
              <p className="mt-1.5 text-[11px] text-faint">
                Máxima copia la pista tal cual (sin recodificar): recodificar no mejora el audio y
                suele pesar más. El formato elegido solo se aplica en Alta y Media.
              </p>
            )}
          </Field>
        ) : (
          <p className="text-[11px] text-faint">Copia la pista tal cual, sin recodificar.</p>
        )}
      </OptionSection>

      <OptionSection
        title="Extraer subtítulos"
        enabled={torrent.extractSubtitles !== "none"}
        onToggle={(on) => onTorrent({ ...torrent, extractSubtitles: on ? lastSubs.current : "none" })}
        off="Al terminar, saca los subtítulos de cada vídeo a archivos sueltos."
      >
        <label className="flex flex-col gap-1.5">
          <FieldLabel>Formato</FieldLabel>
          <select
            value={torrent.extractSubtitles}
            onChange={(e) => onTorrent({ ...torrent, extractSubtitles: e.target.value as TorrentSubExtract })}
            className={`${selectClass} max-w-[280px]`}
          >
            {TORRENT_SUB_EXTRACT_OPTIONS.filter((item) => item.value !== "none").map((item) => (
              <option key={item.value} value={item.value}>
                {item.label}
              </option>
            ))}
          </select>
        </label>
        <p className="text-[11px] text-faint">También marca los subtítulos sueltos que traiga el torrent.</p>
      </OptionSection>

      <AutoVerifySection autoVerify={autoVerify} onAutoVerify={onAutoVerify} torrent />
    </div>
  );
}
