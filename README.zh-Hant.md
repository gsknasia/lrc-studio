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
> 本專案是一個 **由 AI 設計並編寫程式碼的專案**，而非人工逐行撰寫。需求規劃、實機測試與功能驗收由人類維護者完成，絕大部分系統架構、Rust 後端邏輯、前端介面與測試案例皆由 AI 產生與迭代。使用或二次開發前建議自行審閱關鍵程式碼，歡迎提交 Issue 或 PR 共同改進。

---

## 簡介

**LrcStudio** 是一款採用 **Rust + Tauri v2 + React** 打造的 Windows 開源桌面歌詞工具，透過 Windows 原生 **SMTC** 連線 **網易雲音樂、QQ 音樂、Apple Music** 等主流播放器，聚焦三大核心體驗：
1. **無邊框透明桌面逐字歌詞**：像素級固定分層對齊、滑鼠穿透、逐字卡拉 OK 掃光、離線日語漢字注音、韓語羅馬音與中文翻譯；
2. **Apple Music 風格高更新率觀看模式**：最高支援 **240fps／不限幀率**、彈簧波浪切行、動態封面流光背景、獨立顯示開關與純音樂置中舞台；
3. **當機安全的本機 AI 友善工作台**：5 位數字編號純文字多檔儲存、交易日誌恢復與熱重載，支援邊播邊修、無歌詞標註、點改注音與一鍵匯出 AI 翻譯範本。

---

## 核心特色

### 1. 無邊框透明桌面逐字歌詞（核心體驗）
- **透明置頂與滑鼠穿透**：無邊框、不佔工作列，可透過系統匣、主介面工具列或選用全域快速鍵（`Ctrl + Shift + L`，**預設關閉**，可於設定頁依需求開啟）切換穿透鎖定。
- **像素級固定分層對齊與逐字掃光**：為 **假名注音（`<rt>`）**、**主歌詞**、**羅馬音／韓語音譯**、**中文翻譯** 與 **雙行下一句預覽** 保留固定縱向軌道——整首歌含注音時持續保留注音槽位，英文、純假名與漢字句切換不跳動；主歌詞與 `<rt>` 假名同步掃光。
- **精準停靠與獨立排版**：支援固定於**工作列上方置中**、**螢幕頂部置中**或自由拖曳記憶位置；各層皆可獨立選擇本機系統字體、字號、描邊與配色。
- **無歌詞／純音樂靜默模式**：標註為無歌詞的曲目於桌面歌詞保持完全空白不打擾。
- **平滑同步、保留內建偏移與全庫校準重設**：過濾 SMTC 微小抖動並於切歌時以 `0:00` 門控防止閃現上一首末行；自動保留線上抓取、本機匯入與手動編輯的 `[offset:ms]` 標籤；支援依播放器（`Apple Music` / `QQ 音樂` / `網易雲`）獨立儲存全域延遲與單曲偏移，並提供設定頁一鍵 **「清除全庫手動校準」**（還原為檔案內建偏移或 `0 ms`，不更動播放器全域偏移）。

### 2. Apple Music 風格高更新率沉浸觀看模式
- **彈簧物理切行與注音同步掃光**：右上角圖示一鍵切換無邊框橫向觀看模式，臨界阻尼彈簧波浪滾動、逐字與 `<rt>` 注音同步掃光及景深模糊（懸停或點擊即時清晰預覽）。
- **獨立顯示開關與無歌詞置中舞台**：觀看模式具備完全獨立的 **注音／音譯／翻譯** 顯示開關（與桌面歌詞解耦）；曲目標註為 **無歌詞／純音樂** 時，自動隱藏歌詞流並將專輯封面、曲目資訊與播放進度水平置中呈現。
- **自然前奏與極簡懸浮工具列**：前奏期間焦點中央留白，第一句於下方暗態預告；隱藏系統原生標題列（頂部可拖曳、雙擊最大化，按 `Esc` 返回編輯模式），配有 `<` 懸浮毛玻璃收合工具抽屜。
- **獨立縮放、幀率上限與低記憶體駐留**：觀看模式鎖定原生 `1.0` 縮放，獨立調整 **主歌詞大小（`70%–160%`／`Ctrl + 滾輪`）** 與 **翻譯字號**；內建 **`30 / 60 / 90 / 120 / 240 / 不限`** 幀率上限、`128×128` 離屏預烘焙模糊、視口 GPU 圖層動態釋放，並於隱藏至系統匣時自動暫停 WebView2（`TrySuspend`）與回收工作集記憶體。

