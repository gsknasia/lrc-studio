# LrcStudio

<p align="center">
  <strong>Windows Desktop Verbatim Lyrics Overlay, Apple Music-Style High-Refresh Viewing Mode & Local AI-Editable Lyrics Studio</strong>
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

**LrcStudio** is a lightweight, open-source Windows desktop lyrics application built with **Rust + Tauri v2 + React**. It connects natively to **Windows SMTC** to track **NetEase Cloud Music, QQ Music, Apple Music**, and other Windows players, delivering:
1. A crisp, click-through **Desktop Verbatim Lyrics Overlay** with offline Japanese Kanji Furigana, Korean Romanization, and Chinese translations;
2. A silky, frameless **Apple Music-Style High-Refresh Viewing Mode** (up to **240fps / Native**) with spring-physics scrolling and dynamic ambient album-art blur;
3. A clean, **AI-Friendly Local Editable Studio** with 5-digit numbered plain-text folders, live hot-reload, and one-click ruby/translation workflows.

---

## Key Features

### 1. Frameless Click-Through Desktop Verbatim Lyrics (Primary Highlight)
- **Transparent Always-on-Top Overlay**: Frameless, hidden from the Windows taskbar, with global click-through lock (`Ctrl + Shift + L`) so lyrics float cleanly over games, videos, or work without stealing focus.
- **Verbatim Karaoke Sweep & Multi-Layer Display**: Smooth word-by-word karaoke sweep synchronized across main lyrics and Japanese `<rt>` furigana, plus optional bottom **Romaji / Korean Romanization**, **Translation**, and **Dual-Line Preview**.
- **Smart Docking & Full Typography Control**: Dock cleanly above the Windows taskbar (`bottom-center`), pin to `top-center`, or freely drag with remembered geometry; independently choose Windows system fonts, sizes, stroke, and colors for every single layer.
- **Zero-Glitch Multi-Player Playback Sync**: Smoothly blends SMTC micro-jitter, gates stale previous-track tail timestamps at `0:00` so switching tracks never flashes the last lyric line, and stores **independent global timing offsets per player** (`Apple Music` / `QQ Music` / `NetEase`) plus per-song offsets with 400ms debounced rapid-click protection.

### 2. Apple Music-Style High-Refresh Viewing Mode
- **Silky Spring-Physics & Verbatim Sweep**: One-click switch from the top-right icon into a frameless horizontal stage powered by `dt`-independent critically damped spring physics, staggered wave scrolling, synchronized Kanji + `<rt>` karaoke sweep, and soft bokeh depth-of-field blur (clears instantaneously on hover or click-to-peek).
- **Natural Intro Experience**: During song intros before line 1 starts, the focal center stays cleanly open while upcoming lyrics wait gently dimmed below, gliding smoothly up into focus the instant vocals begin.
- **Frameless Borderless UI & Floating Controls**: Native OS titlebar is hidden (drag anywhere along the top edge, double-click to maximize, press `Esc` to exit). Both Viewing Mode and Edit Mode tuck secondary tools into a collapsible `<` floating glass drawer.
- **Independent Scaling, FPS Cap & Low Resource Footprint**: Locks Viewing Mode to native `1.0` scale with independent **Main Lyric scale (`70%–160%` / `Ctrl + Wheel`)** and **Viewing Translation size**; supports **`30 / 60 / 90 / 120 / 240 / Native`** FPS cap, pre-baked `128×128` offscreen canvas blur, viewport GPU layer culling, and idle/minimized pausing for low GPU & memory usage.

### 3. AI-Friendly Editable Local Library & Offline Furigana / Romaji Engine
- **Local Library Always Wins & Edit-While-Playing**: Previously saved local lyrics load first and are never silently overwritten. Click any song in the sidebar to edit without interrupting Desktop Overlay playback, use `▶` to switch playback, or click locate to jump to the active track.
- **5-Digit Sequential Plain-Text Storage & Hot Reload**: Every song lives under `data/lyrics/00001/`, `00002/`, … (oldest → newest) indexed by `data/lyrics/index.json` with real-time **`notify` file watching** so manual or AI edits apply instantly:

```text
data/lyrics/
├── index.json                   # Master song catalog (ID → title, artist, album, lyric type, files)
├── custom_readings.toml         # Global custom Kanji furigana overrides
└── 00001/                       # Sequential 5-digit song ID (oldest → newest)
    ├── lyric.lrc                # Primary lyrics (Enhanced LRC verbatim or standard LRC)
    ├── trans.lrc                # Clean line-level translation (one-click AI template & clipboard copy)
    ├── ruby.lrc                 # Japanese furigana in human/AI-readable {漢字|かんじ} syntax
    ├── roma.lrc                 # Japanese Hepburn / Korean Revised Romanization (auto-syncs with ruby.lrc)
    └── meta.json                # Track metadata, source info, and per-song offset
```

