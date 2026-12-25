# LrcStudio

<p align="center">
  <strong>轻量级 Windows 桌面逐字歌词、日语汉字注音与本地 AI 歌词工作台</strong>
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <strong>简体中文</strong> ·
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
> **AI 项目声明（AI-Authored Project）**
> 本项目是一个 **由 AI 设计并编写代码的项目**，而非人工逐行编写。项目需求提出、实际运行测试与功能验收由人类维护者完成，但绝大部分架构代码、Rust 后端逻辑、前端界面与测试用例均由 AI 生成与迭代。使用或二次开发前建议自行审阅关键代码，欢迎提交 Issue 或 PR 共同改进。

---

## 简介

**LrcStudio** 是一款面向 Windows 平台的开源桌面歌词与本地歌词管理工具，基于 **Rust + Tauri v2 + React** 构建。它通过 Windows 原生 **SMTC（系统媒体传输控件）** 捕获 **网易云音乐、QQ 音乐、Apple Music** 等主流播放器的实时曲目与进度，优先获取高质量歌词与翻译并保存为结构清晰的本地纯文本文件，同时内置离线日语汉字注音（Furigana）与罗马音生成引擎，方便个人听歌展示，也方便随时将本地歌词交给 AI 进行翻译或精修。

---

## 核心特性

### 1. 多播放器支持与 60fps 高精度进度插值
- **广泛兼容主流播放器**：原生通过 Windows WinRT SMTC (`windows` crate) 实时读取曲目、专辑、封面与播放进度，内置 **自动识别** 模式（优先捕获音乐播放器，避免被浏览器视频抢占），也支持手动锁定 **QQ 音乐**、**网易云音乐** 或 **Apple Music**。
- **Apple Music 跨区歌名智能反查**：针对非原曲地区（如美区 / 国区）Apple Music 将日文或外语歌名显示为英文翻译或罗马音音译的情况（如 `Show` → `唱`、`Spinning Globe` → `地球儀`、`Gurenge` → `紅蓮華`），自动结合时长通过跨区目录反查原名并精准匹配歌词。
- **60fps 平滑扫光**：采用「SMTC 进度硬校准 + 本地单调时钟插值」，支持全局及单曲毫秒级时间轴偏移微调。

### 2. 多源歌词匹配（默认网易云优先、有翻译优先、严格防错词）
- **本地歌词库永远优先**：已保存的本地歌词优先加载，绝不静默覆盖用户或 AI 修改过的内容。
- **可切换优先歌词源**：
  - 默认优先 **网易云音乐**（YRC 逐字 / LRC + 优质社区翻译），可在设置中一键切换为 **QQ 音乐**（内置纯 Rust QRC 逐字解密器）优先；
  - 支持优先选取带中文翻译版本，并支持时间轴对齐时的跨源翻译合并；
  - 手动搜词支持 **LRCLIB** 兜底，并支持直接粘贴或导入 `.lrc` / Enhanced LRC / 明文 `.qrc` 文件。
- **防错词与无时间轴过滤**：按「歌手优先 → 时长校验 → 专辑加权」多维打分，自动剔除 `Various Artists` / `群星` 等合辑占位词，拦截无时间轴伪 LRC；无高置信度匹配时保持静默，不误播旧歌歌词。

### 3. AI 友好的本地多文件保存规范
每首歌保存在按从旧到新顺序编号的 5 位纯数字目录（`data/lyrics/00001/`、`00002/`…，超过 `99999` 自动扩展）中，配合根目录总表 `data/lyrics/index.json` 映射曲目元数据，方便直接让 AI 按序号记录和批量校对；全部为纯文本格式，支持 **`notify` 文件热监听**（外部编辑器或 AI 修改保存后瞬间生效）：

```text
data/lyrics/
├── index.json                   # 歌曲总索引（编号 → 歌名、歌手、专辑、歌词类型与伴随文件状态）
├── custom_readings.toml         # 全局自定义日语汉字读音词典
└── 00001/                       # 按从旧到新递增的 5 位数字歌曲编号
    ├── lyric.lrc                # 主歌词（Enhanced LRC 逐字时间轴 / 标准 LRC）
    ├── trans.lrc                # 纯净逐行翻译（一键生成 AI 翻译模板并自动复制剪贴板）
    ├── ruby.lrc                 # 日语汉字注音（人类与 AI 一眼可读的 {漢字|かんじ} 格式）
    ├── roma.lrc                 # 音译 / 罗马音（刷新注音时自动联动更新）
    └── meta.json                # 曲目信息、来源与单曲时间偏移
```

