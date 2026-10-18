import { invoke } from "@tauri-apps/api/core";

/** Deja el aviso en la consola del navegador y en el registro de la app. */
export function logUi(level: "debug" | "info" | "warn" | "error", message: string, detail?: unknown) {
  const text =
    detail == null
      ? message
      : `${message} ${typeof detail === "string" ? detail : JSON.stringify(detail)}`;
  if (level === "error") console.error(text);
  else if (level === "warn") console.warn(text);
  else if (level === "debug") console.debug(text);
  else console.info(text);
  void invoke("client_log", { level, message: text }).catch(() => {});
}
