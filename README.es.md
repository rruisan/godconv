# GodConv

<p align="center">
  <img src="public/logo.svg" width="96" height="96" alt="GodConv" />
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Español</b>
</p>

**GodConv** es una app de escritorio para bajar y convertir en local: vídeos de YouTube, Vimeo, TikTok y otras webs públicas, torrents, audio y subtítulos. Sin cuentas ni nube; eliges calidad, formato y archivos antes de descargar.

El motor va en Rust ([Tauri](https://tauri.app/) 2). Los torrents usan [librqbit](https://github.com/ikatson/rqbit), el vídeo [yt-dlp](https://github.com/yt-dlp/yt-dlp), y FFmpeg y [7-Zip](https://www.7-zip.org/) (para los RAR) viajan embebidos como sidecars.

> La app está en español e inglés: el instalador pregunta cuál usar y se puede cambiar cuando quieras desde la app (abajo a la izquierda).

## Descargar

Baja el instalador `GodConv_X.Y.Z_x64-setup.exe` de la [última versión](https://github.com/rruisan/godconv/releases/latest). Se instala para tu usuario, sin permisos de administrador.

Windows SmartScreen puede avisar la primera vez, porque el instalador no lleva firma de Windows: pulsa **Más información → Ejecutar de todos modos**.

La app avisa sola cuando hay una versión nueva y se actualiza desde dentro (abajo a la izquierda, junto al número de versión). Las actualizaciones van firmadas: si el instalador descargado no coincide con la firma, no se instala.

## Requisitos para compilar

- Node.js 22+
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

El build firma los artefactos del actualizador, así que necesita la clave privada en `TAURI_SIGNING_PRIVATE_KEY` (y su contraseña en `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). Para probar sin ella: `npm run tauri build -- --config '{\"bundle\":{\"createUpdaterArtifacts\":false}}'`.

Las imágenes del instalador (`src-tauri/installer/`) salen del logo con `python scripts/installer-art.py` (necesita Pillow); los textos propios del asistente están en `src-tauri/installer/hooks.nsh`.

## Ramas y versiones

- `main` es lo publicado y `develop`, lo que va a salir. Las dos están protegidas: no se pueden borrar ni reescribir, y solo reciben cambios por pull request.
- Cada cambio va en su rama, sacada de `develop` (`feat/...`, `fix/...`), y entra en `develop` con un pull request.
- Una versión sale de `develop` hacia `main`:

```powershell
npm run release -- 0.2.0
```

La primera vez crea la rama `release/v0.2.0`, sube la versión en `package.json`, `package-lock.json`, `Cargo.toml` y `Cargo.lock`, y abre el pull request a `develop`. Con ese pull request fusionado, `git pull` en `develop` y el mismo comando otra vez abre el pull request de `develop` a `main`. Al fusionarlo, [GitHub Actions](.github/workflows/release.yml) pasa los tests, compila el instalador, lo firma, crea el tag `v0.2.0` y publica la Release con el instalador, su firma y `latest.json`, que es lo que consulta la app para actualizarse. Las notas de la versión salen de los commits desde la anterior. Lo que llegue a `main` sin cambiar la versión no publica nada.

La versión vive en `package.json`; `tauri.conf.json` la lee de ahí.

La clave del actualizador se genera una sola vez (`npx tauri signer generate -w $HOME\.tauri\godconv.key`). La pública va en `plugins.updater.pubkey` de `tauri.conf.json`; la privada y su contraseña, en los secrets del repositorio `TAURI_SIGNING_PRIVATE_KEY` y `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Si se pierde la privada, las versiones instaladas ya no podrán actualizarse solas: guárdala con una copia de seguridad.

### Cuándo toca una versión

```powershell
npm run release:check
```

Mira lo que ha entrado en `develop` desde la última versión publicada y, por el tipo de cada commit, dice si toca sacar otra y con qué número: `fix`/`perf` piden un parche, `feat` una versión menor y un cambio que rompe compatibilidad (`feat!:` o `BREAKING CHANGE`) una mayor (una menor mientras sea 0.x); `docs`, `ci`, `refactor` y demás no piden versión por sí solos. Si la versión ya está preparada en `develop`, recuerda que falta el pull request a `main`.

Para que avise solo cada vez que haces `git pull` en `develop`, actívalo una vez con `npm run hooks` (usa los hooks de `.githooks/`). Si no toca publicar, no dice nada.

## Contribuir

Los PR son bienvenidos. Lee [CONTRIBUTING.md](CONTRIBUTING.md) antes de empezar.

## Licencia

Copyright © 2026 Roberto Ruiz.

GodConv es software libre: puedes usarlo, estudiarlo, compartirlo y modificarlo según la [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`). Si distribuyes una versión, modificada o no, tiene que ir con su código fuente bajo la misma licencia.

El nombre **GodConv** y su logo no entran en la licencia del código: una versión modificada tiene que usar otro nombre y otro logo. Los detalles, en [TRADEMARKS.md](TRADEMARKS.md).

Los componentes de terceros (FFmpeg, yt-dlp, 7-Zip, Tauri…) mantienen sus propias licencias: ver [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
