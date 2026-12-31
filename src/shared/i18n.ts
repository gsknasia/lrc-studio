import { ZH_HANS } from "./locales/zh-Hans";
import { ZH_HANT } from "./locales/zh-Hant";
import { JA } from "./locales/ja";
import { EN } from "./locales/en";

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
  transportSeek: string;
  transportPrevious: string;
  transportPlay: string;
  transportPause: string;
  transportNext: string;
  transportFailed: string;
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
  viewingMainLabel: string;
  viewingMainSizeTitle: string;
  viewingTransSizeTitle: string;
  viewingBlurBtn: string;
  viewingMotionTitle: string;
  viewingMotionCalm: string;
  viewingMotionLively: string;
  viewingMotionReactive: string;
  viewingToggleLyricsTitle: string;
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
  statusAmbiguousBadge: string;
  statusRateLimitedBadge: string;
  statusNetworkErrorBadge: string;
  openSongFolderTitle: string;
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
  coverSearchCardTitle: string;
  searchTabLyrics: string;
  searchTabCover: string;
  coverSearchPlaceholder: string;
  coverSearchAlbumChip: string;
  coverCurrentTitle: string;
  coverNoArt: string;
  coverSourceSmtc: string;
  coverBadgeCached: string;
  coverBadgeManual: string;
  coverBadgeAlbum: string;
  coverUseBtn: string;
  coverCancelUseBtn: string;
  coverZoomHint: string;
  coverClosePreview: string;
  coverApplyingBtn: string;
  coverRematchBtn: string;
  coverNeedPlayingTrack: string;
  coverSearchEmptyHint: string;
  toastCoverNoResults: string;
  toastCoverApplied: string;
  toastCoverApplyFailed: string;
  toastCoverCanceled: string;
  toastCoverRematching: string;
  searchOverwrite: string;
  replaceTrans: string;
  replaceRoma: string;
  replaceRuby: string;
  coverSearching: string;
  coverNotFound: string;
  coverMismatch: string;
  coverUnreadable: string;
  coverNotLarger: string;
  albumCover: string;
  searchPlaceholder: string;
  sourceQQ: string;
  sourceNetEase: string;
  sourceLrclib: string;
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
  saveToLibraryOnlyBtn: string;
  confirmBindMismatch: string;
  bindMismatchVersion: string;
  bindMismatchTitle: string;
  bindMismatchArtist: string;
  bindMismatchAlbum: string;
  bindMismatchDuration: string;
  bindMismatchEvidence: string;
  toastSavedToLibraryOnly: string;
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
  reloadRaw: string;
  noMatchingRows: string;
  partialImport: string;
  duplicateSlot: string;
  draftUnavailable: string;
  draftRestored: string;
  companionWarning: string;
  discardDraft: string;
  saveAndReloadBtn: string;
  importCardTitle: string;
  pickLocalFileBtn: string;
  importTitleLabel: string;
  importTitlePlaceholder: string;
  importArtistLabel: string;
  importArtistPlaceholder: string;
  importTextareaPlaceholder: string;
  importSlotLyric: string;
  importSlotRoma: string;
  importSlotTrans: string;
  importRomaPlaceholder: string;
  importTransPlaceholder: string;
  importClearSlot: string;
  importAndSaveBtn: string;
  markNoLyricsBtn: string;
  unmarkNoLyricsBtn: string;
  noLyricsBadge: string;
  lyricTypeNoLyrics: string;
  toastMarkedNoLyrics: string;
  toastUnmarkedNoLyrics: string;
  toastNoLyricsFailed: string;
  toastQrcMultiLoaded: string;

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
  themeTitle: string;
  themeLight: string;
  themeDark: string;
  themeSystem: string;
  forceSeekTitle: string;
  forceSeekDesc: string;
  uiScaleTitle: string;
  uiScaleDesc: string;
  uiFontTitle: string;
  uiFontDesc: string;
  closeActionTitle: string;
  closeActionDesc: string;
  globalShortcutTitle: string;
  globalShortcutDesc: string;
  autoStartTitle: string;
  autoStartDesc: string;
  startMinimizedTitle: string;
  startMinimizedDesc: string;
  closeActionTray: string;
  closeActionExit: string;
  fpsLimitTitle: string;
  fpsLimitDesc: string;
  fpsLimitNative: string;
  gpuTitle: string;
  gpuDesc: string;
  gpuPrimary: string;
  gpuSystem: string;
  gpuRestartHint: string;
  gpuRestartNowBtn: string;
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
  resetLibraryTitle: string;
  resetLibraryDesc: string;
  resetLibraryBtn: string;
  resetLibraryResult: string;
  coverCacheTitle: string;
  coverCacheDesc: string;
  coverCacheClearBtn: string;
  coverCacheCleared: string;
  coverCacheClearFailed: string;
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
