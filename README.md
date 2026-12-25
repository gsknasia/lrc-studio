# LrcStudio

<p align="center">
  <strong>Lightweight Windows Desktop Verbatim Lyrics, Japanese Furigana & Local AI Lyrics Studio</strong>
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

**LrcStudio** is an open-source Windows desktop lyrics and local lyric management studio built with **Rust + Tauri v2 + React**. It connects natively to **Windows SMTC (System Media Transport Controls)** to track playback from **NetEase Cloud Music, QQ Music, Apple Music**, and other Windows players, fetches synced/verbatim lyrics with translations into clean AI-friendly local text files, and ships with an offline **Japanese Kanji Furigana & Hepburn Romaji** engine.

---

## Key Features

### 1. Multi-Player SMTC Capture, Smoothing & Per-Player Offsets
- **Broad Windows Player Support**: Reads track title, artist, album, cover art, playback status, and timeline via native WinRT SMTC (`windows` crate). Auto-detect mode prioritizes dedicated music players (**NetEase Cloud Music, QQ Music, Apple Music**, Spotify, Foobar2000, etc.) so browser video tabs won't hijack your lyrics, or you can lock to a specific player in Settings.
- **Apple Music Cross-Region Title Resolution**: When Apple Music outside a track's original region displays translated English or romanized titles (e.g., `Show` → `唱`, `Spinning Globe` → `地球儀`, `Gurenge` → `紅蓮華`), LrcStudio automatically resolves the canonical original title & artist via duration-verified cross-region lookup before matching lyrics.
- **120fps-Ready Clock Smoothing & `0:00` Track-Switch Gate**: Smoothly blends SMTC micro-jitter and gates stale previous-track tail timestamps at `0:00` so switching tracks never flashes the last lyric line; supports **independent global timing offsets per player** (`Apple Music` / `QQ Music` / `NetEase`) plus per-song offsets with 400ms debounced rapid-click protection.

### 2. Verbatim-First, Translation-Aware Multi-Source Fetching & Local Encrypted QRC
- **Local Library Always Wins**: Previously saved local lyrics are loaded first—your manual or AI edits are never silently overwritten. Click any song in the sidebar to inspect/edit without interrupting overlay playback, use `▶` to switch overlay playback, or click the locate button to jump to the active track.
- **Configurable Source Priority & Inline Preview**:
  - Defaults to **NetEase Cloud Music** (`YRC` verbatim / `LRC` + community translations), switchable to **QQ Music** (pure-Rust `QRC` verbatim decryptor with orphan `(ms,dur)` tag sanitization) in Settings;
  - Prefers versions with translations and supports timestamp-aligned cross-source translation enrichment;
  - Manual search includes **LRCLIB** fallback, **expandable inline lyric previews** with quality badges, and direct import for `.lrc`, Enhanced LRC, plaintext `.qrc`, and **local encrypted QQ Music `.qrc` (`_qm.qrc`) files** (`QMC1 + 11B + 3DES + Zlib` auto-decryption).
- **Anti-Mismatch Scoring & Quality Filtering**: Ranks candidates by artist priority → duration proximity → album verification, ignores compilation placeholders (`Various Artists`, `群星`, etc.), and filters out NetEase JSON credit blobs, `00:00` unsynced plain text, and credits-only files.

### 3. AI-Friendly Local Multi-File Storage & Hot Reload
Every track is stored as plain text under sequential 5-digit numeric folders (`data/lyrics/00001/`, `00002/`, … ordered oldest → newest, auto-expanding past `99999`) with a master `data/lyrics/index.json` catalog so you or an AI can easily reference songs by ID, plus real-time **`notify` file watching** (save in any external editor or let an AI edit the file and see changes immediately):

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

### 4. Offline Japanese Furigana & Korean Romanization Engine
- **Japanese Furigana & Hepburn Romaji**: Uses embedded offline `lindera` (IPADIC) + `jmdict-furigana` per-Kanji alignment + okurigana stripping; preserves source-provided readings by default and strictly avoids falsely annotating Chinese tracks.
- **Korean Revised Romanization**: Pure-Rust Hangul syllable decomposition with standard phonological rules (liaison, nasalization, liquidization, palatalization, aspiration) generates clean bottom-line romaji (`roma.lrc`) without cluttered top ruby.
- **Strict Unicode Alignment Check**: Loading `ruby.lrc` strips ruby tags back to plain text and compares character-by-character against `lyric.lrc`. Any mismatch is blocked with a clear warning and one-click per-line repair rather than shifting furigana onto the wrong characters.
- **Click-to-Edit & Global Dictionary**: Click any Kanji word in the main studio to adjust its reading and optionally save it to `custom_readings.toml` (great for J-Pop / ACG artistic readings like `{宇宙|そら}` or `{運命|さだめ}`).

### 5. 120fps Apple Music-Style Viewing Mode, Desktop Overlay & Multilingual UI
- **120fps Landscape Viewing Mode**: One-click switch from the topbar into a full-stage ambient blurred album-art view powered by `dt`-independent critically damped spring physics, staggered wave scrolling, distance blur (clears on hover), synchronized `<rt>` karaoke sweep, a collapsible `<` / `×` top-right toolbar, proportional container typography, and independent main-lyric (`Ctrl + Wheel`) and translation font sizing (decoupled from Edit Mode zoom and Desktop Overlay).
- **Frameless Click-Through Overlay**: Transparent, always-on-top, hidden from taskbar, with karaoke word sweep, bottom-center docking above the taskbar, top-center docking, or free dragging with remembered geometry.
- **Per-Layer Typography & 4-Language UI**: Independent Windows system fonts and sizes for every overlay layer, `85%–180%` Edit Mode zoom, **Minimize to System Tray / Exit on Close**, and auto-detected **English / 简体中文 / 繁體中文 / 日本語**.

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
| `Ctrl + Wheel` / `Ctrl + ±` | Main Window | Zoom main UI (`85%–180%`) |
| `Ctrl + 0` | Main Window | Reset main UI zoom to `100%` |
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
- **Japanese NLP**: `lindera` (embedded IPADIC) · `jmdict-furigana`
- **Frontend**: React 19 · TypeScript · Vite · `lucide-react`

---

## License & Disclaimer

- Licensed under the [MIT License](LICENSE).
- Intended strictly for personal study, desktop lyrics display, and local lyric organization. All third-party lyrics, translations, and cover art remain the property of their respective copyright holders.
- Reminder: This project is primarily **AI-generated** and provided "AS-IS" without warranty of any kind.