### 4. 防标错字符的离线日语汉字注音引擎
- 内置离线 `lindera`（IPADIC）形态学分词 + `jmdict-furigana` 汉字粒度映射 + 送假名剥离算法，不把送假名包进汉字注音，不误伤纯中文歌曲。
- **Unicode 逐字严格校验**：加载 `ruby.lrc` 时自动将 `{汉字|读音}` 还原为纯文本并与 `lyric.lrc` 逐字符比对；若人工或 AI 误删改原文字符导致错位，绝不按偏移量错标，而是拦截告警并支持单行一键修复。
- **可视化点改 + 全局词典**：在主界面点击任意汉字词即可修改读音，并可同步写入 `custom_readings.toml`（适配 J-Pop / ACG 常见的特殊读法，如 `{宇宙|そら}`、`{運命|さだめ}`）。

### 5. 高度可定制的透明桌面歌词与多语言界面
- 无边框全透明、始终置顶、不占任务栏，支持鼠标穿透与逐字卡拉 OK 扫光高亮；支持**固定在屏幕中下方（任务栏上方）**、屏幕中上方或自由拖动记忆位置。
- 原文、汉字注音、翻译、音译与预览行均可**独立自定义 Windows 系统字体与字号**；主界面支持 `85%–180%` 原生缩放、自定义界面字体，以及 **关闭主面板时最小化到系统托盘 / 退出程序** 选项。
- **完整多语言支持**：默认跟随系统语言自动切换，支持 **简体中文 / 繁體中文 / 日本語 / English** 随时切换。

---

## 播放器设置（开启 Windows SMTC）

| 播放器 | 开启方式 |
| :--- | :--- |
| **网易云音乐** | 设置 → 常规 / 播放设置 → 开启「系统媒体控制 (SMTC)」 |
| **QQ 音乐** | 设置 → 常规设置 → 勾选「开启系统媒体传输控件 (SMTC)」并重启 |
| **Apple Music (Windows)** | 默认原生支持 Windows SMTC，无需额外设置（非原曲地区英文/音译歌名自动反查原名） |
| **其他播放器** | Spotify、Foobar2000（配合 SMTC 插件）、MusicBee、YesPlayMusic 等在「自动识别」模式下即可直接捕获 |

---

## 常用快捷键

| 快捷键 | 作用域 | 功能 |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | 全局 | 锁定 / 解锁桌面歌词鼠标穿透 |
| `Ctrl + 滚轮` / `Ctrl + ±` | 主窗口 | 缩放主界面（`85%–180%`） |
| `Ctrl + 0` | 主窗口 | 重置主界面缩放为 `100%` |
| 系统托盘菜单 | 全局 | 显示主窗口、显隐桌面歌词、切换穿透锁定、打开歌词目录、退出 |

---

## 下载与便携使用

1. 前往 [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) 下载 **`LrcStudio-windows-x64-portable.zip`**（MSVC 静态编译单文件，无需外置 DLL）。
2. 解压到任意目录（例如 `D:\Apps\LrcStudio\`），直接双击 **`lrc-studio.exe`** 即可运行（Windows 10/11 已内置 WebView2）。
3. 所有歌词、配置与自定义词典均保存在 `lrc-studio.exe` 同级的 `data\` 目录中。

---

## 从源码构建

### 环境要求
- **操作系统**：Windows 10 / 11（64 位）
- **Node.js**：v18+
- **Rust**：Stable 工具链（1.80+）
- **C/C++ 工具链**：推荐 Visual Studio Build Tools（「使用 C++ 的桌面开发」）配合 `x86_64-pc-windows-msvc`，或使用 `x86_64-pc-windows-gnu` 配合本地 C 编译器 / Zig。

```powershell
# 安装前端依赖
npm install

# 开发模式运行
.\scripts\dev.ps1

# 构建独立 Release 可执行文件（内嵌前端 dist/）
.\scripts\build.ps1
```

产物路径：`src-tauri\target\release\lrc-studio.exe`
*（提示：若使用 `x86_64-pc-windows-gnu` 编译，需将同目录下的 `WebView2Loader.dll` 一并拷贝；MSVC 与 GitHub Releases 版本已静态链接，无需该 DLL。）*

---

## 开源协议与免责声明

- 本项目采用 [MIT License](LICENSE) 开源。
- 仅供个人学习、桌面歌词展示与本地歌词整理使用，第三方歌词、翻译与封面版权均归原版权方及对应平台所有。
- 再次提醒：本项目主要由 **AI 生成**，按“现状（AS-IS）”提供，不作任何形式的担保。
