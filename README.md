# GodConv

<p align="center">
  <img src="public/logo.svg" width="96" height="96" alt="GodConv" />
</p>

**GodConv** es una app de escritorio para bajar y convertir en local: vídeos de YouTube, Vimeo, TikTok y otras webs públicas, torrents, audio y subtítulos. Sin cuentas ni nube; eliges calidad, formato y archivos antes de descargar.

El motor va en Rust ([Tauri](https://tauri.app/) 2). Los torrents usan [librqbit](https://github.com/ikatson/rqbit), el vídeo [yt-dlp](https://github.com/yt-dlp/yt-dlp), y FFmpeg y [7-Zip](https://www.7-zip.org/) (para los RAR) viajan embebidos como sidecars.

## Requisitos

- Node.js 20+
- Rust (stable)
- En Windows: [Build Tools de Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) con la carga **Desktop development with C++**
- FFmpeg / ffprobe, yt-dlp y 7-Zip como sidecars (no hace falta instalarlos en el sistema)

## Arranque

```powershell
npm install
npm run fetch-tools
npm run tauri dev
```

`fetch-tools` descarga el build GPL win64 de [BtbN](https://github.com/BtbN/FFmpeg-Builds/releases), el `yt-dlp.exe` oficial y 7-Zip (versión fijada y comprobada por SHA-256), y los deja en `src-tauri/binaries/` con el triple de Rust (`ffmpeg-x86_64-pc-windows-msvc.exe`, `yt-dlp-x86_64-pc-windows-msvc.exe`, etc.). Esos binarios no van al git.

Por separado: `npm run fetch-ffmpeg`, `npm run fetch-ytdlp` y `npm run fetch-7zip`.

Si FFmpeg, yt-dlp o 7-Zip están en el `PATH`, la app también puede usarlos.

## Uso

### Descargas

1. Pega un enlace de vídeo (YouTube, Vimeo, TikTok, Instagram, Twitter/X, Twitch…), un magnet, un infohash o una URL a un `.torrent`, o arrastra / elige un archivo `.torrent`.
2. Elige la carpeta de destino (por defecto `Descargas/godconv`).
3. Pausar, reanudar, quitar de la lista o borrar archivos. En torrents puedes marcar qué ficheros bajar.
4. La sesión se guarda: al reabrir la app, los torrents siguen donde estaban y las descargas de vídeo pausadas o terminadas reaparecen.

El motor usa yt-dlp, así que vale cualquier plataforma pública que yt-dlp sepa leer. Los vídeos se mezclan a MP4 cuando FFmpeg está disponible.

### Conversión

1. Elige **Audio** o **Subtítulos**.
2. Arrastra archivos o pulsa la zona de carga.
3. Elige formato de destino (y calidad en audio).
4. Elige carpeta de salida y pulsa **Convertir**.
5. Puedes cancelar un trabajo en curso.

## Audio

Cualquier contenedor que FFmpeg sepa leer (MP3, WAV, FLAC, AAC/M4A, OGG, Opus, AIFF, ALAC, WMA, AC3, MKV, MP4…). La calidad **Máxima** usa el bitrate o compresión más altos del destino.

## Subtítulos

Ida y vuelta entre SRT, WebVTT, ASS/SSA, MicroDVD `.sub`, LRC, SBV, TTML y TXT. Detecta encoding (UTF-8, Windows-1252, ISO-8859-1…) para no romper tildes. Extrae pistas de texto desde MKV/MP4.

Los subtítulos de **imagen** (PGS, VobSub) no se convierten a texto: eso requiere OCR.

## Build

```powershell
npm run tauri build
```

## Contribuir

Los PR son bienvenidos. Lee [CONTRIBUTING.md](CONTRIBUTING.md) antes de empezar.

## Licencia

Copyright © 2026 Roberto Ruiz.

GodConv es software libre: puedes usarlo, estudiarlo, compartirlo y modificarlo según la [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`). Si distribuyes una versión, modificada o no, tiene que ir con su código fuente bajo la misma licencia.

El nombre **GodConv** y su logo no entran en la licencia del código: una versión modificada tiene que usar otro nombre y otro logo. Los detalles, en [TRADEMARKS.md](TRADEMARKS.md).

Los componentes de terceros (FFmpeg, yt-dlp, 7-Zip, Tauri…) mantienen sus propias licencias: ver [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
