export type Locale = "zh-Hans" | "zh-Hant" | "ja" | "en";
export type LanguagePreference = "auto" | Locale;

export function resolveLocale(pref?: string | null): Locale {
  if (pref === "zh-Hans" || pref === "zh-Hant" || pref === "ja" || pref === "en") {
    return pref;
  }
  const nav =
    (typeof navigator !== "undefined" && (navigator.language || navigator.languages?.[0])) ||
    "en";
  const lower = nav.toLowerCase();
  if (lower.startsWith("ja")) return "ja";
  if (
    lower.includes("hant") ||
    lower.startsWith("zh-tw") ||
    lower.startsWith("zh-hk") ||
    lower.startsWith("zh-mo")
  ) {
    return "zh-Hant";
  }
  if (lower.startsWith("zh")) return "zh-Hans";
  return "en";
}

export function fmt(template: string, vars: Record<string, string | number>): string {
  return template.replace(/\{(\w+)\}/g, (_, k) =>
    vars[k] !== undefined ? String(vars[k]) : `{${k}}`,
  );
}

export interface Messages {
  // Common
  cancel: string;
  search: string;
  searching: string;
  unknownArtist: string;
  manualImportDefaultTitle: string;

  // Sidebar: Now Playing & Nav & Library
  waitingPlayback: string;
  openPlayerHint: string;
  statusPlaying: string;
  statusPaused: string;
  statusNoSmtc: string;
  lyricTypeVerbatim: string;
  lyricTypeLine: string;
  lyricTypePlain: string;
  offsetLabel: string;
  playerGlobalOffsetLabel: string;
  playerOtherLabel: string;
  offsetPendingHint: string;
  switchToViewingBtn: string;
  switchToEditBtn: string;
  switchToEditShort: string;
  viewingMainLabel: string;
  viewingMainSizeTitle: string;
  viewingTransSizeTitle: string;
  viewingBlurBtn: string;
  smtcHintPrefix: string;
  smtcHintBold: string;
  smtcHintSuffix: string;
  navLyrics: string;
  navSearch: string;
  navFiles: string;
  navSettings: string;
  libraryTitle: string;
  jumpToPlayingTitle: string;
  openLyricsRootTitle: string;
  libraryEmpty: string;

  // Topbar
  noLyricsLoaded: string;
  rubyNeedsFixBadge: string;
  matchingBadge: string;
  openSongFolderTitle: string;
  lyricsFolderBtn: string;
  uiZoomTooltip: string;
  uiZoomResetTooltip: string;
  overlayToggleTitle: string;
  overlayBtn: string;
  overlayLockTitle: string;
  lockedBtn: string;
  lockBtn: string;

  // Tab 1: Lyrics & Ruby
  emptyLyricsTitle: string;
  emptyLyricsDesc: string;
  manualSearchBtn: string;
  importLocalLrcBtn: string;
  lyricSubbarHint: string;
  refreshRubyBtn: string;
  syncRomajiBtn: string;
  aiTemplateBtn: string;
  rubyWarningText: string;
  regenerateAllRubyBtn: string;
  clickToEditRubyTitle: string;
  mismatchIntercepted: string;
  mismatchExpected: string;
  mismatchActual: string;
  fixLineRubyBtn: string;

  // Tab 2: Multi-source Search
  searchCardTitle: string;
  searchPlaceholder: string;
  sourceQQ: string;
  sourceNetEase: string;
  sourceLrclib: string;
  verbatimCapableBadge: string;
  albumPrefix: string;
  previewBtn: string;
  hidePreviewBtn: string;
  previewLoading: string;
  previewLineCount: string;
  previewHasTrans: string;
  previewIssueUnsynced: string;
  previewIssueCreditsOnly: string;
  previewIssueInstrumental: string;
  previewIssueEmpty: string;
  previewNoLines: string;
  fetchingBtn: string;
  applyAndSaveBtn: string;
  libraryEditTitle: string;
  libraryPlayTitle: string;
  libraryPlayingTitle: string;
  detachedEditingHint: string;
  returnToPlayingBtn: string;
  toastSwitchedOverlay: string;
  toastPreviewFailed: string;

  // Tab 3: Local Files & Manual Import
  filesCardTitle: string;
  generateAiTemplateBtn: string;
  openFolderBtn: string;
  fileTabLyric: string;
  fileTabTrans: string;
  fileTabRuby: string;
  fileTabRoma: string;
  rawTextareaPlaceholder: string;
  rawHintRuby: string;
  rawHintTrans: string;
  rawHintDefault: string;
  copyAllBtn: string;
  saveAndReloadBtn: string;
  importCardTitle: string;
  pickLocalFileBtn: string;
  importTitleLabel: string;
  importTitlePlaceholder: string;
  importArtistLabel: string;
  importArtistPlaceholder: string;
  importTextareaPlaceholder: string;
  importAndSaveBtn: string;

  // Tab 4: Settings
  previewTag: string;
  previewTransSample: string;
  secOverlayTitle: string;
  secOverlaySub: string;
  toggleRubyTitle: string;
  toggleRubyDesc: string;
  toggleRomajiTitle: string;
  toggleRomajiDesc: string;
  toggleTransTitle: string;
  toggleTransDesc: string;
  toggleDualTitle: string;
  toggleDualDesc: string;
  posModeTitle: string;
  posModeDesc: string;
  posBottomCenter: string;
  posTopCenter: string;
  posCustom: string;
  edgeMarginTitle: string;
  edgeMarginDesc: string;

  secTypoTitle: string;
  secTypoSub: string;
  typoMain: string;
  typoRuby: string;
  typoRomaji: string;
  typoTrans: string;
  typoNext: string;
  followMainFont: string;
  sizeInputTitle: string;
  fontSearchPlaceholder: string;
  fontCustomApply: string;
  fontPreviewSample: string;

  secColorTitle: string;
  secColorSub: string;
  colorActive: string;
  colorInactive: string;
  colorStroke: string;
  bgOpacityTitle: string;
  bgOpacityDesc: string;

  secAppTitle: string;
  secAppSub: string;
  languageTitle: string;
  languageDesc: string;
  languageAuto: string;
  uiScaleTitle: string;
  uiScaleDesc: string;
  uiFontTitle: string;
  uiFontDesc: string;
  closeActionTitle: string;
  closeActionDesc: string;
  closeActionTray: string;
  closeActionExit: string;
  smtcTargetTitle: string;
  smtcTargetDesc: string;
  smtcAuto: string;
  smtcQQ: string;
  smtcNetEase: string;
  smtcApple: string;
  lyricSourceTitle: string;
  lyricSourceDesc: string;
  lyricSourceNetEase: string;
  lyricSourceQQ: string;
  globalOffsetTitle: string;
  globalOffsetDesc: string;
  autoRubyTitle: string;
  autoRubyDesc: string;
  autoRomajiTitle: string;
  autoRomajiDesc: string;
  lyricsDirTitle: string;
  lyricsDirDesc: string;
  openDirBtn: string;
  searchLogBtn: string;
  searchLogTitle: string;
  footnoteShortcutPrefix: string;
  footnoteShortcutSuffix: string;
  footnoteSmtcPrefix: string;
  footnoteNoSmtc: string;

  // Ruby Modal
  rubyModalTitle: string;
  rubyModalBase: string;
  rubyModalRange: string;
  rubyModalInputLabel: string;
  rubyModalGlobalCheck: string;
  rubyModalSave: string;

  // Toasts
  toastSaveSettingsFailed: string;
  toastNoSearchResults: string;
  toastSearchFailed: string;
  toastSwitchedSource: string;
  toastFetchFailed: string;
  toastPasteLrcFirst: string;
  toastQrcDecrypted: string;
  toastQrcDecryptFailed: string;
  toastImported: string;
  toastImportFailed: string;
  toastSavedRaw: string;
  toastSaveFailed: string;
  toastRegeneratedRuby: string;
  toastRegenerateRubyFailed: string;
  toastRegeneratedRomaji: string;
  toastRegenerateRomajiFailed: string;
  toastFixedLineRuby: string;
  toastFixFailed: string;
  toastUpdatedRuby: string;
  toastUpdateRubyFailed: string;
  toastExportedAndCopied: string;
  toastExportedPath: string;
  toastExportFailed: string;
  toastEmptyCannotCopy: string;
  toastCopiedRaw: string;
  toastCopyFailed: string;
  toastOffsetFailed: string;
  toastLoadSongFailed: string;
  toastOpenedLog: string;
  toastOpenLogFailed: string;

  // Desktop Overlay
  overlayDrag: string;
  overlayUnpinTitle: string;
  overlayPinnedBottom: string;
  overlayPinnedTop: string;
  overlayPinBottomTitle: string;
  overlayPinBottom: string;
  overlayAdvance100Title: string;
  overlayDelay100Title: string;
  overlayRuby: string;
  overlayRomaji: string;
  overlayTrans: string;
  overlayDual: string;
  overlayShrinkFontTitle: string;
  overlayGrowFontTitle: string;
  overlayOpenMainTitle: string;
  overlayToolbarLockTitle: string;
  overlayLock: string;
  overlayNoLyricsSuffix: string;
  overlayIdleWaiting: string;
}

