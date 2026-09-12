import { useEffect, useState } from "react";
import type { UiJob } from "./types";

interface Props {
  jobs: UiJob[];
  onCancel: (id: string) => void;
}

function pad(n: number) {
  return n.toString().padStart(2, "0");
}

function formatClock(seconds: number) {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  if (h > 0) return `${h}:${pad(m)}:${pad(sec)}`;
  return `${m}:${pad(sec)}`;
}

function formatEta(seconds: number) {
  const s = Math.max(0, Math.round(seconds));
  if (s <= 0) return "casi listo";
  return `${formatClock(s)} restantes`;
}

function liveEta(job: UiJob, now: number) {
  if (job.status !== "running" || job.etaSecs == null || job.progressAt == null) {
    return job.etaSecs;
  }
  return Math.max(0, job.etaSecs - (now - job.progressAt) / 1000);
}

function liveElapsed(job: UiJob, now: number) {
  if (job.startedAt) return Math.max(0, (now - job.startedAt) / 1000);
  if (job.status === "running" && job.progressAt != null) {
    return job.elapsedSecs + (now - job.progressAt) / 1000;
  }
  return job.elapsedSecs;
}

function liveEncoded(job: UiJob, now: number) {
  if (job.mode !== "audio" || job.status !== "running" || job.progressAt == null || job.encodedMs <= 0) {
    return job.encodedMs;
  }
  const extra = now - job.progressAt;
  return job.encodedMs + extra;
}

function statusLabel(job: UiJob) {
  if (job.status === "error") return "Error";
  if (job.status === "cancelled") return "Cancelado";
  if (job.status === "done") return "Listo";
  if (job.status === "queued") return "En cola";
  return null;
}

export function JobList({ jobs, onCancel }: Props) {
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const running = jobs.some((job) => job.status === "queued" || job.status === "running");
    if (!running) return;
    const timer = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [jobs]);

  if (jobs.length === 0) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center rounded-2xl border border-dashed border-line bg-raised px-4 py-8 text-center text-sm text-faint">
        Aquí verás el progreso de cada conversión.
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-1">
      {jobs.map((job) => {
        const eta = liveEta(job, now);
        const elapsed = liveElapsed(job, now);
        const encoded = liveEncoded(job, now) / 1000;
        const percent = job.status === "done" ? 100 : Math.max(0, job.percent);
        const shown = job.status === "running" ? Math.max(1, Math.round(percent)) : Math.floor(percent);
        const doneLabel = statusLabel(job);
        return (
          <div key={job.id} className="rounded-xl border border-line bg-card px-3 py-2.5">
            <div className="flex items-center justify-between gap-3">
              <div className="min-w-0">
                <p className="truncate text-sm text-ink">{job.name}</p>
                <p className="truncate text-xs text-faint">{job.output}</p>
              </div>
              {(job.status === "queued" || job.status === "running") && (
                <button
                  type="button"
                  onClick={() => onCancel(job.id)}
                  className="shrink-0 rounded-lg px-2 py-1 text-xs text-mute hover:bg-hover hover:text-ink"
                >
                  Cancelar
                </button>
              )}
            </div>

            <div className="mt-2 flex items-baseline justify-between gap-3">
              <span
                className={`text-lg font-semibold tabular-nums ${
                  job.status === "done"
                    ? "text-ok"
                    : job.status === "error" || job.status === "cancelled"
                      ? "text-danger"
                      : "text-accent"
                }`}
              >
                {doneLabel && job.status !== "queued"
                  ? doneLabel === "Listo"
                    ? "100%"
                    : doneLabel
                  : `${Math.min(99, shown)}%`}
              </span>
              <span className="text-right text-xs tabular-nums text-mute">
                {job.status === "queued"
                  ? "Esperando turno"
                  : job.status === "running"
                    ? [
                        job.stage,
                        eta != null ? formatEta(eta) : percent >= 2 ? null : "calculando tiempo…",
                        `${formatClock(elapsed)} transcurridos`,
                        encoded > 0.2
                          ? `${formatClock(encoded)} de ${job.mode === "audio" ? "audio" : "subtítulos"}`
                          : null,
                      ]
                        .filter(Boolean)
                        .join(" · ")
                    : job.status === "done"
                      ? "Terminado"
                      : ""}
              </span>
            </div>

            <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-raised">
              <div
                className={`h-full rounded-full ${
                  job.status === "error" || job.status === "cancelled" ? "bg-danger" : "bg-accent"
                } ${job.status === "running" && percent < 2 ? "animate-pulse" : ""}`}
                style={{
                  width: `${
                    job.status === "done"
                      ? 100
                      : Math.min(100, Math.max(percent, job.status === "queued" ? 0 : percent > 0 ? percent : 4))
                  }%`,
                  transition: "width 200ms linear",
                }}
              />
            </div>
            {job.error ? <p className="mt-1.5 line-clamp-2 text-xs text-danger">{job.error}</p> : null}
          </div>
        );
      })}
    </div>
  );
}
