import { useEffect, useRef, useState } from "react";
import { IconFile } from "./icons";

interface Props {
  label: string;
  hint: string;
  onPaths: (paths: string[]) => void;
  onBrowse: () => void;
}

export function DropZone({ label, hint, onBrowse }: Props) {
  const [hover, setHover] = useState(false);
  const counter = useRef(0);

  useEffect(() => {
    const onDragOver = (e: DragEvent) => e.preventDefault();
    window.addEventListener("dragover", onDragOver as unknown as EventListener);
    return () => window.removeEventListener("dragover", onDragOver as unknown as EventListener);
  }, []);

  return (
    <button
      type="button"
      onClick={onBrowse}
      onDragEnter={(e) => {
        e.preventDefault();
        counter.current += 1;
        setHover(true);
      }}
      onDragLeave={(e) => {
        e.preventDefault();
        counter.current = Math.max(0, counter.current - 1);
        if (counter.current === 0) setHover(false);
      }}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault();
        counter.current = 0;
        setHover(false);
      }}
      className={`group w-full rounded-2xl border border-dashed px-5 py-7 text-left transition ${
        hover ? "border-accent bg-accent/10" : "border-line bg-raised hover:border-accent/60 hover:bg-hover"
      }`}
    >
      <span className="flex items-start gap-3">
        <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-card text-accent">
          <IconFile className="h-5 w-5" />
        </span>
        <span>
          <span className="block text-sm font-medium text-ink">{label}</span>
          <span className="mt-1 block text-sm text-mute">{hint}</span>
          <span className="mt-2 inline-block text-xs font-medium text-accent">Elegir archivos…</span>
        </span>
      </span>
    </button>
  );
}
