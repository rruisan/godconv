# Sidecars

Esta carpeta debe contener los binarios con el triple de Rust, por ejemplo:

- `ffmpeg-x86_64-pc-windows-msvc.exe`
- `ffprobe-x86_64-pc-windows-msvc.exe`
- `yt-dlp-x86_64-pc-windows-msvc.exe`

En Windows:

```powershell
npm run fetch-tools
```

Los ejecutables no se suben al git (son pesados). FFmpeg sale del build GPL de [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases); yt-dlp, de [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp/releases).
