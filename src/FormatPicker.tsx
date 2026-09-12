import type { Quality } from "./types";

interface Props {
  formats: readonly string[];
  format: string;
  onFormat: (value: string) => void;
  quality?: Quality;
  onQuality?: (value: Quality) => void;
  showQuality?: boolean;
}

export function FormatPicker({ formats, format, onFormat, quality, onQuality, showQuality }: Props) {
  return (
    <div className="flex flex-wrap items-end gap-3">
      <label className="flex min-w-[140px] flex-1 flex-col gap-1.5">
        <span className="text-xs font-medium uppercase tracking-wide text-mute">Formato de destino</span>
        <select
          value={format}
          onChange={(e) => onFormat(e.target.value)}
          className="h-10 rounded-xl border border-line bg-raised px-3 text-sm text-ink outline-none focus:border-accent"
        >
          {formats.map((item) => (
            <option key={item} value={item}>
              {item.toUpperCase()}
            </option>
          ))}
        </select>
      </label>
      {showQuality && quality && onQuality ? (
        <label className="flex min-w-[140px] flex-1 flex-col gap-1.5">
          <span className="text-xs font-medium uppercase tracking-wide text-mute">Calidad</span>
          <select
            value={quality}
            onChange={(e) => onQuality(e.target.value as Quality)}
            className="h-10 rounded-xl border border-line bg-raised px-3 text-sm text-ink outline-none focus:border-accent"
          >
            <option value="alta">Alta</option>
            <option value="media">Media</option>
            <option value="original">Máxima (original)</option>
          </select>
        </label>
      ) : null}
    </div>
  );
}
