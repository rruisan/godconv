interface IconProps {
  className?: string;
}

export function IconDownload({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M12 4v12m0 0 4.5-4.5M12 16 7.5 11.5M5 19h14"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function IconConvert({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M7 7h9.5a3.5 3.5 0 1 1 0 7H8m9 3H7.5a3.5 3.5 0 1 1 0-7H16"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function IconSun({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="4" stroke="currentColor" strokeWidth="1.8" />
      <path
        d="M12 3v2m0 14v2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M3 12h2m14 0h2M4.9 19.1l1.4-1.4m11.4-11.4 1.4-1.4"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
    </svg>
  );
}

export function IconMoon({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M18 14.5A7.5 7.5 0 0 1 9.5 6 7.5 7.5 0 1 0 18 14.5Z"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function IconFolder({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M4 7.5A1.5 1.5 0 0 1 5.5 6h4.2l1.6 2H18.5A1.5 1.5 0 0 1 20 9.5v7A1.5 1.5 0 0 1 18.5 18h-13A1.5 1.5 0 0 1 4 16.5v-9Z"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function IconFile({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M7 4h7l4 4v12H7V4Z"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinejoin="round"
      />
      <path d="M14 4v4h4" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
    </svg>
  );
}

export function IconPlus({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d="M12 5v14M5 12h14" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  );
}

export function IconGlobe({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="8" stroke="currentColor" strokeWidth="1.8" />
      <path
        d="M4 12h16M12 4c2.4 2.4 3.6 5.2 3.6 8s-1.2 5.6-3.6 8c-2.4-2.4-3.6-5.2-3.6-8s1.2-5.6 3.6-8Z"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function IconMagnet({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M7 4v8.5a5 5 0 0 0 10 0V4"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
      <path d="M7 4h3.5v5H7V4ZM13.5 4H17v5h-3.5V4Z" stroke="currentColor" strokeWidth="1.8" />
    </svg>
  );
}

export function IconPause({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d="M8 6v12M16 6v12" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  );
}

export function IconPlay({ className = "h-4 w-4" }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d="M8 6.5v11l9-5.5-9-5.5Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
    </svg>
  );
}

function Stroke({ className, d }: IconProps & { d: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d={d} stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

export function IconSearch({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13Zm9.5 3-4.8-4.8" />;
}

export function IconColumns({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M4 5h16v14H4V5Zm5.3 0v14m5.4-14v14" />;
}

export function IconTrash({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M5 7h14M10 4h4M8 7l.7 12h6.6L16 7m-5.5 3.5v5m3-5v5" />;
}

export function IconX({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M6 6l12 12M18 6 6 18" />;
}

export function IconChevronDown({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="m6 9 6 6 6-6" />;
}

export function IconSliders({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M4 7h9m4 0h3M4 17h3m4 0h9M15 5v4M9 15v4" />;
}

export function IconFilm({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M4 5h16v14H4V5Zm4 0v14m8-14v14M4 9.5h4m8 0h4M4 14.5h4m8 0h4" />;
}

export function IconMusic({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M9 17.5V6l10-2v11.5M9 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Zm10-2a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z" />;
}

export function IconSubtitles({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M4 6h16v12H4V6Zm3 8h4m2 0h4M7 11h2m2 0h6" />;
}

export function IconSparkle({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M12 4l1.8 4.7L18.5 10l-4.7 1.8L12 16.5l-1.8-4.7L5.5 10l4.7-1.3L12 4Zm6 11 .8 2.2L21 18l-2.2.8L18 21l-.8-2.2L15 18l2.2-.8L18 15Z" />;
}

export function IconFiles({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M8 7V4h7l4 4v9h-3M5 7h8l3 3v10H5V7Z" />;
}

export function IconCopy({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M9 9h10v10H9V9Zm-4 6V5h10" />;
}

export function IconArrowDown({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M12 5v14m0 0 5-5m-5 5-5-5" />;
}

export function IconArrowUp({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M12 19V5m0 0 5 5m-5-5-5 5" />;
}

export function IconUsers({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M9 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm-5 8a5 5 0 0 1 10 0m2-8a2.5 2.5 0 1 0 0-5m1.5 13H20a4 4 0 0 0-4-4" />;
}

export function IconListRemove({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M4 7h11M4 12h11M4 17h7m4 0h5" />;
}

export function IconTracks({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M5 18V9m4.7 9V5m4.6 13v-7M19 18V8" />;
}

export function IconPanel({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M4 5h16v14H4V5Zm0 9h16" />;
}

export function IconShield({ className = "h-4 w-4" }: IconProps) {
  return <Stroke className={className} d="M12 3.5 5 6v5.5c0 4.2 2.9 7.7 7 9 4.1-1.3 7-4.8 7-9V6l-7-2.5Zm-3 8.7 2.2 2.2L15.5 10" />;
}
