use reqwest::Client;

use crate::matching::{decision::select_recording, gate::*};
use crate::model::lrc::has_valid_timeline;
use crate::model::{LyricLine, LyricType, SearchCandidate};

use super::{
    apple_resolve, build_smart_queries, companion_time, dedup_and_sort_candidates, fetch_candidate,
    score_candidate_with_aliases, search_qq_and_netease_with_stats, qq_same_album, AutoFetchOutcome,
    FetchFailureKind, FetchedLyrics, ProviderSearchStats,
};

fn has_meaningful_translation(lines: &[LyricLine]) -> bool {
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
}

fn try_merge_translation(target: &mut FetchedLyrics, donor: &FetchedLyrics) -> usize {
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
                Some((
                    companion_time(l.start_ms, donor.offset_ms, target.offset_ms)?,
                    t.to_string(),
                ))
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
}

async fn run_pass2_fallbacks(
    client: &Client,
    queries: &[String],
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    all_candidates: &mut Vec<SearchCandidate>,
    stats: &mut ProviderSearchStats,
) {
    if queries.len() >= 4 {
        let ((b2, s2), (b3, s3), (b4, s4)) = tokio::join!(
            super::search_qq_and_netease_fallback(client, &queries[1], title, artist, album, duration_ms),
            super::search_qq_and_netease_fallback(client, &queries[2], title, artist, album, duration_ms),
            super::search_qq_and_netease_fallback(client, &queries[3], title, artist, album, duration_ms),
        );
        all_candidates.extend(b2);
        all_candidates.extend(b3);
        all_candidates.extend(b4);
        stats.merge(s2);
        stats.merge(s3);
        stats.merge(s4);
    } else if queries.len() >= 3 {
        let ((b2, s2), (b3, s3)) = tokio::join!(
            super::search_qq_and_netease_fallback(client, &queries[1], title, artist, album, duration_ms),
            super::search_qq_and_netease_fallback(client, &queries[2], title, artist, album, duration_ms),
        );
        all_candidates.extend(b2);
        all_candidates.extend(b3);
        stats.merge(s2);
        stats.merge(s3);
    } else if queries.len() >= 2 {
        let (b2, s2) =
            super::search_qq_and_netease_fallback(client, &queries[1], title, artist, album, duration_ms)
                .await;
        all_candidates.extend(b2);
        stats.merge(s2);
    }
    dedup_and_sort_candidates(all_candidates, title, artist, album, duration_ms);
}

#[allow(clippy::too_many_arguments)]
async fn run_apple_canonical_pass(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    accepted_titles: &mut Vec<String>,
    accepted_pairs: &mut Vec<(String, String)>,
    gate_albums: &mut Vec<String>,
    gate_duration: &mut u64,
    all_candidates: &mut Vec<SearchCandidate>,
    stats: &mut ProviderSearchStats,
    log: &mut String,
) {
    let Some(resolved) =
        apple_resolve::resolve_original_metadata(client, title, artist, album, duration_ms).await
    else {
        return;
    };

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
    if !resolved.artist.trim().is_empty() && accepted_pairs.iter().any(|(a, _)| !crate::matching::artist::is_generic_artist_placeholder(a)) {
        accepted_pairs.push((resolved.artist.clone(), resolved.title.clone()));
    }

    let resolved_dur = if duration_ms > 0 {
        duration_ms
    } else {
        resolved.duration_ms
    };
    *gate_duration = resolved_dur;
    if !resolved.album.trim().is_empty() && !gate_albums.iter().any(|a| a == &resolved.album) {
        gate_albums.push(resolved.album.clone());
    }
    let canon_queries = build_smart_queries(
        &resolved.cjk_core_title,
        &resolved.artist,
        &resolved.album,
    );
    log.push_str(&format!("Canonical Queries: {:?}\n", canon_queries));

    if let Some(q0) = canon_queries.first() {
        let (cb1, s1) = search_qq_and_netease_with_stats(
            client,
            q0,
            &resolved.cjk_core_title,
            &resolved.artist,
            &resolved.album,
            resolved_dur,
        )
        .await;
        all_candidates.extend(cb1);
        stats.merge(s1);
    }
    if let Some(q1) = canon_queries.get(1) {
        let (cb2, s2) = search_qq_and_netease_with_stats(
            client,
            q1,
            &resolved.title,
            &resolved.artist,
            &resolved.album,
            resolved_dur,
        )
        .await;
        all_candidates.extend(cb2);
        stats.merge(s2);
    }
    // Merge duplicates before canonical scoring so a complete QQ recording is
    // ranked using its own duration and album, not the earlier smartbox score.
    dedup_and_sort_candidates(all_candidates, title, artist, album, duration_ms);
    // Re-score all candidates against canonical metadata too, keeping the higher score
    for c in all_candidates.iter_mut() {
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
    all_candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
}

/// Order only already-verified members of the selected recording. A same
/// album QQ entry wins over other QQ releases before the fetch cap is applied.
fn ordered_verified_source<'a>(
    verified: &[&'a SearchCandidate], source: &str,
    title: &str, artist: &str, album: &str, duration: u64,
) -> Vec<&'a SearchCandidate> {
    let mut ordered: Vec<_> = verified.iter().copied().filter(|c| c.source == source).collect();
    if source == "qqmusic" {
        ordered.sort_by(|a, b|
            qq_same_album(b, title, artist, album, duration)
                .cmp(&qq_same_album(a, title, artist, album, duration))
                .then_with(|| b.score.total_cmp(&a.score)));
    }
    ordered
}

