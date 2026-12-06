import { useEffect, useState } from "react";
import { ConvertView } from "./ConvertView";
import { DownloadsView } from "./DownloadsView";
import { LANGUAGES, useI18n } from "./i18n";
import { IconConvert, IconDownload, IconGlobe, IconMoon, IconSun } from "./icons";
import { applyTheme, persistTheme, readTheme, type Theme } from "./theme";
import type { AppSection } from "./types";
import { UpdateNotice } from "./UpdateNotice";

const SECTIONS: { id: AppSection; icon: typeof IconDownload }[] = [
  { id: "downloads", icon: IconDownload },
  { id: "convert", icon: IconConvert },
];

const navItem = "flex h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-[13px] transition-colors";

export default function App() {
  const [section, setSection] = useState<AppSection>("downloads");
  const [theme, setTheme] = useState<Theme>(() => readTheme());
  const { t } = useI18n();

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
      <nav aria-label={t.app.sections} className="flex w-[200px] shrink-0 flex-col border-r border-line bg-sidebar px-2 pb-2 pt-3">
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
          {SECTIONS.map(({ id, icon: Icon }) => {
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
                {t.app[id]}
              </button>
            );
          })}
        </div>
        <div className="mt-auto border-t border-line pt-2">
          <UpdateNotice />
          <LanguageSwitch />
          <button
            type="button"
            onClick={toggleTheme}
            className={`${navItem} text-mute hover:bg-hover/60 hover:text-ink`}
            aria-label={theme === "dark" ? t.app.toLightTheme : t.app.toDarkTheme}
          >
            {theme === "dark" ? <IconSun className="h-4 w-4 shrink-0" /> : <IconMoon className="h-4 w-4 shrink-0" />}
            {theme === "dark" ? t.app.lightTheme : t.app.darkTheme}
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

/** Selector de idioma de la barra lateral: los dos idiomas a la vista, el activo marcado. */
function LanguageSwitch() {
  const { language, setLanguage, t } = useI18n();
  return (
    <div className="flex h-8 items-center gap-2.5 px-2.5 text-[13px] text-mute" role="group" aria-label={t.app.language}>
      <IconGlobe className="h-4 w-4 shrink-0" />
      <div className="flex gap-0.5">
        {LANGUAGES.map(({ id, label }) => {
          const active = id === language;
          return (
            <button
              key={id}
              type="button"
              lang={id}
              aria-pressed={active}
              onClick={() => setLanguage(id)}
              className={`rounded px-1.5 py-0.5 text-[12px] transition-colors ${
                active ? "bg-hover font-medium text-ink" : "hover:bg-hover/60 hover:text-ink"
              }`}
            >
              {label}
            </button>
          );
        })}
      </div>
    </div>
  );
}