- **Offline Japanese Furigana & Korean Romanization**: Lazy-loaded `lindera` (IPADIC) + `jmdict-furigana` per-Kanji alignment (strict Unicode check, click-to-edit + `custom_readings.toml`, never mis-annotates Chinese tracks), plus pure-Rust Korean Revised Romanization with phonological rules.

### 4. Multi-Player SMTC Capture, Multi-Source Fetching & Local Encrypted QRC
- **Broad Windows Player Support & Apple Music Cross-Region Resolution**: Auto-detect prioritizes dedicated music players (**NetEase Cloud Music, QQ Music, Apple Music**, Spotify, Foobar2000, etc.) and automatically resolves translated/romanized Apple Music titles (e.g., `Show` → `唱`, `Spinning Globe` → `地球儀`) back to canonical originals before matching.
- **Configurable Source Priority, Preview & Encrypted `.qrc` Import**:
  - Defaults to **NetEase Cloud Music** (`YRC` verbatim / `LRC` + translations), switchable to **QQ Music** (pure-Rust `QRC` decryptor with orphan `(ms,dur)` tag sanitization);
  - Manual search adds **LRCLIB** fallback, **expandable inline lyric previews** with quality badges, and direct import for `.lrc`, Enhanced LRC, plaintext `.qrc`, and **local encrypted QQ Music `.qrc` (`_qm.qrc`) files** (`QMC1 + 11B + 3DES + Zlib`);
  - Filters out `Various Artists` / `群星`, NetEase JSON credit blobs, `00:00` unsynced text, and credits-only lyrics.
- **4-Language UI**: Auto-detects Windows language across **English / 简体中文 / 繁體中文 / 日本語**, with `85%–180%` Edit Mode zoom and Minimize-to-Tray / Exit options.

---

## Player Setup (Enable Windows SMTC)

| Player | How to Enable SMTC |
| :--- | :--- |
| **NetEase Cloud Music** | Settings → General / Playback → Enable **System Media Controls (SMTC)** |
| **QQ Music** | Settings → General → Enable **System Media Transport Controls (SMTC)** and restart |
| **Apple Music (Windows)** | Native Windows SMTC supported out of the box (cross-region titles auto-resolve) |
| **Other Players** | Spotify, Foobar2000 (with SMTC component), MusicBee, YesPlayMusic, etc. work automatically in **Auto** mode |

---

## Shortcuts

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | Global | Toggle desktop overlay click-through lock |
| `Esc` | Viewing Mode | Return to Edit Mode |
| `Ctrl + Wheel` | Viewing Mode | Scale Viewing Mode main lyrics (`70%–160%`) |
| `Ctrl + Wheel` / `Ctrl + ±` | Edit Mode | Zoom Edit Mode UI (`85%–180%`) |
| `Ctrl + 0` | Edit Mode | Reset Edit Mode UI zoom to `100%` |
| System Tray Menu | Global | Show main window, toggle overlay, toggle lock, open lyrics folder, quit |

---

## Download & Portable Usage

1. Download **`LrcStudio-windows-x64-portable.zip`** from the [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) page (built with MSVC, statically linked, no external DLLs required).
2. Extract to any folder (e.g., `D:\Apps\LrcStudio\`) and double-click **`lrc-studio.exe`** (Windows 10/11 includes WebView2 out of the box).
3. All lyrics, settings, and custom readings are saved portably in the `data\` folder next to `lrc-studio.exe`.

---

## Building from Source

### Prerequisites
- **OS**: Windows 10 / 11 (64-bit)
- **Node.js**: v18+
- **Rust**: Stable toolchain (1.80+)
- **C/C++ Build Tools**: Visual Studio Build Tools ("Desktop development with C++") for `x86_64-pc-windows-msvc` (recommended), or `x86_64-pc-windows-gnu` with a C compiler / Zig.

```powershell
# Install frontend dependencies
npm install

# Run in development mode
.\scripts\dev.ps1

# Build standalone Release binary (embeds frontend dist/)
.\scripts\build.ps1
```

Output binary: `src-tauri\target\release\lrc-studio.exe`
*(Note: if building with `x86_64-pc-windows-gnu`, copy `src-tauri\target\release\WebView2Loader.dll` alongside `lrc-studio.exe`. MSVC builds and GitHub Releases link it statically.)*

---

## Tech Stack

- **Desktop Shell**: [Tauri v2](https://v2.tauri.app/)
- **Backend**: Rust · `tokio` · `reqwest` · `windows` (WinRT SMTC) · `notify` · `flate2`
- **Japanese NLP**: `lindera` (embedded IPADIC, lazy-loaded) · `jmdict-furigana`
- **Frontend**: React 19 · TypeScript · Vite · `lucide-react`

---

## License & Disclaimer

- Licensed under the [MIT License](LICENSE).
- Intended strictly for personal study, desktop lyrics display, and local lyric organization. All third-party lyrics, translations, and cover art remain the property of their respective copyright holders.
- Reminder: This project is primarily **AI-generated** and provided "AS-IS" without warranty of any kind.
