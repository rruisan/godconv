// Verificación manual de archivos o carpetas: lanza `integrity_check`, escucha sus
// eventos y enseña el avance y los informes.
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { IconShield } from "./icons";
import { ReportList, VERDICT_LABEL, isBadVerdict } from "./integrity";
import { EmptyState, buttonClass } from "./ui";
import type { IntegrityDepth, IntegrityReport, Verdict } from "./types";

interface CheckProgress {
  batch: string;
  index: number;
  total: number;
  path: string;
  stage: string;
  percent: number | null;
}

interface CheckResult {
  batch: string;
  index: number;
  total: number;
  report: IntegrityReport;
}

interface CheckDone {
  batch: string;
  cancelled: boolean;
  checked: number;
}

const PENDING = "pending";

export function useIntegrityChecks() {
  const [reports, setReports] = useState<IntegrityReport[]>([]);
  const [progress, setProgress] = useState<CheckProgress | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const batch = useRef<string | null>(null);

  // Los eventos pueden llegar antes de que `invoke` devuelva el id de la tanda.
  const owns = (id: string) => {
    if (batch.current === PENDING) batch.current = id;
    return batch.current === id;
  };

  useEffect(() => {
    const offs: Promise<() => void>[] = [
      listen<CheckProgress>("integrity://progress", (event) => {
        if (owns(event.payload.batch)) setProgress(event.payload);
      }),
      listen<CheckResult>("integrity://report", (event) => {
        if (!owns(event.payload.batch)) return;
        const report = event.payload.report;
        setReports((prev) => [...prev.filter((item) => item.path !== report.path), report]);
      }),
      listen<CheckDone>("integrity://done", (event) => {
        if (!owns(event.payload.batch)) return;
        batch.current = null;
        setRunning(false);
        setProgress(null);
      }),
    ];
    return () => {
      for (const off of offs) void off.then((fn) => fn());
    };
  }, []);

  const start = useCallback(async (paths: string[], depth: IntegrityDepth) => {
    if (paths.length === 0 || batch.current) return;
    setError(null);
    setRunning(true);
    batch.current = PENDING;
    try {
      const id = await invoke<string>("integrity_check", { paths, depth, force: true });
      // Si la tanda ya terminó (archivos muy cortos), `done` limpió el estado.
      if (batch.current === PENDING) batch.current = id;
    } catch (err) {
      batch.current = null;
      setRunning(false);
      setError(String(err));
    }
  }, []);

  const cancel = useCallback(async () => {
    const id = batch.current;
    if (!id || id === PENDING) return;
    await invoke("integrity_cancel", { batch: id });
  }, []);

  const verdictOf = useCallback(
    (path: string): Verdict | null => reports.find((report) => report.path === path)?.verdict ?? null,
    [reports],
  );

  return {
    reports,
    progress,
    running,
    error,
    start,
    cancel,
    verdictOf,
    clearError: () => setError(null),
    clear: () => setReports([]),
  };
}

export type IntegrityChecks = ReturnType<typeof useIntegrityChecks>;

export function VerifyPanel({ checks }: { checks: IntegrityChecks }) {
  const { reports, progress, running } = checks;
  const bad = reports.filter((report) => isBadVerdict(report.verdict)).length;
  const warned = reports.filter((report) => report.verdict === "warning").length;
  const name = progress?.path.split(/[/\\]/).pop();
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {running ? (
        <div className="border-b border-line/60 px-4 py-2.5">
          <div className="flex items-center gap-3">
            <p className="min-w-0 flex-1 truncate text-xs text-ink" title={progress?.path}>
              {progress ? `${progress.index + 1}/${progress.total} · ${name}` : "Preparando…"}
            </p>
            <span className="shrink-0 text-xs tabular-nums text-mute">
              {progress?.percent != null ? `${progress.percent}%` : ""}
            </span>
            <button type="button" onClick={() => void checks.cancel()} className={buttonClass("ghost")}>
              Cancelar
            </button>
          </div>
          <div className="mr-2 mt-1.5 h-1 overflow-hidden rounded-full bg-raised">
            <div
              className={`h-full rounded-full bg-accent ${progress?.percent == null ? "animate-pulse" : ""}`}
              style={{ width: `${Math.max(progress?.percent ?? 0, 4)}%`, transition: "width 200ms linear" }}
            />
          </div>
          {progress?.stage ? <p className="mt-1 truncate text-[11px] text-faint">{progress.stage}</p> : null}
        </div>
      ) : null}
      {reports.length > 0 ? (
        <>
          <p className="border-b border-line/60 px-4 py-1.5 text-[11px] text-mute">
            {reports.length} {reports.length === 1 ? "archivo verificado" : "archivos verificados"}
            {bad > 0 ? <span className="text-danger"> · {bad} {VERDICT_LABEL.damaged.toLowerCase()}{bad === 1 ? "" : "s"}</span> : null}
            {warned > 0 ? <span className="text-accent-ink"> · {warned} con avisos</span> : null}
          </p>
          <div className="min-h-0 flex-1 overflow-y-auto px-4 py-1">
            <ReportList reports={reports} />
          </div>
        </>
      ) : !running ? (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <EmptyState icon={<IconShield className="h-6 w-6" />} title="Sin verificaciones">
            Comprueba que cada vídeo, audio o subtítulo se reproduce entero: trozos repetidos o solapados, saltos,
            cortes, errores de imagen o sonido y subtítulos con tiempos imposibles.
          </EmptyState>
        </div>
      ) : null}
    </div>
  );
}
