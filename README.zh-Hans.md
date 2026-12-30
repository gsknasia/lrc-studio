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
> 本项目是一个 **由 AI 设计并编写代码的项目**，而非人工逐行编写。需求规划、实机测试与验收由人类维护者完成，绝大部分架构代码、Rust 后端、React 前端与测试均由 AI 生成并迭代。使用或二次开发前建议审阅关键代码，欢迎提交 Issue 或 PR。

---

## 简介

**LrcStudio** 是一款基于 **Rust + Tauri v2 + React** 的开源 Windows 桌面歌词应用，原生接入 **Windows SMTC**（支持 **网易云音乐、QQ 音乐、Apple Music** 等播放器），整合三大核心体验：

1. **桌面逐字歌词悬浮条**：无边框透明置顶、鼠标穿透、像素级固定分层对齐，支持逐字扫光、离线日语注音、韩语罗马音与中文译文。
2. **Apple Music 风格高刷观看模式**：最高 **240fps / 不限帧率**、弹簧物理波浪切行、动态流光封面背景与播放器控制。
3. **本地 AI 友好歌词工作台**：崩溃安全的 5 位编号纯文本目录、实时热重载、离线注音/音译、三文件加密 `.qrc` 导入，以及双源高清封面搜索与去重缓存。

---

## 核心特性

### 1. 无边框透明桌面逐字歌词
- **透明置顶与鼠标穿透**：无边框且不占任务栏，可通过托盘菜单、主界面工具栏或可选全局快捷键（`Ctrl + Shift + L`，默认关闭）切换穿透锁定。
- **像素级固定分层对齐**：为 **假名注音（`<rt>`）**、**主歌词**、**罗马音 / 韩语音译**、**中文翻译** 与 **双行预览** 分配固定纵向槽位，英文、纯假名与汉字句切换不上下跳动；主歌词与 `<rt>` 同步逐字扫光。
- **精准停靠与独立排版**：支持任务栏上方居中、屏幕顶部居中或自由拖动记忆位置；各层均可独立设置系统字体、字号、描边与颜色。
- **平滑同步与时间轴校准**：平滑 SMTC 微抖动，切歌瞬间以 `0:00` 门控拦截残余进度；保留 `[offset:ms]` 内嵌偏移，按播放器（`Apple Music` / `QQ 音乐` / `网易云`）独立保存全局偏移与单曲偏移，设置页支持一键 **「清除全库手动校准」**。标为 **无歌词** 的曲目在桌面歌词保持完全静默空白。

### 2. Apple Music 风格高刷观看模式
- **弹簧物理与同步扫光**：主界面右上角一键切换无边框横屏模式，临界阻尼弹簧波浪滚行、逐字与 `<rt>` 同步扫光、景深模糊（悬停或点击预览即清晰）及自然前奏留白。
- **自动隐藏工具栏、歌词开关与大屏自适应**：右上角半透明悬浮工具栏在未悬停时自动隐去，内置独立于桌面歌词的 **注音 / 音译 / 翻译** 开关及一键 **显示 / 隐藏歌词** 按钮；关闭歌词或曲目标为 **无歌词 / 纯音乐** 时平滑居中展示封面、曲目信息与进度条，2K/4K 大屏与全屏下自动放大封面与排版比例，同时保持小窗紧凑观感。
- **SMTC 播控与进度跳转**：支持上一首、播放/暂停、下一首控制；播放器支持跳转时可点击进度条或同步歌词定位，拖动预览时间松手跳转（设置页提供默认关闭的实验性「强制进度控制」）。
- **三档流光背景、高刷与低内存驻留**：锁定原生 `1.0` 缩放，独立调节 **主歌词大小（`70%–160%` / `Ctrl + 滚轮`）** 与 **翻译字号**；支持 **`30 / 60 / 90 / 120 / 240 / 不限`** 帧率上限；提供 **柔和 / 灵动 / 律动** 三档流光动效，由 `128×128` 离屏羽化图层合成至 `256×256` 轻量画布，配合无黑闪封面与背景叠化切歌；结合视口图层释放，并在最小化到托盘时自动挂起 WebView2（`TrySuspend`）与回收工作集内存。

