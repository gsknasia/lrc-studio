# LrcStudio

<p align="center">
  <strong>轻量级 Windows 桌面逐字歌词、日语汉字注音与本地 AI 歌词工作台</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Built%20with-AI%20Generated-7c3aed?style=flat-square" alt="AI Generated" />
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078d4?style=flat-square" alt="Windows" />
  <img src="https://img.shields.io/badge/Backend-Rust%20%2B%20Tauri%20v2-orange?style=flat-square" alt="Rust + Tauri v2" />
  <img src="https://img.shields.io/badge/Frontend-React%20%2B%20TypeScript-61dafb?style=flat-square" alt="React + TypeScript" />
</p>

> [!IMPORTANT]
> **AI 项目声明（AI-Authored Project）**
> 本项目是一个 **由 AI 设计并编写代码的项目**，而非人工逐行编写。项目需求提出、实际运行测试与功能验收由人类维护者完成，但绝大部分架构代码、Rust 后端逻辑、前端界面与测试用例均由 AI 生成与迭代。使用或二次开发前建议自行审阅关键代码，欢迎提交 Issue 或 PR 共同改进。

---

## 简介

**LrcStudio** 是一款面向 Windows 平台的开源桌面歌词与本地歌词管理工具，基于 **Rust + Tauri v2 + React** 构建。它通过 Windows 原生 **SMTC（系统媒体传输控件）** 捕获 **QQ 音乐、网易云音乐、Apple Music** 等主流播放器的实时曲目与进度，优先获取**逐字时间轴歌词**并保存为结构清晰的本地文件，同时内置离线日语汉字注音（Furigana）与罗马音生成引擎，方便个人听歌展示，也方便随时将本地歌词交给 AI 进行翻译或精修。

---

## 核心特性

### 1. 多播放器支持与高精度进度插值
- **广泛兼容主流播放器**：原生通过 Windows WinRT SMTC (`windows` crate) 实时读取曲目、专辑、封面与播放进度，内置 **自动识别** 模式（优先捕获音乐播放器，避免被浏览器视频抢占），也支持手动锁定 **QQ 音乐**、**网易云音乐** 或 **Apple Music**。
- **Apple Music 跨区歌名智能反查**：针对非原曲地区（如美区 / 国区）Apple Music 将日文或外语歌名显示为英文翻译或罗马音音译的情况（如 `Show` → `唱`、`Spinning Globe` → `地球儀`、`Gurenge` → `紅蓮華`），自动结合时长通过跨区目录反查原名并匹配高准确度逐字歌词。
- **60fps 平滑扫光**：采用「SMTC 进度硬校准 + 本地单调时钟插值」，弥补部分播放器 SMTC 进度更新较慢的问题；支持全局及单曲毫秒级时间轴微调。

### 2. 多源歌词匹配（有逐字必逐字，严格防错词）
- **本地歌词库永远优先**：已保存的本地歌词优先加载，绝不静默覆盖用户或 AI 修改过的内容。
- **多源瀑布流**：
  - 内置纯 Rust **QQ 音乐 QRC** 解密器，优先获取逐字歌词、官方翻译与音译；
  - 支持 **网易云音乐**（YRC 逐字 / LRC），同时兼容别名与译名评分；
  - 手动搜词支持 **LRCLIB** 兜底，并支持直接粘贴或导入 `.lrc` / Enhanced LRC / `.qrc` 文件。
- **防错词与无时间轴过滤**：按「歌手优先 → 时长校验 → 专辑加权」多维打分，自动剔除 `Various Artists` / `群星` 等合辑占位词，自动拦截无时间轴伪 LRC 与纯音乐占位文本；无高置信度匹配时保持静默，不误播旧歌歌词。

### 3. AI 友好的本地多文件保存规范
每首歌保存在 `data/lyrics/<歌手 - 歌名>/` 独立文件夹下，所有文件均为纯文本格式，支持 **`notify` 文件热监听**（外部编辑器或 AI 修改保存后瞬间生效）：

```text
data/lyrics/
├── custom_readings.toml         # 全局自定义日语汉字读音词典
└── YOASOBI - 夜に駆ける/
    ├── lyric.lrc                # 主歌词（Enhanced LRC 逐字时间轴 / 标准 LRC）
    ├── trans.lrc                # 纯净逐行翻译（支持一键导出带原文对照的 AI 翻译模板）
    ├── ruby.lrc                 # 日语汉字注音（人类与 AI 一眼可读的 {漢字|かんじ} 格式）
    ├── roma.lrc                 # 音译 / 罗马音（可基于修改后的 ruby.lrc 一键联动刷新）
    └── meta.json                # 曲目信息、来源与单曲时间偏移
```

### 4. 防标错字符的离线日语汉字注音引擎
- 内置离线 `lindera`（IPADIC）形态学分词 + `jmdict-furigana` 汉字粒度映射 + 送假名剥离算法，不把送假名包进汉字注音，不误伤纯中文歌曲。
- **Unicode 逐字严格校验**：加载 `ruby.lrc` 时自动将 `{汉字|读音}` 还原为纯文本并与 `lyric.lrc` 逐字符比对；若人工或 AI 误删改了原文字符导致错位，绝不按偏移量错标，而是拦截告警并支持单行一键修复。
- **可视化点改 + 全局词典**：在主界面点击任意汉字词即可修改读音，并可同步写入 `custom_readings.toml`（适配 J-Pop / ACG 常见的特殊读法，如 `{宇宙|そら}`、`{運命|さだめ}`）。

