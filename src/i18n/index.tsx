import { invoke } from "@tauri-apps/api/core";
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { logUi } from "../log";
import { en } from "./en";
import { es, type Messages } from "./es";

/**
 * Idioma de la interfaz. Lo decide el backend al arrancar (instalador, lo elegido en
 * la app o el idioma de Windows) y los textos viven en catálogos tipados: `es.ts` es la
 * referencia y `en.ts` tiene que cubrir exactamente lo mismo o TypeScript no compila.
 */
export type Language = "es" | "en";

export const LANGUAGES: { id: Language; label: string }[] = [
  { id: "en", label: "English" },
  { id: "es", label: "Español" },
];

const CATALOGS: Record<Language, Messages> = { es, en };
const LOCALES: Record<Language, string> = { es: "es-ES", en: "en-US" };

let current: Language = "es";

function apply(language: Language) {
  current = language;
  document.documentElement.lang = language;
}

/**
 * Textos del idioma activo para código fuera de los componentes (utilidades, opciones).
 * Los componentes usan `useI18n()`, que además los vuelve a pintar al cambiar de idioma.
 */
export function msg(): Messages {
  return CATALOGS[current];
}

/** Locale para `Intl` y `toLocale*` en el idioma activo. */
export function locale(): string {
  return LOCALES[current];
}

function isLanguage(value: unknown): value is Language {
  return value === "es" || value === "en";
}

/** Pregunta al backend el idioma con el que arrancar. */
export async function loadLanguage(): Promise<Language> {
  try {
    const language = await invoke<string>("i18n_language");
    if (isLanguage(language)) {
      apply(language);
      return language;
    }
  } catch (err) {
    logUi("warn", "No se pudo leer el idioma del backend", String(err));
  }
  const fallback: Language = navigator.language.toLowerCase().startsWith("es") ? "es" : "en";
  apply(fallback);
  return fallback;
}

interface I18nValue {
  language: Language;
  t: Messages;
  locale: string;
  setLanguage: (language: Language) => void;
}

const I18nContext = createContext<I18nValue | null>(null);

export function I18nProvider({ initial, children }: { initial: Language; children: ReactNode }) {
  const [language, setState] = useState<Language>(initial);

  const setLanguage = useCallback((next: Language) => {
    apply(next);
    setState(next);
    void invoke("i18n_set_language", { language: next }).catch((err) =>
      logUi("warn", "No se pudo guardar el idioma", String(err)),
    );
  }, []);

  const value = useMemo<I18nValue>(
    () => ({ language, t: CATALOGS[language], locale: LOCALES[language], setLanguage }),
    [language, setLanguage],
  );
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nValue {
  const value = useContext(I18nContext);
  if (!value) throw new Error("useI18n fuera de I18nProvider");
  return value;
}
