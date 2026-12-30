# LrcStudio

<p align="center">
  <strong>Windows 桌面逐字歌詞 · Apple Music 風格高更新率觀看模式 · 本機 AI 可編輯歌詞工作台</strong>
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-Hans.md">简体中文</a> ·
  <strong>繁體中文</strong> ·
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
> **AI 專案聲明（AI-Authored Project）**
> 本專案是一個 **由 AI 設計並編寫程式碼的專案**，而非人工逐行撰寫。需求規劃、實機測試與驗收由人類維護者完成，絕大部分系統架構、Rust 後端、React 前端與測試案例皆由 AI 產生並迭代。使用或二次開發前建議審閱關鍵程式碼，歡迎提交 Issue 或 PR。

---

## 簡介

**LrcStudio** 是一款採用 **Rust + Tauri v2 + React** 打造的開源 Windows 桌面歌詞應用，透過原生 **Windows SMTC** 連線 **網易雲音樂、QQ 音樂、Apple Music** 等播放器，整合三大核心體驗：

1. **桌面逐字歌詞懸浮條**：無邊框透明置頂、滑鼠穿透、像素級固定分層對齊，支援逐字掃光、離線日語注音、韓語羅馬音與中文翻譯。
2. **Apple Music 風格高更新率觀看模式**：最高 **240fps／不限幀率**、彈簧物理波浪切行、動態流光封面背景與播放器控制。
3. **本機 AI 友善歌詞工作台**：當機安全的 5 位數字純文字目錄、即時熱重載、離線注音／音譯、三檔加密 `.qrc` 匯入，以及雙源高畫質封面搜尋與去重快取。

---

## 核心特色

### 1. 無邊框透明桌面逐字歌詞
- **透明置頂與滑鼠穿透**：無邊框且不佔工作列，可透過系統匣選單、主介面工具列或選用全域快速鍵（`Ctrl + Shift + L`，預設關閉）切換穿透鎖定。
- **像素級固定分層對齊**：為 **假名注音（`<rt>`）**、**主歌詞**、**羅馬音／韓語音譯**、**中文翻譯** 與 **雙行預覽** 保留固定縱向軌道，英文、純假名與漢字句切換不跳動；主歌詞與 `<rt>` 同步逐字掃光。
- **精準停靠與獨立排版**：支援工作列上方置中、螢幕頂部置中或自由拖曳記憶位置；各層皆可獨立設定系統字體、字號、描邊與配色。
- **平滑同步與時間軸校準**：過濾 SMTC 微抖動並於切歌時以 `0:00` 門控攔截殘餘進度；保留 `[offset:ms]` 內建偏移，依播放器（`Apple Music` / `QQ 音樂` / `網易雲`）獨立儲存全域偏移與單曲偏移，設定頁提供一鍵 **「清除全庫手動校準」**。標註為 **無歌詞** 的曲目於桌面歌詞保持完全空白。

### 2. Apple Music 風格高更新率觀看模式
- **彈簧物理與同步掃光**：右上角一鍵切換無邊框橫屏模式，臨界阻尼彈簧波浪滾行、逐字與 `<rt>` 同步掃光、景深模糊（懸停或點擊預覽即清晰）及自然前奏留白。
- **自動隱藏工具列、歌詞開關與大螢幕自適應**：右上角半透明懸浮工具列於未懸停時自動隱去，內建獨立於桌面歌詞的 **注音／音譯／翻譯** 開關及一鍵 **顯示／隱藏歌詞** 按鈕；關閉歌詞或曲目標記為 **無歌詞／純音樂** 時平滑置中呈現封面、曲目資訊與進度條，2K/4K 大螢幕與全螢幕下自動放大封面與排版比例，同時兼顧小視窗緊湊觀感。
- **SMTC 播控與進度跳轉**：支援上一首、播放／暫停、下一首控制；支援跳轉的播放器可點擊進度條或同步歌詞定位，拖曳預覽時間放開跳轉（設定頁提供預設關閉的實驗性「強制進度控制」）。
- **三段流光背景、高更新率與低記憶體駐留**：鎖定原生 `1.0` 縮放，獨立調整 **主歌詞大小（`70%–160%`／`Ctrl + 滾輪`）** 與 **翻譯字號**；支援 **`30 / 60 / 90 / 120 / 240 / 不限`** 幀率上限；提供 **柔和／靈動／律動** 三種流光動效，由 `128×128` 離屏羽化圖層合成至 `256×256` 輕量畫布，搭配無黑閃封面與背景疊化切歌；結合視口圖層釋放，並於最小化至系統匣時自動暫停 WebView2（`TrySuspend`）與回收工作集記憶體。