const ZH_HANS: Messages = {
  cancel: "取消",
  search: "搜索",
  searching: "搜索中...",
  unknownArtist: "未知歌手",
  manualImportDefaultTitle: "手动导入歌曲",

  waitingPlayback: "等待播放音乐...",
  openPlayerHint: "请打开音乐播放器播放歌曲",
  statusPlaying: "● 播放中",
  statusPaused: "❚❚ 已暂停",
  statusNoSmtc: "未检测到 SMTC",
  lyricTypeVerbatim: "逐字",
  lyricTypeLine: "逐行",
  lyricTypePlain: "纯文本",
  offsetLabel: "时间轴偏移: {offset}ms",
  playerGlobalOffsetLabel: "{player} 全局: {offset}ms",
  playerOtherLabel: "通用播放器",
  offsetPendingHint: "待保存",
  switchToViewingBtn: "观看模式",
  switchToEditBtn: "编辑模式",
  switchToEditShort: "编辑",
  viewingMainLabel: "词",
  viewingMainSizeTitle: "调节观看页主歌词与注音大小（支持 Ctrl+滚轮）",
  viewingTransSizeTitle: "调节翻译中文字号（同时同步桌面歌词）",
  viewingBlurBtn: "景深",
  smtcHintPrefix: "若播放器正在播放却未连接，请确认已开启",
  smtcHintBold: "「系统媒体传输控件 (SMTC)」",
  smtcHintSuffix: "，或在设置中切换监听目标。",
  navLyrics: "歌词注音",
  navSearch: "搜词换源",
  navFiles: "文件导入",
  navSettings: "桌面设置",
  libraryTitle: "本地已保存歌词 ({count})",
  jumpToPlayingTitle: "跳转到当前播放歌曲",
  openLyricsRootTitle: "打开本地歌词根目录",
  libraryEmpty: "暂无本地缓存，播放歌曲或手动导入后将自动保存到本地。",

  noLyricsLoaded: "未加载歌词",
  rubyNeedsFixBadge: "注音待校准",
  matchingBadge: "匹配中...",
  openSongFolderTitle: "打开本曲本地文件夹（方便拖给 AI 翻译或修改）",
  lyricsFolderBtn: "歌词目录",
  uiZoomTooltip: "缩放主界面（支持 Ctrl+滚轮 或 Ctrl+± / Ctrl+0）",
  uiZoomResetTooltip: "点击重置 100%",
  overlayToggleTitle: "显示 / 隐藏桌面歌词",
  overlayBtn: "桌面歌词",
  overlayLockTitle: "锁定 / 解锁鼠标穿透 (Ctrl+Shift+L)",
  lockedBtn: "已锁定",
  lockBtn: "穿透锁定",

  emptyLyricsTitle: "等待加载歌词",
  emptyLyricsDesc:
    "在 QQ 音乐、网易云音乐、Apple Music 等播放器播放歌曲后将自动优先匹配本地歌词库，其次抓取歌词并保存到本地（支持 Apple Music 跨区英文/音译歌名自动反查）。你也可以前往「搜词换源」手动搜索，或在「文件导入」中粘贴自定义 LRC。",
  manualSearchBtn: "手动搜索歌词",
  importLocalLrcBtn: "导入本地 LRC",
  lyricSubbarHint: "点任意汉字词可微调注音 · 外部保存 .lrc 自动热重载",
  refreshRubyBtn: "刷新注音",
  syncRomajiBtn: "同步音译",
  aiTemplateBtn: "AI 翻译模板",
  rubyWarningText:
    "检测到 ruby.lrc 中部分行的原文字符与 lyric.lrc 不完全一致。为防止标错字符，已自动拦截失配行，请点击下方单行修复或重新生成注音。",
  regenerateAllRubyBtn: "全部重新生成",
  clickToEditRubyTitle: "点击修改该词读音",
  mismatchIntercepted: "防错标已拦截",
  mismatchExpected: "期望原文：",
  mismatchActual: "实际 ruby.lrc：",
  fixLineRubyBtn: "重新生成此行注音",

  searchCardTitle: "多源在线歌词搜索（网易云 YRC / QQ 音乐 QRC / LRCLIB）",
  searchPlaceholder: "输入歌名 + 歌手，如：夜に駆ける YOASOBI",
  sourceQQ: "QQ 音乐",
  sourceNetEase: "网易云",
  sourceLrclib: "LRCLIB",
  verbatimCapableBadge: "支持逐字",
  albumPrefix: "专辑：",
  previewBtn: "预览",
  hidePreviewBtn: "收起",
  previewLoading: "预览加载中...",
  previewLineCount: "共 {count} 行",
  previewHasTrans: "含翻译",
  previewIssueUnsynced: "无有效时间轴（全 00:00 / 纯文本）",
  previewIssueCreditsOnly: "仅含词曲制作人员，无正文歌词",
  previewIssueInstrumental: "纯音乐占位歌词",
  previewIssueEmpty: "无有效歌词内容",
  previewNoLines: "无可预览的歌词行",
  fetchingBtn: "拉取中...",
  applyAndSaveBtn: "选用并保存到本地",
  libraryEditTitle: "点击仅在主窗口查看/编辑，不影响当前桌面播放",
  libraryPlayTitle: "切换到桌面歌词播放",
  libraryPlayingTitle: "当前正在桌面歌词播放",
  detachedEditingHint: "正在独立编辑其他曲目（桌面歌词仍在播放：{title}）",
  returnToPlayingBtn: "回到正在播放",
  toastSwitchedOverlay: "已切换桌面歌词播放：{title}",
  toastPreviewFailed: "预览失败: {err}",

  filesCardTitle: "本地歌词与伴随文件直编（{folder}）",
  generateAiTemplateBtn: "生成 AI 翻译模板",
  openFolderBtn: "打开文件夹",
  fileTabLyric: "lyric.lrc (原文/逐字)",
  fileTabTrans: "trans.lrc (翻译 · AI友好)",
  fileTabRuby: "ruby.lrc (汉字注音 · 严格校验)",
  fileTabRoma: "roma.lrc (音译/罗马音)",
  rawTextareaPlaceholder: "该伴随文件暂未创建，输入内容并点击保存即可生成...",
  rawHintRuby: "格式：{汉字|读音}。保存后将逐字符校验，若原文字符不匹配会自动拦截不错标。",
  rawHintTrans: "纯净逐行时间戳，推荐直接把本文件发给 AI 翻译后粘贴回这里或直接覆盖原文件。",
  rawHintDefault: "修改并保存后会立即刷新主界面与桌面歌词。",
  copyAllBtn: "复制全文",
  saveAndReloadBtn: "保存并热重载",
  importCardTitle: "手动添加 / 导入本地 LRC 或加密 QRC 歌词",
  pickLocalFileBtn: "选择本地文件 (.lrc / .qrc)",
  importTitleLabel: "歌曲名（默认绑定当前播放歌曲）",
  importTitlePlaceholder: "输入歌曲名",
  importArtistLabel: "歌手",
  importArtistPlaceholder: "输入歌手名",
  importTextareaPlaceholder: "粘贴标准 LRC、Enhanced LRC（逐字）、明文/十六进制 QRC，或直接点右上角选择本地未解密 .qrc 文件自动解密...",
  importAndSaveBtn: "导入并保存到本地库",

  previewTag: "桌面歌词实时预览",
  previewTransSample: "像是沉溺溶化一般",
  secOverlayTitle: "桌面歌词显示与定位",
  secOverlaySub: "自定义展示层级与屏幕停靠位置",
  toggleRubyTitle: "日语汉字注音 (Ruby)",
  toggleRubyDesc: "在汉字上方精准显示假名读音",
  toggleRomajiTitle: "音译 / 罗马音",
  toggleRomajiDesc: "显示官方音译或自动罗马音行",
  toggleTransTitle: "翻译歌词",
  toggleTransDesc: "优先读取本地 trans.lrc 翻译",
  toggleDualTitle: "双行预览",
  toggleDualDesc: "下方柔暗显示即将唱到的下一句",
  posModeTitle: "窗口定位模式",
  posModeDesc: "吸底模式自动避开任务栏并随高分屏缩放居中",
  posBottomCenter: "任务栏上方",
  posTopCenter: "屏幕中上方",
  posCustom: "自由拖动",
  edgeMarginTitle: "距边缘间距",
  edgeMarginDesc: "调节歌词条距离任务栏或屏幕顶部的垂直留白",

  secTypoTitle: "字体与字号排版",
  secTypoSub: "每层独立选择本机字体与字号（输入框支持回车确认）",
  typoMain: "主歌词",
  typoRuby: "日语注音",
  typoRomaji: "音译罗马音",
  typoTrans: "翻译歌词",
  typoNext: "下一句预览",
  followMainFont: "跟随主歌词字体",
  sizeInputTitle: "输入 {min}~{max} 后按回车确认",
  fontSearchPlaceholder: "搜索本机 {count} 款字体（如：萝莉、雅黑、Gothic），回车可直接套用...",
  fontCustomApply: "直接应用自定义字体名：{query}",
  fontPreviewSample: "夜に駆ける 歌词",

  secColorTitle: "色彩与质感",
  secColorSub: "点击色卡即可调色",
  colorActive: "逐字高亮色",
  colorInactive: "未唱歌词色",
  colorStroke: "描边 / 阴影色",
  bgOpacityTitle: "解锁态底板透明度",
  bgOpacityDesc: "锁定穿透后底板会自动全透明，仅保留纯文字",

  secAppTitle: "主界面与系统行为",
  secAppSub: "语言、缩放、播放器捕获与本地歌词库",
  languageTitle: "界面语言",
  languageDesc: "切换主界面、桌面歌词工具栏与窗口标题语言",
  languageAuto: "跟随系统",
  uiScaleTitle: "主界面整体缩放",
  uiScaleDesc: "支持 Ctrl + 滚轮、Ctrl + ± / 0 快速调整",
  uiFontTitle: "主界面字体",
  uiFontDesc: "自定义应用主窗口全局显示字体",
  closeActionTitle: "关闭主面板时",
  closeActionDesc: "最小化到托盘后桌面歌词继续运行，点击右下角系统托盘图标可重新打开主界面",
  closeActionTray: "最小化到托盘",
  closeActionExit: "退出程序",
  smtcTargetTitle: "SMTC 捕获目标",
  smtcTargetDesc:
    "自动识别优先监听音乐播放器（QQ / 网易云 / Apple Music），避免被浏览器抢占；Apple Music 跨区英文/音译歌名自动反查原名",
  smtcAuto: "自动识别",
  smtcQQ: "QQ 音乐",
  smtcNetEase: "网易云",
  smtcApple: "Apple Music",
  lyricSourceTitle: "歌词优先源",
  lyricSourceDesc: "默认优先使用网易云音乐歌词与翻译；若无有效时间轴则自动由 QQ 音乐补位",
  lyricSourceNetEase: "网易云音乐 (推荐)",
  lyricSourceQQ: "QQ 音乐",
  globalOffsetTitle: "全局时间轴偏移",
  globalOffsetDesc: "正值提前、负值延后，叠加于每首歌独立偏移之上",
  autoRubyTitle: "新歌自动生成日语汉字注音",
  autoRubyDesc: "仅对含日语假名的歌曲自动生成 ruby.lrc",
  autoRomajiTitle: "自动补全罗马音音译",
  autoRomajiDesc: "无官方音译时基于注音自动生成 roma.lrc",
  lyricsDirTitle: "本地歌词保存目录",
  lyricsDirDesc: "所有下载与修改后的 lyric / trans / ruby / roma 文件均保存在此目录",
  openDirBtn: "打开目录",
  searchLogBtn: "搜索日志",
  searchLogTitle: "打开搜索匹配诊断日志 data/logs/search.log",
  footnoteShortcutPrefix: "全局快捷键：",
  footnoteShortcutSuffix: " 锁定 / 解锁桌面歌词穿透",
  footnoteSmtcPrefix: "SMTC 会话：",
  footnoteNoSmtc: "暂无活跃会话",

  rubyModalTitle: "微调汉字注音",
  rubyModalBase: "原词：",
  rubyModalRange: "(字符范围 [{start}, {end}])",
  rubyModalInputLabel: "假名读音（留空则移除该词注音）",
  rubyModalGlobalCheck: "同时加入全局自定义词典",
  rubyModalSave: "保存到 ruby.lrc",

  toastSaveSettingsFailed: "保存设置失败: {err}",
  toastNoSearchResults: "未搜索到相关歌曲，可尝试简化关键词",
  toastSearchFailed: "搜索失败: {err}",
  toastSwitchedSource: "已切换并保存歌词 ({source})",
  toastFetchFailed: "拉取歌词失败: {err}",
  toastPasteLrcFirst: "请先粘贴 LRC / QRC 歌词内容或选择本地文件",
  toastQrcDecrypted: "已自动解密本地 QRC 歌词（共 {count} 行），确认歌名歌手后点下方保存即可",
  toastQrcDecryptFailed: "QRC 解密失败: {err}",
  toastImported: "已导入并保存到本地歌词库",
  toastImportFailed: "导入失败: {err}",
  toastSavedRaw: "已保存 {kind}.lrc 并严格校验热重载",
  toastSaveFailed: "保存失败: {err}",
  toastRegeneratedRuby: "已重新生成日语汉字注音 (ruby.lrc)",
  toastRegenerateRubyFailed: "生成注音失败: {err}",
  toastRegeneratedRomaji: "已基于当前注音重新生成音译 (roma.lrc)",
  toastRegenerateRomajiFailed: "生成音译失败: {err}",
  toastFixedLineRuby: "已修复第 {line} 行注音对齐",
  toastFixFailed: "修复失败: {err}",
  toastUpdatedRuby: "已更新注音并写入 ruby.lrc",
  toastUpdateRubyFailed: "更新注音失败: {err}",
  toastExportedAndCopied: "已生成 AI 翻译模板 (trans.lrc) 并复制到剪贴板，可直接粘贴给 AI！",
  toastExportedPath: "已生成 AI 翻译模板: {path}",
  toastExportFailed: "生成失败: {err}",
  toastEmptyCannotCopy: "当前文件为空，无法复制",
  toastCopiedRaw: "已复制 {kind}.lrc 全部内容到剪贴板",
  toastCopyFailed: "复制失败: {err}",
  toastOffsetFailed: "调整偏移失败: {err}",
  toastLoadSongFailed: "加载失败: {err}",
  toastOpenedLog: "已打开日志目录 ({path})",
  toastOpenLogFailed: "打开日志失败: {err}",

  overlayDrag: "拖动",
  overlayUnpinTitle: "点击切回自由拖动",
  overlayPinnedBottom: "已吸底",
  overlayPinnedTop: "已吸顶",
  overlayPinBottomTitle: "固定在屏幕中下方（任务栏上方居中）",
  overlayPinBottom: "中下固定",
  overlayAdvance100Title: "歌词提前 100ms",
  overlayDelay100Title: "歌词延后 100ms",
  overlayRuby: "注音",
  overlayRomaji: "音译",
  overlayTrans: "翻译",
  overlayDual: "双行",
  overlayShrinkFontTitle: "缩小字体",
  overlayGrowFontTitle: "放大字体",
  overlayOpenMainTitle: "打开主窗口",
  overlayToolbarLockTitle: "锁定鼠标穿透 (Ctrl+Shift+L 解锁)",
  overlayLock: "锁定",
  overlayNoLyricsSuffix: "（暂无歌词）",
  overlayIdleWaiting: "LrcStudio · 等待音乐播放器播放中...",
};

