import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";

export function Segmented<T extends string>({
  value,
  options,
  onChange,
  size = "sm",
  disabled = false,
}: {
  value: T;
  options: { value: T; label: ReactNode; title?: string }[];
  onChange: (value: T) => void;
  size?: "xs" | "sm";
  disabled?: boolean;
}) {
  const pad = size === "xs" ? "px-2 py-0.5 text-[11px]" : "px-2.5 py-1 text-xs";
  return (
    <div
      className={`inline-flex max-w-full flex-wrap rounded-lg bg-raised p-0.5 ring-1 ring-line ${
        disabled ? "pointer-events-none opacity-45" : ""
      }`}
    >
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            title={option.title}
            onClick={() => onChange(option.value)}
            className={`rounded-md ${pad} transition ${
              active ? "bg-accent font-medium text-on-accent shadow-sm" : "text-mute hover:text-ink"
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
      className={`relative inline-flex h-[18px] w-8 shrink-0 items-center rounded-full transition ${
        checked ? "bg-accent" : "bg-line"
      }`}
    >
      <span
        className={`absolute h-3.5 w-3.5 rounded-full bg-white shadow transition-transform ${
          checked ? "translate-x-[15px]" : "translate-x-[2px]"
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

export function OptionGroup({
  icon,
  title,
  enabled,
  onToggle,
  off,
  children,
}: {
  icon: ReactNode;
  title: string;
  enabled?: boolean;
  onToggle?: (next: boolean) => void;
  off?: ReactNode;
  children: ReactNode;
}) {
  const toggleable = onToggle != null;
  const on = !toggleable || Boolean(enabled);
  return (
    <div
      className={`flex min-w-0 flex-col gap-2.5 rounded-xl border p-3 transition ${
        on ? "border-line bg-raised/60" : "border-dashed border-line bg-transparent"
      }`}
    >
      <div className="flex min-w-0 items-center gap-2">
        {toggleable ? (
          <Switch checked={Boolean(enabled)} onChange={onToggle} />
        ) : (
          <span className="text-accent">{icon}</span>
        )}
        <span
          className={`min-w-0 cursor-default truncate whitespace-nowrap text-xs font-semibold ${on ? "text-ink" : "text-mute"}`}
          onClick={toggleable ? () => onToggle(!enabled) : undefined}
        >
          {title}
        </span>
      </div>
      {on ? children : <p className="text-[11px] leading-snug text-faint">{off}</p>}
    </div>
  );
}

export function FieldLabel({ children }: { children: ReactNode }) {
  return <span className="text-[10px] font-semibold uppercase tracking-wider text-faint">{children}</span>;
}

export const selectClass =
  "h-8 w-full rounded-lg border border-line bg-card px-2 text-xs text-ink outline-none focus:border-accent";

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
      className="fixed z-50 max-h-[70vh] min-w-[190px] overflow-y-auto rounded-xl border border-line bg-card py-1 shadow-2xl"
      onContextMenu={(event) => event.preventDefault()}
    >
      {entries.map((entry, index) => {
        if (entry.kind === "separator") return <div key={index} className="my-1 border-t border-line" />;
        if (entry.kind === "header") {
          return (
            <p key={index} className="px-3 pb-1 pt-1.5 text-[10px] font-semibold uppercase tracking-wider text-faint">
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
              className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-xs text-ink hover:bg-hover disabled:opacity-40"
            >
              <span
                className={`flex h-3.5 w-3.5 items-center justify-center rounded border text-[9px] ${
                  entry.checked ? "border-accent bg-accent text-on-accent" : "border-line"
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
            className={`flex w-full items-center gap-2 px-3 py-1.5 text-left text-xs hover:bg-hover disabled:cursor-not-allowed disabled:opacity-40 ${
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