fn rank_fetched(f: &FetchedLyrics, sc: f64, is_pref: bool) -> (u8, u8, i64) {
    let is_v = f.lyric_type == LyricType::Verbatim;
    let has_t = has_meaningful_translation(&f.lines);
    let tier = match (is_pref, is_v, has_t) {
        (true, true, true) => 5,
        (true, true, false) => 4,
        (false, true, true) => 3,
        (true, false, true) => 2,
        (false, true, false) | (false, false, true) => 1,
        (true, false, false) | (false, false, false) => 0,
    };
    (tier, u8::from(is_pref), (sc * 10.0) as i64)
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

fn distinct_qq_album_query(first_query: &str, title: &str, album: &str) -> Option<String> {
    let title = title.trim();
    let album = album.trim();
    let clean_title = super::clean_title_for_search(title);
    let clean_album = super::clean_title_for_search(album);
    // Compare cleaned title and album independently. Cleaning an entire query
    // with a top-level "feat." could remove the album portion and make two
    // genuinely different queries appear equal.
    let raw = format!("{title} {album}");
    let alternatives = [
        raw.clone(),
        format!("{title} {clean_album}"),
        format!("{clean_title} {album}"),
        format!("{clean_title} {clean_album}"),
    ];
    (!alternatives.iter().any(|query| query.eq_ignore_ascii_case(first_query.trim())))
        .then_some(raw)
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
            failure_kind: Some(FetchFailureKind::NotFound),
            diagnostic_log: log,
        };
    }

    log.push_str(&format!("Queries: {:?}\n", queries));

    let mut all_candidates: Vec<SearchCandidate> = Vec::new();
    let mut search_stats = ProviderSearchStats::default();
    let mut gate_albums: Vec<String> = if album.trim().is_empty() {
        Vec::new()
    } else {
        vec![album.to_string()]
    };
    let mut gate_duration = duration_ms;
    let mut accepted_titles: Vec<String> = vec![title.to_string()];
    let mut accepted_pairs: Vec<(String, String)> = vec![(artist.to_string(), title.to_string())];

    // Pass 1: literal title plus primary artist (or known album).
    let (b1, s1) =
        search_qq_and_netease_with_stats(client, &queries[0], title, artist, album, duration_ms)
            .await;
    all_candidates.extend(b1);
    search_stats.merge(s1);
    dedup_and_sort_candidates(&mut all_candidates, title, artist, album, duration_ms);

    let best_after_p1 = all_candidates
        .iter()
        .find(|c| passes_auto_match_gate(c, &accepted_titles, &accepted_pairs, album, duration_ms))
        .map(|c| c.score)
        .unwrap_or(f64::NEG_INFINITY);

    // Pass 2: only fire fallback queries (`core_title + album`, `raw (feat.)`, etc.) in parallel
    // if Pass 1 didn't already find a high-confidence match!
    let missing_qq_album = pref_is_qq && !album.trim().is_empty()
        && crate::matching::normalize::normalize_album_key(album) != crate::matching::normalize::normalize_key(title)
        && !all_candidates.iter().any(|c| qq_same_album(c, title, artist, album, duration_ms));
    if best_after_p1 < 75.0 && queries.len() >= 2 {
        run_pass2_fallbacks(
            client,
            &queries,
            title,
            artist,
            album,
            duration_ms,
            &mut all_candidates,
            &mut search_stats,
        )
        .await;
    } else if missing_qq_album {
        // A strong recording match already exists; look for the concrete album
        // with the literal title, without trying stripped-title fallbacks.
        if let Some(album_query) = queries.first().and_then(|q| distinct_qq_album_query(q, title, album)) {
            let result = super::qqmusic::search_fallback(
                client, &album_query, title, artist, album, duration_ms,
            ).await;
            search_stats.record_result(&result);
            if let Ok(more) = result {
                all_candidates.extend(more);
                dedup_and_sort_candidates(&mut all_candidates, title, artist, album, duration_ms);
            }
        }
    }

    // Pass 3 (Apple Music / non-origin region English-translated or romaji-transliterated tracks)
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
        run_apple_canonical_pass(
            client,
            title,
            artist,
            album,
            duration_ms,
            &mut accepted_titles,
            &mut accepted_pairs,
            &mut gate_albums,
            &mut gate_duration,
            &mut all_candidates,
            &mut search_stats,
            &mut log,
        )
        .await;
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
    let eligible: Vec<_> = all_candidates
        .iter()
        .filter(|c| {
            match check_match_with_albums(
                c,
                &accepted_titles,
                &accepted_pairs,
                &gate_albums,
                gate_duration,
            ) {
                Ok(()) => true,
                Err(reason) => {
                    log.push_str(&format!(
                        "Rejected [{}:{}]: {reason}\n",
                        c.source, c.source_id
                    ));
                    false
                }
            }
        })
        .collect();
    let Some(verified) = select_recording(&eligible) else {
        log.push_str("Result: AMBIGUOUS (conflicting recordings within 5 points)\n");
        return AutoFetchOutcome {
            result: Err("存在多个相近版本，请手动选择歌词".into()),
            failure_kind: Some(FetchFailureKind::Ambiguous),
            diagnostic_log: log,
        };
    };

    if verified.is_empty() {
        if all_candidates.is_empty() && search_stats.succeeded == 0 {
            let kind = if search_stats.rate_limited > 0 {
                FetchFailureKind::RateLimited
            } else {
                FetchFailureKind::NetworkError
            };
            log.push_str(&format!(
                "Result: {:?} (all search providers failed: {:?})\n",
                kind, search_stats.last_error
            ));
            return AutoFetchOutcome {
                result: Err(search_stats
                    .last_error
                    .unwrap_or_else(|| "网络请求失败或接口限流".to_string())),
                failure_kind: Some(kind),
                diagnostic_log: log,
            };
        }
        log.push_str(&format!(
            "Result: REJECTED (no QQ/NetEase candidate passed strict gate: score >= {}, title_sim >= {}, artist match, duration diff <= {}ms)\n",
            MIN_AUTO_MATCH_SCORE, MIN_AUTO_TITLE_SIM, MAX_AUTO_DURATION_DIFF_MS
        ));
        return AutoFetchOutcome {
            result: Err("QQ音乐与网易云均未找到高置信度匹配歌词（已暂停歌词展示），可手动搜词或导入".to_string()),
            failure_kind: Some(FetchFailureKind::NotFound),
            diagnostic_log: log,
        };
    }

    let mut qq_best: Option<(FetchedLyrics, f64)> = None;
    let mut ncm_best: Option<(FetchedLyrics, f64)> = None;
    let mut qq_best_same_album = false;
    let mut fetch_stats = ProviderSearchStats::default();
    let fetch_order: [&str; 2] = if pref_is_qq {
        ["qqmusic", "netease"]
    } else {
        ["netease", "qqmusic"]
    };

    for &src_name in &fetch_order {
        let is_pref_src = src_name == pref_name;
        let ordered = ordered_verified_source(&verified, src_name, title, artist, album, duration_ms);
        for cand in ordered.into_iter().take(2) {
            let fetched_res = fetch_candidate(client, cand).await;
            fetch_stats.record_result(&fetched_res);
            if let Ok(fetched) = fetched_res {
                if !has_valid_timeline(&fetched.lines) || fetched.lyric_type == LyricType::Plain {
                    log.push_str(&format!(
                        "Skipped: [{}] {} ({}) — 无有效时间轴/纯文本或纯音乐占位\n",
                        fetched.source, cand.title, cand.source_id
                    ));
                    continue;
                }
                let has_trans = has_meaningful_translation(&fetched.lines);
                if is_pref_src && fetched.lyric_type == LyricType::Verbatim && has_trans {
                    log.push_str(&format!(
                        "Selected: [{} VERBATIM+TRANS] {} ({}) score={:.1}\n",
                        fetched.source, cand.title, cand.source_id, cand.score
                    ));
                    return AutoFetchOutcome {
                        result: Ok(fetched),
                        failure_kind: None,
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
                        let cur_same_album = src_name == "qqmusic"
                            && qq_same_album(cand, title, artist, album, duration_ms);
                        let prev_same_album = src_name == "qqmusic" && qq_best_same_album;
                        cur_tier > prev_tier || (cur_tier == prev_tier
                            && (cur_same_album > prev_same_album
                                || (cur_same_album == prev_same_album && cand.score > *prev_sc)))
                    }
                };
                if replace {
                    *slot = Some((fetched, cand.score));
                    if src_name == "qqmusic" {
                        qq_best_same_album = qq_same_album(cand, title, artist, album, duration_ms);
                    }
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
    // translation from the secondary source.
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

    let chosen = match (qq_best, ncm_best) {
        (Some((q, qs)), Some((n, ns))) => {
            if rank_fetched(&n, ns, !pref_is_qq) >= rank_fetched(&q, qs, pref_is_qq) {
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
            failure_kind: None,
            diagnostic_log: log,
        };
    }

    let failure_kind = if fetch_stats.succeeded == 0 && (fetch_stats.rate_limited > 0 || fetch_stats.network_errors > 0) {
        if fetch_stats.rate_limited > 0 {
            FetchFailureKind::RateLimited
        } else {
            FetchFailureKind::NetworkError
        }
    } else {
        FetchFailureKind::NotFound
    };
    log.push_str(&format!("Result: FAILED ({failure_kind:?})\n"));
    AutoFetchOutcome {
        result: Err("QQ音乐与网易云均未返回带有效时间轴的歌词，可尝试手动搜索或导入本地 LRC".to_string()),
        failure_kind: Some(failure_kind),
        diagnostic_log: log,
    }
}

#[cfg(test)]
mod album_priority_tests {
    use super::*;
    #[test]
    fn album_retry_is_distinct_from_literal_and_cleaned_first_query() {
        assert!(distinct_qq_album_query("Echo Studio", "Echo", "Studio").is_none());
        assert!(distinct_qq_album_query("Echo Studio", "Echo (feat. Bob)", "Studio").is_none());
        assert_eq!(
            distinct_qq_album_query("Echo feat. Bob Alice", "Echo feat. Bob", "Studio").as_deref(),
            Some("Echo feat. Bob Studio"),
        );
    }

    #[test]
    fn verified_qq_same_album_wins_before_fetch_limit() {
        let other = SearchCandidate {
            source: "qqmusic".into(), source_id: "compilation".into(),
            title: "Song".into(), artist: "Alice".into(), album: "Compilation".into(),
            duration_ms: 180_000, score: 110., cover_url: None,
            has_verbatim_hint: true, title_aliases: vec![], artist_aliases: vec![],
        };
        let second = SearchCandidate { source_id: "other".into(), score: 109., ..other.clone() };
        let exact = SearchCandidate { source_id: "studio".into(), album: "Studio".into(), score: 108., ..other.clone() };
        let unrelated = SearchCandidate { source_id: "wrong".into(), artist: "Bob".into(), album: "Studio".into(), score: 111., ..other.clone() };
        let candidates = [&other, &second, &exact, &unrelated];
        let verified: Vec<_> = candidates.into_iter().filter(|c| check_match(c, &["Song".into()], &[("Alice".into(), "Song".into())], "Studio", 180_000).is_ok()).collect();
        let order = ordered_verified_source(&verified, "qqmusic", "Song", "Alice", "Studio", 180_000);
        assert_eq!(order[0].source_id, "studio");
        assert!(!order.iter().any(|c| c.source_id == "wrong"));
        assert_eq!(ordered_verified_source(&verified, "qqmusic", "Song", "Alice", "", 180_000)[0].source_id, "compilation");
    }
}
