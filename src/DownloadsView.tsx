import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { join } from "@tauri-apps/api/path";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import { DownloadDetails, type DetailsTab, type ExtractChoice } from "./DownloadDetails";
import { DownloadsComposer } from "./DownloadsComposer";
import { DownloadsTable, useDownloadColumns } from "./DownloadsTable";
import { OcrInstallDialog } from "./OcrInstallDialog";
import { TorrentAddDialog } from "./TorrentAddDialog";
import {
  STATUS_FILTERS,
  canExtract,
  canPause,
  canResume,
  isMissing,
  magnetFor,
  matchesStatus,
  type StatusFilter,
} from "./downloadItems";
import {
  asQuality,
  asTorrentAudioExtract,
  asTorrentSubExtract,
  detectAddKind,
  mediaHostLabel,
  mediaOptionsSummary,
  normalizeMediaOptions,
  normalizeTorrentOptions,
  persistMediaOptions,
  persistMode,
  persistTorrentOptions,
  readStoredMediaOptions,
  readStoredMode,
  readStoredTorrentOptions,
  selectTorrentFiles,
  wantsExtract,
} from "./downloadOptions";
import { formatSpeed } from "./format";
import {
  IconArrowDown,
  IconArrowUp,
  IconChevronDown,
  IconColumns,
  IconCopy,
  IconDownload,
  IconFolder,
  IconListRemove,
  IconPanel,
  IconPause,
  IconPlay,
  IconSearch,
  IconTracks,
  IconTrash,
  IconX,
} from "./icons";
import { PopupMenu, usePersistentState, type MenuEntry } from "./ui";
import type {
  DownloadAddKind,
  DownloadFile,
  DownloadItem,
  DownloadsSnapshot,
  MediaDownloadOptions,
  OcrInstallStatus,
  OcrPackOffer,
  TorrentDownloadOptions,
  TorrentFileFilter,
} from "./types";

interface Props {
  active: boolean;
}

type KindFilter = "all" | DownloadAddKind;

interface OcrPrompt {
  offers: OcrPackOffer[];
  /** Hay extracciones paradas esperando esta decisión. */
  waiting: boolean;
  /** Descarga a re-extraer al terminar (instalación pedida a mano). */
  item: DownloadItem | null;
}

type PendingTorrentFilter = {
  engineId: number;
  fileFilter: TorrentFileFilter;
  skipSamples: boolean;
  autoStart: boolean;
  includeSidecarSubs: boolean;
};

type MenuState = { x: number; y: number; entries: MenuEntry[] | "columns" } | null;

function isTorrentPath(path: string) {
  return path.toLowerCase().endsWith(".torrent");
}

function isTransientTorrentError(err: string | null) {
  if (!err) return false;
  const lower = err.toLowerCase();
  return (
    lower.includes("initializing") ||
    lower.includes("not resolved") ||
    lower.includes("already live")
  );
}

