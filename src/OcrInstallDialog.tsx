import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { msg, useI18n } from "./i18n";
import { Dialog, DialogFooter, DialogHeader, buttonClass } from "./ui";
import type { OcrInstallStatus, OcrPackOffer } from "./types";

interface Props {
  offers: OcrPackOffer[];
  /** Qué se está haciendo y por qué hace falta el OCR. */
  context: string;
  declineLabel?: string;
  /** El usuario no quiere instalar. */
  onDecline: () => void;
  /** Cerrar sin decidir (Esc / Ocultar). */
  onDismiss: () => void;
  /** La instalación terminó (bien o mal) y el usuario cerró el aviso. */
  onFinished: (status: OcrInstallStatus) => void;
}

type Phase = "ask" | "running" | "done";

function packPhase(status: OcrInstallStatus) {
  if (status.bytesTotal && (status.bytesDone ?? 0) < status.bytesTotal) {
    const mb = (bytes: number) => Math.round(bytes / (1024 * 1024));
    return msg().ocr.downloadingMb(mb(status.bytesDone ?? 0), mb(status.bytesTotal));
  }
  if (status.bytesTotal || (status.percent ?? 0) >= 100) return msg().ocr.installingPack;
  return msg().ocr.preparing;
}

function clock(secs: number) {
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function OcrInstallDialog({
  offers,
  context,
  declineLabel,
  onDecline,
  onDismiss,
  onFinished,
}: Props) {
  const [phase, setPhase] = useState<Phase>("ask");
  const { t } = useI18n();
  const [status, setStatus] = useState<OcrInstallStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [rebootPending, setRebootPending] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const polling = useRef(0);

  const labelOf = useCallback(
    (cap: string) => offers.find((offer) => offer.capability === cap)?.label ?? cap,
    [offers],
  );

  const poll = useCallback(() => {
    window.clearInterval(polling.current);
    setPhase("running");
    polling.current = window.setInterval(async () => {
      try {
        const next = await invoke<OcrInstallStatus>("ocr_packs_status");
        setStatus(next);
        if (!next.running && next.finished) {
          window.clearInterval(polling.current);
          setPhase("done");
        }
      } catch (err) {
        window.clearInterval(polling.current);
        setError(String(err));
        setPhase("ask");
      }
    }, 500);
  }, []);

  useEffect(() => {
    // Una instalación lanzada antes (p. ej. desde otra pestaña) sigue su curso.
    void invoke<OcrInstallStatus>("ocr_packs_status").then((current) => {
      if (current.running) {
        setStatus(current);
        poll();
      }
    });
    void invoke<{ rebootPending: boolean }>("ocr_packs_precheck")
      .then((check) => setRebootPending(check.rebootPending))
      .catch(() => undefined);
    return () => window.clearInterval(polling.current);
  }, [poll]);

  const cancel = async () => {
    setCancelling(true);
    try {
      await invoke("ocr_packs_cancel");
    } catch (err) {
      setError(String(err));
      setCancelling(false);
    }
  };

  const install = async (caps: string[]) => {
    setError(null);
    setStatus(null);
    setCancelling(false);
    try {
      await invoke("ocr_packs_install", { capabilities: caps });
      poll();
    } catch (err) {
      setError(String(err));
    }
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && phase === "ask") onDismiss();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDismiss, phase]);

  const total = status?.total || offers.length;
  const done = status?.done ?? 0;
  const packPct = status?.bytesTotal
    ? ((status.bytesDone ?? 0) / status.bytesTotal) * 100
    : (status?.percent ?? 0);
  const pct =
    phase === "done" ? 100 : total > 0 ? Math.max(3, ((done + Math.min(packPct, 99) / 100) / total) * 100) : 3;
  const failed = status?.failed ?? [];
  const installed = status?.installed ?? [];

  return (
    <Dialog labelledBy="ocr-install-title">
      <DialogHeader
        id="ocr-install-title"
        title={
          phase === "done"
            ? failed.length === 0
              ? t.ocr.titleDone
              : t.ocr.titlePartial
            : t.ocr.titleAsk
        }
        subtitle={t.ocr.subtitle}
      />

      <div className="flex flex-col gap-3 px-5 pb-5 text-[13px] leading-relaxed text-mute">
        {phase === "ask" ? (
          <>
            <p>
              {context} {t.ocr.needs(offers.length)}
            </p>
            <div className="flex flex-wrap gap-1.5">
              {offers.map((offer) => (
                <span
                  key={offer.capability}
                  className="rounded bg-raised px-2 py-0.5 text-xs font-medium text-ink"
                >
                  {offer.label}
                </span>
              ))}
            </div>
            <p className="text-xs text-faint">
              {t.ocr.howItWorks(offers.length)}
            </p>
            {rebootPending ? (
              <p className="rounded-md border-l-2 border-danger bg-danger/10 px-3 py-2 text-xs text-danger">
                {t.ocr.rebootPending}
              </p>
            ) : null}
          </>
        ) : null}

        {phase === "running" ? (
          <>
            <p className="text-ink">
              {cancelling
                ? t.ocr.cancelling
                : status?.current
                  ? `${status.current} (${Math.min(done + 1, total)}/${total}) · ${packPhase(status)}`
                  : done === 0
                    ? t.ocr.waitingPermission
                    : t.ocr.finishing}
            </p>
            <div className="h-1.5 overflow-hidden rounded-full bg-raised">
              <div className="h-full rounded-full bg-accent transition-all" style={{ width: `${pct}%` }} />
            </div>
            <p className="flex justify-between text-xs text-faint">
              <span>
                {status?.current
                  ? t.ocr.workingAlone
                  : t.ocr.pressYes}
              </span>
              {status?.current && status.elapsedSecs > 0 ? (
                <span className="shrink-0 pl-3 tabular-nums">{clock(status.elapsedSecs)}</span>
              ) : null}
            </p>
            {rebootPending && status?.current ? (
              <p className="text-xs text-danger">
                {t.ocr.rebootStuck}
              </p>
            ) : null}
          </>
        ) : null}

        {phase === "done" && status ? (
          <>
            {installed.length > 0 ? (
              <p className="rounded-md border-l-2 border-ok bg-ok/10 px-3 py-2 text-xs text-ink">
                {t.ocr.installed(installed.map(labelOf).join(", "))}
                {status.restartNeeded ? t.ocr.restartNeeded : ""}
              </p>
            ) : null}
            {status.errors.length > 0 ? (
              <ul className="space-y-1 rounded-md border-l-2 border-danger bg-danger/10 px-3 py-2 text-xs text-danger">
                {status.errors.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            ) : null}
            {failed.length > 0 ? (
              <p className="text-xs text-faint">
                {t.ocr.fallback}
              </p>
            ) : null}
          </>
        ) : null}

        {error ? <p className="text-xs text-danger">{error}</p> : null}
      </div>

      <DialogFooter>
        {phase === "ask" ? (
          <>
            <button
              type="button"
              onClick={onDecline}
              className={buttonClass("secondary", "md")}
            >
              {declineLabel ?? t.ocr.continueWithout}
            </button>
            <button
              type="button"
              onClick={() => void install(offers.map((offer) => offer.capability))}
              className={buttonClass("primary", "md")}
            >
              {t.ocr.install}
            </button>
          </>
        ) : null}
        {phase === "running" ? (
          <>
            <button
              type="button"
              onClick={() => void cancel()}
              disabled={cancelling}
              className={`${buttonClass("secondary", "md")} text-danger`}
              title={t.ocr.cancelTitle}
            >
              {t.common.cancel}
            </button>
            <button
              type="button"
              onClick={onDismiss}
              className={buttonClass("secondary", "md")}
              title={t.ocr.hideTitle}
            >
              {t.ocr.hide}
            </button>
          </>
        ) : null}
        {phase === "done" && status ? (
          <>
            {failed.length > 0 ? (
              <button
                type="button"
                onClick={() => void install(failed)}
                className={buttonClass("secondary", "md")}
              >
                {t.ocr.retry}
              </button>
            ) : null}
            <button
              type="button"
              onClick={() => onFinished(status)}
              className={buttonClass("primary", "md")}
            >
              {t.ocr.continue}
            </button>
          </>
        ) : null}
      </DialogFooter>
    </Dialog>
  );
}
