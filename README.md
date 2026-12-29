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
1. A crisp, click-through **Desktop Verbatim Lyrics Overlay** with pixel-locked multi-layer alignment, offline Japanese Kanji Furigana, Korean Romanization, and Chinese translations;
2. A silky, frameless **Apple Music-Style High-Refresh Viewing Mode** (up to **240fps / Native**) with spring-physics scrolling, dynamic ambient album-art blur, and a clean centered instrumental stage;
3. A crash-safe, **AI-Friendly Local Editable Studio** with 5-digit numbered plain-text folders, live hot-reload, journaled multi-file writes, and one-click ruby/translation workflows.

---

## Key Features

### 1. Frameless Click-Through Desktop Verbatim Lyrics (Primary Highlight)
- **Transparent Always-on-Top Overlay**: Frameless and hidden from the Windows taskbar, with click-through lock via system tray, main toolbar, or an optional global hotkey (`Ctrl + Shift + L`, **disabled by default** in Settings to avoid conflicts).
- **Pixel-Locked Multi-Layer Alignment & Karaoke Sweep**: Dedicated fixed vertical tracks for **Furigana (`<rt>`)**, **Main Lyrics**, **Romaji / Korean Romanization**, **Translation**, and **Dual-Line Preview**—reserving the ruby lane consistently throughout songs with furigana so English, kana-only, and Kanji lines never jump up and down. Smooth word-by-word sweep stays synchronized across Kanji and `<rt>`.
- **Smart Docking & Full Typography Control**: Dock above the Windows taskbar (`bottom-center`), pin cleanly to `top-center`, or freely drag with remembered geometry; independently configure Windows system fonts, sizes, stroke, and colors for every layer.
- **No-Lyrics / Instrumental Mode**: Songs marked as no-lyrics keep the Desktop Overlay completely empty and unobtrusive.
- **Zero-Glitch Sync, Embedded Offsets & Calibration**: Smooths SMTC micro-jitter, gates stale previous-track tail timestamps at `0:00`, preserves embedded `[offset:ms]` tags from fetched/imported/edited lyrics, stores **independent global offsets per player** (`Apple Music` / `QQ Music` / `NetEase`) plus per-song offsets, and provides one-click **Reset Library Calibration** in Settings to restore all songs to their embedded offsets (or `0 ms`) without changing player global offsets.

### 2. Apple Music-Style High-Refresh Viewing Mode
- **Silky Spring-Physics & Verbatim Sweep**: One-click switch from the top-right icon into a frameless horizontal stage powered by `dt`-independent critically damped spring physics, staggered wave scrolling, synchronized Kanji + `<rt>` karaoke sweep, and soft bokeh depth-of-field blur (clears instantaneously on hover or click-to-peek).
- **Decoupled Display Controls & Centered Instrumental Stage**: Viewing Mode maintains its own independent **Furigana / Romaji / Translation** display toggles (completely decoupled from Desktop Overlay settings). When a track is marked as **No Lyrics / Instrumental**, the lyric column hides and the album cover, track info, and progress bar center horizontally.
- **Natural Intro & Frameless Controls**: During intros before line 1 starts, the center stays cleanly open while upcoming lyrics wait gently dimmed below; native OS chrome is hidden (drag top edge, double-click to maximize, press `Esc` to exit) with collapsible `<` floating glass drawers.
- **Independent Scaling, FPS Cap & Low Resource Footprint**: Locks Viewing Mode to native `1.0` scale with independent **Main Lyric scale (`70%–160%` / `Ctrl + Wheel`)** and **Viewing Translation size**; supports **`30 / 60 / 90 / 120 / 240 / Native`** FPS cap, pre-baked `128×128` offscreen blur, viewport GPU layer culling, and WebView2 suspension (`TrySuspend`) + Windows working-set trimming when hidden to tray.

### 3. Crash-Safe, AI-Friendly Local Studio & Offline Furigana / Romaji Engine
- **Local Library Always Wins & Edit-While-Playing**: Previously saved local lyrics load first and are never silently overwritten. Click any song in the sidebar to edit without interrupting Desktop Overlay playback, use `▶` to switch overlay playback, and return to the currently playing track anytime (even when it has no lyrics yet) via the **Now Playing** card, Locate button, or banner.
- **No-Lyrics Marking Anywhere**: Mark songs as **No Lyrics / Instrumental** directly from the Lyrics tab, from the empty state when no online lyrics exist, or from the Files/Import tab (creating a local `meta.json` record automatically even without an existing folder).
- **5-Digit Sequential Storage, Crash Recovery & Draft Persistence**: Every song lives under `data/lyrics/00001/`, `00002/`, … (oldest → newest) indexed by `data/lyrics/index.json` with real-time **`notify` file watching**, atomic journaled multi-file commits (`.lrcstudio-pending.json`), 3-generation backups (`.bak`, `.bak.1`, `.bak.2`), resilient companion error warnings, and persistent raw-editor drafts:

