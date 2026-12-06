# Componentes de terceros

GodConv se publica bajo la [GPL-3.0](LICENSE). El instalador incluye estos programas, que van como ejecutables aparte, cada uno con su licencia:

| Componente | Para qué | Licencia | Código fuente |
|---|---|---|---|
| [FFmpeg](https://ffmpeg.org/) (`ffmpeg.exe`, `ffprobe.exe`), build GPL de [BtbN](https://github.com/BtbN/FFmpeg-Builds) | Convertir, analizar y extraer pistas | GPL-3.0 | [FFmpeg/FFmpeg](https://github.com/FFmpeg/FFmpeg) y los scripts del build en [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds) |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) (`yt-dlp.exe`) | Descargar vídeo de webs públicas | Unlicense (dominio público); el ejecutable lleva Python y librerías con sus propias licencias | [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp) |
| [7-Zip](https://www.7-zip.org/) (`7z.exe`, `7z.dll`) | Abrir RAR y los 7z que el lector interno no sabe leer | GNU LGPL-2.1-or-later, partes BSD-3-Clause y la restricción de unRAR para el código de RAR (no se puede usar para crear un compresor RAR) | [ip7z/7zip](https://github.com/ip7z/7zip) |

El propio programa está hecho con [Tauri](https://tauri.app/), [React](https://react.dev/) y librerías de Rust y npm con licencias permisivas compatibles con la GPL-3.0 (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, Unicode-3.0 y similares). La lista completa sale de `src-tauri/Cargo.lock` y `package-lock.json`.

Los modelos y paquetes que la app descarga después, solo si los pides (OCR de Windows y modelos de transcripción), no vienen en el instalador y mantienen sus propias licencias.
