# LrcStudio

<p align="center">
  <strong>Windows Desktop Verbatim Lyrics Overlay · Apple Music-Style High-Refresh Viewing Mode · Local AI-Editable Lyrics Studio</strong>
</p>

<p align="center">
  <strong>English</strong> ·
  <a href="README.zh-Hans.md">简体中文</a> ·
  <a href="README.zh-Hant.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Built%20with-AI%20Generated-7c3aed?style=flat-square" alt="AI Generated" />
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078d4?style=flat-square" alt="Windows" />
  <img src="https://img.shields.io/badge/Backend-Rust%20%2B%20Tauri%20v2-orange?style=flat-square" alt="Rust + Tauri v2" />
  <img src="https://img.shields.io/badge/Frontend-React%20%2B%20TypeScript-61dafb?style=flat-square" alt="React + TypeScript" />
  <img src="https://img.shields.io/badge/License-MIT-22c55e?style=flat-square" alt="MIT License" />
</p>

> [!IMPORTANT]
> **AI-Authored Project Notice**
> This project was **designed and written by AI** rather than hand-coded by a human developer. Requirements, real-world testing, and acceptance were guided by a human maintainer, while the architecture, Rust backend, React frontend, and tests were generated and iterated by AI. Please review critical code before deploying or extending it; issues and pull requests are welcome.

---

## Overview

**LrcStudio** is a lightweight, open-source Windows desktop lyrics application built with **Rust + Tauri v2 + React**. Connecting natively to **Windows SMTC** (**NetEase Cloud Music, QQ Music, Apple Music**, and other Windows players), it combines three workflows in one app:

1. **Desktop Verbatim Lyrics Overlay** — frameless, click-through, pixel-locked multi-layer alignment with karaoke word sweep, offline Japanese furigana, Korean romanization, and translations.
2. **Apple Music-Style Viewing Mode** — frameless high-refresh stage (up to **240fps / Native**) with spring-physics scrolling, dynamic album-art ambient blur, and playback/seek controls.
3. **Local AI-Friendly Lyrics Studio** — crash-safe 5-digit plain-text song folders with live hot-reload, offline ruby/romaji annotation, encrypted 3-file `.qrc` import, and dual-source HD cover search & caching.

---

## Features

### 1. Desktop Verbatim Lyrics Overlay
- **Frameless & Click-Through**: Transparent, always-on-top, hidden from the Windows taskbar. Toggle click-through lock via system tray, toolbar, or optional global hotkey (`Ctrl + Shift + L`, disabled by default).
- **Pixel-Locked Multi-Layer Layout**: Dedicated fixed lanes for **Furigana (`<rt>`)**, **Main Lyrics**, **Romaji / Korean Romanization**, **Translation**, and **Dual-Line Preview** so lines never jump vertically when switching between Kanji, kana, and English; synchronized karaoke sweep across Kanji and `<rt>`.
- **Docking & Typography**: Dock to `bottom-center` (above taskbar), `top-center`, or drag freely with remembered geometry; customize fonts, sizes, stroke, and colors independently per layer.
- **Accurate Timing & Calibration**: Smooths SMTC jitter, gates stale previous-track timestamps at `0:00`, preserves embedded `[offset:ms]` tags, stores independent global offsets per player (`Apple Music` / `QQ Music` / `NetEase`) plus per-song offsets, and offers one-click **Reset Library Calibration** in Settings. Tracks marked **No Lyrics** keep the overlay completely empty.

### 2. Apple Music-Style High-Refresh Viewing Mode
- **Spring-Physics & Karaoke Sweep**: One-click switch from the top-right button into a frameless horizontal stage with `dt`-independent critically damped spring scrolling, synchronized word + `<rt>` sweep, soft bokeh blur (clears on hover or click-to-peek), and natural dimmed intro transitions.
- **Decoupled Controls, Lyrics Toggle & Responsive Stage**: Auto-hiding translucent top-right toolbar with its own **Furigana / Romaji / Translation** toggles independent from the Desktop Overlay, plus a one-click **Show / Hide Lyrics** toggle. Hiding lyrics or playing a track marked **No Lyrics / Instrumental** smoothly centers the album cover, metadata, and progress bar; large/fullscreen (2K/4K) windows automatically scale up artwork and typography while preserving compact window balance.
- **SMTC Playback & Seek**: Built-in previous / play-pause / next controls where supported; click the progress bar or any synced lyric to seek, or drag to preview time before releasing (optional experimental **Force SMTC Seek** in Settings for players that do not advertise seek support).
- **Fluid Liquid Backdrop, High-Refresh & Low Memory**: Native `1.0` scale with independent **Main Lyric scale (`70%–160%` / `Ctrl + Wheel`)** and **Translation size**; **`30 / 60 / 90 / 120 / 240 / Native`** FPS cap; 3 selectable ambient motion styles (**Calm / Lively / Reactive**) composited onto a lightweight `256×256` canvas from pre-baked `128×128` feathered artwork layers with flash-free cover & backdrop crossfades; viewport layer culling, and WebView2 suspension (`TrySuspend`) + working-set trimming when minimized to tray.

