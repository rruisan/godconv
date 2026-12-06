import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useI18n } from "./i18n";
import { IconChevronDown, IconFolder, IconX } from "./icons";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger" | "destructive";

const BUTTON_BASE =
  "inline-flex shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-md transition-colors disabled:cursor-not-allowed disabled:opacity-40";

const BUTTON_VARIANT: Record<ButtonVariant, string> = {
  primary: "bg-accent font-semibold text-on-accent hover:brightness-105",
  secondary: "border border-line-strong bg-field text-ink hover:bg-hover disabled:hover:bg-field",
  ghost: "text-mute hover:bg-hover hover:text-ink disabled:hover:bg-transparent disabled:hover:text-mute",
  danger: "text-danger hover:bg-danger/10 disabled:hover:bg-transparent",
  destructive: "bg-danger font-semibold text-white hover:brightness-110",
};

const BUTTON_SIZE = {
  sm: "h-7 px-2 text-xs",
  md: "h-9 px-3.5 text-[13px]",
};

export function buttonClass(variant: ButtonVariant, size: keyof typeof BUTTON_SIZE = "sm") {
  return `${BUTTON_BASE} ${BUTTON_VARIANT[variant]} ${BUTTON_SIZE[size]}`;
}

export const fieldClass =
  "h-9 rounded-md border border-line-strong bg-field px-3 text-[13px] text-ink outline-none placeholder:text-faint focus:border-accent";

export const selectClass =
  "h-8 w-full rounded-md border border-line-strong bg-field px-2 text-xs text-ink outline-none focus:border-accent";

export function Segmented<T extends string>({
  value,
  options,
  onChange,
  size = "sm",
  disabled = false,
  label,
}: {
  value: T;
  options: { value: T; label: ReactNode; title?: string }[];
  onChange: (value: T) => void;
  size?: "sm" | "md";
  disabled?: boolean;
  label?: string;
}) {
  const item = size === "md" ? "h-8 px-3 text-[13px]" : "h-6 px-2.5 text-xs";
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className={`inline-flex max-w-full shrink-0 flex-wrap rounded-md bg-raised p-0.5 ${
        disabled ? "pointer-events-none opacity-45" : ""
      }`}
    >
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            aria-checked={active}
            title={option.title}
            onClick={() => onChange(option.value)}
            className={`inline-flex items-center gap-1.5 whitespace-nowrap rounded-[5px] ${item} transition-colors ${
              active ? "bg-field font-medium text-ink shadow-sm ring-1 ring-line-strong/70" : "text-mute hover:text-ink"
            }`}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

export function Switch({
  checked,
  onChange,
  label,
  hint,
  disabled = false,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label?: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
}) {
  const knob = (
    <span
      className={`relative inline-flex h-4 w-7 shrink-0 items-center rounded-full transition-colors ${
        checked ? "bg-accent" : "bg-line-strong"
      }`}
    >
      <span
        className={`absolute h-3 w-3 rounded-full bg-white shadow-sm transition-transform ${
          checked ? "translate-x-[14px]" : "translate-x-[2px]"
        }`}
      />
    </span>
  );
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`flex shrink-0 items-start gap-2.5 text-left disabled:cursor-not-allowed disabled:opacity-45 ${
        label ? "w-full" : ""
      }`}
    >
      <span className="mt-px">{knob}</span>
      {label ? (
        <span className="min-w-0">
          <span className="block text-xs text-ink">{label}</span>
          {hint ? <span className="block text-[11px] leading-snug text-faint">{hint}</span> : null}
        </span>
      ) : null}
    </button>
  );
}

/** Columna de ajustes sin marco: título (con interruptor si se puede apagar) y sus campos. */
export function OptionSection({
  title,
  enabled,
  onToggle,
  off,
  children,
}: {
  title: string;
  enabled?: boolean;
  onToggle?: (next: boolean) => void;
  off?: ReactNode;
  children: ReactNode;
}) {
  const toggleable = onToggle != null;
  const on = !toggleable || Boolean(enabled);
  return (
    <section className="flex min-w-0 flex-col gap-3">
      {toggleable ? (
        <Switch
          checked={Boolean(enabled)}
          onChange={onToggle}
          label={<span className="font-semibold">{title}</span>}
        />
      ) : (
        <h3 className="text-xs font-semibold text-ink">{title}</h3>
      )}
      {on ? children : <p className="text-[11px] leading-snug text-faint">{off}</p>}
    </section>
  );
}

export function FieldLabel({ children }: { children: ReactNode }) {
  return <span className="text-[11px] text-mute">{children}</span>;
}

