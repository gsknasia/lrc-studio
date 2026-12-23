pub mod apple_resolve;
pub mod lrclib;
pub mod netease;
pub mod qrc_decrypt;
pub mod qqmusic;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use regex::Regex;
use reqwest::Client;

use crate::model::lrc::has_valid_timeline;
use crate::model::{LyricLine, LyricType, SearchCandidate};

#[derive(Debug, Clone)]
pub struct FetchedLyrics {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub lyric_type: LyricType,
    pub lines: Vec<LyricLine>,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AutoFetchOutcome {
    pub result: Result<FetchedLyrics, String>,
    pub diagnostic_log: String,
}

pub fn build_http_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(5))
        .connect_timeout(Duration::from_secs(3))
        .build()
        .expect("failed to build reqwest client")
}

/// Strip noisy parenthetical credits like `(feat. ...)`, `(ft. ...)`, `(Prod. ...)`, `(CV: ...)`
/// while preserving meaningful title parts such as `md (ay) ²`.
pub fn clean_title_for_search(title: &str) -> String {
    let credit_re = Regex::new(
        r"(?i)\s*[\(\[（【]\s*(?:feat\.?|ft\.?|featuring|prod\.?|produced\s+by|cv\s*[:：]|with\s+)[^)\]）】]*[\)\]）】]",
    )
    .unwrap();
    // Apply iteratively to handle nested parens like `(feat. 八波零音 (CV:yAmmy))`
    let mut s = title.trim().to_string();
    for _ in 0..3 {
        let next = credit_re.replace_all(&s, "").to_string();
        if next == s {
            break;
        }
        s = next;
    }
    // Also remove trailing unmatched `)` if nested parens left one behind
    while s.ends_with(')') && s.matches(')').count() > s.matches('(').count() {
        s.pop();
    }
    s.trim().to_string()
}

/// Strip trailing parenthetical translations that QQ Music appends to Japanese/foreign tracks,
/// e.g. `ノンブレス・オブリージュ (无呼吸义务Non-breath oblige)` -> `ノンブレス・オブリージュ`.
pub fn strip_trailing_paren(title: &str) -> String {
    let re = Regex::new(r"\s*[\(（][^()（）]{3,}[\)）]\s*$").unwrap();
    let stripped = re.replace(title.trim(), "").trim().to_string();
    if stripped.chars().count() >= 2 {
        stripped
    } else {
        title.trim().to_string()
    }
}

/// Further sanitize tricky symbols (`*`, `²`, `³`, `_`, etc.) into search-engine friendly text.
pub fn simplify_symbols(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '²' => out.push('2'),
            '³' => out.push('3'),
            '*' | '＊' | '_' | '/' | '\\' | '|' | '~' | '～' | '・' | '·' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Check whether an artist token is a generic compilation placeholder (e.g. `Various Artists`,
/// `群星`, `V.A.`, `Unknown Artist`) that should NEVER be used as a primary search artist
/// or penalize real singer matching.
pub fn is_generic_artist_placeholder(token: &str) -> bool {
    let lower = token.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    let compact: String = lower
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-' | '_'))
        .collect();
    matches!(
        compact.as_str(),
        "variousartists"
            | "variousartist"
            | "various"
            | "va"
            | "unknown"
            | "unknownartist"
            | "群星"
            | "华语群星"
            | "欧美群星"
            | "日本群星"
            | "日韩群星"
            | "韩国群星"
            | "纯音乐群星"
            | "网络群星"
            | "动漫群星"
            | "影视群星"
            | "合辑"
            | "未知歌手"
            | "未知艺术家"
            | "佚名"
    )
}

/// Extract clean individual artist tokens from a multi-artist SMTC string and optional `(feat. ...)` in title,
/// automatically excluding generic compilation placeholders (`Various Artists`, `群星`, `V.A.`, etc.).
pub fn extract_artist_tokens(artist: &str, title: &str) -> Vec<String> {
    let paren_re = Regex::new(r"[\(\[（【][^)\]）】]*[\)\]）】]").unwrap();
    let feat_re = Regex::new(r"(?i)(?:feat\.?|ft\.?|featuring|prod\.?)\s*([^)\]）】]+)").unwrap();

    let mut raw_parts: Vec<String> = Vec::new();
    for part in artist.split(['/', '、', '&', ',', ';', '×']) {
        let stripped = paren_re.replace_all(part, "");
        let t = stripped.trim();
        if !t.is_empty() && !is_generic_artist_placeholder(t) {
            raw_parts.push(t.to_string());
        }
        // Also capture inner alias inside parens if it's not a CV tag (e.g. `DEN-ON-BU (電音部)` -> `電音部`)
        for cap in paren_re.find_iter(part) {
            let inner = cap
                .as_str()
                .trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | '（' | '）' | '【' | '】'))
                .trim();
            if !inner.is_empty()
                && !inner.to_ascii_lowercase().starts_with("cv")
                && !is_generic_artist_placeholder(inner)
            {
                raw_parts.push(inner.to_string());
            }
        }
    }

    // Extract featured artists from title (e.g. `md (ay) ² (feat. 花隈千冬)` -> `花隈千冬`)
    for cap in feat_re.captures_iter(title) {
        let inner = cap[1].trim();
        for sub in inner.split(['/', '、', '&', ',']) {
            let cleaned = paren_re.replace_all(sub, "");
            let t = cleaned.trim();
            if !t.is_empty() && !is_generic_artist_placeholder(t) {
                raw_parts.push(t.to_string());
            }
        }
    }

    let mut seen = HashSet::new();
    raw_parts
        .into_iter()
        .filter(|s| seen.insert(normalize_key(s)))
        .collect()
}