const ZH_HANT: Messages = {
  cancel: "取消",
  search: "搜尋",
  searching: "搜尋中...",
  unknownArtist: "未知歌手",
  manualImportDefaultTitle: "手動匯入歌曲",

  waitingPlayback: "等待播放音樂...",
  openPlayerHint: "請開啟音樂播放器播放歌曲",
  statusPlaying: "● 播放中",
  statusPaused: "❚❚ 已暫停",
  statusNoSmtc: "未偵測到 SMTC",
  lyricTypeVerbatim: "逐字",
  lyricTypeLine: "逐行",
  lyricTypePlain: "純文字",
  offsetLabel: "時間軸偏移: {offset}ms",
  playerGlobalOffsetLabel: "{player} 全域: {offset}ms",
  playerOtherLabel: "一般播放器",
  offsetPendingHint: "待儲存",
  switchToViewingBtn: "觀看模式",
  switchToEditBtn: "編輯模式",
  switchToEditShort: "編輯",
  viewingMainLabel: "詞",
  viewingMainSizeTitle: "調整觀看頁主歌詞與注音大小（支援 Ctrl+滾輪）",
  viewingTransSizeTitle: "調整翻譯中文字號（同時同步桌面歌詞）",
  viewingBlurBtn: "景深",
  smtcHintPrefix: "若播放器正在播放卻未連線，請確認已開啟",
  smtcHintBold: "「系統媒體傳輸控制 (SMTC)」",
  smtcHintSuffix: "，或在設定中切換監聽目標。",
  navLyrics: "歌詞注音",
  navSearch: "搜詞換源",
  navFiles: "檔案匯入",
  navSettings: "桌面設定",
  libraryTitle: "本機已儲存歌詞 ({count})",
  jumpToPlayingTitle: "跳轉至目前播放歌曲",
  openLyricsRootTitle: "開啟本機歌詞根目錄",
  libraryEmpty: "尚無本機快取，播放歌曲或手動匯入後將自動儲存至本機。",

  noLyricsLoaded: "未載入歌詞",
  rubyNeedsFixBadge: "注音待校準",
  matchingBadge: "比對中...",
  openSongFolderTitle: "開啟此曲本機資料夾（方便交給 AI 翻譯或編輯）",
  lyricsFolderBtn: "歌詞目錄",
  uiZoomTooltip: "縮放主介面（支援 Ctrl+滾輪 或 Ctrl+± / Ctrl+0）",
  uiZoomResetTooltip: "點擊重設為 100%",
  overlayToggleTitle: "顯示 / 隱藏桌面歌詞",
  overlayBtn: "桌面歌詞",
  overlayLockTitle: "鎖定 / 解鎖滑鼠穿透 (Ctrl+Shift+L)",
  lockedBtn: "已鎖定",
  lockBtn: "穿透鎖定",

  emptyLyricsTitle: "等待載入歌詞",
  emptyLyricsDesc:
    "在 QQ 音樂、網易雲音樂、Apple Music 等播放器播放歌曲後，將自動優先載入本機歌詞庫，其次擷取歌詞並儲存至本機（支援 Apple Music 跨區英文／音譯歌名自動反查）。你也可前往「搜詞換源」手動搜尋，或在「檔案匯入」貼上自訂 LRC。",
  manualSearchBtn: "手動搜尋歌詞",
  importLocalLrcBtn: "匯入本機 LRC",
  lyricSubbarHint: "點擊任意漢字詞即可微調讀音 · 外部儲存 .lrc 自動熱重載",
  refreshRubyBtn: "重新注音",
  syncRomajiBtn: "同步音譯",
  aiTemplateBtn: "AI 翻譯範本",
  rubyWarningText:
    "偵測到 ruby.lrc 中部分行的原文與 lyric.lrc 不完全一致。為避免錯標字元，已自動攔截不符行，請點擊下方單行修復或全部重新產生注音。",
  regenerateAllRubyBtn: "全部重新產生",
  clickToEditRubyTitle: "點擊修改此詞讀音",
  mismatchIntercepted: "防錯標已攔截",
  mismatchExpected: "預期原文：",
  mismatchActual: "實際 ruby.lrc：",
  fixLineRubyBtn: "重新產生此行注音",

  searchCardTitle: "多源線上歌詞搜尋（網易雲 YRC / QQ 音樂 QRC / LRCLIB）",
  searchPlaceholder: "輸入歌名 + 歌手，例如：夜に駆ける YOASOBI",
  sourceQQ: "QQ 音樂",
  sourceNetEase: "網易雲",
  sourceLrclib: "LRCLIB",
  verbatimCapableBadge: "支援逐字",
  albumPrefix: "專輯：",
  previewBtn: "預覽",
  hidePreviewBtn: "收起",
  previewLoading: "預覽載入中...",
  previewLineCount: "共 {count} 行",
  previewHasTrans: "含翻譯",
  previewIssueUnsynced: "無有效時間軸（全 00:00／純文字）",
  previewIssueCreditsOnly: "僅含詞曲製作人員，無正文歌詞",
  previewIssueInstrumental: "純音樂佔位歌詞",
  previewIssueEmpty: "無有效歌詞內容",
  previewNoLines: "無可預覽的歌詞行",
  fetchingBtn: "擷取中...",
  applyAndSaveBtn: "選用並儲存至本機",
  libraryEditTitle: "點擊僅於主視窗檢視／編輯，不影響目前桌面播放",
  libraryPlayTitle: "切換至桌面歌詞播放",
  libraryPlayingTitle: "目前正於桌面歌詞播放",
  detachedEditingHint: "正在獨立編輯其他曲目（桌面歌詞仍播放中：{title}）",
  returnToPlayingBtn: "回到播放中",
  toastSwitchedOverlay: "已切換桌面歌詞播放：{title}",
  toastPreviewFailed: "預覽失敗: {err}",

  filesCardTitle: "本機歌詞與伴隨檔案編輯（{folder}）",
  generateAiTemplateBtn: "產生 AI 翻譯範本",
  openFolderBtn: "開啟資料夾",
  fileTabLyric: "lyric.lrc (原文／逐字)",
  fileTabTrans: "trans.lrc (翻譯 · AI 友善)",
  fileTabRuby: "ruby.lrc (漢字注音 · 嚴格校驗)",
  fileTabRoma: "roma.lrc (音譯／羅馬音)",
  rawTextareaPlaceholder: "此伴隨檔案尚未建立，輸入內容並點擊儲存即可產生...",
  rawHintRuby: "格式：{漢字|讀音}。儲存後將逐字元校驗，若原文不符會自動攔截以防錯標。",
  rawHintTrans: "純淨逐行時間戳，建議直接交給 AI 翻譯後貼回此處或直接覆蓋原檔案。",
  rawHintDefault: "修改並儲存後會立即更新主介面與桌面歌詞。",
  copyAllBtn: "複製全文",
  saveAndReloadBtn: "儲存並熱重載",
  importCardTitle: "手動新增 / 匯入本機 LRC 或加密 QRC 歌詞",
  pickLocalFileBtn: "選擇本機檔案 (.lrc / .qrc)",
  importTitleLabel: "歌曲名稱（預設綁定目前播放曲目）",
  importTitlePlaceholder: "輸入歌曲名稱",
  importArtistLabel: "歌手",
  importArtistPlaceholder: "輸入歌手名稱",
  importTextareaPlaceholder: "貼上標準 LRC、Enhanced LRC（逐字）、明文／十六進位 QRC，或點右上角直接選擇本機未解密 .qrc 自動解密...",
  importAndSaveBtn: "匯入並儲存至本機庫",

  previewTag: "桌面歌詞即時預覽",
  previewTransSample: "彷彿沉溺融化一般",
  secOverlayTitle: "桌面歌詞顯示與定位",
  secOverlaySub: "自訂顯示層級與螢幕停靠位置",
  toggleRubyTitle: "日語漢字注音 (Ruby)",
  toggleRubyDesc: "在漢字上方精準顯示假名讀音",
  toggleRomajiTitle: "音譯 / 羅馬音",
  toggleRomajiDesc: "顯示官方音譯或自動產生的羅馬音",
  toggleTransTitle: "翻譯歌詞",
  toggleTransDesc: "優先讀取本機 trans.lrc 翻譯",
  toggleDualTitle: "雙行預覽",
  toggleDualDesc: "下方柔和顯示即將唱到的下一句",
  posModeTitle: "視窗定位模式",
  posModeDesc: "置底模式自動避開工作列並隨高解析螢幕置中",
  posBottomCenter: "工作列上方",
  posTopCenter: "螢幕中上方",
  posCustom: "自由拖曳",
  edgeMarginTitle: "邊緣留白間距",
  edgeMarginDesc: "調整歌詞列距離工作列或螢幕頂部的垂直留白",

  secTypoTitle: "字體與字號排版",
  secTypoSub: "每層可獨立選擇系統字體與字號（輸入框按 Enter 確認）",
  typoMain: "主歌詞",
  typoRuby: "日語注音",
  typoRomaji: "音譯羅馬音",
  typoTrans: "翻譯歌詞",
  typoNext: "下一句預覽",
  followMainFont: "跟隨主歌詞字體",
  sizeInputTitle: "輸入 {min}~{max} 後按 Enter 確認",
  fontSearchPlaceholder: "搜尋本機 {count} 款字體（如：正黑、Gothic），按 Enter 亦可套用...",
  fontCustomApply: "直接套用自訂字體名稱：{query}",
  fontPreviewSample: "夜に駆ける 歌詞",

  secColorTitle: "色彩與質感",
  secColorSub: "點擊色票即可選色",
  colorActive: "逐字高亮色",
  colorInactive: "未唱歌詞色",
  colorStroke: "描邊 / 陰影色",
  bgOpacityTitle: "解鎖態底板透明度",
  bgOpacityDesc: "鎖定穿透後底板會自動全透明，僅保留純文字",

  secAppTitle: "主介面與系統行為",
  secAppSub: "介面語言、縮放、播放器監聽與本機歌詞庫",
  languageTitle: "介面語言",
  languageDesc: "切換主介面、桌面歌詞工具列與視窗標題語言",
  languageAuto: "跟隨系統",
  uiScaleTitle: "主介面整體縮放",
  uiScaleDesc: "支援 Ctrl + 滾輪、Ctrl + ± / 0 快速調整",
  uiFontTitle: "主介面字體",
  uiFontDesc: "自訂主視窗全域顯示字體",
  closeActionTitle: "關閉主面板時",
  closeActionDesc: "最小化至系統匣後桌面歌詞會繼續運作，點擊右下角系統匣圖示即可重新開啟主介面",
  closeActionTray: "最小化至系統匣",
  closeActionExit: "結束程式",
  smtcTargetTitle: "SMTC 監聽目標",
  smtcTargetDesc:
    "自動辨識會優先監聽音樂播放器（QQ / 網易雲 / Apple Music），避免被瀏覽器搶佔；Apple Music 跨區英文／音譯歌名將自動反查原名",
  smtcAuto: "自動辨識",
  smtcQQ: "QQ 音樂",
  smtcNetEase: "網易雲",
  smtcApple: "Apple Music",
  lyricSourceTitle: "歌詞優先來源",
  lyricSourceDesc: "預設優先採用網易雲音樂歌詞與翻譯；若無有效時間軸則自動由 QQ 音樂補位",
  lyricSourceNetEase: "網易雲音樂 (推薦)",
  lyricSourceQQ: "QQ 音樂",
  globalOffsetTitle: "全域時間軸偏移",
  globalOffsetDesc: "正值提前、負值延後，會疊加於單曲獨立偏移之上",
  autoRubyTitle: "新歌自動產生日語漢字注音",
  autoRubyDesc: "僅對含日語假名的歌曲自動產生 ruby.lrc",
  autoRomajiTitle: "自動補全羅馬音音譯",
  autoRomajiDesc: "無官方音譯時依據注音自動產生 roma.lrc",
  lyricsDirTitle: "本機歌詞儲存目錄",
  lyricsDirDesc: "所有下載與修改後的 lyric / trans / ruby / roma 檔案皆儲存於此",
  openDirBtn: "開啟目錄",
  searchLogBtn: "搜尋日誌",
  searchLogTitle: "開啟搜尋比對診斷日誌 data/logs/search.log",
  footnoteShortcutPrefix: "全域快速鍵：",
  footnoteShortcutSuffix: " 鎖定 / 解鎖桌面歌詞穿透",
  footnoteSmtcPrefix: "SMTC 工作階段：",
  footnoteNoSmtc: "目前無作用中工作階段",

  rubyModalTitle: "微調漢字注音",
  rubyModalBase: "原詞：",
  rubyModalRange: "(字元範圍 [{start}, {end}])",
  rubyModalInputLabel: "假名讀音（留空即移除此詞注音）",
  rubyModalGlobalCheck: "同時加入全域自訂詞典",
  rubyModalSave: "儲存至 ruby.lrc",

  toastSaveSettingsFailed: "儲存設定失敗: {err}",
  toastNoSearchResults: "查無相關歌曲，建議簡化關鍵字再試",
  toastSearchFailed: "搜尋失敗: {err}",
  toastSwitchedSource: "已切換並儲存歌詞 ({source})",
  toastFetchFailed: "擷取歌詞失敗: {err}",
  toastPasteLrcFirst: "請先貼上 LRC / QRC 歌詞內容或選擇本機檔案",
  toastQrcDecrypted: "已自動解密本機 QRC 歌詞（共 {count} 行），確認歌名歌手後點擊下方儲存即可",
  toastQrcDecryptFailed: "QRC 解密失敗: {err}",
  toastImported: "已匯入並儲存至本機歌詞庫",
  toastImportFailed: "匯入失敗: {err}",
  toastSavedRaw: "已儲存 {kind}.lrc 並完成嚴格校驗重載",
  toastSaveFailed: "儲存失敗: {err}",
  toastRegeneratedRuby: "已重新產生日語漢字注音 (ruby.lrc)",
  toastRegenerateRubyFailed: "產生注音失敗: {err}",
  toastRegeneratedRomaji: "已依目前注音重新產生音譯 (roma.lrc)",
  toastRegenerateRomajiFailed: "產生音譯失敗: {err}",
  toastFixedLineRuby: "已修復第 {line} 行注音對齊",
  toastFixFailed: "修復失敗: {err}",
  toastUpdatedRuby: "已更新注音並寫入 ruby.lrc",
  toastUpdateRubyFailed: "更新注音失敗: {err}",
  toastExportedAndCopied: "已產生 AI 翻譯範本 (trans.lrc) 並複製到剪貼簿，可直接貼給 AI！",
  toastExportedPath: "已產生 AI 翻譯範本: {path}",
  toastExportFailed: "產生失敗: {err}",
  toastEmptyCannotCopy: "目前檔案為空，無法複製",
  toastCopiedRaw: "已複製 {kind}.lrc 全部內容至剪貼簿",
  toastCopyFailed: "複製失敗: {err}",
  toastOffsetFailed: "調整偏移失敗: {err}",
  toastLoadSongFailed: "載入失敗: {err}",
  toastOpenedLog: "已開啟日誌目錄 ({path})",
  toastOpenLogFailed: "開啟日誌失敗: {err}",

  overlayDrag: "拖曳",
  overlayUnpinTitle: "點擊切回自由拖曳",
  overlayPinnedBottom: "已置底",
  overlayPinnedTop: "已置頂",
  overlayPinBottomTitle: "固定於螢幕中下方（工作列上方置中）",
  overlayPinBottom: "中下固定",
  overlayAdvance100Title: "歌詞提前 100ms",
  overlayDelay100Title: "歌詞延後 100ms",
  overlayRuby: "注音",
  overlayRomaji: "音譯",
  overlayTrans: "翻譯",
  overlayDual: "雙行",
  overlayShrinkFontTitle: "縮小字體",
  overlayGrowFontTitle: "放大字體",
  overlayOpenMainTitle: "開啟主視窗",
  overlayToolbarLockTitle: "鎖定滑鼠穿透 (Ctrl+Shift+L 解鎖)",
  overlayLock: "鎖定",
  overlayNoLyricsSuffix: "（暫無歌詞）",
  overlayIdleWaiting: "LrcStudio · 等待音樂播放器播放中...",
};