### 3. 多源歌詞比對、雙源高畫質封面與本機快取
- **嚴格防誤比對**：自動抓取強制驗證藝人身分（杜絕短英文子字串誤判與僅客串錯配）、版本／Remix 一致性與時長門檻（≤ 15 秒，異專輯 ≤ 8 秒），並支援網易雲跨語種別名與 Apple Music 跨區原名反查（如 `Show` → `唱`、`Spinning Globe` → `地球儀`）。
- **彈性搜詞與內嵌預覽**：預設優先 **網易雲音樂**（`YRC` 逐字／`LRC` + 翻譯），可切換優先 **QQ 音樂**（`QRC` 逐字）；手動搜尋額外提供 **LRCLIB** 備援、展開內嵌預覽與品質警示，以及依項勾選覆寫（預設保留既有附屬檔案）。
- **雙源高畫質封面擇優與內容定址快取**：SMTC 封面短邊不足 `1600 px` 時，平行查詢**網易雲與 QQ 音樂**，透過 **RGB 誤差 + 皮爾森空間相關性** 與即時 SMTC 縮圖比對，自動採用實際解析度較高者並儲存至 `data/cache/covers/`；採用圖片位元組 SHA-256 內容定址與 `(專輯名, 縮圖指紋)` 索引，多藝人合輯僅保存 1 份且後續曲目零請求秒讀，設定頁即時顯示快取張數、容量並支援一鍵 **「清除圖片快取」**。
- **封面手動搜尋、重新比對與全視窗放大預覽**：目前封面來源、解析度與比對狀態集中顯示於 **搜尋換源 → 封面搜尋** 頁（移除封面懸停提示），並支援一鍵 **「重新比對」** 重新整理目前專輯快取；支援手動搜尋網易雲與 QQ 音樂封面、背景探測各候選最高解析度、**點擊封面全視窗置中放大檢視高畫質原圖**，以及一鍵 **「使用此封面／取消使用此封面」**（手動選圖具備最高優先權；切換單曲歌詞不影響播放中的封面）。

### 4. 當機安全的本機 AI 工作台、離線注音與 QRC 匯入
- **本機優先與邊播邊修**：已儲存的本機歌詞永遠優先載入；點擊左側曲庫僅於主視窗編輯，不中斷桌面歌詞，`▶` 可獨立切換播放，隨時一鍵返回目前播放曲目，並可於任意分頁標註 **無歌詞／純音樂**。
- **交易安全純文字目錄**：採 5 位順序編號（`data/lyrics/00001/`、`00002/`…）+ `index.json` 總索引 + **`notify` 即時熱監聽**，支援多檔交易日誌恢復（`.lrcstudio-pending.json`）、3 代自動備份（`.bak` / `.bak.1` / `.bak.2`）、附屬檔容錯提示與未儲存草稿持久化：

