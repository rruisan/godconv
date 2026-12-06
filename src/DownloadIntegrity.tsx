// Verificación de integridad de una descarga: estado, piezas del torrent, informe por
// archivo y botones para volver a verificar o cancelar.
import { useState, type MouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ReportList,
  integrityBusy,
  integrityStatusText,
  verdictDot,
  verdictTone,
} from "./integrity";
import { locale, msg, useI18n } from "./i18n";
import { IconChevronDown, IconShield } from "./icons";
import { FieldLabel, PopupMenu, buttonClass, type MenuEntry } from "./ui";
import type { DownloadIntegrity, DownloadItem, IntegrityDepth, PieceSummary } from "./types";

const LEVELS: IntegrityDepth[] = ["quick", "standard", "thorough"];

function checkedAgo(secs: number | null) {
  if (!secs) return null;
  const date = new Date(secs * 1000);
  return date.toLocaleString(locale(), { dateStyle: "short", timeStyle: "short" });
}

function PiecesLine({ pieces, isTorrent }: { pieces: PieceSummary; isTorrent: boolean }) {
  const { t } = useI18n();
  if (!isTorrent || pieces.checked === 0) return null;
  const bad = pieces.bad;
  return (
    <div className="text-[11px] leading-snug">
      <span className={bad > 0 ? "text-danger" : "text-ok"}>
        {bad > 0
          ? t.downloadIntegrity.piecesBad(bad, pieces.checked)
          : t.downloadIntegrity.piecesOk(pieces.checked)}
      </span>
      {pieces.unverifiable > 0 ? (
        <span className="text-faint"> · {t.downloadIntegrity.unverifiable(pieces.unverifiable)}</span>
      ) : null}
      {pieces.badFiles.length > 0 ? (
        <ul className="mt-0.5 list-inside list-disc text-mute">
          {pieces.badFiles.slice(0, 6).map(([name, count]) => (
            <li key={name} className="truncate" title={name}>
              {name.split("/").pop()} · {t.downloadIntegrity.pieces(count)}
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

function ProgressBar({ integrity }: { integrity: DownloadIntegrity }) {
  const pct = integrity.percent ?? 0;
  return (
    <div className="h-1 overflow-hidden rounded-full bg-raised">
      <div
        className={`h-full rounded-full bg-accent ${integrity.status !== "checking" || pct < 2 ? "animate-pulse" : ""}`}
        style={{ width: `${Math.max(integrity.status === "checking" ? pct : 100, 4)}%`, transition: "width 200ms linear" }}
      />
    </div>
  );
}

export function IntegritySection({ item }: { item: DownloadItem }) {
  const integrity = item.integrity;
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { t } = useI18n();
  if (!integrity) return null;
  const busy = integrityBusy(integrity);
  const isTorrent = item.kind === "torrent";
  const status = integrityStatusText(integrity);
  const tone = integrity.status === "done" ? verdictTone(integrity.verdict) : integrity.status === "error" ? "text-danger" : "text-mute";

  const verify = async (depth: IntegrityDepth) => {
    setError(null);
    try {
      await invoke("downloads_verify", { key: integrity.key, depth });
    } catch (err) {
      setError(String(err));
    }
  };
  const cancel = async () => {
    setError(null);
    try {
      await invoke("downloads_verify_cancel", { key: integrity.key });
    } catch (err) {
      setError(String(err));
    }
  };

  const openMenu = (event: MouseEvent<HTMLButtonElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    setMenu({ x: rect.right - 230, y: rect.bottom + 4 });
  };
  const menuEntries: MenuEntry[] = [
    { kind: "header", label: t.downloadIntegrity.levelHeader },
    ...LEVELS.map<MenuEntry>((value) => ({
      kind: "item",
      label: msg().downloadIntegrity.levels[value],
      onSelect: () => void verify(value),
    })),
  ];

  return (
    <div className="flex flex-col gap-2 border-t border-line pt-3">
      <div className="flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1">
          <FieldLabel>{t.downloadIntegrity.title}</FieldLabel>
          <p className={`flex items-center gap-1.5 text-xs ${tone}`}>
            <span
              className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                integrity.status === "done" ? verdictDot(integrity.verdict) : busy ? "animate-pulse bg-accent" : "bg-faint"
              }`}
            />
            <span className="truncate">{status}</span>
            {integrity.status === "done" && integrity.checkedAt ? (
              <span className="shrink-0 text-faint">· {checkedAgo(integrity.checkedAt)}</span>
            ) : null}
          </p>
        </div>
        {busy ? (
          <button type="button" onClick={() => void cancel()} className={buttonClass("ghost")}>
            {t.common.cancel}
          </button>
        ) : (
          <button
            type="button"
            aria-haspopup="menu"
            aria-expanded={menu != null}
            onClick={openMenu}
            className={buttonClass("secondary")}
          >
            <IconShield className="h-3.5 w-3.5" />
            {integrity.status === "idle" ? t.downloadIntegrity.verify : t.downloadIntegrity.verifyAgain}
            <IconChevronDown className="h-3 w-3 text-faint" />
          </button>
        )}
      </div>
      {menu ? <PopupMenu x={menu.x} y={menu.y} entries={menuEntries} onClose={() => setMenu(null)} /> : null}

      {busy ? (
        <>
          <ProgressBar integrity={integrity} />
          {integrity.stage ? (
            <p className="truncate text-[11px] text-faint" title={integrity.stage}>
              {integrity.stage}
            </p>
          ) : null}
        </>
      ) : null}

      {error ? <p className="text-[11px] text-danger">{error}</p> : null}
      {integrity.status === "error" && integrity.error ? (
        <p className="text-[11px] leading-snug text-danger">{integrity.error}</p>
      ) : null}
      {integrity.summary && integrity.status !== "idle" ? (
        <p className={`text-[11px] leading-snug ${integrity.status === "done" ? tone : "text-mute"}`}>
          {integrity.summary}
        </p>
      ) : null}
      {integrity.repairs > 0 ? (
        <p className="text-[11px] text-mute">
          {integrity.repairs === 1
            ? t.downloadIntegrity.repairedOnce
            : t.downloadIntegrity.repairedTimes(integrity.repairs)}
        </p>
      ) : null}
      {integrity.pieces ? <PiecesLine pieces={integrity.pieces} isTorrent={isTorrent} /> : null}
      {integrity.files.length > 0 ? <ReportList reports={integrity.files} /> : null}
      {integrity.status === "idle" ? (
        <p className="text-[11px] leading-snug text-faint">
          {isTorrent
            ? t.downloadIntegrity.explainTorrent
            : t.downloadIntegrity.explain}
        </p>
      ) : null}
    </div>
  );
}
