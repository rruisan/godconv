import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { selectTorrentFiles, torrentExtractSummary, wantsExtract } from "./downloadOptions";
import { formatBytes } from "./format";
import { IconFile, IconFolder } from "./icons";
import type { DownloadFile, DownloadItem, TorrentDownloadOptions } from "./types";

interface PrepareStatus {
  token: string;
  phase: "resolving" | "ready" | "error" | "cancelled" | string;
  error: string | null;
  item: DownloadItem | null;
}

interface Props {
  source: string;
  downloadDir: string;
  torrent: TorrentDownloadOptions;
  queued: number;
  onClose: () => void;
  onAdded: (item: DownloadItem) => void;
}

interface TreeNode {
  id: string;
  name: string;
  fileIndex: number | null;
  length: number;
  children: TreeNode[];
}

export function TorrentAddDialog({ source, downloadDir, torrent, queued, onClose, onAdded }: Props) {
  const [phase, setPhase] = useState<PrepareStatus["phase"]>("resolving");
  const [error, setError] = useState<string | null>(null);
  const [item, setItem] = useState<DownloadItem | null>(null);
  const [token, setToken] = useState<string | null>(null);
  const tokenRef = useRef("");
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [outputDir, setOutputDir] = useState(downloadDir);
  const [startNow, setStartNow] = useState(!torrent.startPaused);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [saving, setSaving] = useState(false);
  const closed = useRef(false);
  const prepareRef = useRef<Promise<PrepareStatus> | null>(null);
  const watchers = useRef(0);

  useEffect(() => {
    closed.current = false;
    const watcher = ++watchers.current;
    let alive = true;
    let timer = 0;

    const stop = () => {
      alive = false;
      window.clearInterval(timer);
    };

    if (!prepareRef.current) {
      prepareRef.current = invoke<PrepareStatus>("torrent_prepare", {
        req: {
          source,
          outputDir: downloadDir || null,
          subFolder: torrent.subFolder?.trim() || null,
        },
      });
    }
    const preparing = prepareRef.current;

    void (async () => {
      try {
        const status = await preparing;
        if (!alive) return;
        tokenRef.current = status.token;
        setToken(status.token);
        timer = window.setInterval(() => {
          void (async () => {
            try {
              const next = await invoke<PrepareStatus>("torrent_prepare_status", {
                token: status.token,
              });
              if (!alive) return;
              if (next.phase === "ready" && next.item && next.item.files.length > 0) {
                stop();
                const ids = selectTorrentFiles(
                  next.item.files,
                  torrent.fileFilter,
                  torrent.skipSamples,
                  wantsExtract(torrent.extractSubtitles),
                );
                setItem(next.item);
                setOutputDir(next.item.outputDir || downloadDir);
                setSelected(new Set(ids.length > 0 ? ids : next.item.files.map((file) => file.index)));
                setExpanded(defaultExpanded(buildTree(next.item.files)));
                setPhase("ready");
                return;
              }
              if (next.phase === "error") {
                stop();
                setPhase("error");
                setError(next.error ?? "No se pudo leer el torrent.");
                return;
              }
              if (next.phase === "cancelled") {
                stop();
                if (!closed.current) onClose();
              }
            } catch (err) {
              if (!alive) return;
              stop();
              setPhase("error");
              setError(String(err));
            }
          })();
        }, 400);
      } catch (err) {
        if (!alive) return;
        setPhase("error");
        setError(String(err));
      }
    })();

    return () => {
      alive = false;
      window.clearInterval(timer);
      queueMicrotask(() => {
        if (watchers.current !== watcher || closed.current) return;
        prepareRef.current = null;
        const token = tokenRef.current;
        if (token) void invoke("torrent_prepare_cancel", { token });
      });
    };
    // La preparación es de un solo torrent; las opciones iniciales se leen al abrir.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !saving) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, saving]);

  const tree = useMemo(() => buildTree(item?.files ?? []), [item]);
  const selectedBytes = useMemo(() => {
    if (!item) return 0;
    return item.files.reduce((sum, file) => (selected.has(file.index) ? sum + file.length : sum), 0);
  }, [item, selected]);
  const totalBytes = item?.files.reduce((sum, file) => sum + file.length, 0) ?? 0;
  const extractHint = item
    ? torrentExtractSummary({
        status: "paused",
        percent: 0,
        extractAudio: torrent.extractAudio,
        extractSubtitles: torrent.extractSubtitles,
      })
    : null;

  const finish = () => {
    closed.current = true;
    const value = tokenRef.current;
    if (value) void invoke("torrent_prepare_cancel", { token: value });
    onClose();
  };

  const browseDir = async () => {
    const picked = await open({ directory: true, title: "Carpeta de destino", defaultPath: outputDir });
    if (typeof picked === "string" && picked) setOutputDir(picked);
  };

  const commit = async () => {
    if (!token || !item) return;
    if (selected.size === 0) {
      setError("Marca al menos un archivo.");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const added = await invoke<DownloadItem>("torrent_commit", {
        req: {
          token,
          onlyFiles: [...selected],
          start: startNow,
          outputDir,
          extractAudio: torrent.extractAudio,
          extractSubtitles: torrent.extractSubtitles,
          extractAudioQuality: torrent.extractAudioQuality,
        },
      });
      closed.current = true;
      onAdded(added);
    } catch (err) {
      setError(String(err));
      setSaving(false);
    }
  };

  const applyPreset = (preset: "all" | "none" | "video" | "audio" | "nosample") => {
    if (!item) return;
    if (preset === "none") {
      setSelected(new Set());
      return;
    }
    if (preset === "all") {
      setSelected(new Set(item.files.map((file) => file.index)));
      return;
    }
    const ids = selectTorrentFiles(
      item.files,
      preset === "audio" ? "audio" : preset === "video" ? "video" : "all",
      preset === "nosample" || torrent.skipSamples,
      wantsExtract(torrent.extractSubtitles),
    );
    setSelected(new Set(ids));
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="torrent-add-title"
        className="flex h-[min(760px,100%)] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border border-line bg-card shadow-2xl"
      >
        <header className="flex items-start justify-between gap-4 border-b border-line px-5 py-4">
          <div className="min-w-0">
            <p className="text-[11px] font-semibold uppercase tracking-[0.18em] text-accent">Añadir torrent</p>
            <h2 id="torrent-add-title" className="truncate text-lg font-semibold text-ink">
              {item?.name || "Obteniendo metadatos…"}
            </h2>
            <p className="mt-0.5 truncate text-xs text-faint">
              {item ? item.infoHash : source}
              {queued > 0 ? ` · ${queued} más en cola` : ""}
            </p>
          </div>
          <button
            type="button"
            onClick={finish}
            disabled={saving}
            className="rounded-lg px-2 py-1 text-sm text-mute hover:bg-hover hover:text-ink disabled:opacity-40"
          >
            Cerrar
          </button>
        </header>

        {phase === "resolving" ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 px-8 text-center">
            <span className="h-8 w-8 animate-spin rounded-full border-2 border-line border-t-accent" />
            <p className="text-sm text-ink">Leyendo el torrent</p>
            <p className="max-w-md text-sm text-faint">
              Si es un magnet, hay que pedir los metadatos a la red. Puede tardar hasta que aparezca algún par.
            </p>
          </div>
        ) : null}

        {phase === "error" ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 px-8 text-center">
            <p className="text-sm text-danger">{error}</p>
          </div>
        ) : null}

        {phase === "ready" && item ? (
          <>
            <div className="grid gap-3 border-b border-line px-5 py-3 sm:grid-cols-[1fr_auto]">
              <label className="flex min-w-0 flex-col gap-1">
                <span className="text-[11px] font-medium uppercase tracking-wide text-mute">Guardar en</span>
                <input
                  value={outputDir}
                  onChange={(event) => setOutputDir(event.target.value)}
                  className="h-10 w-full rounded-xl border border-line bg-raised px-3 text-sm text-ink outline-none focus:border-accent"
                />
              </label>
              <button
                type="button"
                onClick={() => void browseDir()}
                className="h-10 self-end rounded-xl border border-line bg-raised px-3 text-sm text-ink hover:bg-hover"
              >
                Examinar…
              </button>
              <label className="flex items-center gap-2 text-sm text-ink sm:col-span-2">
                <input
                  type="checkbox"
                  checked={startNow}
                  onChange={(event) => setStartNow(event.target.checked)}
                  className="accent-accent"
                />
                Empezar la descarga al añadir
              </label>
            </div>

            <div className="flex flex-wrap items-center gap-1.5 border-b border-line px-5 py-2">
              {(
                [
                  ["all", "Todos"],
                  ["none", "Ninguno"],
                  ["video", "Sólo vídeo"],
                  ["audio", "Sólo audio"],
                  ["nosample", "Sin samples"],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => applyPreset(id)}
                  className="rounded-full bg-raised px-2.5 py-1 text-[11px] text-mute ring-1 ring-line hover:text-ink"
                >
                  {label}
                </button>
              ))}
            </div>

            <div className="grid grid-cols-[1fr_7.5rem] border-b border-line px-5 py-2 text-[11px] font-medium uppercase tracking-wide text-mute">
              <span className="flex items-center gap-2">
                <TriBox
                  checked={item.files.length > 0 && selected.size === item.files.length}
                  indeterminate={selected.size > 0 && selected.size < item.files.length}
                  onChange={() => applyPreset(selected.size === item.files.length ? "none" : "all")}
                />
                Nombre
              </span>
              <span className="text-right">Tamaño</span>
            </div>

            <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2">
              {tree.map((node) => (
                <TreeRow
                  key={node.id}
                  node={node}
                  depth={0}
                  selected={selected}
                  expanded={expanded}
                  onToggleExpand={(id) =>
                    setExpanded((prev) => {
                      const next = new Set(prev);
                      if (next.has(id)) next.delete(id);
                      else next.add(id);
                      return next;
                    })
                  }
                  onToggleFiles={(indexes, include) =>
                    setSelected((prev) => {
                      const next = new Set(prev);
                      for (const index of indexes) {
                        if (include) next.add(index);
                        else next.delete(index);
                      }
                      return next;
                    })
                  }
                />
              ))}
            </div>
          </>
        ) : null}

        <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-line px-5 py-3">
          <div className="min-w-0 text-xs text-mute">
            {phase === "ready" && item ? (
              <>
                <p className="tabular-nums">
                  {selected.size} de {item.files.length} archivos · {formatBytes(selectedBytes)} de{" "}
                  {formatBytes(totalBytes)}
                </p>
                {extractHint ? <p className="text-faint">{extractHint}</p> : null}
                {error ? <p className="text-danger">{error}</p> : null}
              </>
            ) : (
              <p>{phase === "error" ? "No se ha añadido nada." : "Esperando la lista de archivos."}</p>
            )}
          </div>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={finish}
              disabled={saving}
              className="rounded-xl border border-line bg-raised px-4 py-2 text-sm text-ink hover:bg-hover disabled:opacity-40"
            >
              Cancelar
            </button>
            <button
              type="button"
              onClick={() => void commit()}
              disabled={phase !== "ready" || saving || selected.size === 0}
              className="rounded-xl bg-accent px-4 py-2 text-sm font-semibold text-on-accent hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
            >
              {saving ? "Añadiendo…" : startNow ? "Descargar" : "Añadir en pausa"}
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
}