/** Desplegable compacto para barras: etiqueta en línea, valor y flecha. */
export function Select<T extends string>({
  value,
  onChange,
  options,
  label,
  title,
  highlight = false,
}: {
  value: T;
  onChange: (value: T) => void;
  options: { value: T; label: string }[];
  label?: string;
  title?: string;
  highlight?: boolean;
}) {
  return (
    <label
      title={title}
      className={`relative inline-flex h-7 shrink-0 items-center rounded-md border text-xs focus-within:border-accent ${
        highlight ? "border-accent/60 bg-accent/10" : "border-line-strong bg-field"
      }`}
    >
      {label ? <span className="pointer-events-none whitespace-nowrap pl-2 text-mute">{label}</span> : null}
      <select
        value={value}
        onChange={(e) => onChange(e.target.value as T)}
        className={`h-full cursor-pointer appearance-none bg-transparent pr-6 outline-none ${label ? "pl-1" : "pl-2"} ${
          highlight ? "font-medium text-accent-ink" : "text-ink"
        }`}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      <IconChevronDown className="pointer-events-none absolute right-1.5 h-3.5 w-3.5 text-faint" />
    </label>
  );
}

/** Barra de órdenes de cada vista: fila principal, fila de ajustes y panel opcional. */
export function CommandBar({ main, meta, panel }: { main: ReactNode; meta: ReactNode; panel?: ReactNode }) {
  return (
    <div className="@container shrink-0 border-b border-line bg-header">
      <div className="flex items-center gap-2 px-4 pt-3">{main}</div>
      <div className="flex h-10 min-w-0 items-center gap-1 px-2.5">{meta}</div>
      {panel}
    </div>
  );
}

/** Carpeta de destino; mismo sitio y aspecto en todas las vistas. */
export function FolderButton({ path, onClick }: { path: string; onClick: () => void }) {
  const { t } = useI18n();
  return (
    <button
      type="button"
      onClick={onClick}
      title={path ? t.folder.saveInTitle(path) : t.folder.chooseTitle}
      className={`${buttonClass("ghost")} ml-auto min-w-0 max-w-[50%]`}
    >
      <IconFolder className="h-3.5 w-3.5 shrink-0" />
      <span className="shrink-0">{t.folder.saveIn}</span>
      <span className={`min-w-0 truncate ${path ? "text-ink" : "font-medium text-accent-ink"}`}>
        {path || t.folder.choose}
      </span>
    </button>
  );
}

export function MessageBar({
  tone,
  children,
  onDismiss,
}: {
  tone: "error" | "info";
  children: ReactNode;
  onDismiss?: () => void;
}) {
  const { t } = useI18n();
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      className={`flex shrink-0 items-center gap-3 border-b px-4 py-1.5 text-xs leading-snug ${
        tone === "error" ? "border-danger/20 bg-danger/10 text-danger" : "border-accent/20 bg-accent/10 text-ink"
      }`}
    >
      <span className="min-w-0 flex-1">{children}</span>
      {onDismiss ? (
        <button
          type="button"
          onClick={onDismiss}
          aria-label={t.common.closeNotice}
          className="-mr-1.5 rounded p-1 opacity-70 hover:bg-black/5 hover:opacity-100"
        >
          <IconX className="h-3.5 w-3.5" />
        </button>
      ) : null}
    </div>
  );
}

export function StatusBar({ children }: { children: ReactNode }) {
  return (
    <footer className="flex h-7 shrink-0 items-center gap-4 border-t border-line bg-header px-4 text-[11px] tabular-nums text-mute">
      {children}
    </footer>
  );
}

