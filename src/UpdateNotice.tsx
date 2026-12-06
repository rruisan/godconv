import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { formatBytes } from "./format";
import { IconArrowDown } from "./icons";
import { buttonClass, Dialog, DialogFooter, DialogHeader } from "./ui";
import { releaseUrl, useUpdates, type UpdateInfo, type UpdateState } from "./updates";

const DISMISSED_KEY = "godconv.update.dismissed";

/** Aviso de versión nueva en la barra lateral, número de versión y diálogo para instalar. */
export function UpdateNotice() {
  const { version, state, check, install, reset } = useUpdates();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [dismissed, setDismissed] = useState(() => localStorage.getItem(DISMISSED_KEY) ?? "");
  const openOnFind = useRef(false);

  const info = "info" in state ? state.info : undefined;
  const working = state.phase === "downloading" || state.phase === "installing";

  // "Estás al día" se borra solo.
  useEffect(() => {
    if (state.phase !== "upToDate") return;
    const timer = window.setTimeout(reset, 4000);
    return () => window.clearTimeout(timer);
  }, [state.phase, reset]);

  // Si la búsqueda la pidió el usuario y hay versión nueva, se abre el diálogo directamente.
  useEffect(() => {
    if (state.phase === "checking") return;
    if (state.phase === "available" && openOnFind.current) setDialogOpen(true);
    openOnFind.current = false;
  }, [state.phase]);

  const dismiss = (v: string) => {
    localStorage.setItem(DISMISSED_KEY, v);
    setDismissed(v);
  };

  const showCard = info && state.phase === "available" && dismissed !== info.version;

  return (
    <>
      {showCard ? (
        <div className="mb-2 rounded-md border border-accent/30 bg-accent/10 p-2.5" role="status">
          <p className="text-[12px] font-medium text-ink">GodConv {info.version}</p>
          <p className="mt-0.5 text-[11px] text-mute">Hay una versión nueva.</p>
          <div className="mt-2 flex gap-1.5">
            <button type="button" className={buttonClass("primary")} onClick={() => setDialogOpen(true)}>
              Ver y actualizar
            </button>
            <button type="button" className={buttonClass("ghost")} onClick={() => dismiss(info.version)}>
              Más tarde
            </button>
          </div>
        </div>
      ) : null}

      <VersionLine
        version={version}
        state={state}
        onCheck={() => {
          openOnFind.current = true;
          void check(true);
        }}
        onOpen={() => setDialogOpen(true)}
      />

      {dialogOpen && info ? (
        <UpdateDialog
          info={info}
          state={state}
          onClose={() => {
            if (working) return;
            setDialogOpen(false);
            if (state.phase === "error") reset();
          }}
          onInstall={() => void install(info)}
        />
      ) : null}
    </>
  );
}

function VersionLine({
  version,
  state,
  onCheck,
  onOpen,
}: {
  version: string;
  state: UpdateState;
  onCheck: () => void;
  onOpen: () => void;
}) {
  const base = "flex h-7 w-full items-center gap-2 rounded-md px-2.5 text-left text-[11px] transition-colors";
  if (state.phase === "available" || state.phase === "downloading" || state.phase === "installing") {
    return (
      <button type="button" onClick={onOpen} className={`${base} text-accent-ink hover:bg-hover/60`}>
        <IconArrowDown className="h-3.5 w-3.5 shrink-0" />
        Actualizar a {state.info.version}
      </button>
    );
  }
  const status =
    state.phase === "checking" && state.manual
      ? "Buscando…"
      : state.phase === "upToDate"
        ? "Estás al día"
        : state.phase === "error" && !state.info
          ? "No se pudo comprobar"
          : null;
  return (
    <button
      type="button"
      onClick={onCheck}
      disabled={state.phase === "checking"}
      title={state.phase === "error" ? state.message : "Buscar actualizaciones"}
      className={`${base} text-faint hover:bg-hover/60 hover:text-mute disabled:hover:bg-transparent`}
    >
      <span className="min-w-0 flex-1 truncate">{version ? `Versión ${version}` : "Versión"}</span>
      {status ? <span className={state.phase === "error" ? "text-danger" : ""}>{status}</span> : null}
    </button>
  );
}

function UpdateDialog({
  info,
  state,
  onClose,
  onInstall,
}: {
  info: UpdateInfo;
  state: UpdateState;
  onClose: () => void;
  onInstall: () => void;
}) {
  const working = state.phase === "downloading" || state.phase === "installing";
  const published = info.publishedAt
    ? new Date(info.publishedAt * 1000).toLocaleDateString("es-ES", { day: "numeric", month: "short", year: "numeric" })
    : null;
  const subtitle = [`Tienes la ${info.currentVersion}`, published ? `publicada el ${published}` : null]
    .filter(Boolean)
    .join(" · ");

  return (
    <Dialog labelledBy="update-title">
      <DialogHeader
        id="update-title"
        title={`Actualizar a GodConv ${info.version}`}
        subtitle={subtitle}
        onClose={onClose}
        closeDisabled={working}
      />
      <div className="max-h-[50vh] overflow-y-auto px-5 pb-4">
        {info.notes ? (
          <p className="whitespace-pre-wrap text-[13px] leading-relaxed text-ink">{info.notes}</p>
        ) : (
          <p className="text-[13px] text-mute">Esta versión no trae notas.</p>
        )}
        <button
          type="button"
          className="mt-3 text-xs text-accent-ink hover:underline"
          onClick={() => void openUrl(releaseUrl(info.version))}
        >
          Ver la versión en GitHub
        </button>
        {state.phase === "downloading" ? <Progress downloaded={state.downloaded} total={state.total} /> : null}
        {state.phase === "installing" ? (
          <p className="mt-4 text-xs text-mute">Abriendo el instalador… GodConv se cerrará y volverá a abrirse.</p>
        ) : null}
        {state.phase === "error" ? (
          <p role="alert" className="mt-4 rounded-md bg-danger/10 px-3 py-2 text-xs text-danger">
            {state.message}
          </p>
        ) : null}
      </div>
      <DialogFooter aside="La app se cerrará para instalar y se abrirá sola. Las descargas siguen donde estaban; lo que se esté convirtiendo se cancela.">
        <button type="button" className={buttonClass("secondary", "md")} onClick={onClose} disabled={working}>
          Más tarde
        </button>
        <button type="button" className={buttonClass("primary", "md")} onClick={onInstall} disabled={working}>
          {state.phase === "error" ? "Reintentar" : working ? "Actualizando…" : "Actualizar ahora"}
        </button>
      </DialogFooter>
    </Dialog>
  );
}

function Progress({ downloaded, total }: { downloaded: number; total: number | null }) {
  const pct = total ? Math.min(100, (downloaded / total) * 100) : null;
  return (
    <div className="mt-4">
      <div
        className="h-1 overflow-hidden rounded-full bg-raised"
        role="progressbar"
        aria-label="Descarga de la actualización"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct == null ? undefined : Math.round(pct)}
      >
        <div
          className={`h-full rounded-full bg-accent ${pct == null ? "w-1/3 animate-pulse" : ""}`}
          style={pct == null ? undefined : { width: `${pct}%` }}
        />
      </div>
      <p className="mt-1.5 text-[11px] tabular-nums text-mute">
        Descargando {formatBytes(downloaded)}
        {total ? ` de ${formatBytes(total)}` : ""}
      </p>
    </div>
  );
}