/// Normalize text for fuzzy title/artist/album comparison.
pub fn normalize_key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            '²' => '2',
            '³' => '3',
            _ => c,
        })
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '-' | '_'
                        | '*'
                        | '＊'
                        | '('
                        | ')'
                        | '（'
                        | '）'
                        | '['
                        | ']'
                        | '【'
                        | '】'
                        | '\''
                        | '"'
                        | '’'
                        | '·'
                        | '・'
                        | '/'
                        | '\\'
                        | '&'
                        | '!'
                        | '?'
                        | '！'
                        | '？'
                        | '.'
                        | ','
                        | '、'
                        | ':'
                        | '：'
                )
        })
        .collect()
}

/// Compute character-level Dice similarity in `[0.0, 1.0]` between two normalized strings.
fn char_dice_similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let mut counts_a: HashMap<char, usize> = HashMap::new();
    let mut len_a = 0usize;
    for c in a.chars() {
        *counts_a.entry(c).or_insert(0) += 1;
        len_a += 1;
    }
    let mut overlap = 0usize;
    let mut len_b = 0usize;
    for c in b.chars() {
        len_b += 1;
        if let Some(cnt) = counts_a.get_mut(&c) {
            if *cnt > 0 {
                *cnt -= 1;
                overlap += 1;
            }
        }
    }
    (2.0 * overlap as f64) / ((len_a + len_b) as f64)
}

/// Check whether candidate title has genuine similarity to the expected title.
/// Prevents completely unrelated songs (e.g. `Sweet Sensation` for `md (ay) ²`) from ever passing!
pub fn title_similarity(expected_title: &str, cand_title: &str) -> f64 {
    let et_raw = normalize_key(expected_title);
    let ct_raw = normalize_key(cand_title);
    let et_core = normalize_key(&clean_title_for_search(expected_title));
    let ct_core = normalize_key(&clean_title_for_search(cand_title));
    let et_noparen = normalize_key(&strip_trailing_paren(&clean_title_for_search(expected_title)));
    let ct_noparen = normalize_key(&strip_trailing_paren(&clean_title_for_search(cand_title)));

    let pairs = [
        (&et_raw, &ct_raw),
        (&et_core, &ct_core),
        (&et_noparen, &ct_noparen),
        (&et_noparen, &ct_core),
        (&et_core, &ct_noparen),
        (&et_core, &ct_raw),
        (&et_raw, &ct_core),
    ];

    let mut best = 0.0f64;
    for (a, b) in pairs {
        if a.is_empty() || b.is_empty() {
            continue;
        }
        if a == b {
            return 1.0;
        }
        if a.contains(b.as_str()) || b.contains(a.as_str()) {
            let min_l = a.chars().count().min(b.chars().count()) as f64;
            let max_l = a.chars().count().max(b.chars().count()) as f64;
            let ratio = min_l / max_l.max(1.0);
            if ratio >= 0.45 {
                best = best.max(0.75 + 0.2 * ratio);
                continue;
            }
        }
        best = best.max(char_dice_similarity(a, b));
    }
    best
}

/// Score a candidate song while also checking optional localized/translated title & artist aliases
/// (e.g. NetEase `alia`/`tns` and `ar[].alias` for English/romaji Apple Music titles).
#[allow(clippy::too_many_arguments)]
pub fn score_candidate_with_aliases(
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
    cand_title: &str,
    cand_title_aliases: &[String],
    cand_artist: &str,
    cand_artist_aliases: &[String],
    cand_album: &str,
    cand_duration_ms: u64,
    verbatim_capable: bool,
) -> f64 {
    let combined_artist = if cand_artist_aliases.is_empty() {
        cand_artist.to_string()
    } else {
        format!("{} / {}", cand_artist, cand_artist_aliases.join(" / "))
    };
    let mut best = score_candidate(
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
        cand_title,
        &combined_artist,
        cand_album,
        cand_duration_ms,
        verbatim_capable,
    );
    for alias in cand_title_aliases {
        if alias.trim().is_empty() {
            continue;
        }
        let s = score_candidate(
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
            alias,
            &combined_artist,
            cand_album,
            cand_duration_ms,
            verbatim_capable,
        );
        if s > best {
            best = s;
        }
    }
    best
}

