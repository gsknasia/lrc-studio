# Module boundaries and maintenance

LrcStudio has two WebViews (main editor and desktop lyrics overlay) sharing a small typed playback/settings layer. The Rust backend owns player identity, timed lyric parsing, provider matching, and persistent files. Keep IPC command names and serialized data formats stable unless a migration is explicitly intended.

| Area | Primary modules |
| --- | --- |
| Cover commands | `commands/cover/`: catalog matching, allowlisted URLs and bounded downloads, cancellable resolution probes, download selection, and cache commands. |
| Lyric commands | `commands/search/`: manual online selection, local LRC/QRC import, and automatic track-change loading. |
| Cover storage | `storage/cover_cache/`: image header/size validation, stable cache identity, and synchronized index/blob operations. |
| Lyric formats | `model/lrc.rs` (main LRC/ELRC), `lrc_companion.rs` (timeline mapping), `lrc_quality.rs` (classification), `lrc_ruby.rs` (ruby). |
| Main search UI | `components/SearchTab.tsx` owns mode and request state; `components/search/` renders lyrics, cover grid and controlled lightbox. |
| Cover rendering | `hooks/useCoverArt.ts` orchestrates recording-scoped state; `coverLookup.ts`, `coverSampling.ts`, and `coverSelection.ts` handle request caching, image sampling and matching. |

Concurrency invariants: keep settings locks off Win32 UI calls and slow disk/network work; capture the playing recording and library before long operations; revalidate before committing; do not write into a previous recording or library after a switch. Treat malformed provider/local content as untrusted, enforce bounded reads and exact timeline arithmetic. Preserve cache IDs, disk layout, and timestamp/offset semantics.

Testing:
- `npm run build` type-checks and builds both WebViews.
- `npm test` runs portable frontend unit tests. `npm run test:all` additionally runs isolated Chrome/Edge DOM fixtures for viewing-mode transitions and search interactions (`CHROME_BIN` can select a local browser).
- Windows CI runs the Rust unit suite, compiles integration tests, builds the Tauri binary and NSIS installer, and packages the portable ZIP. Live provider integration tests are opt-in; do not require network/provider availability for ordinary CI.

## Audit follow-up invariants

- Automatic matches must not conflate explicit version/guest credits, plain title extensions, or verified and unverified recordings. A translated-title fallback is still allowed for explicit cross-script translations.
- The cover cache uses a mutation epoch and ordered mutation lock. Reset/clear invalidates pending writes; transient manual-cover read failures cannot authorize automatic fallback. Production image requests are restricted to catalog domains.
- Ruby single-line edits use the original companion offset coordinate space, refuse malformed/over-limit source files before rewriting, and escape literal backslashes, braces and pipes. Untagged preserved companions retain their prior offset when a primary LRC offset changes.
- Durable imports may succeed independently of playback publication; stale operations may not publish over a new track/library. The overlay advances timed word fills via CSS variables, renders only on line changes, and sleeps through gaps.
