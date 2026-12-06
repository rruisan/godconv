import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { IconConvert, IconFile, IconFolder, IconMusic, IconPlus, IconShield, IconSubtitles, IconX } from "./icons";
import { depthOptions, verdictDot, verdictLabel } from "./integrity";
import { useI18n } from "./i18n";
import type { Messages } from "./i18n/es";
import { JobList } from "./JobList";
import { VerifyPanel, useIntegrityChecks } from "./VerifyPanel";
import { OcrInstallDialog } from "./OcrInstallDialog";
import {
  CommandBar,
  EmptyState,
  FolderButton,
  MessageBar,
  PaneHeader,
  Segmented,
  Select,
  StatusBar,
  buttonClass,
  fieldClass,
} from "./ui";
import {
  AUDIO_FORMATS,
  SUB_FORMATS,
  type JobDone,
  type JobProgress,
  type IntegrityDepth,
  type JobStarted,
  type Mode,
  type OcrPackOffer,
  type ProbeResult,
  type Quality,
  type UiJob,
} from "./types";

const OUTPUT_KEY = "godconv-output-dir";

function qualityOptions(t: Messages): { value: Quality; label: string }[] {
  return [
    { value: "alta", label: t.convert.quality.high },
    { value: "media", label: t.convert.quality.medium },
    { value: "original", label: t.convert.quality.original },
  ];
}

interface Props {
  active: boolean;
}

