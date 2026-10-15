import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { DropZone } from "./DropZone";
import { FormatPicker } from "./FormatPicker";
import { IconFolder } from "./icons";
import { JobList } from "./JobList";
import { OcrInstallDialog } from "./OcrInstallDialog";
import {
  AUDIO_FORMATS,
  SUB_FORMATS,
  type JobDone,
  type JobProgress,
  type JobStarted,
  type Mode,
  type OcrPackOffer,
  type ProbeResult,
  type Quality,
  type UiJob,
} from "./types";

const OUTPUT_KEY = "godconv-output-dir";

interface Props {
  active: boolean;
}

export function ConvertView({ active }: Props) {
  const [mode, setMode] = useState<Mode>("audio");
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

  useEffect(() => {
    setFormat(mode === "audio" ? "mp3" : "srt");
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
            return { ...job, status: "done", percent: 100, error: null, output: done.outputPath ?? job.output };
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
          if (event.payload.type === "drop") {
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
    };
  }, [active, addPaths]);

  const browseFiles = async () => {
    const selected = await open({
      multiple: true,
      title: mode === "audio" ? "Elegir audio o vídeo" : "Elegir subtítulos o vídeo",
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    await addPaths(paths);
  };

  const browseFolder = async () => {
    const selected = await open({ directory: true, title: "Carpeta de salida" });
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

  const convert = async () => {
    if (relevant.length === 0) {
      setError("Añade archivos para convertir.");
      return;
    }
    if (!outputDir) {
      setError("Elige una carpeta de salida.");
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

  const kindLabel = (kind: string) => {
    if (kind === "audio") return "Audio";
    if (kind === "subtitle") return "Subtítulos";
    if (kind === "video") return "Vídeo";
    return kind;
  };

  const convertDisabled = busy || relevant.length === 0 || !outputDir;
  const convertHint =
    relevant.length === 0
      ? "Añade archivos a la izquierda."
      : !outputDir
        ? "Elige una carpeta de salida."
        : `${relevant.length} archivo${relevant.length === 1 ? "" : "s"} → ${format.toUpperCase()}`;

  return (
    <div className="flex h-full min-w-0 flex-1 flex-col bg-canvas">
      <header className="flex items-center justify-between gap-4 border-b border-line bg-header px-6 py-4">
        <div>
          <p className="text-[11px] font-semibold uppercase tracking-[0.2em] text-accent">Conversión</p>
          <h1 className="text-lg font-semibold tracking-tight text-ink">Audio y subtítulos</h1>
        </div>
        <div className="flex rounded-full bg-raised p-1 ring-1 ring-line">
          {(["audio", "subtitles"] as const).map((item) => (
            <button
              key={item}
              type="button"
              onClick={() => setMode(item)}
              className={`rounded-full px-4 py-1.5 text-sm transition ${
                mode === item ? "bg-accent font-medium text-on-accent" : "text-mute hover:text-ink"
              }`}
            >
              {item === "audio" ? "Audio" : "Subtítulos"}
            </button>
          ))}
        </div>
      </header>

      <main className="flex min-h-0 flex-1 gap-5 px-6 py-5">
        <section className="flex w-[46%] min-w-[320px] flex-col gap-3">
          <p className="text-xs font-medium uppercase tracking-wide text-mute">1 · Archivos</p>
          <DropZone
            label="Arrastra archivos aquí"
            hint={
              mode === "audio"
                ? "MP3, WAV, FLAC, M4A, MKV… o pulsa para elegir"
                : "SRT, VTT, ASS, LRC, SUP/PGS… El PGS se pasa a texto con OCR"
            }
            onPaths={addPaths}
            onBrowse={browseFiles}
          />

          <div className="min-h-0 flex-1 overflow-y-auto rounded-2xl border border-line bg-card">
            {relevant.length === 0 ? (
              <p className="px-4 py-10 text-center text-sm text-faint">
                Todavía no hay archivos en la cola.
                <br />
                Arrástralos o pulsa la zona de arriba.
              </p>
            ) : (
              <ul className="divide-y divide-line">
                {relevant.map((file) => (
                  <li key={file.path} className="flex items-start justify-between gap-3 px-4 py-3 hover:bg-hover">
                    <div className="min-w-0">
                      <p className="truncate text-sm text-ink">{file.name}</p>
                      <p className="text-xs text-mute">
                        {kindLabel(file.kind)} · {file.formatName.toUpperCase()}
                        {file.durationMs ? ` · ${(file.durationMs / 1000).toFixed(0)}s` : ""}
                      </p>
                      {file.warning ? <p className="mt-1 text-xs text-accent">{file.warning}</p> : null}
                    </div>
                    <button
                      type="button"
                      onClick={() => setFiles((prev) => prev.filter((item) => item.path !== file.path))}
                      className="text-xs text-mute hover:text-ink"
                    >
                      Quitar
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>

        <section className="flex min-w-0 flex-1 flex-col gap-3">
          <p className="text-xs font-medium uppercase tracking-wide text-mute">2 · Destino</p>
          <div className="rounded-2xl border border-line bg-card p-4">
            <FormatPicker
              formats={mode === "audio" ? AUDIO_FORMATS : SUB_FORMATS}
              format={format}
              onFormat={setFormat}
              quality={quality}
              onQuality={setQuality}
              showQuality={mode === "audio"}
            />

            <label className="mt-3 flex flex-col gap-1.5">
              <span className="text-xs font-medium uppercase tracking-wide text-mute">Carpeta de salida</span>
              <button
                type="button"
                onClick={browseFolder}
                className="flex h-10 items-center gap-2 rounded-xl border border-line bg-raised px-3 text-left text-sm text-ink hover:bg-hover"
              >
                <IconFolder className="h-4 w-4 shrink-0 text-mute" />
                <span className={`truncate ${outputDir ? "" : "text-faint"}`}>
                  {outputDir || "Elegir carpeta…"}
                </span>
              </button>
            </label>

            <button
              type="button"
              onClick={convert}
              disabled={convertDisabled}
              className="mt-3 h-11 w-full rounded-xl bg-accent text-sm font-semibold text-on-accent transition hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
            >
              {busy ? "Preparando…" : `Convertir a ${format.toUpperCase()}`}
            </button>
            <p className="mt-2 text-xs text-mute">{convertHint}</p>
            {error ? <p className="mt-2 text-sm text-danger">{error}</p> : null}
          </div>

          <p className="pt-1 text-xs font-medium uppercase tracking-wide text-mute">3 · Trabajos</p>
          <JobList jobs={jobs} onCancel={cancel} />
        </section>
      </main>

      {ocrOffers ? (
        <OcrInstallDialog
          offers={ocrOffers}
          context="Vas a convertir subtítulos de imagen."
          declineLabel="Convertir sin instalar"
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
