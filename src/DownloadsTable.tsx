import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { mediaOptionsSummary, torrentExtractSummary } from "./downloadOptions";
import {
  statusLabel,
  displayStatus,
  itemKindLabel,
  remainingBytes,
  shareRatio,
  shownPercent,
  statusDot,
  statusTone,
  torrentExtractPlan,
} from "./downloadItems";
import { formatBytes, formatEta, formatSpeed } from "./format";
import { useI18n } from "./i18n";
import type { Messages } from "./i18n/es";
import { IconGlobe, IconMagnet } from "./icons";
import { integrityBusy, integrityStatusText, isBadVerdict, verdictTone } from "./integrity";
import { usePersistentState, type MenuEntry } from "./ui";
import type { DownloadItem } from "./types";

export type ColumnId =
  | "name"
  | "source"
  | "status"
  | "progress"
  | "size"
  | "done"
  | "remaining"
  | "down"
  | "up"
  | "eta"
  | "peers"
  | "uploaded"
  | "ratio"
  | "files"
  | "format"
  | "tracks"
  | "integrity"
  | "folder";

type SortValue = number | string | null;

type Fields = Messages["downloads"]["fields"];

interface ColumnDef {
  id: ColumnId;
  /** Clave del texto de la cabecera; `menuLabel`, la del nombre largo para el menú y la ayuda. */
  label: keyof Fields;
  menuLabel?: keyof Fields;
  width: number;
  sort: (item: DownloadItem) => SortValue;
  render: (item: DownloadItem, t: Messages) => ReactNode;
}

function columnLabel(col: ColumnDef, t: Messages) {
  return t.downloads.fields[col.label];
}

function columnMenuLabel(col: ColumnDef, t: Messages) {
  return t.downloads.fields[col.menuLabel ?? col.label];
}

const dim = <span className="text-faint">—</span>;

function speedCell(value: number) {
  return value > 0 ? formatSpeed(value) : <span className="text-faint">·</span>;
}