### 3. 多源歌词匹配、双源高清封面与本地缓存
- **严格防误匹配**：自动拉词强制验证艺人身份（防短英文子串误判与纯客串错配）、版本/Remix 一致性与时长门控（≤ 15 秒，不同专辑 ≤ 8 秒），同时支持网易云跨语种别名与 Apple Music 跨区原名反查（如 `Show` → `唱`、`Spinning Globe` → `地球儀`）。
- **灵活搜词与内联预览**：默认优先 **网易云音乐**（`YRC` 逐字 / `LRC` + 翻译），可切换优先 **QQ 音乐**（`QRC` 逐字）；手动搜索额外提供 **LRCLIB** 兜底、展开内联歌词预览与质量提示，以及按项勾选覆盖（默认保留本地已有伴随文件）。
- **双源高清封面择优与内容寻址缓存**：SMTC 封面短边不足 `1600 px` 时，并行检索**网易云与 QQ 音乐**，结合 **RGB 误差 + 皮尔逊空间相关性** 与实时 SMTC 缩略图比对，自动选用实际分辨率更高的版本并落盘至 `data/cache/covers/`；采用图片字节 SHA-256 内容寻址与 `(专辑名, 缩略图指纹)` 索引，多艺人合辑也只保存 1 份且后续曲目零请求命中，设置页实时展示缓存张数、占用大小并支持一键 **「清除图片缓存」**。
- **封面手动搜索、重新匹配与全窗放大预览**：当前封面来源、分辨率与匹配状态集中展示在 **搜词换源 → 封面搜索** 页（不再在封面上叠加悬停提示），并支持一键 **「重新匹配」** 刷新当前专辑缓存；支持手动搜索网易云与 QQ 音乐封面、后台头部探测各候选最高清分辨率、**点击封面全窗居中放大查看高清原图**，以及一键 **「使用此封面 / 取消使用此封面」**（手动选图最高优先级持久化；切换单曲歌词不影响当前播放封面）。

### 4. 崩溃安全的本地 AI 工作台、离线注音与 QRC 导入
- **本地优先与边播边修**：已保存的本地歌词永远优先加载；点击左侧曲库仅在主窗口查看/编辑，不打断桌面歌词，`▶` 可临时切歌播放，随时一键返回当前播放曲目，并可在任意页面标注 **无歌词 / 纯音乐**。
- **事务安全纯文本目录**：采用 5 位顺序编号（`data/lyrics/00001/`、`00002/`…）+ `index.json` 总索引 + **`notify` 实时热重载**，支持多文件事务日志恢复（`.lrcstudio-pending.json`）、3 代自动备份（`.bak` / `.bak.1` / `.bak.2`）、损坏伴随文件容错与未保存草稿持久化：

```text
data/
├── settings.json                # 应用与桌面歌词配置
├── cache/covers/                # 内容寻址高清封面缓存（index.json + img_<sha256>.*）
└── lyrics/
    ├── index.json               # 歌曲总索引
    ├── custom_readings.toml     # 全局自定义日语汉字读音词典
    └── 00001/                   # 5 位数字顺序编号目录（旧 → 新）
        ├── lyric.lrc            # 主歌词（Enhanced LRC 逐字 / 标准 LRC）
        ├── trans.lrc            # 纯净逐行翻译（支持一键生成 AI 翻译模板并复制）
        ├── ruby.lrc             # 日语汉字注音（{漢字|かんじ} 语法）
        ├── roma.lrc             # 日语黑本式 / 韩语标准罗马音
        └── meta.json            # 元数据、来源、无歌词标记与偏移
```

- **离线注音与罗马音**：懒加载 `lindera`（IPADIC，空闲自动卸载）+ `jmdict-furigana` 汉字粒度对齐（严格 Unicode 校验、点击微调写入 `custom_readings.toml`、自动排除中文歌）；纯 Rust 韩语 Revised Romanization 支持音变规则。
- **三文件加密 `.qrc` 导入**：支持 `.lrc`、Enhanced LRC、明文 `.qrc` 以及一次多选 **QQ 音乐加密 `.qrc` 三件套**（`_qm` + `_qmRoma` + `_qmts`，`QMC1 + 11B + 3DES + Zlib`），带时间戳覆盖率校验（`0%` 拦截、`< 80%` 确认）与原子提交。

### 5. Windows 桌面细节体验
- **主题与硬件**：支持浅色、深色（默认）与跟随系统；支持在设置页指定 **渲染显卡**（自动高性能 / 指定显卡 / 系统默认，重启生效）；窄窗口工具栏自动切换紧凑图标模式；编辑模式支持 `85%–180%` 界面缩放。
- **系统集成**：单实例检测、可选 **开机自启** 与 **启动最小化到托盘**（仅显示桌面歌词、无主窗闪烁），内置四语界面（**简体中文 / 繁體中文 / 日本語 / English**）。

---

## 播放器设置（开启 Windows SMTC）

| 播放器 | 开启方式 |
| :--- | :--- |
| **网易云音乐** | 设置 → 常规 / 播放设置 → 开启「系统媒体控制 (SMTC)」 |
| **QQ 音乐** | 设置 → 常规设置 → 勾选「开启系统媒体传输控件 (SMTC)」并重启 |
| **Apple Music (Windows)** | 原生支持 Windows SMTC，无需额外配置（跨区英文/音译标题自动反查原名） |
| **其他播放器** | Spotify、Foobar2000（配合 SMTC 插件）、MusicBee、YesPlayMusic 等在「自动识别」模式下直接捕获 |

---

## 常用快捷键

