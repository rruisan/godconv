import { useEffect, useState } from "react";
import { IconConvert } from "./icons";
import { msg, useI18n } from "./i18n";
import { verdictLabel, verdictTone } from "./integrity";
import { EmptyState, buttonClass } from "./ui";
import type { UiJob } from "./types";

interface Props {
  jobs: UiJob[];
  onCancel: (id: string) => void;
  onReveal: (job: UiJob) => void;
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
  if (s <= 0) return msg().format.almostDone;
  return msg().jobs.remaining(formatClock(s));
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
  const status = msg().jobs.status;
  if (job.status === "error") return status.error;
  if (job.status === "cancelled") return status.cancelled;
  if (job.status === "done") return job.integrity?.verdict === "ok" ? status.verified : status.done;
  if (job.status === "queued") return status.queued;
  return null;
}


export function JobList({ jobs, onCancel, onReveal }: Props) {
  const [now, setNow] = useState(() => Date.now());
  const { t } = useI18n();

  useEffect(() => {
    const running = jobs.some((job) => job.status === "queued" || job.status === "running");
    if (!running) return;
    const timer = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [jobs]);

  if (jobs.length === 0) {
    return (
      <div className="min-h-0 flex-1 overflow-y-auto">
        <EmptyState icon={<IconConvert className="h-6 w-6" />} title={t.jobs.emptyTitle}>
          {t.jobs.emptyBody}
        </EmptyState>
      </div>
    );
  }

  return (
    <ul className="min-h-0 flex-1 overflow-y-auto">
      {jobs.map((job) => {
        const eta = liveEta(job, now);
        const elapsed = liveElapsed(job, now);
        const encoded = liveEncoded(job, now) / 1000;
        const percent = job.status === "done" ? 100 : Math.max(0, job.percent);
        const shown = job.status === "running" ? Math.max(1, Math.round(percent)) : Math.floor(percent);
        const doneLabel = statusLabel(job);
        const live = job.status === "queued" || job.status === "running";
        const failed = job.status === "error" || job.status === "cancelled";
        const detail =
          job.status === "queued"
            ? t.jobs.waiting
            : job.status === "running"
              ? [
                  job.stage,
                  eta != null ? formatEta(eta) : percent >= 2 ? null : t.jobs.estimating,
                  t.jobs.elapsed(formatClock(elapsed)),
                  encoded > 0.2 ? t.jobs.encoded(formatClock(encoded), job.mode === "audio") : null,
                ]
                  .filter(Boolean)
                  .join(" · ")
              : job.status === "done"
                ? job.output
                : null;
        return (
          <li key={job.id} className="border-b border-line/60 py-2.5 pl-4 pr-2">
            <div className="flex items-center gap-3">
              <p className="min-w-0 flex-1 truncate text-xs text-ink" title={job.input}>
                {job.name}
              </p>
              <span
                className={`shrink-0 text-xs tabular-nums ${
                  job.status === "done" ? "text-ok" : failed ? "text-danger" : "text-mute"
                }`}
              >
                {doneLabel && job.status !== "queued" ? doneLabel : `${Math.min(99, shown)}%`}
              </span>
              {live ? (
                <button type="button" onClick={() => onCancel(job.id)} className={buttonClass("ghost")}>
                  {t.common.cancel}
                </button>
              ) : job.status === "done" ? (
                <button type="button" onClick={() => onReveal(job)} className={buttonClass("ghost")}>
                  {t.common.show}
                </button>
              ) : null}
            </div>

            {live ? (
              <div className="mr-2 mt-1.5 h-1 overflow-hidden rounded-full bg-raised">
                <div
                  className={`h-full rounded-full bg-accent ${job.status === "running" && percent < 2 ? "animate-pulse" : ""}`}
                  style={{
                    width: `${Math.min(100, Math.max(percent, job.status === "queued" ? 0 : percent > 0 ? percent : 4))}%`,
                    transition: "width 200ms linear",
                  }}
                />
              </div>
            ) : null}
            {detail ? (
              <p className="mr-2 mt-1 truncate text-[11px] tabular-nums text-faint" title={detail}>
                {detail}
              </p>
            ) : null}
            {job.status === "done" && job.integrity && job.integrity.verdict !== "ok" ? (
              <p
                className={`mr-2 mt-1 line-clamp-2 text-[11px] ${verdictTone(job.integrity.verdict)}`}
                title={job.integrity.issues.map((issue) => issue.detail).join("\n")}
              >
                {verdictLabel(job.integrity.verdict)}: {job.integrity.summary}
              </p>
            ) : null}
            {job.error && job.status === "error" ? (
              <p className="mr-2 mt-1 line-clamp-2 text-[11px] text-danger">{job.error}</p>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}
