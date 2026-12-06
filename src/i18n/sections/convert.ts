import type { Messages } from "../es";

/** Textos en español de esta sección (forman parte del catálogo de referencia). */
export const esConvert = {
  quality: {
    label: "Calidad",
    high: "Alta",
    medium: "Media",
    original: "Máxima (original)",
  },
  modes: {
    label: "Qué convertir",
    audio: "Audio",
    subtitles: "Subtítulos",
    verify: "Verificar",
    verifyTitle: "Comprobar que vídeos, audios y subtítulos están sanos",
  },
  dialogs: {
    pickAudio: "Elegir audio o vídeo",
    pickVerify: "Elegir archivos para verificar",
    pickSubtitles: "Elegir subtítulos o vídeo",
    outputFolder: "Carpeta de salida",
    verifyFolder: "Carpeta para verificar",
  },
  errors: {
    addFiles: "Añade archivos para convertir.",
    chooseOutput: "Elige una carpeta de salida.",
  },
  hints: {
    addFilesToVerify: "Añade archivos para verificar.",
    files: (n: number) => (n === 1 ? "1 archivo" : `${n} archivos`),
  },
  kinds: {
    audio: "Audio",
    subtitle: "Subtítulos",
    video: "Vídeo",
  },
  pick: {
    audio: "Añade audio o vídeo: arrástralo a la ventana o pulsa para elegir",
    verify: "Añade vídeos, audios, subtítulos o carpetas para verificar",
    subtitles: "Añade subtítulos o vídeos: arrástralos a la ventana o pulsa para elegir",
  },
  actions: {
    verifying: "Verificando…",
    verify: "Verificar",
    preparing: "Preparando…",
    convertTo: (format: string) => `Convertir a ${format}`,
    add: "Añadir",
    empty: "Vaciar",
    chooseFiles: "Elegir archivos…",
    clear: "Limpiar",
    clearFinished: "Limpiar terminadas",
  },
  level: "Nivel",
  format: "Formato",
  folder: "Carpeta…",
  folderTitle: "Verificar todos los vídeos, audios y subtítulos de una carpeta",
  panes: {
    files: "Archivos",
    verification: "Verificación",
    conversions: "Conversiones",
  },
  emptyTitle: "Arrastra archivos aquí",
  emptyBody: {
    audio: "MP3, WAV, FLAC, M4A, MKV… Se convierte el audio de cada archivo.",
    verify: "MKV, MP4, AVI, MP3, FLAC, SRT, ASS, SUP… Se comprueba cada archivo de principio a fin.",
    subtitles: "SRT, VTT, ASS, LRC, SUP/PGS… Los subtítulos de imagen (PGS) se pasan a texto con OCR.",
  },
  removeTitle: "Quitar de la lista",
  removeAria: (name: string) => `Quitar ${name}`,
  dropHere: "Suelta los archivos para añadirlos",
  conversionsRunning: (n: number) => (n === 1 ? "1 conversión en curso" : `${n} conversiones en curso`),
  ocrContext: "Vas a convertir subtítulos de imagen.",
  ocrDecline: "Convertir sin instalar",
};

/** English texts for this section. Same keys as `esConvert`. */
export const enConvert: Messages["convert"] = {
  quality: {
    label: "Quality",
    high: "High",
    medium: "Medium",
    original: "Maximum (original)",
  },
  modes: {
    label: "What to convert",
    audio: "Audio",
    subtitles: "Subtitles",
    verify: "Verify",
    verifyTitle: "Check that videos, audio files and subtitles are healthy",
  },
  dialogs: {
    pickAudio: "Choose audio or video",
    pickVerify: "Choose files to verify",
    pickSubtitles: "Choose subtitles or video",
    outputFolder: "Output folder",
    verifyFolder: "Folder to verify",
  },
  errors: {
    addFiles: "Add files to convert.",
    chooseOutput: "Choose an output folder.",
  },
  hints: {
    addFilesToVerify: "Add files to verify.",
    files: (n: number) => (n === 1 ? "1 file" : `${n} files`),
  },
  kinds: {
    audio: "Audio",
    subtitle: "Subtitles",
    video: "Video",
  },
  pick: {
    audio: "Add audio or video: drag it onto the window or click to choose",
    verify: "Add videos, audio, subtitles or folders to verify",
    subtitles: "Add subtitles or videos: drag them onto the window or click to choose",
  },
  actions: {
    verifying: "Verifying…",
    verify: "Verify",
    preparing: "Preparing…",
    convertTo: (format: string) => `Convert to ${format}`,
    add: "Add",
    empty: "Clear",
    chooseFiles: "Choose files…",
    clear: "Clear",
    clearFinished: "Clear finished",
  },
  level: "Level",
  format: "Format",
  folder: "Folder…",
  folderTitle: "Verify every video, audio and subtitle file in a folder",
  panes: {
    files: "Files",
    verification: "Verification",
    conversions: "Conversions",
  },
  emptyTitle: "Drag files here",
  emptyBody: {
    audio: "MP3, WAV, FLAC, M4A, MKV… The audio of each file is converted.",
    verify: "MKV, MP4, AVI, MP3, FLAC, SRT, ASS, SUP… Each file is checked from start to finish.",
    subtitles: "SRT, VTT, ASS, LRC, SUP/PGS… Image subtitles (PGS) are turned into text with OCR.",
  },
  removeTitle: "Remove from list",
  removeAria: (name: string) => `Remove ${name}`,
  dropHere: "Drop the files to add them",
  conversionsRunning: (n: number) => (n === 1 ? "1 conversion in progress" : `${n} conversions in progress`),
  ocrContext: "You're about to convert image subtitles.",
  ocrDecline: "Convert without installing",
};
