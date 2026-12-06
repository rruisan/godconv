# Sidecars

Esta carpeta debe contener los binarios con el triple de Rust, por ejemplo:

- `ffmpeg-x86_64-pc-windows-msvc.exe`
- `ffprobe-x86_64-pc-windows-msvc.exe`
- `yt-dlp-x86_64-pc-windows-msvc.exe`
- `7z-x86_64-pc-windows-msvc.exe`, con su `7z.dll` al lado (y `7z-License.txt`)

En Windows:

```powershell
npm run fetch-tools
```

Los ejecutables no se suben al git (son pesados). FFmpeg sale del build GPL de [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases); yt-dlp, de [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp/releases); 7-Zip, del instalador MSI oficial de [ip7z/7zip](https://github.com/ip7z/7zip/releases) (versión fijada en `scripts/fetch-7zip.ps1` y comprobada por SHA-256).
