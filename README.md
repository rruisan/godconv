# GodConv

<p align="center">
  <img src="public/logo.svg" width="96" height="96" alt="GodConv" />
</p>

<p align="center">
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

**GodConv** is a desktop app for downloading and converting media locally: videos from YouTube, Vimeo, TikTok and other public sites, torrents, audio and subtitles. No accounts, no cloud; you pick the quality, format and files before downloading.

The engine is written in Rust ([Tauri](https://tauri.app/) 2). Torrents use [librqbit](https://github.com/ikatson/rqbit), video uses [yt-dlp](https://github.com/yt-dlp/yt-dlp), and FFmpeg and [7-Zip](https://www.7-zip.org/) (for RAR files) ship embedded as sidecars.

> The app's interface is in Spanish for now; English is on the way. Below, on-screen labels are quoted as they appear in the app, with their meaning in parentheses.

## Download

Get the `GodConv_X.Y.Z_x64-setup.exe` installer from the [latest release](https://github.com/rruisan/godconv/releases/latest). It installs for your user only, with no administrator rights.

Windows SmartScreen may warn you the first time, because the installer has no Windows code signature: click **More info → Run anyway**.

The app tells you when a new version is out and updates itself (bottom left, next to the version number). Updates are signed: if the downloaded installer doesn't match its signature, it isn't installed.

## Build requirements

- Node.js 22+
- Rust (stable)
- On Windows: [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the **Desktop development with C++** workload
- FFmpeg / ffprobe, yt-dlp and 7-Zip as sidecars (no need to install them system-wide)

## Getting started

```powershell
npm install
npm run fetch-tools
npm run tauri dev
```

`fetch-tools` downloads the win64 GPL build from [BtbN](https://github.com/BtbN/FFmpeg-Builds/releases), the official `yt-dlp.exe` and 7-Zip (pinned version, verified by SHA-256), and puts them in `src-tauri/binaries/` with the Rust target triple (`ffmpeg-x86_64-pc-windows-msvc.exe`, `yt-dlp-x86_64-pc-windows-msvc.exe`, etc.). These binaries are not committed to git.

Individually: `npm run fetch-ffmpeg`, `npm run fetch-ytdlp` and `npm run fetch-7zip`.

If FFmpeg, yt-dlp or 7-Zip are on your `PATH`, the app can use them too.

## Usage

### Downloads

1. Paste a video link (YouTube, Vimeo, TikTok, Instagram, Twitter/X, Twitch…), a magnet link, an infohash or a URL to a `.torrent`, or drag in / pick a `.torrent` file.
2. Choose the destination folder (`Downloads/godconv` by default).
3. Pause, resume, remove from the list or delete files. For torrents you can choose which files to download.
4. The session is saved: when you reopen the app, torrents pick up where they left off and paused or finished video downloads are listed again.

The engine uses yt-dlp, so any public platform yt-dlp can read works. Videos are muxed to MP4 when FFmpeg is available.

### Conversion

1. Choose **Audio** or **Subtítulos** (Subtitles).
2. Drag files in or click the drop zone.
3. Choose the target format (and quality, for audio).
4. Choose the output folder and click **Convertir a …** (Convert to …).
5. You can cancel a running job.

## Audio

Any container FFmpeg can read (MP3, WAV, FLAC, AAC/M4A, OGG, Opus, AIFF, ALAC, WMA, AC3, MKV, MP4…). **Máxima** (Maximum) quality uses the target format's highest bitrate or compression level.

## Subtitles

Round-trip between SRT, WebVTT, ASS/SSA, MicroDVD `.sub`, LRC, SBV, TTML and TXT. Detects the text encoding (UTF-8, Windows-1252, ISO-8859-1…) so accented characters survive. Extracts text tracks from MKV/MP4.

**Image-based** subtitles (PGS, VobSub) aren't converted to text: that requires OCR.

## Build

```powershell
npm run tauri build
```

The build signs the updater artifacts, so it needs the private key in `TAURI_SIGNING_PRIVATE_KEY` (and its password in `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). To test without it: `npm run tauri build -- --config '{\"bundle\":{\"createUpdaterArtifacts\":false}}'`.

The installer images (`src-tauri/installer/`) are generated from the logo with `python scripts/installer-art.py` (requires Pillow); the wizard's custom texts live in `src-tauri/installer/hooks.nsh`.

## Branches and releases

- `main` is what's released and `develop` is what's coming next. Both are protected: they can't be deleted or rewritten, and they only take changes through pull requests.
- Every change goes on its own branch off `develop` (`feat/...`, `fix/...`) and lands in `develop` through a pull request.
- A release goes from `develop` to `main`:

```powershell
npm run release -- 0.2.0
```

The first run creates the `release/v0.2.0` branch, bumps the version in `package.json`, `package-lock.json`, `Cargo.toml` and `Cargo.lock`, and opens the pull request to `develop`. Once that pull request is merged, `git pull` on `develop` and run the same command again: it opens the pull request from `develop` to `main`. When that one is merged, [GitHub Actions](.github/workflows/release.yml) runs the tests, builds and signs the installer, creates the `v0.2.0` tag and publishes the Release with the installer, its signature and `latest.json`, which is what the app checks to update itself. The release notes come from the commits since the previous version. Anything that reaches `main` without a version change publishes nothing.

The version lives in `package.json`; `tauri.conf.json` reads it from there.

The updater key is generated once (`npx tauri signer generate -w $HOME\.tauri\godconv.key`). The public key goes in `plugins.updater.pubkey` in `tauri.conf.json`; the private key and its password go in the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. If the private key is lost, installed versions can no longer update themselves: keep a backup.

### When to release

```powershell
npm run release:check
```

Looks at what has landed in `develop` since the last published version and, based on each commit's type, tells you whether a new release is due and which number it should get: `fix`/`perf` call for a patch, `feat` for a minor version and a breaking change (`feat!:` or `BREAKING CHANGE`) for a major one (a minor one while on 0.x); `docs`, `ci`, `refactor` and the rest don't call for a release on their own. If the version is already prepared in `develop`, it reminds you that the pull request to `main` is still pending.

To get the notice automatically every time you `git pull` on `develop`, enable it once with `npm run hooks` (it uses the hooks in `.githooks/`). If no release is due, it stays quiet.

## Contributing

Pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) (in Spanish for now) before you start.

## License

Copyright © 2026 Roberto Ruiz.

GodConv is free software: you can use, study, share and modify it under the [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`). If you distribute a version, modified or not, it must come with its source code under the same license.

The **GodConv** name and logo are not covered by the code license: a modified version must use a different name and logo. Details in [TRADEMARKS.md](TRADEMARKS.md) (in Spanish).

Third-party components (FFmpeg, yt-dlp, 7-Zip, Tauri…) keep their own licenses: see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