const COLUMNS: ColumnDef[] = [
  {
    id: "name",
    label: "name",
    width: 180,
    sort: (item) => item.name.toLowerCase(),
    render: (item, t) => (
      <span className="flex min-w-0 items-center gap-2">
        {item.kind === "torrent" ? (
          <IconMagnet className="h-3.5 w-3.5 shrink-0 text-faint" />
        ) : (
          <IconGlobe className="h-3.5 w-3.5 shrink-0 text-faint" />
        )}
        <span className="truncate text-ink" title={item.name}>
          {item.name}
        </span>
        {item.integrity?.status === "done" && isBadVerdict(item.integrity.verdict) ? (
          <span
            className="shrink-0 rounded bg-danger/15 px-1 text-[10px] font-medium text-danger"
            title={item.integrity.summary ?? undefined}
          >
            {t.integrity.verdict.damaged}
          </span>
        ) : null}
      </span>
    ),
  },
  {
    id: "source",
    label: "source",
    width: 90,
    sort: (item) => itemKindLabel(item),
    render: (item) => <span className="text-mute">{itemKindLabel(item)}</span>,
  },
  {
    id: "status",
    label: "status",
    width: 180,
    sort: (item) => statusLabel(displayStatus(item)),
    render: (item) => {
      const shown = displayStatus(item);
      return (
        <span
          className={`flex items-center gap-1.5 ${statusTone(shown)}`}
          title={
            item.extractStage && (item.status === "checking" || item.status === "downloading")
              ? item.extractStage
              : (item.error ?? (shown === "extracting" || shown === "transcribing" ? item.extractStage : null) ?? undefined)
          }
        >
          <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${statusDot(shown)}`} />
          <span className="truncate">
            {item.extractStage &&
            (item.status === "checking" || item.status === "downloading" || shown === "transcribing")
              ? item.extractStage
              : statusLabel(shown)}
          </span>
        </span>
      );
    },
  },
  {
    id: "progress",
    label: "progress",
    width: 128,
    sort: (item) => shownPercent(item),
    render: (item) => {
      const pct = shownPercent(item);
      const bar =
        item.status === "error" || item.status === "missing"
          ? "bg-danger"
          : (item.status === "seeding" || item.status === "done") && displayStatus(item) === item.status
            ? "bg-ok"
            : item.status === "paused"
              ? "bg-faint"
              : "bg-accent";
      return (
        <span className="flex items-center gap-2">
          <span className="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-raised">
            <span
              className={`block h-full rounded-full ${bar} ${item.status === "checking" ? "animate-pulse" : ""}`}
              style={{ width: `${Math.max(pct, item.status === "checking" ? 8 : 0)}%` }}
            />
          </span>
          <span className="w-10 shrink-0 text-right text-mute">
            {pct >= 100 ? "100%" : `${pct.toFixed(pct >= 10 ? 0 : 1)}%`}
          </span>
        </span>
      );
    },
  },
  {
    id: "size",
    label: "size",
    width: 76,
    sort: (item) => item.totalBytes,
    render: (item) => (item.totalBytes > 0 ? formatBytes(item.totalBytes) : dim),
  },
  {
    id: "done",
    label: "downloaded",
    width: 84,
    sort: (item) => item.downloadedBytes,
    render: (item) => formatBytes(item.downloadedBytes),
  },
  {
    id: "remaining",
    label: "remaining",
    width: 76,
    sort: (item) => remainingBytes(item),
    render: (item) => (item.totalBytes > 0 ? formatBytes(remainingBytes(item)) : dim),
  },
  {
    id: "down",
    label: "down",
    menuLabel: "downSpeed",
    width: 80,
    sort: (item) => item.downSpeed,
    render: (item) => <span className={item.downSpeed > 0 ? "text-accent-ink" : ""}>{speedCell(item.downSpeed)}</span>,
  },
  {
    id: "up",
    label: "up",
    menuLabel: "upSpeed",
    width: 80,
    sort: (item) => item.upSpeed,
    render: (item) =>
      item.kind === "torrent" ? <span className={item.upSpeed > 0 ? "text-ok" : ""}>{speedCell(item.upSpeed)}</span> : dim,
  },
  {
    id: "eta",
    label: "time",
    menuLabel: "timeLeft",
    width: 66,
    sort: (item) => (item.etaSecs != null && (item.status === "downloading" || item.status === "transcribing") ? item.etaSecs : null),
    render: (item) =>
      (item.status === "downloading" || item.status === "transcribing") && item.etaSecs != null
        ? formatEta(item.etaSecs)
        : item.status === "downloading"
          ? "∞"
          : dim,
  },
  {
    id: "peers",
    label: "peers",
    menuLabel: "peersMenu",
    width: 72,
    sort: (item) => (item.kind === "torrent" ? item.peersLive ?? 0 : null),
    render: (item, t) =>
      item.kind === "torrent" ? (
        <span title={t.downloads.table.peersTitle(item.peersLive ?? 0, item.peersConnecting ?? 0, item.peersSeen ?? 0)}>
          {item.peersLive ?? 0}
          <span className="text-faint"> ({item.peersSeen ?? 0})</span>
        </span>
      ) : (
        dim
      ),
  },
  {
    id: "uploaded",
    label: "uploaded",
    menuLabel: "totalUploaded",
    width: 76,
    sort: (item) => (item.kind === "torrent" ? item.uploadedBytes : null),
    render: (item) => (item.kind === "torrent" ? formatBytes(item.uploadedBytes) : dim),
  },
  {
    id: "ratio",
    label: "ratio",
    width: 56,
    sort: (item) => shareRatio(item),
    render: (item) => {
      const ratio = shareRatio(item);
      if (ratio == null) return dim;
      return <span className={ratio >= 1 ? "text-ok" : ""}>{Number.isFinite(ratio) ? ratio.toFixed(2) : "∞"}</span>;
    },
  },
  {
    id: "files",
    label: "files",
    width: 68,
    sort: (item) => item.files.filter((file) => file.included).length,
    render: (item) => {
      if (item.files.length === 0) return dim;
      const picked = item.files.filter((file) => file.included).length;
      return item.kind === "torrent" && picked !== item.files.length ? `${picked}/${item.files.length}` : item.files.length;
    },
  },
  {
    id: "format",
    label: "format",
    menuLabel: "formatMenu",
    width: 170,
    sort: (item) => (item.kind === "media" ? mediaOptionsSummary(item.mediaOptions) : torrentExtractPlan(item)),
    render: (item) => {
      const text = item.kind === "media" ? mediaOptionsSummary(item.mediaOptions) : torrentExtractPlan(item);
      return text ? (
        <span className="block truncate text-mute" title={text}>
          {text}
        </span>
      ) : (
        dim
      );
    },
  },
  {
    id: "tracks",
    label: "tracks",
    menuLabel: "tracksMenu",
    width: 150,
    sort: (item) => (item.kind === "torrent" ? torrentExtractSummary(item) : null),
    render: (item) => {
      const text = item.kind === "torrent" ? torrentExtractSummary(item) : null;
      if (!text) return dim;
      const tone =
        item.extractStatus === "error"
          ? "text-danger"
          : item.extractStatus === "done"
            ? "text-ok"
            : item.extractStatus === "needs_ocr"
              ? "text-accent-ink"
              : "text-mute";
      return (
        <span
          className={`block truncate ${tone}`}
          title={[item.extractError ?? text, ...(item.extractNotes ?? [])].join("\n")}
        >
          {text}
        </span>
      );
    },
  },
  {
    id: "integrity",
    label: "integrity",
    menuLabel: "integrityMenu",
    width: 170,
    sort: (item) => integrityStatusText(item.integrity),
    render: (item) => {
      const integrity = item.integrity;
      const text = integrityStatusText(integrity);
      if (!integrity || !text) return dim;
      const tone =
        integrity.status === "done"
          ? verdictTone(integrity.verdict)
          : integrity.status === "error"
            ? "text-danger"
            : integrityBusy(integrity)
              ? "text-ink"
              : "text-faint";
      return (
        <span className={`block truncate ${tone}`} title={integrity.summary ?? integrity.error ?? text}>
          {text}
        </span>
      );
    },
  },
  {
    id: "folder",
    label: "folder",
    width: 200,
    sort: (item) => item.outputDir.toLowerCase(),
    render: (item) => (
      <span className="block truncate text-mute" title={item.outputDir}>
        {item.outputDir}
      </span>
    ),
  },
];

const COLUMN_MAP = new Map(COLUMNS.map((col) => [col.id, col]));
const DEFAULT_VISIBLE: ColumnId[] = ["name", "status", "progress", "size", "down", "up", "eta", "peers", "integrity"];
const ABSOLUTE_MIN = 56;
const ABSOLUTE_MAX = 720;
const COLUMN_LIMITS: Partial<Record<ColumnId, { min?: number; max?: number }>> = {
  name: { min: 140, max: 960 },
  status: { min: 92 },
  progress: { min: 108 },
  format: { min: 96 },
  tracks: { min: 96 },
  integrity: { min: 96 },
  folder: { min: 120, max: 960 },
};

function columnLimits(id: ColumnId) {
  const extra = COLUMN_LIMITS[id];
  return { min: extra?.min ?? ABSOLUTE_MIN, max: extra?.max ?? ABSOLUTE_MAX };
}

function clampColumnWidth(col: ColumnDef, value: number) {
  const { min, max } = columnLimits(col.id);
  return Math.max(min, Math.min(max, Math.round(value)));
}

export interface SortState {
  id: ColumnId;
  dir: "asc" | "desc";
}

function sanitizeVisible(raw: unknown): ColumnId[] {
  if (!Array.isArray(raw)) return DEFAULT_VISIBLE;
  const ids = raw.filter((id): id is ColumnId => typeof id === "string" && COLUMN_MAP.has(id as ColumnId));
  if (!ids.includes("name")) ids.unshift("name");
  return ids;
}

function sanitizeWidths(raw: unknown): Partial<Record<ColumnId, number>> {
  if (!raw || typeof raw !== "object") return {};
  const out: Partial<Record<ColumnId, number>> = {};
  for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
    const col = COLUMN_MAP.get(key as ColumnId);
    if (col && typeof value === "number" && Number.isFinite(value)) {
      out[col.id] = clampColumnWidth(col, value);
    }
  }
  return out;
}

function sanitizeSort(raw: unknown): SortState | null {
  if (!raw || typeof raw !== "object") return null;
  const { id, dir } = raw as Partial<SortState>;
  if (!id || !COLUMN_MAP.has(id) || (dir !== "asc" && dir !== "desc")) return null;
  return { id, dir };
}

export function useDownloadColumns() {
  const { t } = useI18n();
  const [visible, setVisible] = usePersistentState<ColumnId[]>("godconv-dl-columns", DEFAULT_VISIBLE, sanitizeVisible);
  const [widths, setWidths] = usePersistentState<Partial<Record<ColumnId, number>>>(
    "godconv-dl-widths",
    {},
    sanitizeWidths,
  );
  const [sort, setSort] = usePersistentState<SortState | null>("godconv-dl-sort", null, sanitizeSort);

  const toggle = useCallback(
    (id: ColumnId) => {
      if (id === "name") return;
      setVisible((prev) => {
        if (prev.includes(id)) return prev.filter((entry) => entry !== id);
        const order = COLUMNS.map((col) => col.id);
        return [...prev, id].sort((a, b) => order.indexOf(a) - order.indexOf(b));
      });
    },
    [setVisible],
  );

  const reset = useCallback(() => {
    setVisible(DEFAULT_VISIBLE);
    setWidths({});
    setSort(null);
  }, [setSort, setVisible, setWidths]);

  const menuEntries = useMemo<MenuEntry[]>(
    () => [
      { kind: "header", label: t.downloads.table.visibleColumns },
      ...COLUMNS.filter((col) => col.id !== "name").map<MenuEntry>((col) => ({
        kind: "check",
        label: columnMenuLabel(col, t),
        checked: visible.includes(col.id),
        onToggle: () => toggle(col.id),
      })),
      { kind: "separator" },
      { kind: "item", label: t.downloads.table.resetColumns, onSelect: reset },
    ],
    [reset, t, toggle, visible],
  );

  return { visible, widths, setWidths, sort, setSort, menuEntries };
}

export type ColumnsState = ReturnType<typeof useDownloadColumns>;

interface Props {
  items: DownloadItem[];
  columns: ColumnsState;
  selectedIds: Set<string>;
  focusId: string | null;
  onSelect: (ids: string[], focusId: string | null) => void;
  onOpen: (item: DownloadItem) => void;
  onRowMenu: (event: MouseEvent, item: DownloadItem) => void;
  onHeaderMenu: (event: MouseEvent) => void;
  onDeleteKey: () => void;
  empty: ReactNode;
}

export function DownloadsTable({
  items,
  columns,
  selectedIds,
  focusId,
  onSelect,
  onOpen,
  onRowMenu,
  onHeaderMenu,
  onDeleteKey,
  empty,
}: Props) {
  const { visible, widths, setWidths, sort, setSort } = columns;
  const { t, locale } = useI18n();
  const anchor = useRef<string | null>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);
  const resizeRef = useRef<{ id: ColumnId; startX: number; startWidth: number; width: number } | null>(null);
  const [resize, setResize] = useState<{ id: ColumnId; width: number } | null>(null);
  const [containerWidth, setContainerWidth] = useState(0);
  const cols = visible.map((id) => COLUMN_MAP.get(id)).filter((col): col is ColumnDef => col != null);
  const baseWidth = (col: ColumnDef) => (resize?.id === col.id ? resize.width : widths[col.id] ?? col.width);
  const freeSpace = Math.max(0, containerWidth - cols.reduce((sum, col) => sum + baseWidth(col), 0));
  // Mientras no se le fije un ancho, el nombre se queda con el espacio libre.
  const growName = widths.name == null && resize?.id !== "name" && visible.includes("name");
  const widthOf = (col: ColumnDef) => baseWidth(col) + (growName && col.id === "name" ? freeSpace : 0);
  const totalWidth = cols.reduce((sum, col) => sum + widthOf(col), 0);
  const slack = growName ? 0 : freeSpace;
  const isResizing = resize !== null;

  useLayoutEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    const update = () => {
      const next = el.clientWidth;
      setContainerWidth((prev) => (prev === next ? prev : next));
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (!isResizing) return;
    const { cursor, userSelect } = document.body.style;
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    return () => {
      document.body.style.cursor = cursor;
      document.body.style.userSelect = userSelect;
    };
  }, [isResizing]);

  const sorted = useMemo(() => {
    if (!sort) return items;
    const col = COLUMN_MAP.get(sort.id);
    if (!col) return items;
    const factor = sort.dir === "asc" ? 1 : -1;
    return [...items].sort((a, b) => {
      const va = col.sort(a);
      const vb = col.sort(b);
      if (va == null && vb == null) return 0;
      if (va == null) return 1;
      if (vb == null) return -1;
      if (typeof va === "number" && typeof vb === "number") return (va - vb) * factor;
      return String(va).localeCompare(String(vb), locale, { numeric: true, sensitivity: "base" }) * factor;
    });
    // `locale` también cambia con el idioma, y algunas claves de orden (estado, origen…) son textos.
  }, [items, locale, sort]);

  const clickHeader = (id: ColumnId) => {
    setSort((prev) => {
      if (!prev || prev.id !== id) return { id, dir: id === "name" || id === "status" || id === "source" ? "asc" : "desc" };
      if (prev.dir === "desc" && id !== "name") return { id, dir: "asc" };
      if (prev.dir === "asc" && id === "name") return { id, dir: "desc" };
      return null;
    });
  };

  const commitWidth = useCallback(
    (id: ColumnId, width: number) => {
      const col = COLUMN_MAP.get(id);
      if (!col) return;
      const next = clampColumnWidth(col, width);
      setWidths((prev) => {
        if (next === col.width) {
          if (prev[id] == null) return prev;
          const cleared = { ...prev };
          delete cleared[id];
          return cleared;
        }
        if (prev[id] === next) return prev;
        return { ...prev, [id]: next };
      });
    },
    [setWidths],
  );

  const resetWidth = useCallback(
    (id: ColumnId) => {
      setWidths((prev) => {
        if (prev[id] == null) return prev;
        const next = { ...prev };
        delete next[id];
        return next;
      });
    },
    [setWidths],
  );

  const startResize = (event: ReactPointerEvent<HTMLSpanElement>, col: ColumnDef) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.detail > 1) {
      resizeRef.current = null;
      setResize(null);
      resetWidth(col.id);
      return;
    }
    const startWidth = widthOf(col);
    resizeRef.current = { id: col.id, startX: event.clientX, startWidth, width: startWidth };
    setResize({ id: col.id, width: startWidth });
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const moveResize = (event: ReactPointerEvent<HTMLSpanElement>, col: ColumnDef) => {
    const session = resizeRef.current;
    if (!session || session.id !== col.id) return;
    const next = clampColumnWidth(col, session.startWidth + event.clientX - session.startX);
    if (next === session.width) return;
    session.width = next;
    setResize({ id: col.id, width: next });
  };

  const endResize = (event: ReactPointerEvent<HTMLSpanElement>, col: ColumnDef) => {
    const session = resizeRef.current;
    if (!session || session.id !== col.id) return;
    resizeRef.current = null;
    setResize(null);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    commitWidth(col.id, session.width);
  };

  const nudgeWidth = (event: KeyboardEvent<HTMLSpanElement>, col: ColumnDef) => {
    const step = event.shiftKey ? 24 : 8;
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      event.preventDefault();
      event.stopPropagation();
      const delta = event.key === "ArrowLeft" ? -step : step;
      commitWidth(col.id, widthOf(col) + delta);
      return;
    }
    if (event.key === "Home") {
      event.preventDefault();
      event.stopPropagation();
      resetWidth(col.id);
    }
  };

  const clickRow = (event: MouseEvent, item: DownloadItem) => {
    if (event.shiftKey && anchor.current) {
      const from = sorted.findIndex((entry) => entry.id === anchor.current);
      const to = sorted.findIndex((entry) => entry.id === item.id);
      if (from >= 0 && to >= 0) {
        const [lo, hi] = from < to ? [from, to] : [to, from];
        const range = sorted.slice(lo, hi + 1).map((entry) => entry.id);
        onSelect(event.ctrlKey || event.metaKey ? [...new Set([...selectedIds, ...range])] : range, item.id);
        return;
      }
    }
    anchor.current = item.id;
    if (event.ctrlKey || event.metaKey) {
      const next = new Set(selectedIds);
      if (next.has(item.id)) next.delete(item.id);
      else next.add(item.id);
      onSelect([...next], next.has(item.id) ? item.id : [...next][0] ?? null);
      return;
    }
    onSelect([item.id], item.id);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (sorted.length === 0) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
      event.preventDefault();
      onSelect(
        sorted.map((item) => item.id),
        focusId ?? sorted[0]!.id,
      );
      return;
    }
    if (event.key === "Delete") {
      event.preventDefault();
      onDeleteKey();
      return;
    }
    if (event.key === "Enter" && focusId) {
      const item = sorted.find((entry) => entry.id === focusId);
      if (item) onOpen(item);
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const index = sorted.findIndex((entry) => entry.id === focusId);
      const nextIndex =
        event.key === "ArrowDown" ? Math.min(sorted.length - 1, index + 1) : Math.max(0, index < 0 ? 0 : index - 1);
      const next = sorted[nextIndex]!;
      anchor.current = next.id;
      onSelect([next.id], next.id);
      document.getElementById(`dl-row-${next.id}`)?.scrollIntoView({ block: "nearest" });
    }
  };

  return (
    <div
      ref={scrollerRef}
      tabIndex={0}
      onKeyDown={onKeyDown}
      className="min-h-0 flex-1 overflow-auto outline-none"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onSelect([], null);
      }}
    >
      <table
        className="table-fixed border-separate border-spacing-0 text-xs tabular-nums"
        style={{ width: totalWidth + slack }}
      >
        <colgroup>
          {cols.map((col) => (
            <col key={col.id} style={{ width: widthOf(col) }} />
          ))}
          <col style={{ width: slack }} />
        </colgroup>
        <thead className="sticky top-0 z-10">
          <tr onContextMenu={onHeaderMenu}>
            {cols.map((col) => {
              const sorting = sort?.id === col.id ? sort.dir : null;
              const width = widthOf(col);
              const { min, max } = columnLimits(col.id);
              const resizing = resize?.id === col.id;
              return (
                <th
                  key={col.id}
                  scope="col"
                  aria-sort={sorting === "asc" ? "ascending" : sorting === "desc" ? "descending" : "none"}
                  style={{ width, maxWidth: width }}
                  className={`relative select-none border-b border-line bg-canvas p-0 text-[11px] font-medium text-mute ${
                    resizing ? "z-20" : ""
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => clickHeader(col.id)}
                    className={`flex h-8 w-full items-center gap-1 pl-3 pr-3.5 hover:bg-hover hover:text-ink ${
                      sorting ? "text-ink" : ""
                    }`}
                    title={columnMenuLabel(col, t)}
                  >
                    <span className="truncate">{columnLabel(col, t)}</span>
                    {sorting ? <span className="shrink-0 text-[9px] text-accent-ink">{sorting === "asc" ? "▲" : "▼"}</span> : null}
                  </button>
                  <span
                    role="separator"
                    aria-orientation="vertical"
                    aria-label={t.downloads.table.widthOf(columnLabel(col, t))}
                    aria-valuemin={min}
                    aria-valuemax={max}
                    aria-valuenow={width}
                    tabIndex={0}
                    title={t.downloads.table.resizeHint}
                    onPointerDown={(event) => startResize(event, col)}
                    onPointerMove={(event) => moveResize(event, col)}
                    onPointerUp={(event) => endResize(event, col)}
                    onPointerCancel={(event) => endResize(event, col)}
                    onLostPointerCapture={(event) => endResize(event, col)}
                    onDoubleClick={(event) => {
                      event.preventDefault();
                      event.stopPropagation();
                      resizeRef.current = null;
                      setResize(null);
                      resetWidth(col.id);
                    }}
                    onKeyDown={(event) => nudgeWidth(event, col)}
                    onClick={(event) => event.stopPropagation()}
                    className={`absolute inset-y-0 right-0 z-20 w-2 cursor-col-resize touch-none outline-none after:absolute after:inset-y-1 after:right-0 after:w-px after:bg-line hover:after:w-0.5 hover:after:bg-accent focus-visible:after:w-0.5 focus-visible:after:bg-accent ${
                      resizing ? "after:w-0.5 after:bg-accent" : ""
                    }`}
                  />
                </th>
              );
            })}
            <th aria-hidden style={{ width: slack }} className="border-b border-line bg-canvas p-0" />
          </tr>
        </thead>
        <tbody>
          {sorted.map((item) => {
            const isSelected = selectedIds.has(item.id);
            return (
              <tr
                key={item.id}
                id={`dl-row-${item.id}`}
                aria-selected={isSelected}
                onMouseDown={(event) => {
                  if (event.button === 0) clickRow(event, item);
                }}
                onDoubleClick={() => onOpen(item)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  if (!selectedIds.has(item.id)) {
                    anchor.current = item.id;
                    onSelect([item.id], item.id);
                  }
                  onRowMenu(event, item);
                }}
                className={`cursor-default select-none ${
                  isSelected
                    ? "bg-accent/15 [&>td]:border-accent/20"
                    : "odd:bg-transparent even:bg-raised/30 hover:bg-hover"
                } ${focusId === item.id && isSelected ? "[&>td:first-child]:shadow-[inset_2px_0_0_var(--gc-accent)]" : ""}`}
              >
                {cols.map((col) => (
                  <td
                    key={col.id}
                    style={{ width: widthOf(col), maxWidth: widthOf(col) }}
                    className="h-8 overflow-hidden whitespace-nowrap border-b border-line/60 px-3 text-left text-ink"
                  >
                    {col.render(item, t)}
                  </td>
                ))}
                <td aria-hidden style={{ width: slack }} className="border-b border-line/50 p-0" />
              </tr>
            );
          })}
        </tbody>
      </table>
      {sorted.length === 0 ? empty : null}
    </div>
  );
}
