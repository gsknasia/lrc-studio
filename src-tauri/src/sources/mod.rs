pub mod apple_resolve;
pub mod lrclib;
pub mod netease;
pub mod qrc_decrypt;
pub mod qqmusic;
pub mod scoring;

pub use scoring::*;

use std::collections::HashSet;
use std::time::Duration;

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
    pub offset_ms: i64,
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
        .pool_max_idle_per_host(2)
        .pool_idle_timeout(Duration::from_secs(30))
        .build()
        .expect("failed to build reqwest client")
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

const MIN_AUTO_MATCH_SCORE: f64 = 58.0;
const MIN_AUTO_TITLE_SIM: f64 = 0.60;
const MAX_AUTO_DURATION_DIFF_MS: u64 = 15_000;
const MAX_AUTO_DURATION_DIFF_ALBUM_MISMATCH_MS: u64 = 8_000;

fn candidate_best_title_sim(accepted_titles: &[String], cand: &SearchCandidate) -> f64 {
    let mut best = 0.0f64;
    for exp in accepted_titles {
        best = best.max(title_similarity(exp, &cand.title));
        for alias in &cand.title_aliases {
            if !alias.trim().is_empty() {
                best = best.max(title_similarity(exp, alias));
            }
        }
    }
    best
}

fn candidate_best_artist_match(
    accepted_pairs: &[(String, String)],
    cand: &SearchCandidate,
) -> Option<f64> {
    let mut saw_expected = false;
    let mut best = 0.0f64;
    for (exp_artist, exp_title) in accepted_pairs {
        if let Some(ratio) = artist_match_ratio(
            exp_artist,
            exp_title,
            &cand.artist,
            &cand.title,
            &cand.artist_aliases,
        ) {
            saw_expected = true;
            if ratio > best {
                best = ratio;
            }
        }
    }
    saw_expected.then_some(best)
}