### 3. 當機安全的本機 AI 友善工作台與離線注音／羅馬音引擎
- **本機優先、邊播邊修與隨時返回**：點擊左側列表僅於主視窗編輯，不中斷桌面歌詞；右側 `▶` 可獨立切換播放，無論目前播放曲目有無歌詞，皆可隨時點擊左上角 **正在播放卡片**、側欄定位按鈕或頂部橫幅返回。
- **隨處一鍵標註無歌詞**：可於「歌詞注音」頁、無歌詞空狀態或「檔案匯入」頁直接標記為 **無歌詞／純音樂**（無須先有本機目錄，後端自動建檔）。
- **5 位數字編號純文字儲存、交易恢復與草稿保存**：依由舊到新編號（`data/lyrics/00001/`、`00002/`…）搭配 `data/lyrics/index.json` 總表與 **`notify` 檔案熱監聽**；多檔寫入具備交易日誌（`.lrcstudio-pending.json` 恢復且不覆寫外部修改）、3 代自動備份（`.bak` / `.bak.1` / `.bak.2`）、附屬檔損壞警示及編輯草稿持久化：

```text
data/lyrics/
├── index.json                   # 歌曲總索引（編號 → 歌名、歌手、專輯、歌詞類型與伴隨檔案狀態）
├── custom_readings.toml         # 全域自訂日語漢字讀音詞典
└── 00001/                       # 依由舊到新遞增的 5 位數字歌曲編號
    ├── lyric.lrc                # 主歌詞（Enhanced LRC 逐字時間軸／標準 LRC）
    ├── trans.lrc                # 純淨逐行翻譯（一鍵產生 AI 翻譯範本並自動複製剪貼簿）
    ├── ruby.lrc                 # 日語漢字注音（易讀易改的 {漢字|かんじ} 格式）
    ├── roma.lrc                 # 日語黑本式／韓語標準羅馬音（支援自動連動更新）
    └── meta.json                # 曲目資訊、來源、無歌詞標註與單曲偏移
```

- **離線日語注音與韓語羅馬音**：按需懶載入 `lindera`（IPADIC，閒置自動卸載省記憶體）+ `jmdict-furigana`（Unicode 逐字校驗、點擊微調並寫入 `custom_readings.toml`、嚴格辨識中文歌絕不誤標）；純 Rust 韓語 Revised Romanization 支援連音／鼻音化／腭化等音變規則。

### 4. 嚴格防誤配、三檔加密 QRC 匯入與 Windows 整合
- **嚴格防誤比對機制**：自動抓取強制驗證真實歌手身分（杜絕短英文歌手子字串誤判、僅客串命中或異歌手套用至純音樂）、版本／Remix 一致性與時長門檻（誤差 ≤ 15 秒，異專輯 ≤ 8 秒），並相容網易雲跨語種別名與 Apple Music 跨區歌名反查（如 `Show` → `唱`、`Spinning Globe` → `地球儀`）。
- **多源切換、展開預覽與三檔加密 `.qrc` 匯入**：
  - 預設優先 **網易雲音樂**，可一鍵切換 **QQ 音樂**（純 Rust QRC 解密與殘餘 `(ms,dur)` 清洗），手動搜尋支援 **LRCLIB** 備援與**展開內嵌預覽**；
  - 保留 SMTC 封面原始解析度。短邊不足 600 像素或缺少封面時，QQ 音樂和網易雲音樂各自從本平台尋找同專輯高解析度封面，Apple Music 跟隨首選歌詞來源。
  - 手動搜尋預設保留既有的翻譯、羅馬字和注音。可分別勾選要覆寫的檔案，僅在對應項目有新內容時覆寫。
  - 支援 `.lrc` / Enhanced LRC / 明文 `.qrc` 以及一次多選 **QQ 音樂三件組加密 `.qrc`（`_qm` 原文 + `_qmRoma` 羅馬字 + `_qmts` 翻譯）** 自動分類解密（`QMC1 + 11B + 3DES + Zlib`），匯入時自動驗證時間戳記符合率（`0%` 拒絕、`<80%` 確認）並原子提交。
