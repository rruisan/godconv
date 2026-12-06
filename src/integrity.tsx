// Piezas compartidas para enseñar la verificación de integridad (descargas, conversiones
// y verificación manual).
import { useState } from "react";
import { IconChevronDown } from "./icons";
import type { DownloadIntegrity, IntegrityDepth, IntegrityIssue, IntegrityReport, Verdict } from "./types";

export const VERDICT_LABEL: Record<Verdict, string> = {
  ok: "Sin problemas",
  warning: "Con avisos",
  damaged: "Dañado",
  unreadable: "Ilegible",
};

export const DEPTH_OPTIONS: { value: IntegrityDepth; label: string; title: string }[] = [
  {
    value: "quick",
    label: "Rápida",
    title: "Contenedor y marcas de tiempo de todo el archivo, y decodifica muestras repartidas.",
  },
  {
    value: "standard",
    label: "Normal",
    title: "Además decodifica el vídeo y el audio enteros (saltando lo que no afecta a otros fotogramas).",
  },
  {
    value: "thorough",
    label: "A fondo",
    title: "Decodifica cada fotograma y comprueba los CRC del audio. La más lenta.",
  },
];

export function verdictTone(verdict: Verdict | null | undefined) {
  if (verdict === "ok") return "text-ok";
  if (verdict === "warning") return "text-accent-ink";
  if (verdict === "damaged" || verdict === "unreadable") return "text-danger";
  return "text-mute";
}

export function verdictDot(verdict: Verdict | null | undefined) {
  if (verdict === "ok") return "bg-ok";
  if (verdict === "warning") return "bg-accent";
  if (verdict === "damaged" || verdict === "unreadable") return "bg-danger";
  return "bg-faint";
}

export function isBadVerdict(verdict: Verdict | null | undefined) {
  return verdict === "damaged" || verdict === "unreadable";
}

/** `1:02:03` o `12:34`. */
export function clock(secs: number) {
  const total = Math.max(0, Math.round(secs));
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  const s = total % 60;
  const pad = (n: number) => n.toString().padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

/** Texto corto del estado de la verificación de una descarga (tabla y detalles). */
export function integrityStatusText(integrity: DownloadIntegrity | null | undefined): string | null {
  if (!integrity) return null;
  switch (integrity.status) {
    case "idle":
      return "Sin verificar";
    case "pending":
      return "Verificación en cola";
    case "repairing":
      return "Reparando piezas dañadas…";
    case "checking": {
      const what = integrity.phase === "pieces" ? "Comprobando piezas" : "Verificando";
      const count =
        integrity.phase !== "pieces" && integrity.total && integrity.total > 1
          ? ` ${Math.min(integrity.current ?? 1, integrity.total)}/${integrity.total}`
          : "";
      const pct = integrity.percent != null ? ` · ${integrity.percent}%` : "";
      return `${what}${count}${pct}`;
    }
    case "error":
      return "No se pudo verificar";
    case "done":
      return integrity.verdict ? VERDICT_LABEL[integrity.verdict] : "Verificado";
    default:
      return integrity.status;
  }
}

export function integrityBusy(integrity: DownloadIntegrity | null | undefined) {
  return integrity?.status === "pending" || integrity?.status === "checking" || integrity?.status === "repairing";
}

function issueWhere(issue: IntegrityIssue) {
  if (issue.atSecs == null) return null;
  if (issue.endSecs != null && issue.endSecs - issue.atSecs >= 1) {
    return `${clock(issue.atSecs)}–${clock(issue.endSecs)}`;
  }
  return clock(issue.atSecs);
}

function IssueRow({ issue }: { issue: IntegrityIssue }) {
  const where = issueWhere(issue);
  return (
    <li className="flex min-w-0 gap-2 text-[11px] leading-snug">
      <span className={`mt-1 h-1.5 w-1.5 shrink-0 rounded-full ${verdictDot(issue.severity)}`} />
      <span className="w-16 shrink-0 font-mono tabular-nums text-mute">{where ?? "—"}</span>
      <span className="min-w-0 flex-1 text-ink">
        {issue.detail}
        {issue.stream ? <span className="text-faint"> · {issue.stream}</span> : null}
        {issue.count > 1 ? <span className="text-faint"> · ×{issue.count}</span> : null}
      </span>
    </li>
  );
}

/** Un archivo verificado: veredicto, resumen y, al desplegar, cada problema con su momento. */
export function ReportRow({ report, defaultOpen = false }: { report: IntegrityReport; defaultOpen?: boolean }) {
  const [open, setOpen] = useState(defaultOpen);
  const issues = [...report.issues].sort(
    (a, b) => (a.atSecs ?? Number.MAX_VALUE) - (b.atSecs ?? Number.MAX_VALUE),
  );
  const expandable = issues.length > 0;
  return (
    <li className="border-b border-line/50 py-1.5 last:border-b-0">
      <button
        type="button"
        disabled={!expandable}
        onClick={() => setOpen((value) => !value)}
        aria-expanded={expandable ? open : undefined}
        className="flex w-full min-w-0 items-start gap-2 text-left disabled:cursor-default"
      >
        <span className={`mt-1 h-1.5 w-1.5 shrink-0 rounded-full ${verdictDot(report.verdict)}`} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-xs text-ink" title={report.path}>
            {report.name}
          </span>
          <span className={`block text-[11px] leading-snug ${verdictTone(report.verdict)}`}>
            {report.verdict === "ok" ? VERDICT_LABEL.ok : report.summary}
            {report.durationSecs ? <span className="text-faint"> · {clock(report.durationSecs)}</span> : null}
          </span>
        </span>
        {expandable ? (
          <IconChevronDown
            className={`mt-0.5 h-3.5 w-3.5 shrink-0 text-faint transition-transform ${open ? "rotate-180" : ""}`}
          />
        ) : null}
      </button>
      {open && expandable ? (
        <ul className="mt-1.5 flex flex-col gap-1 pl-3.5">
          {issues.map((issue, index) => (
            <IssueRow key={`${issue.kind}-${index}`} issue={issue} />
          ))}
        </ul>
      ) : null}
    </li>
  );
}

/** Lista de informes, los peores primero. */
export function ReportList({ reports }: { reports: IntegrityReport[] }) {
  const rank: Record<Verdict, number> = { unreadable: 0, damaged: 1, warning: 2, ok: 3 };
  const sorted = [...reports].sort((a, b) => rank[a.verdict] - rank[b.verdict] || a.name.localeCompare(b.name));
  return (
    <ul className="flex flex-col">
      {sorted.map((report) => (
        <ReportRow key={report.path} report={report} defaultOpen={reports.length === 1 && report.verdict !== "ok"} />
      ))}
    </ul>
  );
}