| 快捷键 | 作用域 | 功能 |
| :--- | :--- | :--- |
| `Ctrl + Shift + L` | 全局 *（可选）* | 锁定 / 解锁桌面歌词鼠标穿透 *（默认关闭，可在设置页开启）* |
| `Esc` | 观看模式 / 封面放大 | 返回编辑模式 / 关闭封面预览 |
| `Ctrl + 滚轮` | 观看模式 | 调节观看模式主歌词大小（`70%–160%`） |
| `Ctrl + 滚轮` / `Ctrl + ±` | 编辑模式 | 缩放编辑界面（`85%–180%`） |
| `Ctrl + 0` | 编辑模式 | 重置编辑界面缩放为 `100%` |
| 系统托盘菜单 | 全局 | 显示主窗口、显隐桌面歌词、切换穿透锁定、打开歌词目录、退出 |

---

## 下载与安装

前往 [GitHub Releases](https://github.com/gsknasia/lrc-studio/releases) 选择任一版本（均采用 MSVC 静态链接，Windows 10/11 内置 WebView2）：

- **Windows 安装包（推荐）**：**`LrcStudio-windows-x64-setup.exe`** — NSIS 安装器，支持当前用户免 UAC 或所有用户安装，方便后续覆盖升级。
- **便携免安装版**：**`LrcStudio-windows-x64-portable.zip`** — 解压到任意目录（如 `D:\Apps\LrcStudio\`）后直接运行 **`lrc-studio.exe`**。

**数据目录说明**：便携版或当前用户可写目录下运行时，数据存放在同级 `data\`；安装到 `Program Files` 等只读目录时自动存入 `%LOCALAPPDATA%\LrcStudio\data`（歌词目录可随时在设置页更改）。

---

## 从源码构建

### 环境要求
- **系统**：Windows 10 / 11（64 位）
- **Node.js**：v20+（兼容 v18+）
- **Rust**：Stable 工具链（1.80+）
- **C/C++ 工具链**：推荐 Visual Studio Build Tools（「使用 C++ 的桌面开发」）配合 `x86_64-pc-windows-msvc`，或使用 `x86_64-pc-windows-gnu` 配合 C 编译器 / Zig。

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

产物位于 `src-tauri\target\release\lrc-studio.exe`（NSIS 安装包在 `src-tauri\target\release\bundle\nsis\`）。
*（使用 `x86_64-pc-windows-gnu` 编译时需一并拷贝 `WebView2Loader.dll`；MSVC 与 GitHub Releases 版本已静态链接。）*

---

## 已知限制与说明

- **网易云播放进度**：部分 Windows 客户端不上报总时长或手动拖动后的进度；LrcStudio 会以匹配歌词补全时长并用本地时钟平滑推演，但未上报的拖动仍可能导致偏移。
- **封面与缓存限制**：SMTC 缩略图保留原生尺寸（单张上限 16 MiB）；短边不足 `1600 px` 时并发查询网易云与 QQ 音乐，基于像素与空间相关性比对并在双源间择高分辨率（网易云原图 / 1600 / 1080 / 800 对比 QQ `T002M000` 原图 / 1200 / 800 / 500 / 300），缓存至 `data/cache/covers/`（单张上限 8 MiB）。无可用 SMTC 缩略图时严格按专辑/主唱/版本元数据唯一匹配。
- **QQ 音乐仅客户端曲目**：QQ 音乐桌面端搜索接口在无登录态下会触发部分服务端过滤；LrcStudio 已结合公开 smartbox 与网易云跨源补全，仅客户端可见的歌词仍可直接通过本地 `.qrc` 导入。
- **网易云第三方 SMTC 辅助工具**：独立的第三方项目如 [InfLink-rs](https://github.com/apoint123/inflink-rs)（专辑/封面/进度）与 [netease-smtc-inject](https://github.com/hashirinio-chan/netease-smtc-inject)（封面）可视客户端版本增强 SMTC 信息；LrcStudio 不会安装或加载它们。

---

## 技术栈

- **桌面框架**：[Tauri v2](https://v2.tauri.app/)（`single-instance` / `dialog` / `global-shortcut` / `opener`）
- **后端**：Rust · `tokio` · `reqwest` · `windows`（WinRT SMTC、注册表、DXGI 显卡、工作集回收）· `notify` · `flate2`
- **离线分词**：`lindera`（内嵌 IPADIC，懒加载 + 空闲释放）· `jmdict-furigana`
- **前端**：React 19 · TypeScript · Vite · `lucide-react`

---

## 开源协议与免责声明

- 本项目基于 [MIT License](LICENSE) 开源。
- 仅供个人学习、桌面歌词展示与本地歌词整理使用，第三方歌词、翻译与封面版权归原版权方及对应平台所有。
- 再次提醒：本项目主要由 **AI 生成**，按「现状（AS-IS）」提供，不附带任何形式的担保。
