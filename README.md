# Toolbox (Tauri)

A lightweight, multiplatform desktop toolkit: 20 small tools in one window, built with **Rust + Tauri v2** and a dependency-free vanilla JS/CSS interface. Nothing runs in the cloud except the explicit network tools (YouTube downloads and Speed Test).

The original Python/PySide6 app lives one directory up and is untouched.

## Download / build

You need [Rust](https://rustup.rs) (1.77+), the Tauri v2 CLI, and the platform prerequisites below.

```bash
cd toolbox-tauri
cargo install tauri-cli --version "^2" --locked   # one-time
npm run dev                                        # run the desktop app
npm run build                                      # produce installers in target/release/bundle/
```

The npm scripts are shortcuts to the Tauri CLI; the interface is still plain HTML, CSS and JavaScript with no npm dependencies or frontend build step.

GitHub Actions builds Windows MSI/NSIS installers and Linux `.deb`, `.rpm`, and AppImage packages on pushes and pull requests. Bump the app version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, then push a matching version tag such as `v0.2.0` to create a GitHub Release with all five package formats attached.

### Platform prerequisites (Tauri v2)

- **Linux (Debian/Ubuntu)**
  ```bash
  sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
    libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
  ```
  Fedora/Arch equivalents: `webkit2gtk4.1-devel`, `gtk3-devel`, `librsvg2-devel`, `openssl-devel`, `libappindicator-gtk3-devel`. The installer bundled on Linux is `.deb` / `.rpm` / `.AppImage`.
- **macOS**: Xcode command line tools (`xcode-select --install`). Produces a `.dmg` / `.app`.
- **Windows**: Microsoft C++ Build Tools and WebView2 (pre-installed on Windows 10/11). Produces `.msi` / `.exe`.

The binary itself is small (a few MB) and uses the OS webview, so there is no bundled Chromium or Node runtime.

### Optional external tools

Toolbox detects these at runtime and shows status pills in the header:

| Tool | Used by | Where to get it |
| --- | --- | --- |
| `ffmpeg` + `ffprobe` | Audio/video conversion, GIF maker, Voice Changer, Audio Clean-up, YouTube MP3 | ffmpeg.org or your package manager |
| `yt-dlp` | YouTube → MP4/MP3 | github.com/yt-dlp/yt-dlp |
| OBS Studio | Stream Setup | obsproject.com |

Lookup order for `ffmpeg`/`ffprobe`/`yt-dlp`: `TOOLBOX_FFMPEG`, `TOOLBOX_FFPROBE`, `TOOLBOX_YTDLP` environment variables → next to the Toolbox executable → `PATH`. On macOS/Linux you can also just `brew install ffmpeg yt-dlp` / `sudo apt install ffmpeg yt-dlp`.

## Tools

| Group | Tools |
| --- | --- |
| **Create** | File Conversion (images, audio, video, documents → PDF/HTML, data files), YouTube → MP4/MP3, GIF Maker (images or video), Voice Changer (pitch/echo/robot), Audio Clean-up (noise reduction + loudness normalising) |
| **Files** | Bulk Rename (plan + apply, conflict detection), Archive Manager (zip / tar / tar.gz create, list, extract), Background Remover (colour-distance cut-out with feathering), Palette Extractor, Colour Picker (image sampling + screen capture) |
| **Developer** | Text Tools (14 transforms, find & replace, live counts), Python Runner (run a local `.py` script with arguments and captured output), Unit Converter (length, mass, temperature, data, speed, time), Passwords & Hashes (passwords, passphrases, SHA/MD5/BLAKE2/BLAKE3 hashes, checksum verify), Cryptography (AES-256-GCM text/file encryption, Ed25519 keys & signatures, random tokens), Random Picker (pick, shuffle, coin, dice), QR Code Maker |
| **System** | Stream Setup (OBS profiles/scenes, scripts, extra apps, launch plan), Speed Test (Cloudflare), Image Effects (CRT, VHS, glitch, pixelate, palettes, presets) |

### Image Effects

Nine sliders (blur, pixelate, scanlines, chromatic aberration, VHS, glitch, vignette, film grain) plus retro palettes (Game Boy, PICO-8, CGA, sepia, mono, terminal). Effects scale with image width so saved results match the live preview. Built-in presets plus your own saved looks; "Apply to whole folder" batch-processes a directory.

## Using it

- **Ctrl/Cmd+K** opens the command palette; **Ctrl/Cmd+F** focuses the sidebar search.
- Drop files straight onto a page's drop zone.
- Long jobs appear in the progress panel (bottom-right); progress is streamed from Rust.
- Recently used tools are remembered on the home screen.
- Open **Customize** in the sidebar to choose system/light/dark theme, accent colour, compact spacing, home screen sections, and pinned tools. Pins appear in both the sidebar and on Home.
- Stream setups, colour history, speed-test history and custom effect presets are stored locally (config file / webview localStorage).

Config file location: `$XDG_CONFIG_HOME/toolbox/config.json` on Linux (`~/.config/toolbox/config.json`), `~/Library/Application Support/dev.toolbox.desktop/config.json` on macOS, `%APPDATA%\dev.toolbox.desktop\config.json` on Windows. Set `TOOLBOX_CONFIG_DIR` to override. On Linux, if the config dir looks like a macOS path, `~/.config/toolbox` is used instead.

## Project layout

```
toolbox-tauri/
├── crates/toolbox-core/   # Pure Rust logic, no Tauri; unit-tested (`cargo test -p toolbox-core`)
│   └── src/               # convert, pdf, effects, qr, bgremove, palette, voice, audioclean,
│                          # gifmaker, archive, stream, youtube, speedtest, screencap,
│                          # texttools, units, passwords, crypto, random, rename, config, ffmpeg
├── src-tauri/             # Tauri shell: commands, dialogs, clipboard, OS integration
│   ├── src/lib.rs         # all #[tauri::command] handlers
│   ├── tauri.conf.json
│   ├── capabilities/default.json
│   └── icons/
├── ui/                    # Static frontend (no build step, no npm deps)
│   ├── index.html, styles.css
│   ├── app.js             # shell: routing, palette, jobs, toasts, drag & drop
│   ├── registry.js, util.js
│   └── pages/             # home, media, image, data, system
└── scripts/gen_icons.py   # regenerate app icons
```

To add a tool: add an entry to `ui/registry.js`, write its `render<id>(root, ctx)` function in one of `ui/pages/*.js`, add a core module if it needs Rust logic, and expose a `#[tauri::command]` in `src-tauri/src/lib.rs`.

## Behaviour & scope notes

- **File Conversion** supports images (png/jpg/webp/bmp/tiff/gif/ico/tga), audio (mp3/wav/flac/ogg/opus/m4a/aac/wma/aiff), video (mp4/webm/mkv/mov/avi/gif, or audio-only extraction), documents (md/html/txt → PDF via a built-in minimal PDF writer, or HTML for markdown/txt) and data files (json/yaml/csv/tsv). Converting never modifies the source; collisions get a ` (1)` suffix unless *Overwrite* is ticked.
- **Archives**: zip, tar and tar.gz are supported for create/list/extract. `.tar.bz2` and `.tar.xz` are recognised but return a clear "not supported in this build" error. Extract rejects path-traversal entries and skips symlinks/hardlinks.
- **Background Remover** is a colour-distance tool (tolerance + edge feather), not an AI segmentation model; it works best on plain walls, skies and chroma-key backdrops. Preview is capped at 1600 px before sampling.
- **Voice Changer** relies on ffmpeg's `rubberband` filter for pitch shifting. If your ffmpeg build lacks it, pitch changes error while echo/robot still work. Window/tab capture from the original Stream Setup and live microphone input are not part of this v1.
- **YouTube** uses `yt-dlp`; format selection is best-effort per quality choice. Only download content you have the right to save.
- **PDF output** is intentionally minimal (Base-14 Helvetica, text and simple headings/lists). It is not a full HTML/CSS renderer.
- **GIF from images** uses Rust's image encoder rather than Pillow's exact palette/dither, so frames can differ slightly from the Python version.
- **Encrypted files** use the `.tbx` format (`TBXE1` magic, Argon2id-derived key, chunked AES-256-GCM). Wrong passwords and tampered/truncated files are rejected.
- **Python Runner** executes the selected local script directly without a shell. It uses `python3`/`python` on Linux and macOS, or `py -3`/`python` on Windows. Set `TOOLBOX_PYTHON` to select a specific interpreter.

## Verifying

```bash
cargo test -p toolbox-core        # core logic tests (ffmpeg-dependent ones skip gracefully if ffmpeg is absent)
cargo check -p toolbox-core
```

Building `toolbox` (`src-tauri`) requires the platform webview libraries listed above.
