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

### 1. 多播放器支援、SMTC 平滑與分播放器獨立全域延遲
- **廣泛相容主流播放器**：原生透過 Windows WinRT SMTC (`windows` crate) 讀取曲目、專輯、封面與播放進度；「自動辨識」模式會優先監聽音樂播放器，亦可手動鎖定 **QQ 音樂**、**網易雲音樂** 或 **Apple Music**。
- **Apple Music 跨區歌名自動反查**：自動將海外區英文翻譯或羅馬音歌名（例如 `Show` → `唱`、`Spinning Globe` → `地球儀`）反查還原為原曲名稱並精準比對歌詞。
- **120fps 時鐘平滑與切歌 `0:00` 門控**：切歌瞬間自動攔截上一首殘留的尾段進度，歸零後再走詞不閃現末行歌詞；支援依播放器（`Apple Music` / `QQ 音樂` / `網易雲`）獨立儲存全域延遲與單曲偏移，搭配 400ms 防連點防抖提交。

### 2. 多源歌詞比對、展開預覽與本機加密 QRC 自動解密
- **本機歌詞庫永遠優先，編輯與播放解耦**：優先載入本機已儲存檔案，點擊左側列表僅於主視窗檢視／編輯而不打斷桌面歌詞播放，可透過 `▶` 切換播放或一鍵定位目前播放歌曲。
- **可自訂優先來源與內嵌預覽**：
  - 預設優先使用 **網易雲音樂**（YRC 逐字／LRC 與優質翻譯），可一鍵切換為 **QQ 音樂**（純 Rust QRC 解密器並自動清洗殘餘 `(ms,dur)` 標籤碎片）；
  - 手動搜尋支援 **LRCLIB** 備援、**展開內嵌歌詞預覽與品質徽章**，並可直接匯入 `.lrc`、Enhanced LRC、明文 `.qrc` 與 **QQ 音樂本機加密 `.qrc`（`_qm.qrc`）自動解密**（`QMC1 + 11B + 3DES + Zlib`）。
- **嚴格防錯詞與異常歌詞過濾**：依「歌手優先 → 曲長校驗 → 專輯加權」評分，自動略過 `Various Artists`／`群星` 並攔截網易雲 JSON 中繼資料、全 `00:00` 無時間軸純文字及僅含詞曲名單的偽歌詞。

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
    ├── roma.lrc                 # 日語黑本式／韓語標準羅馬音（支援自動連動更新）
    └── meta.json                # 曲目資訊、來源與單曲偏移
```

### 4. 防錯標字元的離線日語注音與韓語羅馬音引擎
- **日語漢字注音**：內建離線 `lindera`（IPADIC）+ `jmdict-furigana` 漢字粒度對應 + 送假名剝離，預設尊重來源自帶讀音，且嚴格辨識中文歌絕不誤標日語注音或羅馬音。
- **韓語羅馬音引擎**：純 Rust 實作標準 Revised Romanization（支援連音、鼻音化、流音化、顎音化與送氣音化規則），僅產生清爽底部羅馬音行（`roma.lrc`）。
- **Unicode 逐字嚴格校驗 + 點擊微調**：載入 `ruby.lrc` 時逐字元比對防錯位，失配自動攔截並支援單行一鍵修復；點擊任意漢字詞即可自訂讀音並加入 `custom_readings.toml`。

### 5. 120fps Apple Music 風格觀看模式、透明桌面歌詞與多語言介面
- **120fps 沉浸式觀看模式**：頂欄一鍵切換，動態模糊封面背景 + 彈簧波浪切行 + 景深模糊（懸停去模糊）+ 注音同步掃光；右上角收縮為 `<` / `×` 兩顆按鈕，獨立原生 `1.0` 縮放，主歌詞（`詞- / 詞+` 與 `Ctrl + 滾輪`）及翻譯字號皆獨立調節，與編輯頁和桌面歌詞互不干擾。
- **無邊框滑鼠穿透桌面歌詞**：透明置頂、不佔工作列，支援固定於工作列上方、螢幕中上方或自由拖曳記憶位置；各層皆可獨立選擇本機字體與字號。
- **完整四語支援**：自動跟隨系統語言，隨時可於 **繁體中文 / 简体中文 / 日本語 / English** 間自由切換。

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
