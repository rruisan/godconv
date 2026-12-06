import { useEffect, useState } from "react";
import { ConvertView } from "./ConvertView";
import { DownloadsView } from "./DownloadsView";
import { IconConvert, IconDownload, IconMoon, IconSun } from "./icons";
import { applyTheme, persistTheme, readTheme, type Theme } from "./theme";
import type { AppSection } from "./types";
import { UpdateNotice } from "./UpdateNotice";

const SECTIONS: { id: AppSection; label: string; icon: typeof IconDownload }[] = [
  { id: "downloads", label: "Descargas", icon: IconDownload },
  { id: "convert", label: "Conversión", icon: IconConvert },
];

const navItem = "flex h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-[13px] transition-colors";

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
      <nav aria-label="Secciones" className="flex w-[200px] shrink-0 flex-col border-r border-line bg-sidebar px-2 pb-2 pt-3">
        <div className="flex h-9 items-center gap-2.5 px-2">
          <img
            src="/icons/logo-64.png"
            srcSet="/icons/logo-64.png 1x, /icons/logo-128.png 2x"
            width={24}
            height={24}
            alt=""
            className="h-6 w-6 shrink-0 rounded-md"
          />
          <span className="text-[13px] font-semibold tracking-tight text-ink">GodConv</span>
        </div>
        <div className="mt-3 flex flex-col gap-0.5">
          {SECTIONS.map(({ id, label, icon: Icon }) => {
            const active = section === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => setSection(id)}
                aria-current={active ? "page" : undefined}
                className={`${navItem} ${
                  active ? "bg-hover font-medium text-ink" : "text-mute hover:bg-hover/60 hover:text-ink"
                }`}
              >
                <Icon className={`h-4 w-4 shrink-0 ${active ? "text-accent" : ""}`} />
                {label}
              </button>
            );
          })}
        </div>
        <div className="mt-auto border-t border-line pt-2">
          <UpdateNotice />
          <button
            type="button"
            onClick={toggleTheme}
            className={`${navItem} text-mute hover:bg-hover/60 hover:text-ink`}
            aria-label={theme === "dark" ? "Cambiar a tema claro" : "Cambiar a tema oscuro"}
          >
            {theme === "dark" ? <IconSun className="h-4 w-4 shrink-0" /> : <IconMoon className="h-4 w-4 shrink-0" />}
            {theme === "dark" ? "Tema claro" : "Tema oscuro"}
          </button>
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
