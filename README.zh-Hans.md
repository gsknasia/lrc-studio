# LrcStudio

<p align="center">
  <strong>Windows 桌面逐字歌词 · Apple Music 风格高刷观看模式 · 本地 AI 可编辑歌词工作台</strong>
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

**LrcStudio** 是一款基于 **Rust + Tauri v2 + React** 的 Windows 开源桌面歌词工具，原生通过 **Windows SMTC** 捕获 **网易云音乐、QQ 音乐、Apple Music** 等主流播放器的实时播放进度，围绕三大核心体验打造：
1. **无边框透明桌面逐字歌词**：像素级固定分层对齐、鼠标穿透、逐字扫光、离线日语汉字注音、韩语罗马音与中文译文，清晰悬浮于桌面任意位置；
2. **Apple Music 风格高刷沉浸观看模式**：支持最高 **240fps / 不限帧率**、弹簧波浪滚动、动态流光封面背景、独立显示开关与纯音乐居中展示；
3. **崩溃安全的本地 AI 友好工作台**：5 位编号纯文本多文件存储 + 事务日志恢复 + 实时热重载，支持边播边修、无歌词标注、可视化微调注音与一键导出 AI 翻译模板。

---

## 核心特性

### 1. 无边框透明桌面逐字歌词（核心体验）
- **透明置顶与鼠标穿透**：无边框、不占任务栏，支持通过托盘菜单、主界面工具栏或可选全局快捷键（`Ctrl + Shift + L`，**默认关闭**，可在设置页按需启用以免快捷键冲突）切换穿透锁定。
- **像素级固定分层对齐 & 逐字扫光**：为 **假名注音（`<rt>`）**、**主歌词**、**罗马音 / 韩语音译**、**中文翻译** 与 **双行下一句预览** 分配固定纵向轨道——整首歌存在注音时持续保留注音槽位，英文、纯假名与汉字句切换绝不上下跳动；主歌词与 `<rt>` 假名同步卡拉 OK 扫光。
- **精准停靠与独立排版**：支持固定在**任务栏上方居中**、**屏幕顶部居中**或自由拖动记忆位置；各层均可分别挑选本机系统字体、字号、描边与配色。
- **无歌词 / 纯音乐静默展示**：标注为无歌词的曲目在桌面歌词上保持完全空白不打扰。
- **平滑同步、自带偏移保留与全库校准重置**：平滑融合 SMTC 微小抖动并在切歌瞬间以 `0:00` 门控拦截残余进度；自动保留在线拉取、本地导入与手动编辑的 `[offset:ms]` 偏移标签；支持按播放器（`Apple Music` / `QQ 音乐` / `网易云`）独立保存全局偏移及单曲偏移，并提供设置页一键 **「清除全库手动校准」**（将全部歌曲恢复为文件自带偏移或 `0 ms`，不改动播放器全局偏移）。

### 2. Apple Music 风格高刷沉浸观看模式
- **高刷弹簧物理与注音同步扫光**：主界面右上角图标一键切换无边框横屏观看模式，临界阻尼弹簧波浪切行、逐字与 `<rt>` 注音同步扫光、非当前行景深模糊（鼠标悬停或点击即可清晰预览）。
- **独立显示开关 & 无歌词居中舞台**：观看模式拥有完全独立的 **注音 / 音译 / 翻译** 显示开关（与桌面歌词解耦）；曲目标注为 **无歌词 / 纯音乐** 时，自动隐藏歌词流并将专辑封面、曲目信息与播放进度水平居中展示。
- **自然前奏过渡与极简悬浮控制**：前奏期间焦点中央保持留白，第一句在下方暗态预告；隐藏原生标题栏（顶部可拖拽、双击最大化，按 `Esc` 返回编辑模式），配备 `<` 悬浮毛玻璃收缩工具栏。
- **独立缩放、帧率上限与低内存驻留**：观看模式锁定原生 `1.0` 缩放，支持独立调节**主歌词大小（`70%–160%` / `Ctrl + 滚轮`）**与**翻译字号**；提供 **`30 / 60 / 90 / 120 / 240 / 不限`** 帧率上限、`128×128` 离屏预烘焙模糊、视口 GPU 图层动态释放，并在隐藏到托盘时自动挂起 WebView2（`TrySuspend`）及回收工作集内存。