function TreeRow({
  node,
  depth,
  selected,
  expanded,
  onToggleExpand,
  onToggleFiles,
}: {
  node: TreeNode;
  depth: number;
  selected: Set<number>;
  expanded: Set<string>;
  onToggleExpand: (id: string) => void;
  onToggleFiles: (indexes: number[], include: boolean) => void;
}) {
  const indexes = indexesOf(node);
  const picked = indexes.filter((index) => selected.has(index)).length;
  const checked = indexes.length > 0 && picked === indexes.length;
  const indeterminate = picked > 0 && picked < indexes.length;
  const isDir = node.fileIndex == null;
  const open = expanded.has(node.id);

  return (
    <>
      <div
        className="grid grid-cols-[1fr_7.5rem] items-center gap-2 rounded-lg px-2 py-1 hover:bg-hover"
        style={{ paddingLeft: `${depth * 16 + 8}px` }}
      >
        <label className="flex min-w-0 items-center gap-2 text-sm text-ink">
          {isDir ? (
            <button
              type="button"
              onClick={() => onToggleExpand(node.id)}
              className="w-4 shrink-0 text-center text-[10px] text-mute"
              aria-label={open ? "Contraer" : "Expandir"}
            >
              {open ? "▼" : "▶"}
            </button>
          ) : (
            <span className="w-4 shrink-0" />
          )}
          <TriBox
            checked={checked}
            indeterminate={indeterminate}
            onChange={() => onToggleFiles(indexes, !checked)}
          />
          {isDir ? (
            <IconFolder className="h-3.5 w-3.5 shrink-0 text-accent" />
          ) : (
            <IconFile className="h-3.5 w-3.5 shrink-0 text-faint" />
          )}
          <span className="truncate">{node.name}</span>
        </label>
        <span className="text-right text-xs tabular-nums text-faint">{formatBytes(node.length)}</span>
      </div>
      {isDir && open
        ? node.children.map((child) => (
            <TreeRow
              key={child.id}
              node={child}
              depth={depth + 1}
              selected={selected}
              expanded={expanded}
              onToggleExpand={onToggleExpand}
              onToggleFiles={onToggleFiles}
            />
          ))
        : null}
    </>
  );
}