```text
data/lyrics/
├── index.json                   # Master song catalog (ID → title, artist, album, lyric type, files)
├── custom_readings.toml         # Global custom Kanji furigana overrides
└── 00001/                       # Sequential 5-digit song ID (oldest → newest)
    ├── lyric.lrc                # Primary lyrics (Enhanced LRC verbatim or standard LRC)
    ├── trans.lrc                # Clean line-level translation (one-click AI template & clipboard copy)
    ├── ruby.lrc                 # Japanese furigana in human/AI-readable {漢字|かんじ} syntax
    ├── roma.lrc                 # Japanese Hepburn / Korean Revised Romanization (auto-syncs with ruby.lrc)
    └── meta.json                # Track metadata, source info, no-lyrics flag, and offsets
```

- **Offline Japanese Furigana & Korean Romanization**: Lazy-loaded `lindera` (IPADIC, auto-unloaded when idle to save RAM) + `jmdict-furigana` per-Kanji alignment (strict Unicode check, click-to-edit + `custom_readings.toml`, never mis-annotates Chinese tracks), plus pure-Rust Korean Revised Romanization with phonological rules.

### 4. Strict Multi-Source Matching, 3-File Encrypted QRC Import & Windows Integration
- **Strict Anti-Mismatch Auto-Matching**: Automatic fetching enforces artist identity verification (preventing short ASCII substring traps, guest-only mismatches, or different-artist hits on instrumental tracks), version/remix checks, and duration gates (≤15s, or ≤8s when albums differ), while still supporting NetEase cross-language aliases and Apple Music cross-region title resolution (`Show` → `唱`, `Spinning Globe` → `地球儀`).
- **Configurable Source Priority, Preview & 3-File `.qrc` Import**:
  - Defaults to **NetEase Cloud Music** (`YRC` verbatim / `LRC` + translations), switchable to **QQ Music** (pure-Rust `QRC` decryptor with orphan `(ms,dur)` sanitization);
  - Manual search adds **LRCLIB** fallback and **expandable inline previews** with quality badges;
  - In narrow panels, lyric and search actions show icons. Hover for button names. Overwrite options wrap as whole labels.
  - Viewing Mode smoothly transitions between lyrics and centered artwork. Previous, play/pause and next control the selected SMTC player when supported. If the player supports seeking, click the progress bar or a synced lyric to jump, or drag to preview the time and release to seek.
  - Choose Light, Dark (default) or System for the main window. Experimental force seek is off by default. It requests SMTC seeking even when support is not advertised. Players may still reject the request.
  - **Render GPU selection** defaults to automatic high performance. Choose a specific GPU or System Default in Settings and restart to apply changes.
  - QQ Music and NetEase use their own catalogs first. Apple Music follows the preferred lyrics provider. Changing lyrics for a song leaves playback artwork alone. Hover over the cover to see its decoded dimensions and source.
  - Manual search preserves existing files by default. Select translation, romaji or furigana to overwrite each file only when new content is available.
  - Direct import supports `.lrc`, Enhanced LRC, plaintext `.qrc`, and **multi-selecting all 3 encrypted QQ Music `.qrc` files** (`_qm.qrc` original + `_qmRoma.qrc` romaji + `_qmts.qrc` translation) at once (`QMC1 + 11B + 3DES + Zlib`), with timestamp-coverage validation (`0%` rejected, `<80%` asks confirmation) and atomic bundle commit.
- **Desktop Polish**: Single-instance guard (re-launching activates the existing window), optional **Launch on Windows Startup** & **Start Minimized to Tray** (zero window flash—only the Desktop Overlay appears), 4-language UI (**English / 简体中文 / 繁體中文 / 日本語**), `85%–180%` Edit Mode zoom, and version indicator in Settings.

---

## Player Setup (Enable Windows SMTC)