### 3. 崩溃安全的本地 AI 友好工作台 & 离线注音/音译引擎
- **本地优先、边播边修与随时返回**：已保存的本地歌词永远优先加载，点击左侧列表仅在主界面查看/编辑，不打断桌面歌词；右侧 `▶` 可临时切换播放，无论当前播放歌曲有无本地歌词，均可随时点击左上角 **正在播放卡片**、侧栏定位按钮或顶部横幅一键返回。
- **随处一键标注无歌词**：支持在「歌词注音」页、无歌词空状态以及「文件导入」页直接将曲目标记为 **无歌词 / 纯音乐**（无需先有本地目录，后端自动建档记录）。
- **5 位编号纯文本存储、事务恢复与草稿保护**：按从旧到新编号（`data/lyrics/00001/`、`00002/`…）配合 `data/lyrics/index.json` 总索引和 **`notify` 实时热重载**；多文件写入带事务日志（`.lrcstudio-pending.json` 崩溃恢复且不覆盖外部修改）与 3 代自动备份（`.bak` / `.bak.1` / `.bak.2`），损坏的附属文件仅提示不隐藏主歌词，文件页未保存草稿自动持久化防丢：

```text
data/lyrics/
├── index.json                   # 歌曲总索引（编号 → 歌名、歌手、专辑、歌词类型与伴随文件状态）
├── custom_readings.toml         # 全局自定义日语汉字读音词典
└── 00001/                       # 按从旧到新递增的 5 位数字歌曲编号
    ├── lyric.lrc                # 主歌词（Enhanced LRC 逐字时间轴 / 标准 LRC）
    ├── trans.lrc                # 纯净逐行翻译（一键生成 AI 翻译模板并自动复制剪贴板）
    ├── ruby.lrc                 # 日语汉字注音（人类与 AI 一眼可读的 {漢字|かんじ} 格式）
    ├── roma.lrc                 # 日语黑本式 / 韩语标准罗马音（支持自动联动更新）
    └── meta.json                # 曲目信息、来源、无歌词标注与时间偏移
```

- **离线日语汉字注音 & 韩语罗马音**：按需懒加载 `lindera`（IPADIC，空闲自动卸载省内存）+ `jmdict-furigana` 汉字粒度对齐（Unicode 逐字严格校验、点击微调并写入 `custom_readings.toml`、严格区分中文歌不误标）；纯 Rust 韩语 Revised Romanization 支持连音/鼻音化/腭化等音变规则。

### 4. 严格防误匹配、三文件加密 QRC 导入与 Windows 桌面集成
- **严格多源匹配防误拉**：自动拉词强制校验真实歌手身份（彻底修复短英文歌手名子串误判、仅客串命中及不同歌手套用到纯音乐的问题）、版本/Remix 一致性与时长门控（误差 ≤ 15 秒，不同专辑 ≤ 8 秒），同时保留网易云跨语种歌手别名与 Apple Music 跨区原名反查（如 `Show` → `唱`、`Spinning Globe` → `地球儀`）。
- **多源切换、展开预览与三文件加密 `.qrc` 导入**：
  - 默认优先 **网易云音乐**，可一键切换 **QQ 音乐**（纯 Rust QRC 解密器并清洗残余 `(ms,dur)` 碎片），手动搜词支持 **LRCLIB** 兜底与**展开内联歌词预览**；
  - 空间较窄时，歌词和搜词工具栏仅显示图标，悬停可查看操作名称。覆盖选项按整项换行。
  - 展示模式在歌词与居中封面之间平滑过渡。进度条下方可控制当前 SMTC 播放器的上一首、播放／暂停和下一首，具体支持取决于播放器。 支持跳转的播放器可点击进度条或同步歌词定位，拖动时预览时间，松手后跳转。
  - 主窗口支持浅色、深色（默认）和跟随系统。设置中可开启实验性的强制进度控制（默认关闭）。即使播放器未声明支持，也会尝试通过 SMTC 跳转，播放器仍可能拒绝。
  - 保留 SMTC 封面原始分辨率。短边不足 600 像素或缺少封面时，QQ 音乐和网易云音乐各自从本平台查找同专辑高清封面，Apple Music 跟随首选歌词源。
  - 手动搜词默认保留已有的翻译、罗马音和注音。可分别勾选要覆盖的文件，仅在对应项有新内容时覆盖。
  - 本地导入支持 `.lrc` / Enhanced LRC / 明文 `.qrc`，并支持一次多选 **QQ 音乐三件套加密 `.qrc`（`_qm` 原文 + `_qmRoma` 罗马字 + `_qmts` 翻译）** 自动分类解密（`QMC1 + 11B + 3DES + Zlib`），导入附属文件时自动校验时间戳匹配率（`0%` 拦截、`<80%` 弹确认框）并原子化提交。