const JA: Messages = {
  cancel: "キャンセル",
  search: "検索",
  searching: "検索中...",
  unknownArtist: "不明なアーティスト",
  manualImportDefaultTitle: "手動インポート曲",

  waitingPlayback: "再生を待機中...",
  openPlayerHint: "音楽プレイヤーで曲を再生してください",
  statusPlaying: "● 再生中",
  statusPaused: "❚❚ 一時停止",
  statusNoSmtc: "SMTC 未検出",
  lyricTypeVerbatim: "逐字",
  lyricTypeLine: "行単位",
  lyricTypePlain: "テキスト",
  offsetLabel: "タイミング補正: {offset}ms",
  playerGlobalOffsetLabel: "{player} 全体: {offset}ms",
  playerOtherLabel: "その他プレイヤー",
  offsetPendingHint: "保存待ち",
  switchToViewingBtn: "鑑賞モード",
  switchToEditBtn: "編集モード",
  switchToEditShort: "編集",
  viewingMainLabel: "詞",
  viewingMainSizeTitle: "鑑賞画面のメイン歌詞サイズを調整（Ctrl+ホイール対応）",
  viewingTransSizeTitle: "翻訳フォントサイズを調整（デスクトップ歌詞にも反映）",
  viewingBlurBtn: "ぼかし",
  smtcHintPrefix: "再生中なのに連携されない場合は、プレイヤー設定で",
  smtcHintBold: "「システムメディアコントロール (SMTC)」",
  smtcHintSuffix: "を有効にするか、設定で監視対象を切り替えてください。",
  navLyrics: "歌詞・ルビ",
  navSearch: "歌詞検索",
  navFiles: "ファイル",
  navSettings: "設定",
  libraryTitle: "ローカル保存済み ({count})",
  jumpToPlayingTitle: "再生中の曲へジャンプ",
  openLyricsRootTitle: "ローカル歌詞フォルダを開く",
  libraryEmpty: "保存済みの歌詞はありません。再生または手動インポートで自動保存されます。",

  noLyricsLoaded: "歌詞未読み込み",
  rubyNeedsFixBadge: "ルビ要確認",
  matchingBadge: "検索中...",
  openSongFolderTitle: "この曲のフォルダを開く（AI 翻訳や直接編集に便利）",
  lyricsFolderBtn: "フォルダ",
  uiZoomTooltip: "メイン画面のズーム（Ctrl+ホイール / Ctrl+± / Ctrl+0）",
  uiZoomResetTooltip: "クリックで 100% にリセット",
  overlayToggleTitle: "デスクトップ歌詞の表示 / 非表示",
  overlayBtn: "デスクトップ歌詞",
  overlayLockTitle: "クリックスルーのロック / 解除 (Ctrl+Shift+L)",
  lockedBtn: "ロック中",
  lockBtn: "ロック",

  emptyLyricsTitle: "歌詞の読み込みを待機中",
  emptyLyricsDesc:
    "QQ Music・NetEase Cloud Music・Apple Music などで曲を再生すると、まずローカルライブラリを優先し、見つからない場合はオンラインから自動取得して保存します（Apple Music の海外ストア英語・ローマ字表記も原題へ自動解決）。手動検索や LRC インポートも可能です。",
  manualSearchBtn: "手動で歌詞を検索",
  importLocalLrcBtn: "ローカル LRC をインポート",
  lyricSubbarHint: "漢字をクリックして読みを編集可能 · 外部で .lrc を保存すると即座に反映",
  refreshRubyBtn: "ルビ再生成",
  syncRomajiBtn: "ローマ字同期",
  aiTemplateBtn: "AI 翻訳テンプレート",
  rubyWarningText:
    "ruby.lrc の一部行の本文が lyric.lrc と一致しません。誤った振り仮名を防ぐため該当行を保留しています。下のボタンから単行修復または全体再生成を行ってください。",
  regenerateAllRubyBtn: "すべて再生成",
  clickToEditRubyTitle: "クリックして読みを編集",
  mismatchIntercepted: "不一致のため保護",
  mismatchExpected: "期待する原文：",
  mismatchActual: "実際の ruby.lrc：",
  fixLineRubyBtn: "この行のルビを再生成",

  searchCardTitle: "オンライン歌詞検索（NetEase YRC / QQ Music QRC / LRCLIB）",
  searchPlaceholder: "曲名 + アーティスト名を入力（例：夜に駆ける YOASOBI）",
  sourceQQ: "QQ Music",
  sourceNetEase: "NetEase",
  sourceLrclib: "LRCLIB",
  verbatimCapableBadge: "逐字対応",
  albumPrefix: "アルバム：",
  previewBtn: "プレビュー",
  hidePreviewBtn: "閉じる",
  previewLoading: "読み込み中...",
  previewLineCount: "全 {count} 行",
  previewHasTrans: "翻訳あり",
  previewIssueUnsynced: "有効なタイムラインなし（全 00:00 / テキストのみ）",
  previewIssueCreditsOnly: "作詞・作曲クレジットのみで歌詞本文なし",
  previewIssueInstrumental: "インストゥルメンタル表記のみ",
  previewIssueEmpty: "有効な歌詞がありません",
  previewNoLines: "プレビュー可能な行がありません",
  fetchingBtn: "取得中...",
  applyAndSaveBtn: "適用して保存",
  libraryEditTitle: "クリックでメイン画面のみ表示・編集（デスクトップ再生は継続）",
  libraryPlayTitle: "デスクトップ歌詞の再生をこの曲へ切替",
  libraryPlayingTitle: "現在デスクトップ歌詞で再生中",
  detachedEditingHint: "別曲を編集中（デスクトップ歌詞は再生中：{title}）",
  returnToPlayingBtn: "再生中の曲へ戻る",
  toastSwitchedOverlay: "デスクトップ歌詞を切り替えました：{title}",
  toastPreviewFailed: "プレビュー取得失敗: {err}",

  filesCardTitle: "ローカル歌詞・関連ファイル編集（{folder}）",
  generateAiTemplateBtn: "AI 翻訳テンプレート生成",
  openFolderBtn: "フォルダを開く",
  fileTabLyric: "lyric.lrc (原文 / 逐字)",
  fileTabTrans: "trans.lrc (翻訳 · AI 向け)",
  fileTabRuby: "ruby.lrc (ルビ · 厳密検証)",
  fileTabRoma: "roma.lrc (ローマ字)",
  rawTextareaPlaceholder: "このファイルはまだ作成されていません。入力して保存すると作成されます...",
  rawHintRuby: "形式：{漢字|よみ}。保存時に1文字ずつ検証し、原文と一致しない行は誤表記を防止します。",
  rawHintTrans: "行単位のタイムスタンプ形式。そのまま AI に渡して翻訳し、貼り付けて保存できます。",
  rawHintDefault: "保存するとメイン画面とデスクトップ歌詞へ即座に反映されます。",
  copyAllBtn: "全文コピー",
  saveAndReloadBtn: "保存して再読み込み",
  importCardTitle: "ローカル LRC / 暗号化 QRC 歌詞の追加・インポート",
  pickLocalFileBtn: "ファイルを選択 (.lrc / .qrc)",
  importTitleLabel: "曲名（空欄なら再生中の曲に紐付け）",
  importTitlePlaceholder: "曲名を入力",
  importArtistLabel: "アーティスト",
  importArtistPlaceholder: "アーティスト名を入力",
  importTextareaPlaceholder: "標準 LRC・Enhanced LRC・平文/HEX QRC を貼り付けるか、右上から未復号のローカル .qrc を選んで自動復号...",
  importAndSaveBtn: "インポートして保存",

  previewTag: "デスクトップ歌詞ライブプレビュー",
  previewTransSample: "まるで沈み溶けていくように",
  secOverlayTitle: "デスクトップ歌詞の表示と位置",
  secOverlaySub: "表示レイヤーと画面上の固定位置をカスタマイズ",
  toggleRubyTitle: "漢字の振り仮名 (Ruby)",
  toggleRubyDesc: "漢字の上に読み仮名を正確に表示",
  toggleRomajiTitle: "ローマ字 / 音訳",
  toggleRomajiDesc: "公式音訳または自動生成ローマ字を表示",
  toggleTransTitle: "翻訳歌詞",
  toggleTransDesc: "ローカルの trans.lrc を優先表示",
  toggleDualTitle: "2 行プレビュー",
  toggleDualDesc: "次に歌う行を下部に薄く予告表示",
  posModeTitle: "配置モード",
  posModeDesc: "下部固定ではタスクバーを自動で避け、DPI に合わせて中央配置",
  posBottomCenter: "タスクバー上",
  posTopCenter: "画面上部中央",
  posCustom: "自由移動",
  edgeMarginTitle: "端からの余白",
  edgeMarginDesc: "タスクバーまたは画面上端からの垂直マージンを調整",

  secTypoTitle: "フォントと文字サイズ",
  secTypoSub: "レイヤーごとにシステムフォントとサイズを設定（数値入力は Enter で確定）",
  typoMain: "メイン歌詞",
  typoRuby: "振り仮名",
  typoRomaji: "ローマ字",
  typoTrans: "翻訳歌詞",
  typoNext: "次行プレビュー",
  followMainFont: "メイン歌詞と同じ",
  sizeInputTitle: "{min}〜{max} を入力して Enter で確定",
  fontSearchPlaceholder: "{count} 種のシステムフォントを検索（例：Yu Gothic、Meiryo）...",
  fontCustomApply: "入力したフォント名を適用：{query}",
  fontPreviewSample: "夜に駆ける 歌詞",

  secColorTitle: "カラーと質感",
  secColorSub: "カラースウォッチをクリックして変更",
  colorActive: "ハイライト色",
  colorInactive: "未再生テキスト色",
  colorStroke: "縁取り / 影の色",
  bgOpacityTitle: "ロック解除時の背景透明度",
  bgOpacityDesc: "ロック時は背景が完全透明になり文字のみ表示されます",

  secAppTitle: "画面とシステム動作",
  secAppSub: "言語、ズーム、プレイヤー連携、保存先フォルダ",
  languageTitle: "表示言語",
  languageDesc: "メイン画面・デスクトップ歌詞・ウィンドウタイトルの言語を切替",
  languageAuto: "システムに合わせる",
  uiScaleTitle: "メイン画面のズーム倍率",
  uiScaleDesc: "Ctrl + ホイール / Ctrl + ± / Ctrl + 0 でも調整可能",
  uiFontTitle: "メイン画面フォント",
  uiFontDesc: "メインウィンドウ全体の表示フォントを設定",
  closeActionTitle: "メイン画面を閉じる時の動作",
  closeActionDesc: "トレイに最小化するとデスクトップ歌詞はそのまま継続し、トレイアイコンから再表示できます",
  closeActionTray: "トレイに最小化",
  closeActionExit: "アプリを終了",
  smtcTargetTitle: "SMTC 監視対象プレイヤー",
  smtcTargetDesc:
    "自動判定は音楽プレイヤー（QQ / NetEase / Apple Music）を優先しブラウザ動画の割り込みを防止。Apple Music の英訳・ローマ字曲名も自動解決",
  smtcAuto: "自動判定",
  smtcQQ: "QQ Music",
  smtcNetEase: "NetEase",
  smtcApple: "Apple Music",
  lyricSourceTitle: "優先歌詞ソース",
  lyricSourceDesc: "既定で NetEase の歌詞と翻訳を優先し、タイムラインが無い場合は QQ Music で補完",
  lyricSourceNetEase: "NetEase (推奨)",
  lyricSourceQQ: "QQ Music",
  globalOffsetTitle: "全体タイミング補正",
  globalOffsetDesc: "正の値で早く、負の値で遅く表示（曲ごとの補正に加算）",
  autoRubyTitle: "新曲で漢字ルビを自動生成",
  autoRubyDesc: "仮名を含む日本語楽曲のみ ruby.lrc を自動生成",
  autoRomajiTitle: "ローマ字を自動補完",
  autoRomajiDesc: "公式音訳が無い場合にルビから roma.lrc を生成",
  lyricsDirTitle: "ローカル歌詞保存フォルダ",
  lyricsDirDesc: "取得・編集した lyric / trans / ruby / roma ファイルはすべてここに保存されます",
  openDirBtn: "フォルダを開く",
  searchLogBtn: "検索ログ",
  searchLogTitle: "検索診断ログ data/logs/search.log を開く",
  footnoteShortcutPrefix: "グローバルショートカット：",
  footnoteShortcutSuffix: " デスクトップ歌詞のロック切替",
  footnoteSmtcPrefix: "SMTC セッション：",
  footnoteNoSmtc: "アクティブなセッションなし",

  rubyModalTitle: "漢字ルビの編集",
  rubyModalBase: "対象語：",
  rubyModalRange: "(文字範囲 [{start}, {end}])",
  rubyModalInputLabel: "読み仮名（空欄にするとルビを削除）",
  rubyModalGlobalCheck: "グローバルカスタム辞書にも登録",
  rubyModalSave: "ruby.lrc に保存",

  toastSaveSettingsFailed: "設定の保存に失敗しました: {err}",
  toastNoSearchResults: "該当する曲が見つかりません。キーワードを短くして再試行してください",
  toastSearchFailed: "検索に失敗しました: {err}",
  toastSwitchedSource: "歌詞を切り替え保存しました ({source})",
  toastFetchFailed: "歌詞の取得に失敗しました: {err}",
  toastPasteLrcFirst: "LRC / QRC の内容を貼り付けるかファイルを選択してください",
  toastQrcDecrypted: "ローカル QRC を自動復号しました（{count} 行）。曲名を確認して保存してください",
  toastQrcDecryptFailed: "QRC の復号に失敗しました: {err}",
  toastImported: "インポートしてローカルライブラリに保存しました",
  toastImportFailed: "インポートに失敗しました: {err}",
  toastSavedRaw: "{kind}.lrc を保存し検証・再読み込みしました",
  toastSaveFailed: "保存に失敗しました: {err}",
  toastRegeneratedRuby: "漢字ルビ (ruby.lrc) を再生成しました",
  toastRegenerateRubyFailed: "ルビ生成に失敗しました: {err}",
  toastRegeneratedRomaji: "現在のルビからローマ字 (roma.lrc) を再生成しました",
  toastRegenerateRomajiFailed: "ローマ字生成に失敗しました: {err}",
  toastFixedLineRuby: "{line} 行目のルビ整列を修復しました",
  toastFixFailed: "修復に失敗しました: {err}",
  toastUpdatedRuby: "ルビを更新し ruby.lrc に保存しました",
  toastUpdateRubyFailed: "ルビ更新に失敗しました: {err}",
  toastExportedAndCopied: "AI 翻訳テンプレート (trans.lrc) を生成しクリップボードへコピーしました！",
  toastExportedPath: "AI 翻訳テンプレートを生成しました: {path}",
  toastExportFailed: "テンプレート生成に失敗しました: {err}",
  toastEmptyCannotCopy: "内容が空のためコピーできません",
  toastCopiedRaw: "{kind}.lrc の全文をコピーしました",
  toastCopyFailed: "コピーに失敗しました: {err}",
  toastOffsetFailed: "タイミング補正の更新に失敗しました: {err}",
  toastLoadSongFailed: "読み込みに失敗しました: {err}",
  toastOpenedLog: "ログフォルダを開きました ({path})",
  toastOpenLogFailed: "ログを開けませんでした: {err}",

  overlayDrag: "移動",
  overlayUnpinTitle: "クリックで自由移動へ戻す",
  overlayPinnedBottom: "下部固定",
  overlayPinnedTop: "上部固定",
  overlayPinBottomTitle: "画面下部中央（タスクバー上）に固定",
  overlayPinBottom: "下部固定",
  overlayAdvance100Title: "歌詞を 100ms 早める",
  overlayDelay100Title: "歌詞を 100ms 遅らせる",
  overlayRuby: "ルビ",
  overlayRomaji: "ローマ字",
  overlayTrans: "翻訳",
  overlayDual: "2行",
  overlayShrinkFontTitle: "文字を小さく",
  overlayGrowFontTitle: "文字を大きく",
  overlayOpenMainTitle: "メイン画面を開く",
  overlayToolbarLockTitle: "クリックスルーをロック (Ctrl+Shift+L で解除)",
  overlayLock: "ロック",
  overlayNoLyricsSuffix: "（歌詞なし）",
  overlayIdleWaiting: "LrcStudio · 音楽の再生を待機中...",
};