/// Strict anti-mismatch gate for automatic lyric fetching:
/// - Rejects low score or low title similarity
/// - HARD-REJECTS candidates with mismatched artist whenever the track has a non-generic artist
/// - HARD-REJECTS candidates whose duration differs significantly (>15s, or >8s when albums differ)
/// - When the playing track has only a generic/empty artist ("Various Artists" / "群星"), requires
///   high title similarity plus album or tight duration agreement
pub(crate) fn passes_auto_match_gate(
    cand: &SearchCandidate,
    accepted_titles: &[String],
    accepted_pairs: &[(String, String)],
    expected_album: &str,
    expected_duration_ms: u64,
) -> bool {
    if cand.source != "qqmusic" && cand.source != "netease" {
        return false;
    }
    if cand.score < MIN_AUTO_MATCH_SCORE {
        return false;
    }

    let t_sim = candidate_best_title_sim(accepted_titles, cand);
    if t_sim < MIN_AUTO_TITLE_SIM {
        return false;
    }

    let primary_title = accepted_titles.first().map(String::as_str).unwrap_or("");
    let album_status = album_match_status(expected_album, &cand.album, primary_title);

    if expected_duration_ms > 0 && cand.duration_ms > 0 {
        let diff = expected_duration_ms.abs_diff(cand.duration_ms);
        let max_diff = if album_status == Some(false) {
            MAX_AUTO_DURATION_DIFF_ALBUM_MISMATCH_MS
        } else {
            MAX_AUTO_DURATION_DIFF_MS
        };
        if diff > max_diff {
            return false;
        }
    }

    match candidate_best_artist_match(accepted_pairs, cand) {
        Some(ratio) => ratio > 0.0,
        None => {
            // Expected artist is empty or a generic placeholder ("Various Artists", "群星"):
            // require strong title match + score + (album match or tight duration match).
            let dur_tight = expected_duration_ms > 0
                && cand.duration_ms > 0
                && expected_duration_ms.abs_diff(cand.duration_ms) <= 3500;
            cand.score >= 70.0 && t_sim >= 0.80 && (album_status == Some(true) || dur_tight)
        }
    }
}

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
    let mut accepted_pairs: Vec<(String, String)> = vec![(artist.to_string(), title.to_string())];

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
        passes_auto_match_gate(c, &accepted_titles, &accepted_pairs, album, duration_ms)
            && c.score >= if is_apple { 78.0 } else { 68.0 }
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
            if !resolved.artist.trim().is_empty() {
                accepted_pairs.push((resolved.artist.clone(), resolved.title.clone()));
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
                let s_core = score_candidate_with_aliases(
                    &resolved.cjk_core_title,
                    &resolved.artist,
                    &resolved.album,
                    resolved_dur,
                    &c.title,
                    &c.title_aliases,
                    &c.artist,
                    &c.artist_aliases,
                    &c.album,
                    c.duration_ms,
                    c.has_verbatim_hint,
                );
                let s_full = score_candidate_with_aliases(
                    &resolved.title,
                    &resolved.artist,
                    &resolved.album,
                    resolved_dur,
                    &c.title,
                    &c.title_aliases,
                    &c.artist,
                    &c.artist_aliases,
                    &c.album,
                    c.duration_ms,
                    c.has_verbatim_hint,
                );
                c.score = c.score.max(s_core).max(s_full);
            }
            dedup_and_sort_candidates(&mut all_candidates);
        }
    }

    log.push_str(&format!("Candidates ({} total, top 8):\n", all_candidates.len()));
    for (idx, c) in all_candidates.iter().take(8).enumerate() {
        let t_sim = candidate_best_title_sim(&accepted_titles, c);
        let a_sim = candidate_best_artist_match(&accepted_pairs, c)
            .map(|r| format!("{:.2}", r))
            .unwrap_or_else(|| "any".to_string());
        log.push_str(&format!(
            "  #{}: [{}] id={} score={:.1} t_sim={:.2} a_sim={} | {:?} - {:?} | al={:?} | dur={}ms\n",
            idx + 1,
            c.source,
            c.source_id,
            c.score,
            t_sim,
            a_sim,
            c.title,
            c.artist,
            c.album,
            c.duration_ms
        ));
    }

    // Strict anti-mismatch filter: NEVER auto-select different-artist or wrong-duration tracks!
    let verified: Vec<&SearchCandidate> = all_candidates
        .iter()
        .filter(|c| passes_auto_match_gate(c, &accepted_titles, &accepted_pairs, album, duration_ms))
        .collect();

    if verified.is_empty() {
        log.push_str(&format!(
            "Result: REJECTED (no QQ/NetEase candidate passed strict gate: score >= {}, title_sim >= {}, artist match, duration diff <= {}ms)\n",
            MIN_AUTO_MATCH_SCORE, MIN_AUTO_TITLE_SIM, MAX_AUTO_DURATION_DIFF_MS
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

        // Real singer must NOT receive -55 penalty when SMTC artist is "Various Artists" or "群星"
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

    #[test]
    fn test_strict_auto_match_rejects_wrong_artist_substring_and_duration() {
        let make_cand = |title: &str,
                         artist: &str,
                         artist_aliases: Vec<&str>,
                         album: &str,
                         dur: u64,
                         exp_t: &str,
                         exp_a: &str,
                         exp_al: &str,
                         exp_dur: u64| {
            let aliases: Vec<String> = artist_aliases.into_iter().map(str::to_string).collect();
            let score = score_candidate_with_aliases(
                exp_t,
                exp_a,
                exp_al,
                exp_dur,
                title,
                &[],
                artist,
                &aliases,
                album,
                dur,
                true,
            );
            SearchCandidate {
                source: "netease".to_string(),
                source_id: "1".to_string(),
                title: title.to_string(),
                artist: artist.to_string(),
                album: album.to_string(),
                duration_ms: dur,
                has_verbatim_hint: true,
                score,
                cover_url: None,
                title_aliases: Vec::new(),
                artist_aliases: aliases,
            }
        };

        let titles = vec!["Blush".to_string()];
        let pairs = vec![("AIKA".to_string(), "Blush".to_string())];

        // 1. Different artist on same-title track MUST be rejected even with identical duration & single album
        let wrong_artist = make_cand(
            "Blush",
            "woo!ah!",
            vec![],
            "Blush",
            277_000,
            "Blush",
            "AIKA",
            "",
            277_000,
        );
        assert!(!passes_auto_match_gate(&wrong_artist, &titles, &pairs, "", 277_000));

        // 2. Short ASCII substring trap ("AIKA" vs "Maika", "Eve" vs "Steve") MUST NOT match
        assert!(!artist_token_matches("AIKA", "Maika"));
        assert!(!artist_token_matches("Eve", "Steve"));
        assert!(!artist_token_matches("Ado", "Shadow"));
        assert!(artist_token_matches("Kenshi Yonezu", "Yonezu Kenshi"));
        let substr_trap = make_cand(
            "Blush",
            "Maika",
            vec![],
            "Blush",
            277_000,
            "Blush",
            "AIKA",
            "",
            277_000,
        );
        assert!(!passes_auto_match_gate(&substr_trap, &titles, &pairs, "", 277_000));

        // 3. Same artist & title, but wildly different duration (04:37 vs 02:10) MUST be rejected
        let wrong_dur = make_cand(
            "Blush",
            "AIKA",
            vec![],
            "Other EP",
            130_000,
            "Blush",
            "AIKA",
            "",
            277_000,
        );
        assert!(!passes_auto_match_gate(&wrong_dur, &titles, &pairs, "", 277_000));

        // 4. Right artist + right title + compatible duration (even different album) MUST pass
        let right = make_cand(
            "Blush",
            "AIKA",
            vec![],
            "Blush - Single",
            276_000,
            "Blush",
            "AIKA",
            "Some Album",
            277_000,
        );
        assert!(passes_auto_match_gate(
            &right,
            &titles,
            &pairs,
            "Some Album",
            277_000
        ));

        // 5. Cross-language NetEase artist alias ("Kenshi Yonezu" <-> "米津玄師") MUST pass
        let alias_titles = vec!["KICK BACK".to_string()];
        let alias_pairs = vec![("Kenshi Yonezu".to_string(), "KICK BACK".to_string())];
        let alias_cand = make_cand(
            "KICK BACK",
            "米津玄師",
            vec!["Kenshi Yonezu"],
            "KICK BACK",
            193_000,
            "KICK BACK",
            "Kenshi Yonezu",
            "KICK BACK",
            193_000,
        );
        assert!(passes_auto_match_gate(
            &alias_cand,
            &alias_titles,
            &alias_pairs,
            "KICK BACK",
            193_000
        ));

        // 6. Generic placeholder artist ("Various Artists") requires album or tight duration
        let va_titles = vec!["夜に駆ける".to_string()];
        let va_pairs = vec![("Various Artists".to_string(), "夜に駆ける".to_string())];
        let va_good = make_cand(
            "夜に駆ける",
            "YOASOBI",
            vec![],
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "Various Artists",
            "THE BOOK",
            261_000,
        );
        assert!(passes_auto_match_gate(
            &va_good,
            &va_titles,
            &va_pairs,
            "THE BOOK",
            261_000
        ));
        let va_bad = make_cand(
            "夜に駆ける",
            "Random",
            vec![],
            "Other",
            248_000,
            "夜に駆ける",
            "Various Artists",
            "",
            261_000,
        );
        assert!(!passes_auto_match_gate(&va_bad, &va_titles, &va_pairs, "", 261_000));
    }
}
