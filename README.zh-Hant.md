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
1. **無邊框透明桌面逐字歌詞**：滑鼠穿透、逐字卡拉 OK 掃光、離線日語漢字注音、韓語羅馬音與中文翻譯；
2. **Apple Music 風格高更新率觀看模式**：最高支援 **240fps／不限幀率**、彈簧波浪切行、動態封面流光背景與景深模糊；
3. **本機 AI 友善可編輯工作台**：5 位數字編號純文字多檔儲存與熱重載，支援邊播邊修、點改注音與一鍵匯出 AI 翻譯範本。

---

## 核心特色

### 1. 無邊框透明桌面逐字歌詞（核心體驗）
- **透明置頂與全域穿透**：不佔工作列，支援 `Ctrl + Shift + L` 全域切換滑鼠穿透鎖定，遊戲、追劇或辦公時清爽懸浮不搶焦點。
- **逐字掃光與多層資訊顯示**：主歌詞與 `<rt>` 假名同步掃光，可自由開關 **假名注音**、**羅馬音／韓語音譯**、**中文翻譯** 與 **雙行下一句預覽**。
- **精準停靠與獨立排版**：支援固定於**工作列上方置中**、螢幕中上方或自由拖曳記憶位置；各層皆可獨立選擇本機系統字體、字號、描邊與配色。
- **平滑同步與分播放器獨立延遲**：過濾 SMTC 微小抖動並於切歌時以 `0:00` 門控防止閃現上一首末行；支援依播放器（`Apple Music` / `QQ 音樂` / `網易雲`）獨立儲存全域延遲與單曲偏移（400ms 防連點防抖）。

### 2. Apple Music 風格高更新率沉浸觀看模式
- **彈簧物理切行與注音同步掃光**：右上角小圖示一鍵切換無邊框橫向觀看模式，臨界阻尼彈簧波浪滾動、逐字與 `<rt>` 注音同步掃光及景深模糊（懸停或點擊即時清晰預覽）。
- **自然前奏過渡**：前奏期間焦點中央留白，第一句於下方暗態預告，到點平滑上滑並點亮。
- **無邊框介面與懸浮收縮工具列**：隱藏系統原生標題列（頂部可直接拖曳、雙擊最大化／還原，按 `Esc` 返回編輯模式）；觀看與編輯模式右上角皆配有 `<` 懸浮毛玻璃收合工具抽屜。
- **獨立縮放、可調幀率上限與低資源佔用**：觀看模式鎖定原生 `1.0` 清晰縮放，獨立調整 **主歌詞大小（`70%–160%`／`Ctrl + 滾輪`）** 與 **觀看模式翻譯字號**；內建 **`30 / 60 / 90 / 120 / 240 / 不限`** 幀率上限、`128×128` 離屏預烘焙模糊畫布與視口 GPU 圖層動態釋放。

### 3. 本機 AI 友善可編輯工作台與離線注音／羅馬音引擎
- **本機優先、邊播邊修解耦**：點擊左側列表僅於主視窗編輯，不中斷桌面歌詞播放，可透過 `▶` 切換播放或一鍵定位目前播放歌曲。
- **5 位數字編號純文字儲存與熱重載**：依由舊到新編號（`data/lyrics/00001/`、`00002/`…）搭配 `data/lyrics/index.json` 總表與 **`notify` 檔案熱監聽**，外部編輯器或 AI 修改存檔後瞬間生效：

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

- **離線日語注音與韓語羅馬音**：按需懶載入 `lindera`（IPADIC）+ `jmdict-furigana`（Unicode 逐字校驗防錯位、點擊漢字詞微調並寫入 `custom_readings.toml`、嚴格辨識中文歌絕不誤標）；純 Rust 韓語 Revised Romanization 支援連音／鼻音化／腭化等音變規則。

### 4. 多播放器 SMTC、多源比對與本機加密 QRC 自動解密
- **多播放器相容與 Apple Music 跨區歌名反查**：「自動辨識」優先監聽音樂播放器，並自動將海外區英文／羅馬音歌名（如 `Show` → `唱`、`Spinning Globe` → `地球儀`）反查還原為原曲名。
- **多源切換、展開預覽與加密 `.qrc` 匯入**：預設優先 **網易雲音樂**，可一鍵切換 **QQ 音樂**（純 Rust QRC 解密與殘餘 `(ms,dur)` 清洗）；手動搜尋支援 **LRCLIB** 備援、**展開內嵌預覽**，並直接支援 **QQ 音樂本機加密 `.qrc`（`_qm.qrc`）自動解密**；自動過濾 `Various Artists`／`群星`、JSON 中繼資料、全 `00:00` 與純詞曲名單。
- **四語介面**：自動跟隨系統語言切換 **繁體中文 / 简体中文 / 日本語 / English**。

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
| `Esc` | 觀看模式 | 返回編輯模式 |
| `Ctrl + 滾輪` | 觀看模式 | 調整觀看模式主歌詞大小（`70%–160%`） |
| `Ctrl + 滾輪` / `Ctrl + ±` | 編輯模式 | 縮放編輯介面（`85%–180%`） |
| `Ctrl + 0` | 編輯模式 | 重設編輯介面縮放為 `100%` |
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