function TriBox({
  checked,
  indeterminate,
  onChange,
}: {
  checked: boolean;
  indeterminate: boolean;
  onChange: () => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = indeterminate;
  }, [indeterminate]);
  return (
    <input
      ref={ref}
      type="checkbox"
      checked={checked}
      onChange={onChange}
      className="accent-accent"
    />
  );
}

function buildTree(files: DownloadFile[]): TreeNode[] {
  const root: TreeNode[] = [];
  for (const file of files) {
    const parts = file.name.split(/[\\/]+/).filter(Boolean);
    if (parts.length === 0) continue;
    let level = root;
    let acc = "";
    parts.forEach((part, index) => {
      acc = acc ? `${acc}/${part}` : part;
      const last = index === parts.length - 1;
      let node = level.find((entry) => entry.name === part && (last ? entry.fileIndex === file.index : entry.fileIndex == null));
      if (!node) {
        node = {
          id: last ? `f-${file.index}` : `d-${acc}`,
          name: part,
          fileIndex: last ? file.index : null,
          length: last ? file.length : 0,
          children: [],
        };
        level.push(node);
      }
      if (!last) level = node.children;
    });
  }
  const sum = (node: TreeNode): number => {
    if (node.fileIndex != null) return node.length;
    node.length = node.children.reduce((total, child) => total + sum(child), 0);
    node.children.sort(compareNodes);
    return node.length;
  };
  for (const node of root) sum(node);
  root.sort(compareNodes);
  return root;
}

function compareNodes(a: TreeNode, b: TreeNode) {
  const aDir = a.fileIndex == null;
  const bDir = b.fileIndex == null;
  if (aDir !== bDir) return aDir ? -1 : 1;
  return a.name.localeCompare(b.name, "es", { sensitivity: "base" });
}

function indexesOf(node: TreeNode): number[] {
  if (node.fileIndex != null) return [node.fileIndex];
  return node.children.flatMap(indexesOf);
}

function defaultExpanded(nodes: TreeNode[]) {
  const ids = new Set<string>();
  const fileCount = nodes.reduce((sum, node) => sum + indexesOf(node).length, 0);
  const walk = (list: TreeNode[], depth: number) => {
    for (const node of list) {
      if (node.fileIndex != null) continue;
      if (fileCount <= 400 || depth < 1) ids.add(node.id);
      walk(node.children, depth + 1);
    }
  };
  walk(nodes, 0);
  return ids;
}