```text
data/
├── settings.json                # 應用與桌面歌詞設定
├── cache/covers/                # 內容定址高畫質封面快取（index.json + img_<sha256>.*）
└── lyrics/
    ├── index.json               # 歌曲總索引
    ├── custom_readings.toml     # 全域自訂日語漢字讀音詞典
    └── 00001/                   # 5 位數字順序編號目錄（舊 → 新）
        ├── lyric.lrc            # 主歌詞（Enhanced LRC 逐字／標準 LRC）
        ├── trans.lrc            # 純淨逐行翻譯（支援一鍵產生 AI 翻譯範本並複製）
        ├── ruby.lrc             # 日語漢字注音（{漢字|かんじ} 語法）
        ├── roma.lrc             # 日語黑本式／韓語標準羅馬音
        └── meta.json            # 中繼資料、來源、無歌詞標記與偏移
```

- **離線注音與羅馬音**：懶載入 `lindera`（IPADIC，閒置自動卸載）+ `jmdict-furigana` 漢字粒度對齊（嚴格 Unicode 校驗、點擊微調寫入 `custom_readings.toml`、自動排除中文歌）；純 Rust 韓語 Revised Romanization 支援音變規則。
- **三檔加密 `.qrc` 匯入**：支援 `.lrc`、Enhanced LRC、明文 `.qrc` 以及一次多選 **QQ 音樂加密 `.qrc` 三件組**（`_qm` + `_qmRoma` + `_qmts`，`QMC1 + 11B + 3DES + Zlib`），具時間戳記涵蓋率驗證（`0%` 拒絕、`< 80%` 確認）與原子提交。

### 5. Windows 桌面體驗
- **外觀與硬體**：支援淺色、深色（預設）與跟隨系統；設定頁可選擇 **渲染顯示卡**（自動高效能／指定顯示卡／系統預設，重啟生效）；窄視窗工具列自動切換圖示模式；編輯模式支援 `85%–180%` 縮放。
- **系統整合**：單一執行個體偵測、選用 **開機自動啟動** 與 **啟動時最小化至系統匣**（僅顯示桌面歌詞、零閃爍），內建四語介面（**繁體中文 / 简体中文 / 日本語 / English**）。

---

## 播放器設定（開啟 Windows SMTC）

| 播放器 | 開啟方式 |
| :--- | :--- |
| **網易雲音樂** | 設定 → 一般／播放設定 → 開啟「系統媒體控制 (SMTC)」 |
| **QQ 音樂** | 設定 → 一般設定 → 勾選「開啟系統媒體傳輸控制 (SMTC)」並重啟 |
| **Apple Music (Windows)** | 原生支援 Windows SMTC，無須額外設定（跨區英文／音譯標題自動反查原名） |
| **其他播放器** | Spotify、Foobar2000（搭配 SMTC 外掛）、MusicBee、YesPlayMusic 等於「自動辨識」模式即可直接連線 |

---

## 常用快速鍵

| 快速鍵 | 作用範圍 | 功能 |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | 全域 *（選用）* | 鎖定／解鎖桌面歌詞滑鼠穿透 *（預設關閉，可於設定頁開啟）* |
| `Esc` | 觀看模式／封面放大 | 返回編輯模式／關閉封面預覽 |
| `Ctrl + 滾輪` | 觀看模式 | 調整觀看模式主歌詞大小（`70%–160%`） |
| `Ctrl + 滾輪` / `Ctrl + ±` | 編輯模式 | 縮放編輯介面（`85%–180%`） |
| `Ctrl + 0` | 編輯模式 | 重設編輯介面縮放為 `100%` |
| 系統匣右鍵選單 | 全域 | 顯示主視窗、顯隱桌面歌詞、切換穿透鎖定、開啟歌詞目錄、結束程式 |

---

## 下載與安裝

前往 [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) 選擇任一版本（皆為 MSVC 靜態編譯，Windows 10/11 內建 WebView2）：