pub fn score_candidate(
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
    cand_title: &str,
    cand_artist: &str,
    cand_album: &str,
    cand_duration_ms: u64,
    verbatim_capable: bool,
) -> f64 {
    let mut score = 0.0;

    // 1. Title similarity (up to +55; heavy penalty if completely mismatched!)
    let t_sim = title_similarity(expected_title, cand_title);
    if t_sim >= 0.99 {
        score += 55.0;
    } else if t_sim >= 0.75 {
        score += 40.0 + (t_sim - 0.75) * 40.0;
    } else if t_sim >= 0.50 {
        score += 22.0 * t_sim;
    } else {
        score -= 35.0;
    }

    // 2. Artist token overlap (HIGHEST priority after title — different singers/covers have
    // different tempos & timings even for the same song or compilation album!).
    // Generic placeholders (`Various Artists`, `群星`, etc.) are filtered out of `exp_tokens`,
    // so compilation tracks never falsely penalize the actual singer.
    let exp_tokens = extract_artist_tokens(expected_artist, expected_title);
    let cand_tokens = extract_artist_tokens(cand_artist, cand_title);
    let ea_full = normalize_key(expected_artist);
    let ca_full = normalize_key(cand_artist);

    let mut artist_matched = false;
    if !exp_tokens.is_empty() && !cand_tokens.is_empty() {
        if !ea_full.is_empty() && ea_full == ca_full {
            score += 42.0;
            artist_matched = true;
        } else {
            let mut hits = 0usize;
            for et in &exp_tokens {
                let nek = normalize_key(et);
                if nek.is_empty() {
                    continue;
                }
                let matched_one = cand_tokens.iter().any(|ct| {
                    let nck = normalize_key(ct);
                    !nck.is_empty()
                        && (nek == nck
                            || (nek.chars().count() >= 3
                                && (nck.contains(&nek) || nek.contains(&nck))))
                });
                if matched_one {
                    hits += 1;
                }
            }
            if hits > 0 {
                let coverage = (hits as f64) / (exp_tokens.len().max(1) as f64);
                score += (26.0 + 14.0 * coverage).min(40.0);
                artist_matched = true;
            } else {
                // Heavy penalty when singer doesn't match at all (prevents picking another
                // singer's cover with different speed even if album name happens to match)
                score -= 30.0;
            }
        }
    }

    // 3. Album verification (secondary disambiguator AFTER artist — picks exact album edition
    // when the singer already matches, without overriding a singer mismatch!)
    let eal = normalize_key(&clean_title_for_search(expected_album));
    let cal = normalize_key(&clean_title_for_search(cand_album));
    let et_core = normalize_key(&clean_title_for_search(expected_title));

    if !eal.is_empty() && !cal.is_empty() {
        if eal == cal {
            score += 20.0;
        } else if (eal.chars().count() >= 3 && cal.contains(&eal))
            || (cal.chars().count() >= 3 && eal.contains(&cal))
        {
            score += 12.0;
        } else if eal != et_core && cal != et_core {
            score -= if artist_matched { 6.0 } else { 16.0 };
        }
    }

    // 4. Penalize unwanted remix/live/instrumental/ver mismatches if not in expected title
    let lower_cand = cand_title.to_lowercase();
    let lower_exp = expected_title.to_lowercase();
    for tag in [
        "live",
        "伴奏",
        "instrumental",
        "off vocal",
        "karaoke",
        "dj",
        "remix",
        "ver.",
    ] {
        if lower_cand.contains(tag) && !lower_exp.contains(tag) {
            score -= 20.0;
        }
    }

    // 5. Duration proximity (crucial when the same song has fast/slow/short/full versions!)
    if expected_duration_ms > 0 && cand_duration_ms > 0 {
        let diff = expected_duration_ms.abs_diff(cand_duration_ms);
        if diff <= 1500 {
            score += 22.0;
        } else if diff <= 3500 {
            score += 12.0;
        } else if diff <= 8000 {
            score += 2.0;
        } else {
            score -= 24.0;
        }
    }

    if verbatim_capable {
        score += 4.0;
    }
    score
}

