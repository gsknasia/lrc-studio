use reqwest::Client;

use crate::matching::{decision::select_recording, gate::*};
use crate::model::lrc::has_valid_timeline;
use crate::model::{LyricLine, LyricType, SearchCandidate};

use super::{
    apple_resolve, build_smart_queries, companion_time, dedup_and_sort_candidates, fetch_candidate,
    score_candidate_with_aliases, search_qq_and_netease, AutoFetchOutcome, FetchedLyrics,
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
) {
    if queries.len() >= 4 {
        let (b2, b3, b4) = tokio::join!(
            search_qq_and_netease(client, &queries[1], title, artist, album, duration_ms),
            search_qq_and_netease(client, &queries[2], title, artist, album, duration_ms),
            search_qq_and_netease(client, &queries[3], title, artist, album, duration_ms),
        );
        all_candidates.extend(b2);
        all_candidates.extend(b3);
        all_candidates.extend(b4);
    } else if queries.len() >= 3 {
        let (b2, b3) = tokio::join!(
            search_qq_and_netease(client, &queries[1], title, artist, album, duration_ms),
            search_qq_and_netease(client, &queries[2], title, artist, album, duration_ms),
        );
        all_candidates.extend(b2);
        all_candidates.extend(b3);
    } else if queries.len() >= 2 {
        let b2 = search_qq_and_netease(client, &queries[1], title, artist, album, duration_ms).await;
        all_candidates.extend(b2);
    }
    dedup_and_sort_candidates(all_candidates);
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
    if !resolved.artist.trim().is_empty() {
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
    dedup_and_sort_candidates(all_candidates);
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
    let mut gate_albums: Vec<String> = if album.trim().is_empty() {
        Vec::new()
    } else {
        vec![album.to_string()]
    };
    let mut gate_duration = duration_ms;
    let mut accepted_titles: Vec<String> = vec![title.to_string()];
    let mut accepted_pairs: Vec<(String, String)> = vec![(artist.to_string(), title.to_string())];

    // Pass 1: lean query (`core_title + primary_artist`) — hits 95%+ of songs in a single fast request!
    let b1 = search_qq_and_netease(client, &queries[0], title, artist, album, duration_ms).await;
    all_candidates.extend(b1);
    dedup_and_sort_candidates(&mut all_candidates);

    let best_after_p1 = all_candidates
        .iter()
        .find(|c| passes_auto_match_gate(c, &accepted_titles, &accepted_pairs, album, duration_ms))
        .map(|c| c.score)
        .unwrap_or(f64::NEG_INFINITY);

    // Pass 2: only fire fallback queries (`core_title + album`, `raw (feat.)`, etc.) in parallel
    // if Pass 1 didn't already find a high-confidence match!
    if best_after_p1 < 75.0 && queries.len() >= 2 {
        run_pass2_fallbacks(
            client,
            &queries,
            title,
            artist,
            album,
            duration_ms,
            &mut all_candidates,
        )
        .await;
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
            diagnostic_log: log,
        };
    };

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
            diagnostic_log: log,
        };
    }

    log.push_str("Result: FAILED (no QQ/NetEase candidate had valid synced timeline)\n");
    AutoFetchOutcome {
        result: Err("QQ音乐与网易云均未返回带有效时间轴的歌词，可尝试手动搜索或导入本地 LRC".to_string()),
        diagnostic_log: log,
    }
}