- **Windows 安裝程式（推薦）**：**`LrcStudio-windows-x64-setup.exe`** — NSIS 安裝器，支援目前使用者免 UAC 或所有使用者安裝，方便後續升級。
- **可攜免安裝版**：**`LrcStudio-windows-x64-portable.zip`** — 解壓至任意資料夾（如 `D:\Apps\LrcStudio\`）後直接執行 **`lrc-studio.exe`**。

**資料目錄說明**：於可攜或目前使用者可寫目錄執行時，資料預設存於同層 `data\`；安裝於 `Program Files` 等唯讀目錄時自動存入 `%LOCALAPPDATA%\LrcStudio\data`（歌詞目錄可隨時於設定頁變更）。

---

## 從原始碼建置

### 環境需求
- **作業系統**：Windows 10 / 11（64 位元）
- **Node.js**：v20+（相容 v18+）
- **Rust**：Stable 工具鏈（1.80+）
- **C/C++ 工具鏈**：推薦 Visual Studio Build Tools（「使用 C++ 的桌面開發」）搭配 `x86_64-pc-windows-msvc`，或使用 `x86_64-pc-windows-gnu` 搭配 C 編譯器／Zig。

```powershell
# 安裝前端相依套件
npm install

# 開發模式啟動
.\scripts\dev.ps1

# 建置獨立 Release 執行檔（內嵌前端 dist/）
.\scripts\build.ps1

# 或封裝 Windows NSIS 安裝程式
npm run tauri -- build --bundles nsis
```

產出位於 `src-tauri\target\release\lrc-studio.exe`（NSIS 安裝檔位於 `src-tauri\target\release\bundle\nsis\`）。
*（使用 `x86_64-pc-windows-gnu` 編譯時須一併複製 `WebView2Loader.dll`；MSVC 與 GitHub Releases 版本已靜態連結。）*

---

## 已知限制與說明

- **網易雲播放進度**：部分 Windows 版本未回報曲目總時長或拖曳後的進度；程式會以相符歌詞補足時長並以本機時鐘推算，但未回報的跳轉仍可能導致錯位。
- **封面與快取限制**：SMTC 縮圖保留原生尺寸（每張上限 16 MiB）；短邊不足 `1600 px` 時同時查詢網易雲與 QQ 音樂，以像素與空間相關性比對並在雙源間擇高解析度（網易雲原圖 / 1600 / 1080 / 800 對比 QQ `T002M000` 原圖 / 1200 / 800 / 500 / 300），快取至 `data/cache/covers/`（單檔上限 8 MiB）。無可用 SMTC 縮圖時嚴格依專輯／主唱／版本中繼資料唯一相符。
- **QQ 音樂僅用戶端曲目**：QQ 音樂桌面端搜尋介面於未登入狀態下會觸發部分伺服器端過濾；LrcStudio 結合公開 smartbox 與網易雲跨源補全，僅用戶端可見的歌詞仍可直接透過本機 `.qrc` 匯入。
- **網易雲第三方 SMTC 輔助工具**：獨立第三方專案如 [InfLink-rs](https://github.com/apoint123/inflink-rs)（專輯／封面／進度）與 [netease-smtc-inject](https://github.com/hashirinio-chan/netease-smtc-inject)（封面）可視用戶端版本增強 SMTC 資訊；LrcStudio 不會安裝或載入它們。

---

## 技術棧

- **桌面框架**：[Tauri v2](https://v2.tauri.app/)（`single-instance` / `dialog` / `global-shortcut` / `opener`）
- **後端**：Rust · `tokio` · `reqwest` · `windows`（WinRT SMTC、登錄檔、DXGI 顯示卡、工作集回收）· `notify` · `flate2`
- **離線分詞**：`lindera`（內嵌 IPADIC，懶載入 + 閒置釋放）· `jmdict-furigana`
- **前端**：React 19 · TypeScript · Vite · `lucide-react`

---

## 授權與免責聲明

- 本專案採用 [MIT License](LICENSE) 授權。
- 僅供個人學習、桌面歌詞顯示與本機歌詞整理之用；第三方歌詞、翻譯與專輯封面著作權歸原權利人及對應平台所有。
- 再次提醒：本專案主要由 **AI 產生**，依「現狀（AS-IS）」提供，不附帶任何明示或默示保證。
