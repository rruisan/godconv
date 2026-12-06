import { getVersion } from "@tauri-apps/api/app";
import { Channel, invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { logUi } from "./log";

export type UpdateInfo = {
  version: string;
  currentVersion: string;
  notes: string | null;
  /** Segundos desde 1970 (UTC). */
  publishedAt: number | null;
};

type InstallEvent =
  | { event: "progress"; data: { downloaded: number; total: number | null } }
  | { event: "installing" };

export type UpdateState =
  | { phase: "idle" }
  | { phase: "checking"; manual: boolean }
  | { phase: "upToDate" }
  | { phase: "available"; info: UpdateInfo }
  | { phase: "downloading"; info: UpdateInfo; downloaded: number; total: number | null }
  | { phase: "installing"; info: UpdateInfo }
  | { phase: "error"; message: string; info?: UpdateInfo };

/** Primera comprobación al poco de abrir (sin competir con el arranque) y luego cada 6 h. */
const FIRST_CHECK_MS = 8_000;
const RECHECK_MS = 6 * 60 * 60 * 1000;

export const RELEASES_URL = "https://github.com/rruisan/godconv/releases";

export function releaseUrl(version: string) {
  return `${RELEASES_URL}/tag/v${version}`;
}

export function useUpdates() {
  const [version, setVersion] = useState("");
  const [state, setState] = useState<UpdateState>({ phase: "idle" });
  const busy = useRef(false);

  const check = useCallback(async (manual: boolean) => {
    if (busy.current) return;
    busy.current = true;
    setState({ phase: "checking", manual });
    try {
      const info = await invoke<UpdateInfo | null>("update_check");
      setState(info ? { phase: "available", info } : manual ? { phase: "upToDate" } : { phase: "idle" });
    } catch (err) {
      logUi("warn", "No se pudo comprobar si hay actualizaciones", String(err));
      // En segundo plano no se molesta: sin red o sin releases no es un problema.
      setState(manual ? { phase: "error", message: String(err) } : { phase: "idle" });
    } finally {
      busy.current = false;
    }
  }, []);

  const install = useCallback(async (info: UpdateInfo) => {
    if (busy.current) return;
    busy.current = true;
    setState({ phase: "downloading", info, downloaded: 0, total: null });
    const onEvent = new Channel<InstallEvent>();
    onEvent.onmessage = (message) => {
      if (message.event === "progress") {
        setState({ phase: "downloading", info, ...message.data });
      } else {
        setState({ phase: "installing", info });
      }
    };
    try {
      // En Windows no vuelve: la app se cierra y el instalador la abre de nuevo.
      await invoke("update_install", { onEvent });
    } catch (err) {
      logUi("error", "No se pudo instalar la actualización", String(err));
      setState({ phase: "error", message: String(err), info });
    } finally {
      busy.current = false;
    }
  }, []);

  useEffect(() => {
    void getVersion().then(setVersion).catch(() => {});
    if (import.meta.env.DEV) return;
    const first = window.setTimeout(() => void check(false), FIRST_CHECK_MS);
    const again = window.setInterval(() => void check(false), RECHECK_MS);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(again);
    };
  }, [check]);

  return { version, state, check, install, reset: () => setState({ phase: "idle" }) };
}