- **桌面日常体验**：单实例检测（重复打开自动唤起已有窗口）、可选 **开机自启** 与 **启动时最小化到托盘（仅显示桌面歌词、无主窗口闪烁）**、四语界面（**简体中文 / 繁體中文 / 日本語 / English**）、编辑页 `85%–180%` 缩放及设置页左下角版本号展示。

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
| `Ctrl + Shift + L` | 全局 *（可选）* | 锁定 / 解锁桌面歌词鼠标穿透 *（默认关闭，可在设置页开启）* |
| `Esc` | 观看模式 | 返回编辑模式 |
| `Ctrl + 滚轮` | 观看模式 | 调节观看模式主歌词大小（`70%–160%`） |
| `Ctrl + 滚轮` / `Ctrl + ±` | 编辑模式 | 缩放编辑界面（`85%–180%`） |
| `Ctrl + 0` | 编辑模式 | 重置编辑界面缩放为 `100%` |
| 系统托盘菜单 | 全局 | 显示主窗口、显隐桌面歌词、切换穿透锁定、打开歌词目录、退出 |

---

## 下载与安装

前往 [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) 按需选择以下任一版本（均采用 MSVC 静态编译，Windows 10/11 已内置 WebView2）：

- **Windows 安装包（推荐）**：下载 **`LrcStudio-windows-x64-setup.exe`**（NSIS 安装器，支持仅当前用户免 UAC 安装或所有用户 UAC 安装，方便后续覆盖升级）。
- **便携免安装版**：下载 **`LrcStudio-windows-x64-portable.zip`**，解压到任意目录（例如 `D:\Apps\LrcStudio\`）后直接双击 **`lrc-studio.exe`** 即可运行。

**数据目录说明**：便携版或当前用户可写目录下运行时，歌词与配置默认保存在 `lrc-studio.exe` 同级的 `data\` 目录；若通过安装器安装到 `Program Files` 等只读目录，则自动保存在 `%LOCALAPPDATA%\LrcStudio\data`（也可在设置中自定义本地歌词目录）。

---

## 从源码构建

### 环境要求
- **操作系统**：Windows 10 / 11（64 位）
- **Node.js**：v20+（兼容 v18+）
- **Rust**：Stable 工具链（1.80+）
- **C/C++ 工具链**：推荐 Visual Studio Build Tools（「使用 C++ 的桌面开发」）配合 `x86_64-pc-windows-msvc`，或使用 `x86_64-pc-windows-gnu` 配合本地 C 编译器 / Zig。

```powershell
# 安装前端依赖
npm install

# 开发模式运行
.\scripts\dev.ps1

# 构建独立 Release 可执行文件（内嵌前端 dist/）
.\scripts\build.ps1

# 或打包 Windows NSIS 安装程序
npm run tauri -- build --bundles nsis
```

产物路径：`src-tauri\target\release\lrc-studio.exe`（NSIS 安装包位于 `src-tauri\target\release\bundle\nsis\`）。
*（提示：若使用 `x86_64-pc-windows-gnu` 编译，需将同目录下的 `WebView2Loader.dll` 一并拷贝；MSVC 与 GitHub Releases 版本已静态链接，无需该 DLL。）*

---

## 技术栈

- **桌面框架**：[Tauri v2](https://v2.tauri.app/)（`single-instance` / `dialog` / `global-shortcut` / `opener` 插件）
- **后端**：Rust · `tokio` · `reqwest` · `windows`（WinRT SMTC、开机自启注册表、工作集回收）· `notify` · `flate2`
- **离线日语分词**：`lindera`（内嵌 IPADIC，懒加载 + 空闲释放）· `jmdict-furigana`
- **前端**：React 19 · TypeScript · Vite · `lucide-react`

---

## 开源协议与免责声明

- 本项目采用 [MIT License](LICENSE) 开源。
- 仅供个人学习、桌面歌词展示与本地歌词整理使用，第三方歌词、翻译与封面版权均归原版权方及对应平台所有。
- 再次提醒：本项目主要由 **AI 生成**，按“现状（AS-IS）”提供，不作任何形式的担保。
