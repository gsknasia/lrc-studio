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
1. **无边框透明桌面逐字歌词**：支持鼠标穿透、逐字扫光、离线日语汉字注音、韩语罗马音与中文译文，清晰悬浮于桌面任意位置；
2. **Apple Music 风格高刷沉浸观看模式**：支持最高 **240fps / 不限帧率**、弹簧波浪滚动、动态流光封面背景与景深模糊；
3. **本地 AI 友好可编辑工作台**：5 位编号纯文本多文件存储 + 实时热重载，支持边播边修、可视化微调注音与一键导出 AI 翻译模板。

---

## 核心特性

### 1. 无边框透明桌面逐字歌词（核心体验）
- **透明置顶与全局穿透**：无边框、不占任务栏，支持 `Ctrl + Shift + L` 全局切换鼠标穿透锁定，游戏、看视频或办公时悬浮展示不抢焦点。
- **逐字扫光与多层信息展示**：主歌词与汉字上方 `<rt>` 日语注音同步卡拉 OK 扫光，可自由开关 **假名注音**、**罗马音 / 韩语标准音译**、**中文翻译** 与 **双行下一句预览**。
- **精准停靠与独立排版**：支持一键固定在**任务栏上方居中**、屏幕中上方或自由拖动记忆位置；主歌词、注音、翻译、音译与预览行均可分别挑选本机系统字体、字号、描边与配色。
- **多播放器平滑同步与独立全局延迟**：平滑融合 SMTC 微小抖动，切歌瞬间 `0:00` 门控拦截上一首残余进度（告别闪现末尾歌词）；支持按播放器（`Apple Music` / `QQ 音乐` / `网易云`）独立保存全局延迟及单曲偏移，带 400ms 防连点防抖提交。

### 2. Apple Music 风格高刷沉浸观看模式
- **高刷弹簧物理与注音同步扫光**：主界面右上角小图标一键切换无边框横屏观看模式，临界阻尼弹簧波浪切行、逐字与 `<rt>` 注音同步扫光、非当前行景深模糊（鼠标悬停或点击即可清晰预览）。
- **自然前奏过渡**：歌曲前奏期间焦点中央保持留白，第一句在下方暗态模糊预告，到点平滑上滑并点亮。
- **无边框界面与悬浮收缩工具栏**：隐藏系统原生顶部标题栏（顶部可直接拖拽、双击最大化/还原，按 `Esc` 返回编辑模式）；观看模式与主界面右上角均配备 `<` 悬浮毛玻璃收缩工具栏，日常极简无打扰。
- **独立缩放、可选帧率上限与低资源占用**：观看模式锁定原生 `1.0` 缩放，支持独立调节**主歌词大小（`70%–160%` / `Ctrl + 滚轮`）**与**观看模式翻译字号**（与桌面歌词解耦）；设置页提供 **`30 / 60 / 90 / 120 / 240 / 不限`** 六档帧率上限，结合 `128×128` 离屏预烘焙背景模糊、视口 GPU 图层动态释放及暂停/最小化自动停绘，在高刷大屏上也能保持低 GPU 与低内存占用。

### 3. 本地 AI 友好可编辑工作台 & 离线注音/音译引擎
- **本地歌词库优先，边播边修解耦**：已保存的本地歌词永远优先加载，点击左侧列表仅在主界面查看/编辑，不打断桌面歌词播放；右侧 `▶` 独立切换播放，并支持一键定位当前播放曲目。
- **5 位数字编号纯文本存储 + `notify` 实时热重载**：按从旧到新编号（`data/lyrics/00001/`、`00002/`…）配合 `data/lyrics/index.json` 总索引，方便直接交给 AI 按编号批量翻译或校对，外部保存瞬间生效：

```text
data/lyrics/
├── index.json                   # 歌曲总索引（编号 → 歌名、歌手、专辑、歌词类型与伴随文件状态）
├── custom_readings.toml         # 全局自定义日语汉字读音词典
└── 00001/                       # 按从旧到新递增的 5 位数字歌曲编号
    ├── lyric.lrc                # 主歌词（Enhanced LRC 逐字时间轴 / 标准 LRC）
    ├── trans.lrc                # 纯净逐行翻译（一键生成 AI 翻译模板并自动复制剪贴板）
    ├── ruby.lrc                 # 日语汉字注音（人类与 AI 一眼可读的 {漢字|かんじ} 格式）
    ├── roma.lrc                 # 日语黑本式 / 韩语标准罗马音（支持自动联动更新）
    └── meta.json                # 曲目信息、来源与单曲时间偏移
```

- **离线日语汉字注音 & 韩语罗马音**：按需懒加载 `lindera`（IPADIC）+ `jmdict-furigana` 汉字粒度对齐（Unicode 逐字严格校验防错位、支持点击汉字词微调并写入 `custom_readings.toml`、严格识别中文歌绝不误标）；纯 Rust 韩语 Revised Romanization 支持连音/鼻音化/腭化等音变规则。

### 4. 多播放器 SMTC、多源匹配与本地加密 QRC 自动解密
- **多播放器支持与 Apple Music 跨区歌名反查**：「自动识别」模式优先捕获音乐播放器（网易云、QQ 音乐、Apple Music、Spotify、Foobar2000 等），避免浏览器视频抢占；自动将非原曲地区 Apple Music 英文/音译歌名（如 `Show` → `唱`、`Spinning Globe` → `地球儀`）结合时长反查原名再匹配。
- **多源切换、展开预览与本地加密 `.qrc` 直解**：默认优先 **网易云音乐**，可一键切换 **QQ 音乐**（纯 Rust QRC 解密器并清洗残余 `(ms,dur)` 碎片）；手动搜词支持 **LRCLIB** 兜底、**展开内联歌词预览**，并支持导入 `.lrc` / Enhanced LRC / 明文 `.qrc` 以及 **QQ 音乐本地未解密 `.qrc`（`_qm.qrc`）自动解密**（`QMC1 + 11B + 3DES + Zlib`）；自动过滤 `Various Artists` / `群星`、网易云 JSON 元数据、全 `00:00` 文本及纯词曲名单。
- **四语界面与托盘驻留**：自动跟随系统语言切换 **简体中文 / 繁體中文 / 日本語 / English**，支持编辑页 `85%–180%` 缩放与关闭最小化到托盘 / 退出设置。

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
| `Esc` | 观看模式 | 返回编辑模式 |
| `Ctrl + 滚轮` | 观看模式 | 调节观看模式主歌词大小（`70%–160%`） |
| `Ctrl + 滚轮` / `Ctrl + ±` | 编辑模式 | 缩放编辑界面（`85%–180%`） |
| `Ctrl + 0` | 编辑模式 | 重置编辑界面缩放为 `100%` |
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