export function DownloadsView({ active }: Props) {
  const [snapshot, setSnapshot] = useState<DownloadsSnapshot | null>(null);
  const [mode, setMode] = useState<DownloadAddKind>(() => readStoredMode());
  const [source, setSource] = useState("");
  const [mediaOpts, setMediaOpts] = useState<MediaDownloadOptions>(() =>
    normalizeMediaOptions(readStoredMediaOptions()),
  );
  const [torrentOpts, setTorrentOpts] = useState<TorrentDownloadOptions>(() =>
    normalizeTorrentOptions(readStoredTorrentOptions()),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [focusId, setFocusId] = useState<string | null>(null);
  const [kindFilter, setKindFilter] = usePersistentState<KindFilter>("godconv-dl-kind-filter", "all", (raw) =>
    raw === "media" || raw === "torrent" ? raw : "all",
  );
  const [statusFilter, setStatusFilter] = usePersistentState<StatusFilter>(
    "godconv-dl-status-filter",
    "all",
    (raw) => (STATUS_FILTERS.some((entry) => entry.id === raw) ? (raw as StatusFilter) : "all"),
  );
  const [search, setSearch] = useState("");
  const [detailsOpen, setDetailsOpen] = usePersistentState("godconv-dl-details-open", true, (raw) => raw !== false);
  const [detailsHeight, setDetailsHeight] = usePersistentState("godconv-dl-details-h", 160, (raw) =>
    typeof raw === "number" && Number.isFinite(raw) ? Math.max(120, Math.min(600, raw)) : 160,
  );
  const [detailsTab, setDetailsTab] = usePersistentState<DetailsTab>("godconv-dl-details-tab", "general", (raw) =>
    raw === "files" || raw === "tracks" ? raw : "general",
  );
  const [menu, setMenu] = useState<MenuState>(null);
  const [pickerSource, setPickerSource] = useState<string | null>(null);
  const [pickerQueued, setPickerQueued] = useState(0);
  const [ocrPrompt, setOcrPrompt] = useState<OcrPrompt | null>(null);
  /** Esperas de OCR que el usuario cerró sin decidir; no se le vuelve a abrir solo. */
  const ocrDismissed = useRef(new Set<string>());
  const pendingFilters = useRef<PendingTorrentFilter[]>([]);
  const pickerQueue = useRef<string[]>([]);
  const pickerOpen = useRef(false);
  const columns = useDownloadColumns();

  const refresh = useCallback(async () => {
    try {
      const next = await invoke<DownloadsSnapshot>("downloads_snapshot");
      setSnapshot(next);
      if (next.session.error) setError(next.session.error);
      else {
        setError((prev) => (isTransientTorrentError(prev) ? null : prev));
      }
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

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), 6000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  const changeMode = (next: DownloadAddKind) => {
    if (next === mode) return;
    setMode(next);
    setError(null);
  };

  const selectOnly = useCallback((item: DownloadItem) => {
    setSelectedIds([item.id]);
    setFocusId(item.id);
  }, []);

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
            ? "Es un enlace de vídeo: he cambiado a YouTube y webs. Revisa las opciones y pulsa Descargar."
            : "Es un torrent: he cambiado a Torrent. Pulsa Añadir para elegir los archivos.",
        );
        setSource(trimmed);
        setError(null);
        return;
      }

      if (kind === "torrent") {
        const trimmedSource = trimmed;
        setSource("");
        setError(null);
        if (pickerOpen.current) {
          pickerQueue.current.push(trimmedSource);
          setPickerQueued(pickerQueue.current.length);
          setNotice(
            pickerQueue.current.length === 1
              ? "Hay otro torrent en el selector. Este espera en cola."
              : `${pickerQueue.current.length} torrents esperan en el selector.`,
          );
          return;
        }
        pickerOpen.current = true;
        setPickerSource(trimmedSource);
        setPickerQueued(0);
        return;
      }

      setBusy(true);
      setError(null);
      try {
        const item = await invoke<DownloadItem>("downloads_add", {
          req: {
            source: trimmed,
            outputDir: snapshot?.session.downloadDir ?? null,
            kind,
            media: kind === "media" ? mediaOpts : null,
            torrent: null,
          },
        });
        setSource("");
        selectOnly(item);
        setKindFilter((prev) => (prev === "all" || prev === item.kind ? prev : "all"));
        setStatusFilter("all");
        setNotice(`Añadido de ${mediaHostLabel(item.source)} · ${mediaOptionsSummary(mediaOpts)}.`);
        await refresh();
      } catch (err) {
        setError(String(err));
      } finally {
        setBusy(false);
      }
    },
    [mediaOpts, mode, refresh, selectOnly, setKindFilter, setStatusFilter, snapshot?.session.downloadDir],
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

  const items = useMemo(() => snapshot?.items ?? [], [snapshot]);
  const kindItems = useMemo(
    () => (kindFilter === "all" ? items : items.filter((item) => item.kind === kindFilter)),
    [items, kindFilter],
  );
  const statusCounts = useMemo(() => {
    const counts = {} as Record<StatusFilter, number>;
    for (const entry of STATUS_FILTERS) counts[entry.id] = kindItems.filter((item) => matchesStatus(item, entry.id)).length;
    return counts;
  }, [kindItems]);
  const visibleItems = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return kindItems.filter(
      (item) =>
        matchesStatus(item, statusFilter) &&
        (!needle ||
          item.name.toLowerCase().includes(needle) ||
          item.source.toLowerCase().includes(needle) ||
          item.infoHash.toLowerCase().includes(needle)),
    );
  }, [kindItems, search, statusFilter]);

  const selectedSet = useMemo(() => {
    const visible = new Set(visibleItems.map((item) => item.id));
    return new Set(selectedIds.filter((id) => visible.has(id)));
  }, [selectedIds, visibleItems]);
  const selectedItems = useMemo(
    () => visibleItems.filter((item) => selectedSet.has(item.id)),
    [selectedSet, visibleItems],
  );
  const focused =
    visibleItems.find((item) => item.id === focusId && selectedSet.has(item.id)) ?? selectedItems[0] ?? null;

  const ocrWaiting = useMemo(() => {
    const byCap = new Map<string, OcrPackOffer>();
    const names: string[] = [];
    for (const item of items) {
      if (item.extractStatus !== "needs_ocr" || !item.extractOcrOffer?.length) continue;
      names.push(item.name);
      for (const offer of item.extractOcrOffer) byCap.set(offer.capability, offer);
    }
    const offers = [...byCap.values()].sort((a, b) => a.label.localeCompare(b.label));
    return { offers, names, key: offers.map((offer) => offer.capability).join(",") };
  }, [items]);

  useEffect(() => {
    if (!active || ocrPrompt || !ocrWaiting.key || ocrDismissed.current.has(ocrWaiting.key)) return;
    setOcrPrompt({ offers: ocrWaiting.offers, waiting: true, item: null });
  }, [active, ocrPrompt, ocrWaiting]);

  const openOcrPrompt = (item: DownloadItem, offers: OcrPackOffer[], waiting: boolean) => {
    setOcrPrompt(
      waiting
        ? { offers: ocrWaiting.offers.length ? ocrWaiting.offers : offers, waiting, item: null }
        : { offers, waiting, item },
    );
  };

  const closeOcrPrompt = (remember: boolean) => {
    if (remember && ocrPrompt?.waiting && ocrWaiting.key) ocrDismissed.current.add(ocrWaiting.key);
    setOcrPrompt(null);
  };

  const declineOcr = async () => {
    const prompt = ocrPrompt;
    // La cola aún puede traer la espera vieja hasta el siguiente refresco.
    if (ocrWaiting.key) ocrDismissed.current.add(ocrWaiting.key);
    setOcrPrompt(null);
    if (!prompt?.waiting) return;
    try {
      await invoke("downloads_ocr_decline", { capabilities: prompt.offers.map((offer) => offer.capability) });
      setNotice("Se sigue sin instalar: esos subtítulos saldrán con OCR aproximado o como imagen (.sup).");
      await refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const ocrFinished = (status: OcrInstallStatus) => {
    const prompt = ocrPrompt;
    if (ocrWaiting.key) ocrDismissed.current.add(ocrWaiting.key);
    setOcrPrompt(null);
    if (prompt?.item && status.installed.length > 0) extractWithSaved(prompt.item);
    void refresh();
  };

  useEffect(() => {
    const pending = pendingFilters.current;
    if (pending.length === 0) return;
    const still: PendingTorrentFilter[] = [];
    for (const entry of pending) {
      const item = items.find((it) => it.kind === "torrent" && it.engineId === entry.engineId);
      if (!item) continue;
      if (item.files.length === 0 || item.status === "checking" || item.status === "queued") {
        still.push(entry);
        continue;
      }
      void (async () => {
        const ids = selectTorrentFiles(item.files, entry.fileFilter, entry.skipSamples, entry.includeSidecarSubs);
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
          const message = String(err);
          if (isTransientTorrentError(message)) {
            pendingFilters.current.push(entry);
            return;
          }
          setError(message);
        }
      })();
    }
    pendingFilters.current = still;
  }, [items, refresh]);

  const runAction = async (action: "start" | "pause" | "forget" | "delete", targets: DownloadItem[]) => {
    if (targets.length === 0) return;
    setError(null);
    const failures: string[] = [];
    for (const item of targets) {
      try {
        const cmd = item.kind === "media" ? `media_${action}` : `torrent_${action}`;
        await invoke(cmd, { id: item.engineId });
      } catch (err) {
        failures.push(String(err));
      }
    }
    if (action === "forget" || action === "delete") {
      const gone = new Set(targets.map((item) => item.id));
      setSelectedIds((prev) => prev.filter((id) => !gone.has(id)));
      setFocusId((prev) => (prev && gone.has(prev) ? null : prev));
    }
    if (failures.length > 0) setError(failures[0]!);
    await refresh();
  };

  const confirmRemove = (targets: DownloadItem[], withData: boolean) => {
    if (targets.length === 0) return;
    const what = targets.length === 1 ? `«${targets[0]!.name}»` : `${targets.length} descargas`;
    const message = withData
      ? `¿Borrar ${what} y sus archivos del disco?`
      : `¿Quitar ${what} de la lista? Los archivos se quedan en el disco.`;
    if (window.confirm(message)) void runAction(withData ? "delete" : "forget", targets);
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

  const applyFileSelection = async (item: DownloadItem, filter: TorrentFileFilter, skipSamples: boolean) => {
    const ids = selectTorrentFiles(
      item.files,
      filter,
      skipSamples,
      wantsExtract(item.extractSubtitles) || wantsExtract(torrentOpts.extractSubtitles),
    );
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

  const extractTracks = async (item: DownloadItem, choice: ExtractChoice) => {
    if (!wantsExtract(choice.extractAudio) && !wantsExtract(choice.extractSubtitles)) {
      setError("Elige si quieres el audio, los subtítulos o los dos, y en qué formato.");
      return;
    }
    setError(null);
    try {
      await invoke("torrent_extract_tracks", {
        id: item.engineId,
        extractAudio: choice.extractAudio,
        extractSubtitles: choice.extractSubtitles,
        extractAudioQuality: choice.extractAudioQuality,
      });
      setNotice("Sacando el audio y los subtítulos a archivos sueltos, aparte del vídeo…");
      await refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const extractWithSaved = (item: DownloadItem) => {
    const audio = wantsExtract(item.extractAudio) ? item.extractAudio : torrentOpts.extractAudio;
    const subs = wantsExtract(item.extractSubtitles) ? item.extractSubtitles : torrentOpts.extractSubtitles;
    void extractTracks(item, {
      extractAudio: asTorrentAudioExtract(audio),
      extractSubtitles: asTorrentSubExtract(subs),
      extractAudioQuality: asQuality(item.extractAudioQuality || torrentOpts.extractAudioQuality),
    });
  };

  const askExtract = (targets: DownloadItem[]) => {
    const ready = targets.filter(canExtract);
    if (ready.length === 0) return;
    const configured = ready.some(
      (item) =>
        wantsExtract(item.extractAudio) ||
        wantsExtract(item.extractSubtitles) ||
        wantsExtract(torrentOpts.extractAudio) ||
        wantsExtract(torrentOpts.extractSubtitles),
    );
    if (!configured) {
      selectOnly(ready[0]!);
      setDetailsOpen(true);
      setDetailsTab("tracks");
      setNotice(
        "Esto saca el audio y los subtítulos del vídeo a archivos sueltos, para tenerlos aparte. Elige el formato y pulsa Sacar ahora.",
      );
      return;
    }
    ready.forEach(extractWithSaved);
  };

  const revealFile = async (item: DownloadItem, file: DownloadFile | undefined) => {
    try {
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

  const locateFiles = async (item: DownloadItem) => {
    const selected = await open({
      directory: true,
      defaultPath: item.outputDir,
      title: "Carpeta donde están ahora los archivos",
    });
    if (typeof selected !== "string" || !selected) return;
    try {
      const result = await invoke<{ moved: number; missing: number }>("torrent_locate_files", {
        id: item.engineId,
        dir: selected,
      });
      if (result.missing === 0) setNotice(`Archivos recuperados (${result.moved}). Ya puedes reanudar el torrent.`);
      else if (result.moved > 0) setNotice(`Recuperados ${result.moved}; aún faltan ${result.missing}.`);
      else setError("No encontré en esa carpeta ningún archivo que falte (mismo nombre y tamaño).");
      await refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const openFolder = (item: DownloadItem) =>
    void revealFile(item, item.files.find((entry) => entry.included) ?? item.files[0]);

  const copyText = async (text: string, what: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setNotice(`${what} copiado al portapapeles.`);
    } catch (err) {
      setError(String(err));
    }
  };

  const openRowMenu = (event: MouseEvent, item: DownloadItem) => {
    const targets = selectedSet.has(item.id) ? selectedItems : [item];
    const many = targets.length > 1;
    const entries: MenuEntry[] = [];
    if (many) entries.push({ kind: "header", label: `${targets.length} seleccionadas` });
    entries.push(
      {
        kind: "item",
        label: "Reanudar",
        icon: <IconPlay className="h-3.5 w-3.5" />,
        disabled: !targets.some(canResume),
        onSelect: () => void runAction("start", targets.filter(canResume)),
      },
      {
        kind: "item",
        label: "Pausar",
        icon: <IconPause className="h-3.5 w-3.5" />,
        disabled: !targets.some(canPause),
        onSelect: () => void runAction("pause", targets.filter(canPause)),
      },
      { kind: "separator" },
      {
        kind: "item",
        label: "Abrir carpeta",
        icon: <IconFolder className="h-3.5 w-3.5" />,
        onSelect: () => openFolder(item),
      },
      {
        kind: "item",
        label: item.kind === "torrent" ? "Copiar magnet" : "Copiar enlace",
        icon: <IconCopy className="h-3.5 w-3.5" />,
        onSelect: () =>
          void copyText(
            targets.map((entry) => (entry.kind === "torrent" ? magnetFor(entry) : entry.source)).join("\n"),
            item.kind === "torrent" ? "Magnet" : "Enlace",
          ),
      },
      ...(isMissing(item)
        ? [
            {
              kind: "item" as const,
              label: "Buscar archivos…",
              icon: <IconFolder className="h-3.5 w-3.5" />,
              onSelect: () => void locateFiles(item),
            },
          ]
        : []),
      {
        kind: "item",
        label: "Copiar nombre",
        onSelect: () => void copyText(targets.map((entry) => entry.name).join("\n"), "Nombre"),
      },
    );
    if (item.kind === "torrent") {
      entries.push(
        { kind: "separator" },
        {
          kind: "item",
          label: "Sacar audio y subtítulos",
          icon: <IconTracks className="h-3.5 w-3.5" />,
          disabled: !targets.some(canExtract) || targets.every((entry) => entry.extractStatus === "extracting"),
          onSelect: () => askExtract(targets),
        },
      );
    }
    entries.push({
      kind: "item",
      label: "Ver pistas originales",
      icon: <IconTracks className="h-3.5 w-3.5" />,
      onSelect: () => {
        selectOnly(item);
        setDetailsOpen(true);
        setDetailsTab("tracks");
      },
    });
    entries.push(
      { kind: "separator" },
      {
        kind: "item",
        label: "Quitar de la lista",
        icon: <IconListRemove className="h-3.5 w-3.5" />,
        onSelect: () => confirmRemove(targets, false),
      },
      {
        kind: "item",
        label: "Borrar con archivos",
        icon: <IconTrash className="h-3.5 w-3.5" />,
        danger: true,
        onSelect: () => confirmRemove(targets, true),
      },
    );
    setMenu({ x: event.clientX, y: event.clientY, entries });
  };

  const openColumnsMenu = (event: MouseEvent) => {
    event.preventDefault();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const fromButton = event.type === "click";
    setMenu({
      x: fromButton ? rect.right - 200 : event.clientX,
      y: fromButton ? rect.bottom + 4 : event.clientY,
      entries: "columns",
    });
  };

  const startDetailsResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    const handle = event.currentTarget;
    handle.setPointerCapture(event.pointerId);
    const startY = event.clientY;
    const startHeight = detailsHeight;
    const move = (ev: PointerEvent) => {
      setDetailsHeight(Math.max(120, Math.min(600, Math.round(startHeight - (ev.clientY - startY)))));
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  };

  const session = snapshot?.session;
  const liveCount = items.filter((item) => item.status === "downloading" || item.status === "seeding").length;
  const mediaCount = items.filter((item) => item.kind === "media").length;
  const torrentCount = items.length - mediaCount;
  const totalDown = items.reduce((sum, item) => sum + item.downSpeed, 0);
  const totalUp = items.reduce((sum, item) => sum + item.upSpeed, 0);
  const anyResumable = selectedItems.some(canResume);
  const anyPausable = selectedItems.some(canPause);
  const engineNotice =
    session && !session.ready && !session.error ? "Arrancando motor BitTorrent…" : null;

  return (
    <div className="flex h-full min-w-0 flex-1 flex-col bg-canvas">
      <header className="flex items-center justify-between gap-4 border-b border-line bg-header px-5 py-2.5">
        <div className="flex items-baseline gap-3">
          <h1 className="text-base font-semibold tracking-tight text-ink">Descargas</h1>
          <p className="text-xs text-faint">YouTube, webs y torrents en una sola cola</p>
        </div>
        <div className="flex flex-wrap items-center gap-1.5 text-xs tabular-nums">
          <span className="inline-flex items-center gap-1 rounded-lg bg-raised px-2 py-1 text-mute ring-1 ring-line">
            <IconArrowDown className="h-3.5 w-3.5 text-accent" />
            {formatSpeed(Math.max(totalDown, session?.downSpeed ?? 0))}
          </span>
          <span className="inline-flex items-center gap-1 rounded-lg bg-raised px-2 py-1 text-mute ring-1 ring-line">
            <IconArrowUp className="h-3.5 w-3.5 text-ok" />
            {formatSpeed(Math.max(totalUp, session?.upSpeed ?? 0))}
          </span>
          <span className="rounded-lg bg-raised px-2 py-1 text-mute ring-1 ring-line">
            {liveCount} activas · {items.length} en total
          </span>
        </div>
      </header>

      <div className="flex min-h-0 flex-1 flex-col gap-3 px-5 py-3">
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
          notice={notice ?? engineNotice}
          error={error}
          onBrowseFolder={() => void browseFolder()}
          onBrowseTorrent={() => void browseTorrent()}
          onSubmit={() => void addSource(source)}
        />

        <section className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl border border-line bg-card">
          <div className="@container flex items-center gap-1 border-b border-line px-2 py-1.5">
            <ToolButton
              icon={<IconPlay className="h-3.5 w-3.5" />}
              label="Reanudar"
              disabled={!anyResumable}
              onClick={() => void runAction("start", selectedItems.filter(canResume))}
            />
            <ToolButton
              icon={<IconPause className="h-3.5 w-3.5" />}
              label="Pausar"
              disabled={!anyPausable}
              onClick={() => void runAction("pause", selectedItems.filter(canPause))}
            />
            <Divider />
            <ToolButton
              icon={<IconFolder className="h-3.5 w-3.5" />}
              label="Carpeta"
              disabled={!focused}
              onClick={() => focused && openFolder(focused)}
            />
            {focused && isMissing(focused) ? (
              <ToolButton
                icon={<IconFolder className="h-3.5 w-3.5" />}
                label="Buscar archivos"
                title="Indica la carpeta donde están ahora los archivos y se devuelven a su sitio, sin descargar nada."
                onClick={() => void locateFiles(focused)}
              />
            ) : null}
            <ToolButton
              icon={<IconTracks className="h-3.5 w-3.5" />}
              label="Sacar pistas"
              title={
                selectedItems.some(canExtract)
                  ? "Saca el audio y los subtítulos de cada vídeo ya descargado a archivos sueltos, para oírlos o leerlos aparte del vídeo."
                  : "Cuando un torrent termine, aquí sacas su audio y sus subtítulos a archivos sueltos, aparte del vídeo."
              }
              disabled={!selectedItems.some(canExtract)}
              onClick={() => askExtract(selectedItems)}
            />
            <Divider />
            <ToolButton
              icon={<IconListRemove className="h-3.5 w-3.5" />}
              label="Quitar"
              disabled={selectedItems.length === 0}
              onClick={() => confirmRemove(selectedItems, false)}
            />
            <ToolButton
              icon={<IconTrash className="h-3.5 w-3.5" />}
              label="Borrar"
              danger
              disabled={selectedItems.length === 0}
              onClick={() => confirmRemove(selectedItems, true)}
            />
            <div className="ml-auto flex items-center gap-1.5">
              <FilterSelect
                label="Estado"
                value={statusFilter}
                onChange={setStatusFilter}
                options={STATUS_FILTERS.map((entry) => ({
                  value: entry.id,
                  label: `${entry.label} (${statusCounts[entry.id]})`,
                }))}
              />
              <FilterSelect
                label="Tipo"
                value={kindFilter}
                onChange={setKindFilter}
                options={[
                  { value: "all", label: `Todo (${items.length})` },
                  { value: "media", label: `Web (${mediaCount})` },
                  { value: "torrent", label: `Torrent (${torrentCount})` },
                ]}
              />
              <label className="relative flex items-center">
                <IconSearch className="pointer-events-none absolute left-2 h-3.5 w-3.5 text-faint" />
                <input
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Buscar"
                  className="h-7 w-28 rounded-lg border border-line bg-raised pl-7 pr-6 text-xs text-ink outline-none transition-[width] placeholder:text-faint focus:w-48 focus:border-accent"
                />
                {search ? (
                  <button
                    type="button"
                    onClick={() => setSearch("")}
                    className="absolute right-1.5 text-faint hover:text-ink"
                    aria-label="Limpiar búsqueda"
                  >
                    <IconX className="h-3 w-3" />
                  </button>
                ) : null}
              </label>
              <ToolButton
                icon={<IconColumns className="h-3.5 w-3.5" />}
                label="Columnas"
                onClick={openColumnsMenu}
              />
            </div>
          </div>

          <DownloadsTable
            items={visibleItems}
            columns={columns}
            selectedIds={selectedSet}
            focusId={focused?.id ?? null}
            onSelect={(ids, focus) => {
              setSelectedIds(ids);
              setFocusId(focus);
            }}
            onOpen={openFolder}
            onRowMenu={openRowMenu}
            onHeaderMenu={openColumnsMenu}
            onDeleteKey={() => confirmRemove(selectedItems, false)}
            empty={
              <div className="flex flex-col items-center justify-center gap-2 px-6 py-10 text-center">
                <span className="flex h-10 w-10 items-center justify-center rounded-2xl bg-raised text-accent">
                  <IconDownload className="h-5 w-5" />
                </span>
                <p className="text-sm text-ink">
                  {items.length === 0 ? "Todavía no hay descargas" : "Nada coincide con este filtro"}
                </p>
                <p className="max-w-sm text-xs text-faint">
                  {items.length === 0
                    ? "Pega un enlace de YouTube o un magnet arriba, o arrastra un .torrent a la ventana."
                    : "Cambia el filtro de estado, el tipo o la búsqueda."}
                </p>
              </div>
            }
          />

          {detailsOpen ? (
            <div
              className="flex shrink-0 flex-col border-t border-line"
              style={{ height: detailsHeight, maxHeight: "50%" }}
            >
              <div
                role="separator"
                aria-orientation="horizontal"
                onPointerDown={startDetailsResize}
                className="-mt-1 h-2 shrink-0 cursor-row-resize"
              />
              <div className="-mt-1 min-h-0 flex-1">
                {focused ? (
                  <DownloadDetails
                    item={focused}
                    tab={detailsTab}
                    onTab={setDetailsTab}
                    selectionCount={selectedItems.length}
                    onToggleFile={(item, index, included) => void toggleFile(item, index, included)}
                    onApplyFiles={(item, filter, skip) => void applyFileSelection(item, filter, skip)}
                    onOpenFolder={openFolder}
                    onReveal={(item, file) => void revealFile(item, file)}
                    onCopy={(text, what) => void copyText(text, what)}
                    onInstallOcr={openOcrPrompt}
                  />
                ) : (
                  <div className="flex h-full items-center justify-center px-6 text-center text-xs text-faint">
                    Selecciona una descarga para ver su estado, archivos y pistas. Clic derecho para más acciones.
                  </div>
                )}
              </div>
            </div>
          ) : null}

          <div className="flex items-center gap-3 border-t border-line bg-raised/40 px-3 py-1 text-[11px] tabular-nums text-faint">
            <span>
              {visibleItems.length} {visibleItems.length === 1 ? "elemento" : "elementos"}
              {selectedItems.length > 0 ? ` · ${selectedItems.length} seleccionados` : ""}
            </span>
            <span className="hidden sm:inline">
              Ctrl/Mayús para selección múltiple · doble clic abre la carpeta · clic derecho para más
            </span>
            <button
              type="button"
              onClick={() => setDetailsOpen(!detailsOpen)}
              className={`ml-auto inline-flex items-center gap-1 rounded px-1.5 py-0.5 hover:bg-hover hover:text-ink ${
                detailsOpen ? "text-mute" : ""
              }`}
              title={detailsOpen ? "Ocultar detalles" : "Mostrar detalles"}
            >
              <IconPanel className="h-3 w-3" />
              Detalles
            </button>
          </div>
        </section>
      </div>

      {menu ? (
        <PopupMenu
          x={menu.x}
          y={menu.y}
          entries={menu.entries === "columns" ? columns.menuEntries : menu.entries}
          onClose={() => setMenu(null)}
        />
      ) : null}

      {pickerSource ? (
        <TorrentAddDialog
          key={pickerSource}
          source={pickerSource}
          downloadDir={session?.downloadDir ?? ""}
          torrent={torrentOpts}
          queued={pickerQueued}
          onClose={() => {
            const next = pickerQueue.current.shift() ?? null;
            pickerOpen.current = next != null;
            setPickerQueued(pickerQueue.current.length);
            setPickerSource(next);
          }}
          onAdded={(item) => {
            selectOnly(item);
            setKindFilter((prev) => (prev === "all" || prev === "torrent" ? prev : "all"));
            setStatusFilter("all");
            setNotice(
              item.status === "paused"
                ? `Torrent en pausa: ${item.name}.`
                : `Descargando: ${item.name}.`,
            );
            const next = pickerQueue.current.shift() ?? null;
            pickerOpen.current = next != null;
            setPickerQueued(pickerQueue.current.length);
            setPickerSource(next);
            void refresh();
          }}
        />
      ) : null}

      {ocrPrompt && !pickerSource ? (
        <OcrInstallDialog
          offers={ocrPrompt.offers}
          context={
            ocrPrompt.item
              ? `En «${ocrPrompt.item.name}» algunos subtítulos salieron con OCR aproximado o como imagen.`
              : ocrWaiting.names.length === 1
                ? `Se están sacando los subtítulos de «${ocrWaiting.names[0]}».`
                : `Se están sacando los subtítulos de ${ocrWaiting.names.length} descargas.`
          }
          declineLabel={ocrPrompt.waiting ? "Seguir sin instalar" : "Cancelar"}
          onDecline={() => (ocrPrompt.waiting ? void declineOcr() : closeOcrPrompt(false))}
          onDismiss={() => closeOcrPrompt(true)}
          onFinished={ocrFinished}
        />
      ) : null}
    </div>
  );
}

function ToolButton({
  icon,
  label,
  title,
  onClick,
  disabled = false,
  danger = false,
}: {
  icon: ReactNode;
  label: string;
  title?: string;
  onClick: (event: MouseEvent) => void;
  disabled?: boolean;
  danger?: boolean;
}) {
  const hint = title ?? label;
  const button = (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={disabled ? undefined : hint}
      className={`inline-flex h-7 items-center gap-1.5 rounded-lg px-2 text-xs transition hover:bg-hover disabled:cursor-not-allowed disabled:opacity-35 disabled:hover:bg-transparent ${
        danger ? "text-danger" : "text-ink"
      }`}
    >
      {icon}
      <span className="hidden @4xl:inline">{label}</span>
    </button>
  );
  // Un botón desactivado no muestra el texto de ayuda; el span sí.
  return disabled ? (
    <span title={hint} className="inline-flex">
      {button}
    </span>
  ) : (
    button
  );
}

function FilterSelect<T extends string>({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: T;
  onChange: (value: T) => void;
  options: { value: T; label: string }[];
}) {
  const filtered = value !== "all";
  return (
    <label className="relative flex items-center" title={`Filtrar por ${label.toLowerCase()}`}>
      <span className="sr-only">{label}</span>
      <select
        value={value}
        onChange={(e) => onChange(e.target.value as T)}
        className={`h-7 appearance-none rounded-lg border pl-2 pr-6 text-xs outline-none focus:border-accent ${
          filtered ? "border-accent/60 bg-accent/10 font-medium text-accent" : "border-line bg-raised text-ink"
        }`}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      <IconChevronDown className="pointer-events-none absolute right-1.5 h-3.5 w-3.5 text-faint" />
    </label>
  );
}

function Divider() {
  return <span className="mx-0.5 h-4 w-px bg-line" />;
}