- **桌面日常整合**：單一執行個體偵測、選用 **開機自動啟動** 與 **啟動時最小化至系統匣（僅顯示桌面歌詞、零閃爍）**、四語介面（**繁體中文 / 简体中文 / 日本語 / English**）、`85%–180%` 編輯介面縮放及設定頁左下角版本號。

---

## 播放器設定（開啟 Windows SMTC）

| 播放器 | 開啟方式 |
| :--- | :--- |
| **網易雲音樂** | 設定 → 一般／播放設定 → 開啟「系統媒體控制 (SMTC)」 |
| **QQ 音樂** | 設定 → 一般設定 → 勾選「開啟系統媒體傳輸控制 (SMTC)」並重啟 |
| **Apple Music (Windows)** | 預設原生支援 Windows SMTC，無須額外設定（跨區英文／音譯歌名將自動反查原名） |
| **其他播放器** | Spotify、Foobar2000（搭配 SMTC 外掛）、MusicBee、YesPlayMusic 等於「自動辨識」模式即可直接連線 |

---

## 常用快速鍵

| 快速鍵 | 作用範圍 | 功能 |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | 全域 *（選用）* | 鎖定／解鎖桌面歌詞滑鼠穿透 *（預設關閉，可於設定頁開啟）* |
| `Esc` | 觀看模式 | 返回編輯模式 |
| `Ctrl + 滾輪` | 觀看模式 | 調整觀看模式主歌詞大小（`70%–160%`） |
| `Ctrl + 滾輪` / `Ctrl + ±` | 編輯模式 | 縮放編輯介面（`85%–180%`） |
| `Ctrl + 0` | 編輯模式 | 重設編輯介面縮放為 `100%` |
| 系統匣右鍵選單 | 全域 | 顯示主視窗、顯隱桌面歌詞、切換穿透鎖定、開啟歌詞目錄、結束程式 |

---

## 下載與安裝

前往 [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) 選擇任一版本（皆為 MSVC 靜態編譯，Windows 10/11 已內建 WebView2）：

- **Windows 安裝程式（推薦）**：下載 **`LrcStudio-windows-x64-setup.exe`**（NSIS 安裝器，可選擇僅目前使用者免 UAC 安裝或所有使用者 UAC 安裝，方便後續升級）。
- **可攜免安裝版**：下載 **`LrcStudio-windows-x64-portable.zip`**，解壓至任意資料夾（例如 `D:\Apps\LrcStudio\`）後雙擊 **`lrc-studio.exe`** 即可使用。

**資料目錄說明**：於可攜或目前使用者可寫目錄執行時，歌詞與設定預設存於執行檔同層的 `data\`；若安裝於 `Program Files` 等唯讀目錄，則自動存於 `%LOCALAPPDATA%\LrcStudio\data`（亦可於設定頁自訂歌詞目錄）。

---

## 從原始碼建置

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

產出路徑：`src-tauri\target\release\lrc-studio.exe`（NSIS 安裝檔位於 `src-tauri\target\release\bundle\nsis\`）。
*（註：若使用 `x86_64-pc-windows-gnu` 工具鏈編譯，請一併複製同目錄下的 `WebView2Loader.dll`；MSVC 與 GitHub Releases 版本已靜態連結。）*

---

## 授權與免責聲明

- 本專案採用 [MIT License](LICENSE) 授權。
- 僅供個人學習、桌面歌詞顯示與本機歌詞整理之用；第三方歌詞、翻譯與專輯封面之著作權歸原權利人及對應平台所有。
- 再次提醒：本專案主要由 **AI 產生**，依「現狀（AS-IS）」提供，不附帶任何明示或默示保證。