### 5. 高度可定制的透明置顶桌面歌词
- 无边框全透明、始终置顶、不占任务栏，支持鼠标穿透与逐字卡拉 OK 扫光高亮。
- 支持**固定在屏幕中下方（任务栏上方）**、屏幕中上方或自由拖动记忆位置。
- 原文、汉字注音、翻译、音译与预览行均可**独立自定义 Windows 系统字体与字号**（支持自定义中文字体及带点号/特殊符号字体名），主界面支持 `85%–180%` 原生缩放与自定义字体。

---

## 播放器设置（开启 Windows SMTC）

LrcStudio 依赖 Windows 系统媒体传输控件（SMTC）获取播放信息，首次使用请确认播放器已开启对应选项：

| 播放器 | 开启方式 |
| :--- | :--- |
| **QQ 音乐** | 设置 → 常规设置 → 勾选「开启系统媒体传输控件 (SMTC)」或「允许 Windows 系统控制媒体播放」，重启生效 |
| **网易云音乐** | 设置 → 常规 / 播放设置 → 开启「系统媒体控制 (SMTC)」 |
| **Apple Music (Windows)** | 默认原生支持 Windows SMTC，无需额外设置（非原曲地区英文/音译歌名会自动反查原名） |
| **其他播放器** | Spotify、Foobar2000（配合 SMTC 插件）、MusicBee、YesPlayMusic 等均可在「自动识别」模式下直接捕获 |

---

## 常用快捷键

| 快捷键 | 作用域 | 功能 |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | 全局 | 锁定 / 解锁桌面歌词鼠标穿透 |
| `Ctrl + 滚轮` / `Ctrl + ±` | 主窗口 | 缩放主界面（`85%–180%`） |
| `Ctrl + 0` | 主窗口 | 重置主界面缩放为 `100%` |
| 系统托盘右键菜单 | 全局 | 显示主窗口、显隐桌面歌词、切换穿透锁定、打开歌词目录、退出 |

---

## 从源码构建与使用

### 环境要求
- **操作系统**：Windows 10 / 11（64 位，系统自带 WebView2 运行时）
- **Node.js**：v18+
- **Rust**：Stable 工具链（1.80+）
- **C/C++ 链接工具**：
  - 推荐：安装 [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)（勾选「使用 C++ 的桌面开发」）配合默认 `x86_64-pc-windows-msvc` 工具链；
  - 或使用 `x86_64-pc-windows-gnu` 工具链配合本地 C 编译器 / Zig。

### 1. 安装前端依赖

```powershell
npm install
```

### 2. 开发模式运行

```powershell
# 方式一：使用脚本启动（Windows PowerShell）
.\scripts\dev.ps1

# 方式二：直接通过 Tauri CLI 启动
npm run tauri dev
```

### 3. 构建独立 Release 可执行文件

```powershell
# 一键编译前端静态资源与 Rust Release 二进制
.\scripts\build.ps1
```

构建完成后会生成独立单文件可执行程序：

```text
src-tauri\target\release\lrc-studio.exe
```

### 4. 编译后如何直接运行（便携模式）
1. 将 `src-tauri\target\release\lrc-studio.exe` 复制到任意你喜欢的目录（例如 `D:\Apps\LrcStudio\`）。
   - **重要提示（`windows-gnu` 工具链构建）**：如果同目录下存在 `src-tauri\target\release\WebView2Loader.dll`，**必须将其与 `lrc-studio.exe` 一起复制到同一文件夹**，否则启动会提示缺少 `WebView2Loader.dll`。（使用 `windows-msvc` 或 GitHub Actions 构建的版本已静态链接，无需单独拷贝该 DLL。）
2. 如之前在开发模式下已积累了本地歌词与偏好设置，可将项目根目录下的 `data\` 文件夹一并复制到 `lrc-studio.exe` 同级目录（Release 版本会自动读写 `<exe所在目录>\data\`）。
3. **双击 `lrc-studio.exe` 即可直接运行**，无需启动终端、Node.js 或 Rust 环境。
4. 确认可执行文件工作正常后，可安全删除源码目录中的 `src-tauri\target\` 以释放开发编译缓存占用的磁盘空间。

---

## 技术栈

- **桌面框架**：[Tauri v2](https://v2.tauri.app/)（系统托盘、全局快捷键、透明穿透多窗口）
- **后端核心**：Rust · `tokio` · `reqwest` · `windows` (WinRT SMTC) · `notify` · `flate2`
- **日语注音**：`lindera`（内嵌 IPADIC 词典）· `jmdict-furigana`
- **前端界面**：React 19 · TypeScript · Vite · `lucide-react`

---

## 开源协议

本项目采用 [MIT License](LICENSE) 开源。

## 免责声明

- 本项目仅供个人学习、桌面歌词展示与本地歌词整理研究使用。
- 歌词、翻译与专辑封面等第三方数据版权均归原版权方及对应音乐平台所有，请勿将本项目用于任何商业用途或大规模抓取行为。
- 再次提醒：本项目主要由 **AI 生成**，代码与功能按“现状（AS-IS）”提供，不作任何形式的担保。