| Player | How to Enable SMTC |
| :--- | :--- |
| **NetEase Cloud Music** | Settings → General / Playback → Enable **System Media Controls (SMTC)** |
| **QQ Music** | Settings → General → Enable **System Media Transport Controls (SMTC)** and restart |
| **Apple Music (Windows)** | Native Windows SMTC supported out of the box (cross-region titles auto-resolve) |
| **Other Players** | Spotify, Foobar2000 (with SMTC component), MusicBee, YesPlayMusic, etc. work automatically in **Auto** mode |

---

## Known Limitations

- **NetEase playback position** Some Windows versions omit the end time or fail to report seeks. LrcStudio uses matching lyric metadata for missing duration and a local clock between updates. Lyrics can drift after an unreported seek.
- **Artwork** SMTC images retain their native resolution (16 MiB per image). Below 800 px on the short edge for QQ Music or 1600 px for NetEase, LrcStudio looks for a larger image. QQ Music tries 800×800, the unsized URL, 500×500 and the saved thumbnail using the same artwork ID. NetEase tries the original, then 1600, 1080, 800 and the thumbnail. Only a larger decoded short edge qualifies. If the preferred catalog has no match, the other catalog is checked. Artwork search runs even without lyrics. If the album is missing, the app searches by title and artist and compares the SMTC thumbnail. When pixels are unavailable, a unique cover must match the title, lead artist and recording version.
- **Optional NetEase tools** [InfLink-rs](https://github.com/apoint123/inflink-rs) can publish album names, covers and progress via SMTC. [netease-smtc-inject](https://github.com/hashirinio-chan/netease-smtc-inject) only improves artwork. Both are independent third-party projects with client version constraints. LrcStudio does not install or load them.

---

## Shortcuts

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | Global *(optional)* | Toggle desktop overlay click-through lock *(disabled by default; enable in Settings)* |
| `Esc` | Viewing Mode | Return to Edit Mode |
| `Ctrl + Wheel` | Viewing Mode | Scale Viewing Mode main lyrics (`70%–160%`) |
| `Ctrl + Wheel` / `Ctrl + ±` | Edit Mode | Zoom Edit Mode UI (`85%–180%`) |
| `Ctrl + 0` | Edit Mode | Reset Edit Mode UI zoom to `100%` |
| System Tray Menu | Global | Show main window, toggle overlay, toggle lock, open lyrics folder, quit |

---

## Download & Installation

Choose either package from [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) (both are MSVC statically linked; Windows 10/11 includes WebView2 out of the box):

- **Windows Installer (Recommended)**: Download **`LrcStudio-windows-x64-setup.exe`** (NSIS installer supporting both current-user install without UAC and all-users install with UAC, plus seamless upgrades).
- **Portable ZIP**: Download **`LrcStudio-windows-x64-portable.zip`**, extract to any folder (e.g., `D:\Apps\LrcStudio\`), and double-click **`lrc-studio.exe`**.

**Data Directory**: When launched from a writable folder (portable ZIP or per-user install), lyrics and settings are stored portably in `data\` beside `lrc-studio.exe`. When installed for all users under `Program Files`, data is automatically stored in `%LOCALAPPDATA%\LrcStudio\data` (the lyrics directory can also be changed anytime in Settings).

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

Output binary: `src-tauri\target\release\lrc-studio.exe` (and NSIS installer under `src-tauri\target\release\bundle\nsis\`).
*(Note: if building with `x86_64-pc-windows-gnu`, copy `src-tauri\target\release\WebView2Loader.dll` alongside `lrc-studio.exe`. MSVC builds and GitHub Releases link it statically.)*

---

## Tech Stack

- **Desktop Shell**: [Tauri v2](https://v2.tauri.app/) (`tauri-plugin-single-instance`, `tauri-plugin-dialog`, `tauri-plugin-global-shortcut`, `tauri-plugin-opener`)
- **Backend**: Rust · `tokio` · `reqwest` · `windows` (WinRT SMTC + Registry + working-set trim) · `notify` · `flate2`
- **Japanese NLP**: `lindera` (embedded IPADIC, lazy-loaded & idle-trimmed) · `jmdict-furigana`
- **Frontend**: React 19 · TypeScript · Vite · `lucide-react`

---

## License & Disclaimer

- Licensed under the [MIT License](LICENSE).
- Intended strictly for personal study, desktop lyrics display, and local lyric organization. All third-party lyrics, translations, and cover art remain the property of their respective copyright holders.
- Reminder: This project is primarily **AI-generated** and provided "AS-IS" without warranty of any kind.