export function ConvertView({ active }: Props) {
  const { t } = useI18n();
  const c = t.convert;
  const [mode, setMode] = useState<Mode | "verify">("audio");
  const [depth, setDepth] = useState<IntegrityDepth>("standard");
  const checks = useIntegrityChecks();
  const [files, setFiles] = useState<ProbeResult[]>([]);
  const [format, setFormat] = useState("mp3");
  const [quality, setQuality] = useState<Quality>("alta");
  const [outputDir, setOutputDir] = useState(
    () => localStorage.getItem(OUTPUT_KEY) ?? localStorage.getItem("god-converter-output-dir") ?? "",
  );
  const [jobs, setJobs] = useState<UiJob[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [ocrOffers, setOcrOffers] = useState<OcrPackOffer[] | null>(null);
  const [dragging, setDragging] = useState(false);

  useEffect(() => {
    if (mode !== "verify") setFormat(mode === "audio" ? "mp3" : "srt");
  }, [mode]);

  const addPaths = useCallback(async (paths: string[]) => {
    if (paths.length === 0) return;
    setError(null);
    try {
      const probed = await invoke<ProbeResult[]>("probe_paths", { paths });
      setFiles((prev) => {
        const map = new Map(prev.map((f) => [f.path, f]));
        for (const item of probed) map.set(item.path, item);
        return Array.from(map.values());
      });
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    let unlistenDrop: (() => void) | undefined;
    let unlistenProgress: (() => void) | undefined;
    let unlistenDone: (() => void) | undefined;

    listen<JobProgress>("job-progress", (event) => {
      const { id, percent, etaSecs, encodedMs, elapsedSecs, stage } = event.payload;
      setJobs((prev) =>
        prev.map((job) =>
          job.id === id
            ? {
                ...job,
                status: "running",
                percent,
                etaSecs,
                encodedMs: encodedMs ?? job.encodedMs,
                elapsedSecs: elapsedSecs ?? job.elapsedSecs,
                stage: stage ?? job.stage,
                progressAt: Date.now(),
                startedAt: job.startedAt ?? Date.now(),
              }
            : job,
        ),
      );
    }).then((fn) => {
      unlistenProgress = fn;
    });

    listen<JobDone>("job-done", (event) => {
      const done = event.payload;
      setJobs((prev) =>
        prev.map((job) => {
          if (job.id !== done.id) return job;
          if (done.ok) {
            return {
              ...job,
              status: "done",
              percent: 100,
              error: null,
              output: done.outputPath ?? job.output,
              integrity: done.integrity ?? null,
            };
          }
          const cancelled = done.error === "Cancelado";
          return {
            ...job,
            status: cancelled ? "cancelled" : "error",
            error: done.error,
          };
        }),
      );
    }).then((fn) => {
      unlistenDone = fn;
    });

    if (active) {
      getCurrentWebview()
        .onDragDropEvent((event) => {
          if (event.payload.type === "enter") setDragging(true);
          if (event.payload.type === "leave") setDragging(false);
          if (event.payload.type === "drop") {
            setDragging(false);
            void addPaths(event.payload.paths);
          }
        })
        .then((fn) => {
          unlistenDrop = fn;
        });
    }

    return () => {
      unlistenDrop?.();
      unlistenProgress?.();
      unlistenDone?.();
      setDragging(false);
    };
  }, [active, addPaths]);

  const browseFiles = async () => {
    const selected = await open({
      multiple: true,
      title:
        mode === "audio"
          ? c.dialogs.pickAudio
          : mode === "verify"
            ? c.dialogs.pickVerify
            : c.dialogs.pickSubtitles,
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    await addPaths(paths);
  };

  const browseFolder = async () => {
    const selected = await open({ directory: true, title: c.dialogs.outputFolder, defaultPath: outputDir || undefined });
    if (typeof selected === "string" && selected) {
      setOutputDir(selected);
      localStorage.setItem(OUTPUT_KEY, selected);
    }
  };

  const relevant = useMemo(
    () =>
      files.filter((file) =>
        mode === "audio" ? file.hasAudio || file.kind === "audio" || file.kind === "video" : true,
      ),
    [files, mode],
  );

  const verifyFolder = async () => {
    const selected = await open({ directory: true, title: c.dialogs.verifyFolder });
    if (typeof selected === "string" && selected) await checks.start([selected], depth);
  };

  const convert = async () => {
    if (mode === "verify") {
      await checks.start(
        relevant.map((file) => file.path),
        depth,
      );
      return;
    }
    if (relevant.length === 0) {
      setError(c.errors.addFiles);
      return;
    }
    if (!outputDir) {
      setError(c.errors.chooseOutput);
      return;
    }
    setBusy(true);
    setError(null);
    if (mode === "subtitles") {
      const bitmap = relevant.filter((file) => file.hasBitmapSubs && !file.hasTextSubs).map((file) => file.path);
      if (bitmap.length > 0) {
        try {
          const offers = await invoke<OcrPackOffer[]>("ocr_packs_for_files", { paths: bitmap });
          if (offers.length > 0) {
            setOcrOffers(offers);
            return;
          }
        } catch {
          // Sin la comprobación se convierte igual; el OCR avisará si falta algo.
        }
      }
    }
    await startJobs();
  };

  const startJobs = async () => {
    if (mode === "verify") return;
    setBusy(true);
    setError(null);
    try {
      const started = await invoke<JobStarted[]>("start_jobs", {
        req: {
          files: relevant.map((f) => f.path),
          mode,
          outputFormat: format,
          quality,
          outputDir,
        },
      });
      setJobs((prev) => [
        ...started.map((job) => ({
          id: job.id,
          input: job.input,
          output: job.output,
          name: job.input.split(/[/\\]/).pop() ?? job.input,
          mode,
          status: "queued" as const,
          percent: 0,
          etaSecs: null,
          encodedMs: 0,
          elapsedSecs: 0,
          progressAt: null,
          startedAt: null,
          error: null,
          stage: null,
        })),
        ...prev,
      ]);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const cancel = async (id: string) => {
    await invoke("cancel_job", { id });
    setJobs((prev) =>
      prev.map((job) =>
        job.id === id && (job.status === "queued" || job.status === "running")
          ? { ...job, status: "cancelled", error: "Cancelado" }
          : job,
      ),
    );
  };

  const reveal = async (job: UiJob) => {
    try {
      await revealItemInDir(job.output);
    } catch (err) {
      setError(String(err));
    }
  };

  const kindLabel = (kind: string) => {
    if (kind === "audio") return c.kinds.audio;
    if (kind === "subtitle") return c.kinds.subtitle;
    if (kind === "video") return c.kinds.video;
    return kind;
  };

  const running = jobs.filter((job) => job.status === "queued" || job.status === "running").length;
  const finished = jobs.length - running;
  const verifying = mode === "verify";
  const convertDisabled = verifying ? checks.running || relevant.length === 0 : busy || relevant.length === 0 || !outputDir;
  const depths = depthOptions();
  const depthTitle = depths.find((o) => o.value === depth)?.title;
  const convertHint =
    relevant.length === 0
      ? verifying
        ? c.hints.addFilesToVerify
        : c.errors.addFiles
      : verifying
        ? `${c.hints.files(relevant.length)} · ${depthTitle}`
        : !outputDir
        ? c.errors.chooseOutput
        : `${c.hints.files(relevant.length)} → ${format.toUpperCase()}`;

  const main = (
    <>
      <Segmented
        size="md"
        label={c.modes.label}
        value={mode}
        onChange={setMode}
        options={[
          {
            value: "audio",
            label: (
              <>
                <IconMusic className="h-4 w-4" /> {c.modes.audio}
              </>
            ),
          },
          {
            value: "subtitles",
            label: (
              <>
                <IconSubtitles className="h-4 w-4" /> {c.modes.subtitles}
              </>
            ),
          },
          {
            value: "verify",
            title: c.modes.verifyTitle,
            label: (
              <>
                <IconShield className="h-4 w-4" /> {c.modes.verify}
              </>
            ),
          },
        ]}
      />
      <button
        type="button"
        onClick={() => void browseFiles()}
        className={`${fieldClass} flex min-w-0 flex-1 items-center gap-2.5 text-left hover:border-accent/60`}
      >
        <IconFile className="h-4 w-4 shrink-0 text-faint" />
        <span className="truncate text-faint">
          {mode === "audio" ? c.pick.audio : verifying ? c.pick.verify : c.pick.subtitles}
        </span>
      </button>
      <button
        type="button"
        onClick={() => void convert()}
        disabled={convertDisabled}
        title={convertHint}
        className={`${buttonClass("primary", "md")} min-w-[112px]`}
      >
        {verifying ? <IconShield className="h-4 w-4" /> : <IconConvert className="h-4 w-4" />}
        {verifying
          ? checks.running
            ? c.actions.verifying
            : c.actions.verify
          : busy
            ? c.actions.preparing
            : c.actions.convertTo(format.toUpperCase())}
      </button>
    </>
  );

  const meta = verifying ? (
    <span className="flex items-center gap-1.5 pl-1.5">
      <Select
        label={c.level}
        value={depth}
        onChange={setDepth}
        title={depthTitle}
        options={depths.map(({ value, label }) => ({ value, label }))}
      />
      <button
        type="button"
        onClick={() => void verifyFolder()}
        disabled={checks.running}
        className={buttonClass("ghost")}
        title={c.folderTitle}
      >
        <IconFolder className="h-3.5 w-3.5" /> {c.folder}
      </button>
    </span>
  ) : (
    <>
      <span className="flex items-center gap-1.5 pl-1.5">
        <Select
          label={c.format}
          value={format}
          onChange={setFormat}
          options={(mode === "audio" ? AUDIO_FORMATS : SUB_FORMATS).map((item) => ({
            value: item,
            label: item.toUpperCase(),
          }))}
        />
        {mode === "audio" ? (
          <Select label={c.quality.label} value={quality} onChange={setQuality} options={qualityOptions(t)} />
        ) : null}
      </span>
      <FolderButton path={outputDir} onClick={() => void browseFolder()} />
    </>
  );

  return (
    <div className="flex h-full min-w-0 flex-1 flex-col bg-canvas">
      <CommandBar main={main} meta={meta} />

      {error ? (
        <MessageBar tone="error" onDismiss={() => setError(null)}>
          {error}
        </MessageBar>
      ) : null}
      {checks.error ? (
        <MessageBar tone="error" onDismiss={checks.clearError}>
          {checks.error}
        </MessageBar>
      ) : null}

      <div className="relative flex min-h-0 flex-1">
        <section className="flex min-w-0 flex-1 flex-col">
          <PaneHeader title={c.panes.files} count={relevant.length}>
            {relevant.length > 0 ? (
              <>
                <button type="button" onClick={() => void browseFiles()} className={buttonClass("ghost")}>
                  <IconPlus className="h-3.5 w-3.5" /> {c.actions.add}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const gone = new Set(relevant.map((file) => file.path));
                    setFiles((prev) => prev.filter((file) => !gone.has(file.path)));
                  }}
                  className={buttonClass("ghost")}
                >
                  {c.actions.empty}
                </button>
              </>
            ) : null}
          </PaneHeader>
          <div className="min-h-0 flex-1 overflow-y-auto">
            {relevant.length === 0 ? (
              <EmptyState
                icon={<IconFile className="h-6 w-6" />}
                title={c.emptyTitle}
                action={
                  <button type="button" onClick={() => void browseFiles()} className={buttonClass("secondary")}>
                    {c.actions.chooseFiles}
                  </button>
                }
              >
                {mode === "audio" ? c.emptyBody.audio : verifying ? c.emptyBody.verify : c.emptyBody.subtitles}
              </EmptyState>
            ) : (
              <ul>
                {relevant.map((file) => (
                  <li
                    key={file.path}
                    className="group flex items-center gap-3 border-b border-line/60 py-2 pl-4 pr-2 hover:bg-hover"
                  >
                    {verifying ? (
                      <span
                        className={`h-1.5 w-1.5 shrink-0 rounded-full ${verdictDot(checks.verdictOf(file.path))}`}
                        title={(() => {
                          const verdict = checks.verdictOf(file.path);
                          return verdict ? verdictLabel(verdict) : t.integrity.status.idle;
                        })()}
                      />
                    ) : null}
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-xs text-ink" title={file.path}>
                        {file.name}
                      </p>
                      <p className="truncate text-[11px] text-faint">
                        {kindLabel(file.kind)} · {file.formatName.toUpperCase()}
                        {file.durationMs ? ` · ${(file.durationMs / 1000).toFixed(0)} s` : ""}
                      </p>
                      {file.warning ? <p className="mt-0.5 text-[11px] text-accent-ink">{file.warning}</p> : null}
                    </div>
                    <button
                      type="button"
                      onClick={() => setFiles((prev) => prev.filter((item) => item.path !== file.path))}
                      title={c.removeTitle}
                      aria-label={c.removeAria(file.name)}
                      className={`${buttonClass("ghost")} w-7 px-0 opacity-0 focus-visible:opacity-100 group-hover:opacity-100`}
                    >
                      <IconX className="h-3.5 w-3.5" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>

        <section className="flex w-[44%] min-w-[300px] flex-col border-l border-line">
          {verifying ? (
            <>
              <PaneHeader title={c.panes.verification} count={checks.reports.length}>
                {checks.reports.length > 0 && !checks.running ? (
                  <button type="button" onClick={checks.clear} className={buttonClass("ghost")}>
                    {c.actions.clear}
                  </button>
                ) : null}
              </PaneHeader>
              <VerifyPanel checks={checks} />
            </>
          ) : (
            <>
              <PaneHeader title={c.panes.conversions} count={jobs.length}>
                {finished > 0 ? (
                  <button
                    type="button"
                    onClick={() =>
                      setJobs((prev) => prev.filter((job) => job.status === "queued" || job.status === "running"))
                    }
                    className={buttonClass("ghost")}
                  >
                    {c.actions.clearFinished}
                  </button>
                ) : null}
              </PaneHeader>
              <JobList jobs={jobs} onCancel={(id) => void cancel(id)} onReveal={(job) => void reveal(job)} />
            </>
          )}
        </section>

        {dragging ? (
          <div className="pointer-events-none absolute inset-2 z-30 flex items-center justify-center rounded-lg border-2 border-dashed border-accent bg-canvas/90">
            <p className="text-[13px] font-medium text-ink">{c.dropHere}</p>
          </div>
        ) : null}
      </div>

      <StatusBar>
        <span>
          {c.hints.files(relevant.length)}
          {running > 0 ? ` · ${c.conversionsRunning(running)}` : ""}
        </span>
      </StatusBar>

      {ocrOffers ? (
        <OcrInstallDialog
          offers={ocrOffers}
          context={c.ocrContext}
          declineLabel={c.ocrDecline}
          onDecline={() => {
            setOcrOffers(null);
            void startJobs();
          }}
          onDismiss={() => {
            setOcrOffers(null);
            setBusy(false);
          }}
          onFinished={() => {
            setOcrOffers(null);
            void startJobs();
          }}
        />
      ) : null}
    </div>
  );
}