const EN: Messages = {
  cancel: "Cancel",
  search: "Search",
  searching: "Searching...",
  unknownArtist: "Unknown Artist",
  manualImportDefaultTitle: "Imported Track",

  waitingPlayback: "Waiting for playback...",
  openPlayerHint: "Start playing a song in your music player",
  statusPlaying: "● Playing",
  statusPaused: "❚❚ Paused",
  statusNoSmtc: "No SMTC",
  lyricTypeVerbatim: "Verbatim",
  lyricTypeLine: "Line",
  lyricTypePlain: "Plain",
  offsetLabel: "Offset: {offset}ms",
  playerGlobalOffsetLabel: "{player} Global: {offset}ms",
  playerOtherLabel: "Other Player",
  offsetPendingHint: "Pending",
  switchToViewingBtn: "Viewing",
  switchToEditBtn: "Edit Mode",
  switchToEditShort: "Edit",
  viewingMainLabel: "Text",
  viewingMainSizeTitle: "Adjust Viewing Mode main lyric & furigana size (Ctrl+Wheel supported)",
  viewingTransSizeTitle: "Adjust translation font size (syncs with Desktop Overlay)",
  viewingBlurBtn: "Blur",
  smtcHintPrefix: "If your player is playing but not detected, ensure",
  smtcHintBold: "System Media Transport Controls (SMTC)",
  smtcHintSuffix: "is enabled, or switch the SMTC target in Settings.",
  navLyrics: "Lyrics & Ruby",
  navSearch: "Search Source",
  navFiles: "Local Files",
  navSettings: "Settings",
  libraryTitle: "Saved Lyrics ({count})",
  jumpToPlayingTitle: "Jump to currently playing song",
  openLyricsRootTitle: "Open local lyrics directory",
  libraryEmpty: "No local lyrics yet. Tracks are saved automatically once matched or imported.",

  noLyricsLoaded: "No lyrics loaded",
  rubyNeedsFixBadge: "Ruby check",
  matchingBadge: "Matching...",
  openSongFolderTitle: "Open this track's local folder (easy to edit or send to AI)",
  lyricsFolderBtn: "Folder",
  uiZoomTooltip: "Zoom main UI (Ctrl+Wheel or Ctrl+± / Ctrl+0)",
  uiZoomResetTooltip: "Click to reset to 100%",
  overlayToggleTitle: "Show / Hide desktop lyrics overlay",
  overlayBtn: "Overlay",
  overlayLockTitle: "Lock / Unlock click-through (Ctrl+Shift+L)",
  lockedBtn: "Locked",
  lockBtn: "Click-through",

  emptyLyricsTitle: "Waiting for Lyrics",
  emptyLyricsDesc:
    "Play a song in QQ Music, NetEase Cloud Music, Apple Music, or any Windows SMTC player. LrcStudio checks your local library first, then fetches synced lyrics (including automatic cross-region title resolution for Apple Music). You can also search manually or import LRC/QRC files.",
  manualSearchBtn: "Manual Search",
  importLocalLrcBtn: "Import Local LRC",
  lyricSubbarHint: "Click any Kanji word to edit furigana · External .lrc edits hot-reload automatically",
  refreshRubyBtn: "Refresh Ruby",
  syncRomajiBtn: "Sync Romaji",
  aiTemplateBtn: "AI Trans Template",
  rubyWarningText:
    "Some lines in ruby.lrc do not match lyric.lrc character-for-character. Mismatched lines are blocked to prevent wrong furigana—fix individual lines below or regenerate all.",
  regenerateAllRubyBtn: "Regenerate All",
  clickToEditRubyTitle: "Click to edit furigana",
  mismatchIntercepted: "Misalignment Blocked",
  mismatchExpected: "Expected text: ",
  mismatchActual: "Actual ruby.lrc: ",
  fixLineRubyBtn: "Fix This Line",

  searchCardTitle: "Multi-Source Lyric Search (NetEase YRC / QQ Music QRC / LRCLIB)",
  searchPlaceholder: "Enter title + artist, e.g. 夜に駆ける YOASOBI",
  sourceQQ: "QQ Music",
  sourceNetEase: "NetEase",
  sourceLrclib: "LRCLIB",
  verbatimCapableBadge: "Verbatim",
  albumPrefix: "Album: ",
  previewBtn: "Preview",
  hidePreviewBtn: "Hide",
  previewLoading: "Loading preview...",
  previewLineCount: "{count} lines",
  previewHasTrans: "Translated",
  previewIssueUnsynced: "No valid timeline (all 00:00 / plain text)",
  previewIssueCreditsOnly: "Credits only (composer/lyricist, no lyrics)",
  previewIssueInstrumental: "Instrumental placeholder",
  previewIssueEmpty: "No usable lyric content",
  previewNoLines: "No lyric lines available to preview",
  fetchingBtn: "Fetching...",
  applyAndSaveBtn: "Apply & Save",
  libraryEditTitle: "Click to view/edit in main window without interrupting overlay playback",
  libraryPlayTitle: "Switch desktop overlay playback to this song",
  libraryPlayingTitle: "Currently playing on desktop overlay",
  detachedEditingHint: "Editing another track (overlay still playing: {title})",
  returnToPlayingBtn: "Back to Playing",
  toastSwitchedOverlay: "Switched overlay playback to: {title}",
  toastPreviewFailed: "Preview failed: {err}",

  filesCardTitle: "Local Lyric & Companion File Editor ({folder})",
  generateAiTemplateBtn: "Generate AI Template",
  openFolderBtn: "Open Folder",
  fileTabLyric: "lyric.lrc (Original / Verbatim)",
  fileTabTrans: "trans.lrc (Translation · AI-ready)",
  fileTabRuby: "ruby.lrc (Furigana · Strict Check)",
  fileTabRoma: "roma.lrc (Romaji / Translit)",
  rawTextareaPlaceholder: "This companion file does not exist yet. Type content and save to create it...",
  rawHintRuby: "Format: {Kanji|reading}. Validated character-by-character on save so furigana never misaligns.",
  rawHintTrans: "Clean line-level timestamps. Copy and paste straight to any AI to translate without breaking verbatim timings.",
  rawHintDefault: "Saving immediately reloads both the main window and desktop overlay.",
  copyAllBtn: "Copy All",
  saveAndReloadBtn: "Save & Reload",
  importCardTitle: "Add / Import Local LRC or Encrypted QRC Lyrics",
  pickLocalFileBtn: "Choose File (.lrc / .qrc)",
  importTitleLabel: "Track Title (binds to current playing track by default)",
  importTitlePlaceholder: "Enter track title",
  importArtistLabel: "Artist",
  importArtistPlaceholder: "Enter artist name",
  importTextareaPlaceholder: "Paste LRC, Enhanced LRC, plain/hex QRC, or pick an encrypted local .qrc file above to auto-decrypt...",
  importAndSaveBtn: "Import & Save Locally",

  previewTag: "Live Desktop Overlay Preview",
  previewTransSample: "As if sinking and melting away",
  secOverlayTitle: "Overlay Display & Positioning",
  secOverlaySub: "Customize visible lyric layers and screen docking",
  toggleRubyTitle: "Japanese Furigana (Ruby)",
  toggleRubyDesc: "Display kana readings accurately above Kanji",
  toggleRomajiTitle: "Romaji / Transliteration",
  toggleRomajiDesc: "Show official transliteration or auto-generated romaji",
  toggleTransTitle: "Translated Lyrics",
  toggleTransDesc: "Load local trans.lrc translations when available",
  toggleDualTitle: "Dual-Line Preview",
  toggleDualDesc: "Subtly preview the upcoming lyric line below",
  posModeTitle: "Window Docking Mode",
  posModeDesc: "Bottom Center automatically avoids the taskbar and centers on HiDPI screens",
  posBottomCenter: "Above Taskbar",
  posTopCenter: "Top Center",
  posCustom: "Free Drag",
  edgeMarginTitle: "Edge Margin",
  edgeMarginDesc: "Vertical padding from the taskbar or top edge of the screen",

  secTypoTitle: "Fonts & Typography",
  secTypoSub: "Customize system font and size per layer (press Enter to confirm numeric input)",
  typoMain: "Main Lyric",
  typoRuby: "Furigana",
  typoRomaji: "Romaji",
  typoTrans: "Translation",
  typoNext: "Next Line",
  followMainFont: "Follows Main Lyric font",
  sizeInputTitle: "Enter {min}–{max} and press Enter",
  fontSearchPlaceholder: "Search {count} installed fonts (e.g. Yu Gothic, Segoe UI)...",
  fontCustomApply: "Apply custom font name: {query}",
  fontPreviewSample: "夜に駆ける Lyrics",

  secColorTitle: "Colors & Backdrop",
  secColorSub: "Click any swatch to pick a color",
  colorActive: "Active Sweep",
  colorInactive: "Inactive Lyric",
  colorStroke: "Outline / Shadow",
  bgOpacityTitle: "Unlocked Backdrop Opacity",
  bgOpacityDesc: "Automatically becomes fully transparent when click-through lock is active",

  secAppTitle: "Interface & System Behavior",
  secAppSub: "Language, zoom, SMTC player capture, and local library",
  languageTitle: "Interface Language",
  languageDesc: "Switch UI language for the main window, overlay toolbar, and window title",
  languageAuto: "System",
  uiScaleTitle: "Main Window Zoom",
  uiScaleDesc: "Also supports Ctrl + Wheel and Ctrl + ± / 0 shortcuts",
  uiFontTitle: "Main Window Font",
  uiFontDesc: "Customize the global UI font of the main studio window",
  closeActionTitle: "When Closing Main Window",
  closeActionDesc: "Minimizing to tray keeps desktop lyrics running; click the tray icon to restore",
  closeActionTray: "Minimize to Tray",
  closeActionExit: "Exit App",
  smtcTargetTitle: "SMTC Capture Target",
  smtcTargetDesc:
    "Auto prefers music apps (QQ / NetEase / Apple Music) over browser tabs; Apple Music translated/romanized titles auto-resolve to originals",
  smtcAuto: "Auto",
  smtcQQ: "QQ Music",
  smtcNetEase: "NetEase",
  smtcApple: "Apple Music",
  lyricSourceTitle: "Preferred Lyric Source",
  lyricSourceDesc: "Prioritizes NetEase lyrics & translations by default; falls back to QQ Music if needed",
  lyricSourceNetEase: "NetEase (Default)",
  lyricSourceQQ: "QQ Music",
  globalOffsetTitle: "Global Timing Offset",
  globalOffsetDesc: "Positive advances, negative delays; combined with per-song offset",
  autoRubyTitle: "Auto-Generate Japanese Furigana",
  autoRubyDesc: "Automatically creates ruby.lrc for songs containing Japanese kana",
  autoRomajiTitle: "Auto-Fill Romaji Transliteration",
  autoRomajiDesc: "Generates roma.lrc from furigana when no official transliteration exists",
  lyricsDirTitle: "Local Lyrics Directory",
  lyricsDirDesc: "All downloaded and edited lyric / trans / ruby / roma files are stored here",
  openDirBtn: "Open Dir",
  searchLogBtn: "Search Log",
  searchLogTitle: "Open lyric match diagnostic log data/logs/search.log",
  footnoteShortcutPrefix: "Global hotkey: ",
  footnoteShortcutSuffix: " toggles overlay click-through lock",
  footnoteSmtcPrefix: "SMTC sessions: ",
  footnoteNoSmtc: "No active sessions",

  rubyModalTitle: "Edit Kanji Furigana",
  rubyModalBase: "Word: ",
  rubyModalRange: "(Char range [{start}, {end}])",
  rubyModalInputLabel: "Kana reading (leave blank to remove furigana)",
  rubyModalGlobalCheck: "Also save to global custom dictionary",
  rubyModalSave: "Save to ruby.lrc",

  toastSaveSettingsFailed: "Failed to save settings: {err}",
  toastNoSearchResults: "No matching tracks found; try a shorter query",
  toastSearchFailed: "Search failed: {err}",
  toastSwitchedSource: "Applied and saved lyrics ({source})",
  toastFetchFailed: "Failed to fetch lyrics: {err}",
  toastPasteLrcFirst: "Please paste LRC/QRC content or choose a local file first",
  toastQrcDecrypted: "Decrypted local QRC ({count} lines) — review title/artist and click Import & Save",
  toastQrcDecryptFailed: "Failed to decrypt QRC: {err}",
  toastImported: "Imported and saved to local library",
  toastImportFailed: "Import failed: {err}",
  toastSavedRaw: "Saved {kind}.lrc and reloaded with strict validation",
  toastSaveFailed: "Save failed: {err}",
  toastRegeneratedRuby: "Regenerated Japanese furigana (ruby.lrc)",
  toastRegenerateRubyFailed: "Failed to generate furigana: {err}",
  toastRegeneratedRomaji: "Regenerated romaji from current furigana (roma.lrc)",
  toastRegenerateRomajiFailed: "Failed to generate romaji: {err}",
  toastFixedLineRuby: "Fixed furigana alignment on line {line}",
  toastFixFailed: "Fix failed: {err}",
  toastUpdatedRuby: "Updated furigana and wrote to ruby.lrc",
  toastUpdateRubyFailed: "Failed to update furigana: {err}",
  toastExportedAndCopied: "Generated AI template (trans.lrc) & copied to clipboard!",
  toastExportedPath: "Generated AI template: {path}",
  toastExportFailed: "Failed to generate template: {err}",
  toastEmptyCannotCopy: "File is empty; nothing to copy",
  toastCopiedRaw: "Copied full {kind}.lrc to clipboard",
  toastCopyFailed: "Copy failed: {err}",
  toastOffsetFailed: "Failed to adjust offset: {err}",
  toastLoadSongFailed: "Failed to load track: {err}",
  toastOpenedLog: "Opened log directory ({path})",
  toastOpenLogFailed: "Failed to open log: {err}",

  overlayDrag: "Drag",
  overlayUnpinTitle: "Click to switch back to free drag",
  overlayPinnedBottom: "Docked Bottom",
  overlayPinnedTop: "Docked Top",
  overlayPinBottomTitle: "Dock bottom-center above taskbar",
  overlayPinBottom: "Dock Bottom",
  overlayAdvance100Title: "Advance lyrics by 100ms",
  overlayDelay100Title: "Delay lyrics by 100ms",
  overlayRuby: "Ruby",
  overlayRomaji: "Romaji",
  overlayTrans: "Trans",
  overlayDual: "Dual",
  overlayShrinkFontTitle: "Decrease font size",
  overlayGrowFontTitle: "Increase font size",
  overlayOpenMainTitle: "Open main studio window",
  overlayToolbarLockTitle: "Lock click-through (Ctrl+Shift+L to unlock)",
  overlayLock: "Lock",
  overlayNoLyricsSuffix: " (No lyrics)",
  overlayIdleWaiting: "LrcStudio · Waiting for music playback...",
};

export const DICTIONARIES: Record<Locale, Messages> = {
  "zh-Hans": ZH_HANS,
  "zh-Hant": ZH_HANT,
  ja: JA,
  en: EN,
};

export function getMessages(pref?: string | null): { locale: Locale; t: Messages } {
  const locale = resolveLocale(pref);
  return { locale, t: DICTIONARIES[locale] };
}