/// Fast domestic-first concurrent search against QQ Music and NetEase Cloud Music only.
/// Avoids slow overseas LRCLIB latency during automatic track switching!
pub async fn search_qq_and_netease(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Vec<SearchCandidate> {
    let (qq_res, ncm_res) = tokio::join!(
        qqmusic::search(
            client,
            query,
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
        ),
        netease::search(
            client,
            query,
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
        ),
    );

    let mut all = Vec::new();
    if let Ok(mut list) = qq_res {
        all.append(&mut list);
    }
    if let Ok(mut list) = ncm_res {
        all.append(&mut list);
    }

    dedup_and_sort_candidates(&mut all);
    all
}

/// Manual search: prioritizes QQ Music & NetEase (fast), only includes LRCLIB if needed
/// or within a short timeout so manual searches also feel snappy.
pub async fn search_all(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Vec<SearchCandidate> {
    let mut all = search_qq_and_netease(
        client,
        query,
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
    )
    .await;

    // Only query overseas LRCLIB as a fallback if QQ + NetEase returned very few results
    if all.len() < 3 {
        if let Ok(Ok(mut lrc_list)) = tokio::time::timeout(
            Duration::from_millis(2500),
            lrclib::search(
                client,
                query,
                expected_title,
                expected_artist,
                expected_album,
                expected_duration_ms,
            ),
        )
        .await
        {
            all.append(&mut lrc_list);
            dedup_and_sort_candidates(&mut all);
        }
    }

    all
}

fn dedup_and_sort_candidates(all: &mut Vec<SearchCandidate>) {
    all.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut seen = HashSet::new();
    all.retain(|c| seen.insert(format!("{}:{}", c.source, c.source_id)));
}

pub async fn fetch_candidate(
    client: &Client,
    cand: &SearchCandidate,
) -> Result<FetchedLyrics, String> {
    let mut res = match cand.source.as_str() {
        "qqmusic" => {
            qqmusic::fetch_lyrics(
                client,
                &cand.source_id,
                &cand.title,
                &cand.artist,
                &cand.album,
                cand.duration_ms,
            )
            .await
        }
        "netease" => {
            netease::fetch_lyrics(
                client,
                &cand.source_id,
                &cand.title,
                &cand.artist,
                &cand.album,
                cand.duration_ms,
            )
            .await
        }
        "lrclib" => {
            lrclib::fetch_lyrics(
                client,
                &cand.source_id,
                &cand.title,
                &cand.artist,
                &cand.album,
                cand.duration_ms,
            )
            .await
        }
        other => Err(format!("未知歌词源: {other}")),
    }?;
    if res.cover_url.is_none() {
        res.cover_url = cand.cover_url.clone();
    }
    Ok(res)
}

/// Build ordered, deduplicated smart search queries handling special symbols, `(feat. ...)`,
/// multi-artist credits, and album disambiguation.
pub fn build_smart_queries(title: &str, artist: &str, album: &str) -> Vec<String> {
    let clean_t = clean_title_for_search(title);
    let noparen_t = strip_trailing_paren(&clean_t);
    let simple_t = simplify_symbols(&noparen_t);
    let artists = extract_artist_tokens(artist, title);
    let primary_artist = artists.first().cloned().unwrap_or_default();
    let second_artist = artists.get(1).cloned().unwrap_or_default();
    let clean_al = strip_trailing_paren(&clean_title_for_search(album));

    let mut raw_queries = Vec::new();
    if !noparen_t.is_empty() && !primary_artist.is_empty() {
        raw_queries.push(format!("{} {}", noparen_t, primary_artist));
    }
    if !noparen_t.is_empty()
        && !clean_al.is_empty()
        && normalize_key(&clean_al) != normalize_key(&noparen_t)
    {
        raw_queries.push(format!("{} {}", noparen_t, clean_al));
    }
    if !clean_t.is_empty() && clean_t != noparen_t && !primary_artist.is_empty() {
        raw_queries.push(format!("{} {}", clean_t, primary_artist));
    }
    if !simple_t.is_empty() && simple_t != noparen_t && !primary_artist.is_empty() {
        raw_queries.push(format!("{} {}", simple_t, primary_artist));
    }
    if !noparen_t.is_empty() && !second_artist.is_empty() {
        raw_queries.push(format!("{} {}", noparen_t, second_artist));
    }
    if !noparen_t.is_empty() {
        raw_queries.push(noparen_t);
    } else if !title.trim().is_empty() {
        raw_queries.push(title.trim().to_string());
    }

    let mut seen = HashSet::new();
    raw_queries
        .into_iter()
        .map(|q| q.trim().to_string())
        .filter(|q| !q.is_empty() && seen.insert(q.to_lowercase()))
        .collect()
}

const MIN_AUTO_MATCH_SCORE: f64 = 42.0;
const MIN_AUTO_TITLE_SIM: f64 = 0.50;

/// Automatic fast waterfall fetch targeting QQ Music & NetEase Cloud Music,
/// with automatic Apple Music / iTunes cross-region canonical title resolution when
/// non-origin storefronts emit translated or romanized English metadata.
pub async fn auto_fetch_best(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> AutoFetchOutcome {
    auto_fetch_best_with_app(client, title, artist, album, duration_ms, "").await
}

pub async fn auto_fetch_best_with_app(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    source_app_id: &str,
) -> AutoFetchOutcome {
    auto_fetch_best_with_options(
        client,
        title,
        artist,
        album,
        duration_ms,
        source_app_id,
        "netease",
    )
    .await
}

pub async fn auto_fetch_best_with_options(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    source_app_id: &str,
    preferred_source: &str,
) -> AutoFetchOutcome {
    let pref_is_qq = preferred_source.eq_ignore_ascii_case("qqmusic");
    let pref_name = if pref_is_qq { "qqmusic" } else { "netease" };
    let mut log = format!(
        "Track: app={:?} | pref_src={} | title={:?} | artist={:?} | album={:?} | duration_ms={}\n",
        source_app_id, pref_name, title, artist, album, duration_ms
    );

    let queries = build_smart_queries(title, artist, album);
    if queries.is_empty() {
        log.push_str("Result: ABORT (empty title)\n");
        return AutoFetchOutcome {
            result: Err("歌曲标题为空，无法搜索歌词".to_string()),
            diagnostic_log: log,
        };
    }

    log.push_str(&format!("Queries: {:?}\n", queries));

    let mut all_candidates: Vec<SearchCandidate> = Vec::new();
    let mut accepted_titles: Vec<String> = vec![title.to_string()];

    // Pass 1: lean query (`core_title + primary_artist`) — hits 95%+ of songs in a single fast request!
    let b1 = search_qq_and_netease(client, &queries[0], title, artist, album, duration_ms).await;
    all_candidates.extend(b1);
    dedup_and_sort_candidates(&mut all_candidates);

    let best_after_p1 = all_candidates
        .first()
        .map(|c| c.score)
        .unwrap_or(f64::NEG_INFINITY);

    // Pass 2: only fire fallback queries (`core_title + album` / `core_title`) in parallel
    // if Pass 1 didn't already find a high-confidence match!
    if best_after_p1 < 75.0 && queries.len() >= 2 {
        if queries.len() >= 3 {
            let (b2, b3) = tokio::join!(
                search_qq_and_netease(client, &queries[1], title, artist, album, duration_ms),
                search_qq_and_netease(client, &queries[2], title, artist, album, duration_ms),
            );
            all_candidates.extend(b2);
            all_candidates.extend(b3);
        } else {
            let b2 =
                search_qq_and_netease(client, &queries[1], title, artist, album, duration_ms).await;
            all_candidates.extend(b2);
        }
        dedup_and_sort_candidates(&mut all_candidates);
    }

    // Pass 3 (Apple Music / non-origin region English-translated or romaji-transliterated tracks):
    // Only fires when Pass 1-2 didn't produce a strong verified match AND metadata is Latin/ASCII
    // (or active player is Apple Music). Zero latency impact on regular QQ/NetEase tracks!
    let is_apple = apple_resolve::is_apple_music_app(source_app_id);
    let has_strong_verified = all_candidates.iter().any(|c| {
        (c.source == "qqmusic" || c.source == "netease")
            && c.score >= if is_apple { 78.0 } else { 58.0 }
            && title_similarity(title, &c.title) >= MIN_AUTO_TITLE_SIM
    });

    if !has_strong_verified
        && (is_apple
            || apple_resolve::looks_latin_only(title)
            || apple_resolve::looks_latin_only(artist))
    {
        if let Some(resolved) =
            apple_resolve::resolve_original_metadata(client, title, artist, album, duration_ms)
                .await
        {
            log.push_str(&format!(
                "Apple/iTunes Cross-Region Resolved [{}]: title={:?} (core={:?}) | artist={:?} | album={:?} | dur={}ms\n",
                resolved.storefront,
                resolved.title,
                resolved.cjk_core_title,
                resolved.artist,
                resolved.album,
                resolved.duration_ms
            ));
            accepted_titles.push(resolved.title.clone());
            if resolved.cjk_core_title != resolved.title {
                accepted_titles.push(resolved.cjk_core_title.clone());
            }

            let resolved_dur = if duration_ms > 0 {
                duration_ms
            } else {
                resolved.duration_ms
            };
            let canon_queries = build_smart_queries(
                &resolved.cjk_core_title,
                &resolved.artist,
                &resolved.album,
            );
            log.push_str(&format!("Canonical Queries: {:?}\n", canon_queries));

            if let Some(q0) = canon_queries.first() {
                let cb1 = search_qq_and_netease(
                    client,
                    q0,
                    &resolved.cjk_core_title,
                    &resolved.artist,
                    &resolved.album,
                    resolved_dur,
                )
                .await;
                all_candidates.extend(cb1);
            }
            if let Some(q1) = canon_queries.get(1) {
                let cb2 = search_qq_and_netease(
                    client,
                    q1,
                    &resolved.title,
                    &resolved.artist,
                    &resolved.album,
                    resolved_dur,
                )
                .await;
                all_candidates.extend(cb2);
            }
            // Re-score all candidates against canonical metadata too, keeping the higher score
            for c in &mut all_candidates {
                let s_core = score_candidate(
                    &resolved.cjk_core_title,
                    &resolved.artist,
                    &resolved.album,
                    resolved_dur,
                    &c.title,
                    &c.artist,
                    &c.album,
                    c.duration_ms,
                    c.has_verbatim_hint,
                );
                let s_full = score_candidate(
                    &resolved.title,
                    &resolved.artist,
                    &resolved.album,
                    resolved_dur,
                    &c.title,
                    &c.artist,
                    &c.album,
                    c.duration_ms,
                    c.has_verbatim_hint,
                );
                c.score = c.score.max(s_core).max(s_full);
            }
            dedup_and_sort_candidates(&mut all_candidates);
        }
    }

    let best_title_sim = |cand_title: &str| -> f64 {
        accepted_titles
            .iter()
            .map(|t| title_similarity(t, cand_title))
            .fold(0.0f64, f64::max)
    };

    log.push_str(&format!("Candidates ({} total, top 8):\n", all_candidates.len()));
    for (idx, c) in all_candidates.iter().take(8).enumerate() {
        let t_sim = best_title_sim(&c.title);
        log.push_str(&format!(
            "  #{}: [{}] id={} score={:.1} t_sim={:.2} | {:?} - {:?} | al={:?} | dur={}ms\n",
            idx + 1,
            c.source,
            c.source_id,
            c.score,
            t_sim,
            c.title,
            c.artist,
            c.album,
            c.duration_ms
        ));
    }

    // Strict anti-mismatch filter: NEVER auto-select garbage / unrelated tracks!
    let verified: Vec<&SearchCandidate> = all_candidates
        .iter()
        .filter(|c| {
            (c.source == "qqmusic" || c.source == "netease")
                && c.score >= MIN_AUTO_MATCH_SCORE
                && best_title_sim(&c.title) >= MIN_AUTO_TITLE_SIM
        })
        .collect();

    if verified.is_empty() {
        log.push_str(&format!(
            "Result: REJECTED (no QQ/NetEase candidate passed score >= {} & title_sim >= {})\n",
            MIN_AUTO_MATCH_SCORE, MIN_AUTO_TITLE_SIM
        ));
        return AutoFetchOutcome {
            result: Err("QQ音乐与网易云均未找到高置信度匹配歌词（已暂停歌词展示），可手动搜词或导入".to_string()),
            diagnostic_log: log,
        };
    }

    let has_meaningful_translation = |lines: &[LyricLine]| -> bool {
        lines
            .iter()
            .filter(|l| {
                l.translation
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            })
            .count()
            >= 2
    };

    let try_merge_translation = |target: &mut FetchedLyrics, donor: &FetchedLyrics| -> usize {
        if has_meaningful_translation(&target.lines) || !has_meaningful_translation(&donor.lines) {
            return 0;
        }
        let pairs: Vec<(u64, String)> = donor
            .lines
            .iter()
            .filter_map(|l| {
                let t = l.translation.as_deref()?.trim();
                if t.is_empty() {
                    None
                } else {
                    Some((l.start_ms, t.to_string()))
                }
            })
            .collect();
        if pairs.is_empty() {
            return 0;
        }
        let mut trial = target.lines.clone();
        crate::model::lrc::merge_companion_lines(&mut trial, &pairs, true);
        let non_empty = trial
            .iter()
            .filter(|l| !l.text.trim().is_empty())
            .count()
            .max(1);
        let matched = trial
            .iter()
            .filter(|l| {
                l.translation
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            })
            .count();
        if matched >= 3 && (matched as f64) / (non_empty as f64) >= 0.35 {
            target.lines = trial;
            matched
        } else {
            0
        }
    };

    let mut qq_best: Option<(FetchedLyrics, f64)> = None;
    let mut ncm_best: Option<(FetchedLyrics, f64)> = None;

    let fetch_order: [&str; 2] = if pref_is_qq {
        ["qqmusic", "netease"]
    } else {
        ["netease", "qqmusic"]
    };

    for &src_name in &fetch_order {
        let is_pref_src = src_name == pref_name;
        for cand in verified.iter().filter(|c| c.source == src_name).take(2) {
            if let Ok(fetched) = fetch_candidate(client, cand).await {
                if !has_valid_timeline(&fetched.lines) || fetched.lyric_type == LyricType::Plain {
                    log.push_str(&format!(
                        "Skipped: [{}] {} ({}) — 无有效时间轴/纯文本或纯音乐占位\n",
                        fetched.source, cand.title, cand.source_id
                    ));
                    continue;
                }
                let has_trans = has_meaningful_translation(&fetched.lines);
                // Fast-path: if the preferred source returns Verbatim + Translation, return immediately!
                if is_pref_src && fetched.lyric_type == LyricType::Verbatim && has_trans {
                    log.push_str(&format!(
                        "Selected: [{} VERBATIM+TRANS] {} ({}) score={:.1}\n",
                        fetched.source, cand.title, cand.source_id, cand.score
                    ));
                    return AutoFetchOutcome {
                        result: Ok(fetched),
                        diagnostic_log: log,
                    };
                }

                let slot = if src_name == "qqmusic" {
                    &mut qq_best
                } else {
                    &mut ncm_best
                };
                let replace = match slot {
                    None => true,
                    Some((prev, prev_sc)) => {
                        let cur_tier = (fetched.lyric_type == LyricType::Verbatim, has_trans);
                        let prev_tier = (
                            prev.lyric_type == LyricType::Verbatim,
                            has_meaningful_translation(&prev.lines),
                        );
                        cur_tier > prev_tier || (cur_tier == prev_tier && cand.score > *prev_sc)
                    }
                };
                if replace {
                    *slot = Some((fetched, cand.score));
                }
                if slot
                    .as_ref()
                    .map(|(f, _)| {
                        f.lyric_type == LyricType::Verbatim
                            && has_meaningful_translation(&f.lines)
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }
    }

    // Cross-source enrichment: ONLY enrich the preferred source's Verbatim lyrics with aligned
    // translation from the secondary source (never let an untranslated secondary source steal
    // translation to override the preferred source's accurate lyrics!).
    if let (Some((ref mut qq, _)), Some((ref mut ncm, _))) = (&mut qq_best, &mut ncm_best) {
        if !pref_is_qq
            && ncm.lyric_type == LyricType::Verbatim
            && !has_meaningful_translation(&ncm.lines)
        {
            let merged = try_merge_translation(ncm, qq);
            if merged > 0 {
                log.push_str(&format!(
                    "Enriched: merged {} translated lines from [{}] onto [{}]\n",
                    merged, qq.source, ncm.source
                ));
            }
        } else if pref_is_qq
            && qq.lyric_type == LyricType::Verbatim
            && !has_meaningful_translation(&qq.lines)
        {
            let merged = try_merge_translation(qq, ncm);
            if merged > 0 {
                log.push_str(&format!(
                    "Enriched: merged {} translated lines from [{}] onto [{}]\n",
                    merged, ncm.source, qq.source
                ));
            }
        }
    }

    // Final priority ranking respecting `preferred_lyric_source` (default: NetEase):
    //   5: Preferred Verbatim + Trans
    //   4: Preferred Verbatim (no trans)
    //   3: Secondary Verbatim + Trans (genuinely high-quality official verbatim+trans)
    //   2: Preferred Line + Trans  (beats secondary untranslated verbatim/line!)
    //   1: Secondary Verbatim (no trans) or Secondary Line + Trans
    //   0: Preferred Line > Secondary Line
    let rank = |f: &FetchedLyrics, sc: f64, is_pref: bool| -> (u8, u8, i64) {
        let is_v = f.lyric_type == LyricType::Verbatim;
        let has_t = has_meaningful_translation(&f.lines);
        let tier = match (is_pref, is_v, has_t) {
            (true, true, true) => 5,
            (true, true, false) => 4,
            (false, true, true) => 3,
            (true, false, true) => 2,
            (false, true, false) | (false, false, true) => 1,
            (true, false, false) => 0,
            (false, false, false) => 0,
        };
        let pref_tie = u8::from(is_pref);
        (tier, pref_tie, (sc * 10.0) as i64)
    };

    let chosen = match (qq_best, ncm_best) {
        (Some((q, qs)), Some((n, ns))) => {
            if rank(&n, ns, !pref_is_qq) >= rank(&q, qs, pref_is_qq) {
                Some((n, ns))
            } else {
                Some((q, qs))
            }
        }
        (Some(q), None) => Some(q),
        (None, Some(n)) => Some(n),
        (None, None) => None,
    };

    if let Some((best, sc)) = chosen {
        let mode = if best.lyric_type == LyricType::Verbatim {
            "VERBATIM"
        } else {
            "LINE"
        };
        let trans_tag = if has_meaningful_translation(&best.lines) {
            "+TRANS"
        } else {
            ""
        };
        log.push_str(&format!(
            "Selected: [{} {}{}] {} ({}) score={:.1}\n",
            best.source, mode, trans_tag, best.title, best.source_id, sc
        ));
        return AutoFetchOutcome {
            result: Ok(best),
            diagnostic_log: log,
        };
    }

    log.push_str("Result: FAILED (no QQ/NetEase candidate had valid synced timeline)\n");
    AutoFetchOutcome {
        result: Err("QQ音乐与网易云均未返回带有效时间轴的歌词，可尝试手动搜索或导入本地 LRC".to_string()),
        diagnostic_log: log,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_title_and_smart_queries_mday() {
        let title = "md (ay) ² (feat. 花隈千冬)";
        let artist = "NEXTLIGHT/purini";
        let album = "NX WIRED";

        assert_eq!(clean_title_for_search(title), "md (ay) ²");
        let qs = build_smart_queries(title, artist, album);
        assert!(qs.iter().any(|q| q == "md (ay) ² NEXTLIGHT"));
        assert!(qs.iter().any(|q| q == "md (ay) ² NX WIRED"));

        // Good candidate (matching title + artist token + album + duration) MUST beat garbage!
        let good = score_candidate(
            title,
            artist,
            album,
            155_343,
            "md (ay) ²",
            "purini / 花隈千冬",
            "NX WIRED",
            155_343,
            true,
        );
        let bad = score_candidate(
            title,
            artist,
            album,
            155_343,
            "Sweet Sensation",
            "Mose N / MD DJ",
            "Sweet Sensation",
            180_480,
            true,
        );
        assert!(good >= 100.0, "good match score too low: {good}");
        assert!(bad < 0.0, "garbage candidate should have negative score: {bad}");
        assert!(title_similarity(title, "Sweet Sensation") < MIN_AUTO_TITLE_SIM);
    }

    #[test]
    fn test_artist_priority_beats_album_only_cover() {
        // Right artist + right duration (different album) MUST beat wrong artist on same album!
        let right_singer_diff_album = score_candidate(
            "夜に駆ける",
            "YOASOBI",
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "YOASOBI",
            "夜に駆ける - Single",
            261_000,
            true,
        );
        let wrong_singer_same_album = score_candidate(
            "夜に駆ける",
            "YOASOBI",
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "Cover Artist",
            "THE BOOK",
            245_000,
            true,
        );
        assert!(
            right_singer_diff_album > wrong_singer_same_album + 40.0,
            "right singer ({right_singer_diff_album}) must strongly beat wrong singer ({wrong_singer_same_album})"
        );
    }

    #[test]
    fn test_unsynced_zero_timestamp_qq_lrc_rejected() {
        let pseudo_lrc = "[00:00.00]第一句没有时间轴\n[00:00.00]第二句也没有时间轴\n[00:00.00]第三句还是00:00\n[00:00.00]第四句\n";
        let parsed = crate::model::lrc::parse_lrc(pseudo_lrc);
        assert!(!has_valid_timeline(&parsed.lines));

        let instrumental = "[00:00.00]此歌曲为没有填词的纯音乐，请您欣赏\n";
        let parsed_inst = crate::model::lrc::parse_lrc(instrumental);
        assert!(!has_valid_timeline(&parsed_inst.lines));

        let real_lrc = "[00:01.20]第一句\n[00:05.50]第二句\n[00:10.00]第三句\n";
        let parsed_real = crate::model::lrc::parse_lrc(real_lrc);
        assert!(has_valid_timeline(&parsed_real.lines));
    }

    #[test]
    fn test_generic_various_artists_and_qunxing_filtered() {
        let qs1 = build_smart_queries("夜に駆ける", "Various Artists/YOASOBI", "J-Pop Hits");
        assert_eq!(qs1[0], "夜に駆ける YOASOBI");
        assert!(!qs1.iter().any(|q| q.contains("Various")));

        let qs2 = build_smart_queries("夜に駆ける", "群星", "THE BOOK");
        assert_eq!(qs2[0], "夜に駆ける THE BOOK");
        assert!(!qs2.iter().any(|q| q.contains("群星")));

        // Real singer must NOT receive -30 penalty when SMTC artist is "Various Artists" or "群星"
        let sc = score_candidate(
            "夜に駆ける",
            "Various Artists",
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "YOASOBI",
            "THE BOOK",
            261_000,
            true,
        );
        assert!(sc >= 95.0, "Various Artists should not penalize real singer: {sc}");
    }
}