export function Tabs<T extends string>({
  value,
  onChange,
  options,
}: {
  value: T;
  onChange: (value: T) => void;
  options: { value: T; label: ReactNode }[];
}) {
  return (
    <div role="tablist" className="flex h-full items-stretch gap-5">
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="tab"
            aria-selected={active}
            onClick={() => onChange(option.value)}
            className={`relative whitespace-nowrap text-xs transition-colors after:absolute after:inset-x-0 after:bottom-0 after:h-0.5 after:rounded-full ${
              active ? "font-medium text-ink after:bg-accent" : "text-mute after:bg-transparent hover:text-ink"
            }`}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

/** Cabecera de un panel de lista: título con recuento y acciones a la derecha. */
export function PaneHeader({ title, count, children }: { title: string; count?: number; children?: ReactNode }) {
  return (
    <div className="flex h-9 shrink-0 items-center gap-2 border-b border-line bg-header pl-4 pr-2">
      <h2 className="text-xs font-semibold text-ink">{title}</h2>
      {count != null && count > 0 ? <span className="text-xs tabular-nums text-faint">{count}</span> : null}
      <div className="ml-auto flex items-center gap-1">{children}</div>
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  children,
  action,
}: {
  icon: ReactNode;
  title: string;
  children?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center justify-center gap-1.5 px-6 py-14 text-center">
      <span className="mb-1.5 text-faint">{icon}</span>
      <p className="text-[13px] font-medium text-ink">{title}</p>
      {children ? <p className="max-w-sm text-xs leading-relaxed text-faint">{children}</p> : null}
      {action ? <div className="mt-3">{action}</div> : null}
    </div>
  );
}

export function Dialog({
  labelledBy,
  className = "max-w-lg",
  children,
}: {
  labelledBy: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-6">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        className={`flex w-full flex-col overflow-hidden rounded-lg border border-line-strong bg-card shadow-xl ${className}`}
      >
        {children}
      </div>
    </div>
  );
}

export function DialogHeader({
  id,
  title,
  subtitle,
  onClose,
  closeDisabled = false,
}: {
  id: string;
  title: ReactNode;
  subtitle?: ReactNode;
  onClose?: () => void;
  closeDisabled?: boolean;
}) {
  const { t } = useI18n();
  return (
    <header className="flex items-start gap-4 px-5 pb-3 pt-4">
      <div className="min-w-0 flex-1">
        <h2 id={id} className="truncate text-[15px] font-semibold text-ink">
          {title}
        </h2>
        {subtitle ? <p className="mt-0.5 truncate text-xs text-faint">{subtitle}</p> : null}
      </div>
      {onClose ? (
        <button
          type="button"
          onClick={onClose}
          disabled={closeDisabled}
          aria-label={t.common.close}
          className={`${buttonClass("ghost")} -mr-2 -mt-0.5 w-7 px-0`}
        >
          <IconX className="h-4 w-4" />
        </button>
      ) : null}
    </header>
  );
}

export function DialogFooter({ aside, children }: { aside?: ReactNode; children: ReactNode }) {
  return (
    <footer className="flex flex-wrap items-center gap-3 border-t border-line bg-header px-5 py-3">
      <div className="min-w-0 flex-1 text-xs text-mute">{aside}</div>
      <div className="flex gap-2">{children}</div>
    </footer>
  );
}

export type MenuEntry =
  | { kind: "item"; label: string; icon?: ReactNode; onSelect: () => void; danger?: boolean; disabled?: boolean }
  | { kind: "check"; label: string; checked: boolean; onToggle: () => void; disabled?: boolean }
  | { kind: "separator" }
  | { kind: "header"; label: string };

export function PopupMenu({
  x,
  y,
  entries,
  onClose,
  keepOpenOnCheck = true,
}: {
  x: number;
  y: number;
  entries: MenuEntry[];
  onClose: () => void;
  keepOpenOnCheck?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const left = Math.max(4, Math.min(x, window.innerWidth - rect.width - 8));
    const top = Math.max(4, Math.min(y, window.innerHeight - rect.height - 8));
    setPos({ left, top });
  }, [x, y]);

  useEffect(() => {
    const onDown = (event: MouseEvent) => {
      if (ref.current && !ref.current.contains(event.target as Node)) onClose();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", onClose);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("resize", onClose);
    };
  }, [onClose]);

  return (
    <div
      ref={ref}
      role="menu"
      style={{ left: pos.left, top: pos.top }}
      className="fixed z-50 max-h-[70vh] min-w-[200px] overflow-y-auto rounded-lg border border-line-strong bg-card p-1 shadow-lg"
      onContextMenu={(event) => event.preventDefault()}
    >
      {entries.map((entry, index) => {
        if (entry.kind === "separator") return <div key={index} className="-mx-1 my-1 border-t border-line" />;
        if (entry.kind === "header") {
          return (
            <p key={index} className="px-2 pb-1 pt-1.5 text-[11px] font-medium text-faint">
              {entry.label}
            </p>
          );
        }
        if (entry.kind === "check") {
          return (
            <button
              key={index}
              type="button"
              role="menuitemcheckbox"
              aria-checked={entry.checked}
              disabled={entry.disabled}
              onClick={() => {
                entry.onToggle();
                if (!keepOpenOnCheck) onClose();
              }}
              className="flex h-7 w-full items-center gap-2 rounded px-2 text-left text-xs text-ink hover:bg-hover disabled:opacity-40"
            >
              <span
                className={`flex h-3.5 w-3.5 items-center justify-center rounded-[3px] border text-[9px] ${
                  entry.checked ? "border-accent bg-accent text-on-accent" : "border-line-strong"
                }`}
              >
                {entry.checked ? "✓" : ""}
              </span>
              {entry.label}
            </button>
          );
        }
        return (
          <button
            key={index}
            type="button"
            role="menuitem"
            disabled={entry.disabled}
            onClick={() => {
              onClose();
              entry.onSelect();
            }}
            className={`flex h-7 w-full items-center gap-2 rounded px-2 text-left text-xs hover:bg-hover disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent ${
              entry.danger ? "text-danger" : "text-ink"
            }`}
          >
            <span className="flex w-3.5 justify-center text-mute">{entry.icon}</span>
            {entry.label}
          </button>
        );
      })}
    </div>
  );
}

export function usePersistentState<T>(key: string, initial: T, sanitize?: (raw: unknown) => T) {
  const [value, setValue] = useState<T>(() => {
    try {
      const raw = localStorage.getItem(key);
      if (raw == null) return initial;
      const parsed = JSON.parse(raw) as unknown;
      return sanitize ? sanitize(parsed) : (parsed as T);
    } catch {
      return initial;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(key, JSON.stringify(value));
    } catch {
      /* ignore */
    }
  }, [key, value]);
  return [value, setValue] as const;
}