### 3. Multi-Source Lyrics, Dual-Source HD Covers & Local Cache
- **Strict Anti-Mismatch Auto-Fetching**: Verifies artist identity (preventing short ASCII substring and guest-only false matches), recording version/remix compatibility, and duration bounds (`≤ 15 s`, or `≤ 8 s` across differing albums), while supporting NetEase multi-language aliases and Apple Music cross-region title resolution (`Show` → `唱`, `Spinning Globe` → `地球儀`).
- **Flexible Lyric Search & Preview**: Defaults to **NetEase Cloud Music** (`YRC` verbatim / `LRC` + translations) and can switch priority to **QQ Music** (`QRC` verbatim). Manual search adds **LRCLIB** fallback, expandable inline previews with quality checks, and selective overwrite checkboxes (preserving existing local companions by default).
- **Dual-Source HD Cover Resolution & Content-Addressed Cache**: For SMTC covers below `1600 px`, concurrently queries **NetEase and QQ Music**, matches candidates against the live SMTC thumbnail via **RGB error + Pearson spatial correlation**, downloads whichever source offers higher actual resolution, and stores deduplicated images under `data/cache/covers/` (keyed by image SHA-256 + `(album, thumbnail fingerprint)` so multi-artist compilations store only one file and hit disk with zero API calls). View live cache count/size and clear anytime in Settings.
- **Manual Cover Search, Rematch & Full-Window Lightbox**: View current cover source, resolution, and status cleanly under **Search → Cover Art** (no cluttering cover hover tooltips), or trigger one-click **Rematch** to refresh the album's cache entry. Search both NetEase and QQ Music with background header-probed max resolution badges, **click any cover to open a centered HD zoom lightbox**, and **apply or cancel a manual cover** (manual selections take highest priority; changing lyrics never alters playback artwork).

### 4. Local AI-Friendly Studio, Offline Furigana & QRC Import
- **Local-First & Edit-While-Playing**: Saved local files always take priority. Inspect or edit any library entry without interrupting Desktop Overlay playback, use `▶` to play another track on the overlay, return to the active SMTC track anytime, and mark tracks as **No Lyrics / Instrumental** from any tab.
- **Crash-Safe Plain-Text Storage**: Sequential 5-digit folders (`data/lyrics/00001/`, `00002/`, …) indexed by `index.json` with live **`notify` hot-reload**, journaled atomic multi-file commits (`.lrcstudio-pending.json`), 3-generation backups (`.bak` / `.bak.1` / `.bak.2`), resilient companion warnings, and persistent raw-editor drafts:

```text
data/
├── settings.json                # App & overlay preferences
├── cache/covers/                # Content-addressed HD cover cache (index.json + img_<sha256>.*)
└── lyrics/
    ├── index.json               # Master song catalog
    ├── custom_readings.toml     # Global custom Kanji furigana dictionary
    └── 00001/                   # Sequential 5-digit song folder (oldest → newest)
        ├── lyric.lrc            # Primary lyrics (Enhanced LRC verbatim or standard LRC)
        ├── trans.lrc            # Line-level translation (+ one-click AI translation template)
        ├── ruby.lrc             # Japanese furigana in {漢字|かんじ} syntax
        ├── roma.lrc             # Japanese Hepburn / Korean Revised Romanization
        └── meta.json            # Metadata, source info, no-lyrics flag, and offsets
```

- **Offline Furigana & Romanization**: Lazy-loaded `lindera` (IPADIC, auto-unloaded when idle) + `jmdict-furigana` with strict Unicode alignment, click-to-edit readings (`custom_readings.toml`), and automatic Chinese track exclusion; pure-Rust Korean Revised Romanization with phonological rules.
- **Direct & 3-File Encrypted `.qrc` Import**: Supports `.lrc`, Enhanced LRC, plaintext `.qrc`, and **multi-selecting all 3 encrypted QQ Music `.qrc` files** (`_qm` + `_qmRoma` + `_qmts`, `QMC1 + 11B + 3DES + Zlib`) with timestamp-coverage validation (`0%` rejected, `< 80%` asks confirmation) and atomic commits.

### 5. Windows Desktop Experience
- **Appearance & Hardware**: Light, Dark (default), and System themes; **Render GPU selection** (auto high-performance, specific adapter, or system default, applied on restart); adaptive icon-only action bars in narrow panels; Edit Mode zoom (`85%–180%`).
- **System Integration**: Single-instance guard, optional **Launch on Windows Startup** and **Start Minimized to Tray** (zero main-window flash), and 4-language UI (**English / 简体中文 / 繁體中文 / 日本語**).

---

## Player Setup (Enable Windows SMTC)

