import { useEffect, useState } from "react";
import { ConvertView } from "./ConvertView";
import { DownloadsView } from "./DownloadsView";
import { IconConvert, IconDownload, IconMoon, IconSun } from "./icons";
import { applyTheme, persistTheme, readTheme, type Theme } from "./theme";
import type { AppSection } from "./types";

const SECTIONS: { id: AppSection; label: string; hint: string; icon: typeof IconDownload }[] = [
  { id: "downloads", label: "Descargas", hint: "Web, YouTube y torrents", icon: IconDownload },
  { id: "convert", label: "Conversión", hint: "Audio y subtítulos", icon: IconConvert },
];

export default function App() {
  const [section, setSection] = useState<AppSection>("downloads");
  const [theme, setTheme] = useState<Theme>(() => readTheme());

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const toggleTheme = () => {
    const next = theme === "dark" ? "light" : "dark";
    setTheme(next);
    persistTheme(next);
  };

  return (
    <div className="flex h-full bg-canvas text-ink">
      <nav className="flex w-[196px] shrink-0 flex-col border-r border-line bg-sidebar px-3 py-4">
        <div className="flex items-center gap-2.5 px-2">
          <img
            src="/icons/logo-128.png"
            srcSet="/icons/logo-128.png 1x, /icons/logo-256.png 2x"
            width={48}
            height={48}
            alt=""
            className="h-12 w-12 shrink-0 rounded-[12px]"
          />
          <div>
            <p className="text-[13px] font-semibold tracking-tight text-ink">GodConv</p>
            <p className="text-[11px] leading-snug text-faint">Descargar y convertir</p>
          </div>
        </div>
        <div className="mt-5 flex flex-col gap-1">
          {SECTIONS.map(({ id, label, hint, icon: Icon }) => {
            const active = section === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => setSection(id)}
                className={`flex items-start gap-2.5 rounded-xl px-2.5 py-2.5 text-left transition ${
                  active ? "bg-accent text-on-accent" : "text-mute hover:bg-hover hover:text-ink"
                }`}
              >
                <Icon className="mt-0.5 h-4 w-4 shrink-0" />
                <span>
                  <span className="block text-sm font-medium">{label}</span>
                  <span className={`block text-[11px] ${active ? "text-on-accent/70" : "text-faint"}`}>{hint}</span>
                </span>
              </button>
            );
          })}
        </div>
        <div className="mt-auto space-y-2 px-1">
          <button
            type="button"
            onClick={toggleTheme}
            className="flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left text-sm text-mute hover:bg-hover hover:text-ink"
            aria-label={theme === "dark" ? "Cambiar a tema claro" : "Cambiar a tema oscuro"}
          >
            {theme === "dark" ? <IconSun /> : <IconMoon />}
            {theme === "dark" ? "Tema claro" : "Tema oscuro"}
          </button>
          <p className="px-1.5 text-[11px] leading-relaxed text-faint">
            Web y torrents por separado: calidad en YouTube, archivos en magnets.
          </p>
        </div>
      </nav>

      <div className={section === "downloads" ? "flex min-h-0 min-w-0 flex-1" : "hidden"}>
        <DownloadsView active={section === "downloads"} />
      </div>
      <div className={section === "convert" ? "flex min-h-0 min-w-0 flex-1" : "hidden"}>
        <ConvertView active={section === "convert"} />
      </div>
    </div>
  );
}
