# LrcStudio

<p align="center">
  <strong>輕量級 Windows 桌面逐字歌詞、日語漢字注音與本機 AI 歌詞工作台</strong>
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

**LrcStudio** 是一款專為 Windows 平台打造的開源桌面歌詞與本機歌詞管理工具，採用 **Rust + Tauri v2 + React** 開發。它透過 Windows 原生 **SMTC（系統媒體傳輸控制）** 即時擷取 **網易雲音樂、QQ 音樂、Apple Music** 等主流播放器的曲目與進度，優先取得高品質歌詞與翻譯並儲存為乾淨的本機純文字檔案，同時內建離線日語漢字注音（Furigana）與羅馬音產生引擎，兼顧日常聽歌展示與交由 AI 翻譯、精修的工作流程。

---

## 核心特色

### 1. 多播放器支援與 60fps 高精度進度插值
- **廣泛相容主流播放器**：原生透過 Windows WinRT SMTC (`windows` crate) 讀取曲目、專輯、封面與播放進度；「自動辨識」模式會優先監聽音樂播放器，避免被瀏覽器影片搶佔，亦可手動鎖定 **QQ 音樂**、**網易雲音樂** 或 **Apple Music**。
- **Apple Music 跨區歌名自動反查**：針對非原曲地區 Apple Music 將日文或外語歌名顯示為英文翻譯或羅馬音音譯的情況（例如 `Show` → `唱`、`Spinning Globe` → `地球儀`、`Gurenge` → `紅蓮華`），自動結合曲長反查原曲名稱並精準比對歌詞。
- **60fps 滑順掃光**：結合 SMTC 時間軸硬校準與本機單調時鐘插值，並支援全域與單曲毫秒級時間軸微調。

### 2. 多源歌詞比對（預設網易雲優先、優先有翻譯、嚴格防錯詞）
- **本機歌詞庫永遠優先**：優先載入本機已儲存檔案，絕不靜默覆蓋你或 AI 修改過的內容。
- **可自訂優先歌詞來源**：
  - 預設優先使用 **網易雲音樂**（YRC 逐字／LRC 與優質翻譯），可在設定中一鍵切換為 **QQ 音樂**（內建純 Rust QRC 逐字解密器）優先；
  - 優先挑選帶翻譯版本，並支援時間軸對齊時的跨源翻譯合併；
  - 手動搜尋亦支援 **LRCLIB** 備援，並可直接貼上或匯入 `.lrc`、Enhanced LRC 與明文 `.qrc`。
- **嚴格防錯詞與無時間軸過濾**：依「歌手優先 → 曲長校驗 → 專輯加權」評分，自動略過 `Various Artists`／`群星` 等合輯佔位詞並攔截無時間軸偽 LRC。

### 3. AI 友善的本機多檔儲存與熱重載
每首歌曲皆以純文字儲存於依由舊到新排序的 5 位純數字資料夾（`data/lyrics/00001/`、`00002/`…，超過 `99999` 自動擴展），並以根目錄總表 `data/lyrics/index.json` 記錄曲目中繼資料，方便直接讓 AI 依序號追蹤與批次校對；同時支援 **`notify` 檔案熱監聽**（外部編輯器或 AI 修改存檔後立即生效）：

```text
data/lyrics/
├── index.json                   # 歌曲總索引（編號 → 歌名、歌手、專輯、歌詞類型與伴隨檔案狀態）
├── custom_readings.toml         # 全域自訂日語漢字讀音詞典
└── 00001/                       # 依由舊到新遞增的 5 位數字歌曲編號
    ├── lyric.lrc                # 主歌詞（Enhanced LRC 逐字時間軸／標準 LRC）
    ├── trans.lrc                # 純淨逐行翻譯（一鍵產生 AI 翻譯範本並自動複製剪貼簿）
    ├── ruby.lrc                 # 日語漢字注音（易讀易改的 {漢字|かんじ} 格式）
    ├── roma.lrc                 # 音譯／羅馬音（重新注音時自動連動更新）
    └── meta.json                # 曲目資訊、來源與單曲偏移
```

### 4. 防錯標字元的離線日語漢字注音引擎
- 內建離線 `lindera`（IPADIC）形態學斷詞 + `jmdict-furigana` 漢字粒度對應 + 送假名剝離演算法，不把送假名包進注音，亦不誤標純中文歌曲。
- **Unicode 逐字嚴格校驗**：載入 `ruby.lrc` 時還原純文字並與 `lyric.lrc` 逐字元比對，若發現原文遭誤刪改絕不錯位標註，而是即時攔截告警並支援單行一鍵修復。
- **視覺化點擊微調 + 全域詞典**：主介面點擊任意漢字詞即可修改讀音，並可同步加入 `custom_readings.toml`（適合 J-Pop／ACG 常見特殊讀法，如 `{宇宙|そら}`、`{運命|さだめ}`）。

### 5. 高度自訂的透明桌面歌詞與多語言介面
- 無邊框全透明、永遠置頂、不佔工作列，支援滑鼠穿透與逐字卡拉 OK 掃光；支援**固定於螢幕中下方（工作列上方）**、螢幕中上方或自由拖曳記憶位置。
- 主歌詞、漢字注音、翻譯、羅馬音與預覽行皆可**獨立選擇本機字體與字號**；主視窗支援 `85%–180%` 原生縮放、自訂字體，以及 **關閉主面板時最小化至系統匣／結束程式** 選項。
- **完整多語言支援**：預設跟隨系統語言自動切換，隨時可於 **繁體中文 / 简体中文 / 日本語 / English** 間自由切換。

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
| `Ctrl + Shift + L` | 全域 | 鎖定／解鎖桌面歌詞滑鼠穿透 |
| `Ctrl + 滾輪` / `Ctrl + ±` | 主視窗 | 縮放主介面（`85%–180%`） |
| `Ctrl + 0` | 主視窗 | 重設主介面縮放為 `100%` |
| 系統匣右鍵選單 | 全域 | 顯示主視窗、顯隱桌面歌詞、切換穿透鎖定、開啟歌詞目錄、結束程式 |

---

## 下載與可攜使用

1. 前往 [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) 下載 **`LrcStudio-windows-x64-portable.zip`**（MSVC 靜態編譯單一執行檔，免外置 DLL）。
2. 解壓至任意資料夾（例如 `D:\Apps\LrcStudio\`），直接雙擊 **`lrc-studio.exe`** 即可使用（Windows 10/11 已內建 WebView2）。
3. 所有歌詞、設定與自訂詞典皆可攜儲存於執行檔同層的 `data\` 資料夾中。

---

## 從原始碼建置

```powershell
# 安裝前端相依套件
npm install

# 開發模式啟動
.\scripts\dev.ps1

# 建置獨立 Release 執行檔（內嵌前端 dist/）
.\scripts\build.ps1
```

產出路徑：`src-tauri\target\release\lrc-studio.exe`
*（註：若使用 `x86_64-pc-windows-gnu` 工具鏈編譯，請一併複製同目錄下的 `WebView2Loader.dll`；MSVC 與 GitHub Releases 版本已靜態連結。）*

---

## 授權與免責聲明

- 本專案採用 [MIT License](LICENSE) 授權。
- 僅供個人學習、桌面歌詞顯示與本機歌詞整理之用；第三方歌詞、翻譯與專輯封面之著作權歸原權利人及對應平台所有。
- 再次提醒：本專案主要由 **AI 產生**，依「現狀（AS-IS）」提供，不附帶任何明示或默示保證。