| Player | How to Enable SMTC |
| :--- | :--- |
| **NetEase Cloud Music** | Settings → General / Playback → Enable **System Media Controls (SMTC)** |
| **QQ Music** | Settings → General → Enable **System Media Transport Controls (SMTC)** and restart |
| **Apple Music (Windows)** | Supported natively out of the box (cross-region titles auto-resolve) |
| **Other Players** | Spotify, Foobar2000 (with SMTC component), MusicBee, YesPlayMusic, etc. work automatically in **Auto** mode |

---

## Shortcuts

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | Global *(optional)* | Toggle desktop overlay click-through lock *(disabled by default; enable in Settings)* |
| `Esc` | Viewing Mode / Lightbox | Return to Edit Mode / close cover preview |
| `Ctrl + Wheel` | Viewing Mode | Scale Viewing Mode main lyrics (`70%–160%`) |
| `Ctrl + Wheel` / `Ctrl + ±` | Edit Mode | Zoom Edit Mode UI (`85%–180%`) |
| `Ctrl + 0` | Edit Mode | Reset Edit Mode UI zoom to `100%` |
| System Tray Menu | Global | Show main window, toggle overlay, toggle lock, open lyrics folder, quit |

---

## Download & Installation

Choose either package from [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) (MSVC statically linked; WebView2 is built into Windows 10/11):

- **Windows Installer (Recommended)**: **`LrcStudio-windows-x64-setup.exe`** — NSIS installer supporting current-user (no UAC) and all-users installs plus seamless upgrades.
- **Portable ZIP**: **`LrcStudio-windows-x64-portable.zip`** — extract anywhere (e.g., `D:\Apps\LrcStudio\`) and run **`lrc-studio.exe`**.

**Data Directory**: Portable and writable per-user folders store data in `data\` next to `lrc-studio.exe`. Read-only `Program Files` installs store data automatically in `%LOCALAPPDATA%\LrcStudio\data` (the lyrics directory can be changed anytime in Settings).

---

## Building from Source

### Prerequisites
- **OS**: Windows 10 / 11 (64-bit)
- **Node.js**: v20+ (v18+ supported)
- **Rust**: Stable toolchain (1.80+)
- **C/C++ Build Tools**: Visual Studio Build Tools ("Desktop development with C++") for `x86_64-pc-windows-msvc` (recommended), or `x86_64-pc-windows-gnu` with a C compiler / Zig.

```powershell
# Install frontend dependencies
npm install

# Run in development mode
.\scripts\dev.ps1

# Build standalone Release binary (embeds frontend dist/)
.\scripts\build.ps1

# Or build the NSIS Windows installer
npm run tauri -- build --bundles nsis
```

Output: `src-tauri\target\release\lrc-studio.exe` (NSIS installer under `src-tauri\target\release\bundle\nsis\`).
*(GNU builds require copying `WebView2Loader.dll` next to `lrc-studio.exe`; MSVC builds and GitHub Releases link it statically.)*

---

## Known Limitations

- **NetEase playback position**: Some Windows builds omit track end times or fail to report seeks. LrcStudio fills missing duration from matched lyrics and interpolates locally, so lyrics may drift after an unreported seek.
- **Cover art & cache**: SMTC thumbnails retain native resolution (up to 16 MiB). Below `1600 px`, LrcStudio queries both NetEase and QQ Music, verifies visual similarity (RGB error + Pearson spatial correlation), picks the highest decoded resolution (`NetEase` original / 1600 / 1080 / 800 vs. `QQ Music` `T002M000` original / 1200 / 800 / 500 / 300), and caches up to 8 MiB per file in `data/cache/covers/`. When no usable SMTC thumbnail exists, strict metadata matching applies.
- **QQ Music client-only tracks**: QQ Music's desktop search API filters some unauthenticated requests on the server side. LrcStudio combines QQ's public smartbox endpoint with cross-source NetEase fallback; client-only QQ lyrics can still be imported via local `.qrc` files.
- **Optional NetEase SMTC tools**: Third-party projects such as [InfLink-rs](https://github.com/apoint123/inflink-rs) (album/cover/progress) and [netease-smtc-inject](https://github.com/hashirinio-chan/netease-smtc-inject) (artwork) can enrich NetEase SMTC metadata depending on client version; LrcStudio does not bundle or load them.

---

## Tech Stack

- **Desktop Shell**: [Tauri v2](https://v2.tauri.app/) (`single-instance`, `dialog`, `global-shortcut`, `opener`)
- **Backend**: Rust · `tokio` · `reqwest` · `windows` (WinRT SMTC, Registry, DXGI GPU, working-set trim) · `notify` · `flate2`
- **Offline NLP**: `lindera` (embedded IPADIC, lazy-loaded & idle-trimmed) · `jmdict-furigana`
- **Frontend**: React 19 · TypeScript · Vite · `lucide-react`

---

## License & Disclaimer

- Licensed under the [MIT License](LICENSE).
- Intended strictly for personal study, desktop lyrics display, and local lyric organization. All third-party lyrics, translations, and cover art belong to their respective copyright holders.
- Reminder: This project is primarily **AI-generated** and provided "AS-IS" without warranty of any kind.
