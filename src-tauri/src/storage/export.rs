use super::atomic_write;
use crate::model::{LyricLine, SongMeta};
use std::path::{Path, PathBuf};

/// Write an AI-ready translation scaffold (`trans.lrc`) containing song context, prompt rules,
/// original lyrics in `# 原文:` comments, and exact `[mm:ss.xxx]` timestamps so the user can
/// hand it directly to any LLM to translate line-by-line!
pub fn export_ai_translation_template(
    folder: &Path,
    meta: &SongMeta,
    lines: &[LyricLine],
) -> Result<(PathBuf, String), String> {
    let path = folder.join("translation_template.lrc");
    let mut out = format!(
        "# LrcStudio AI 翻译模板\n\
         # 歌曲: {} - {}\n\
         # 任务: 请将每行 `# 原文:` 翻译为自然流畅的中文，直接写在紧随其后的 `[mm:ss.xxx]` 后面。\n\
         # 规则: 1) 严格保留所有 `[mm:ss.xxx]` 时间戳不变；2) 不要合并行、不要省略重复副歌；3) 直接输出完整 LRC 内容即可，无需额外解释。\n",
        meta.title.replace(['\r', '\n'], " "),
        if meta.artist.trim().is_empty() { "未知歌手".to_string() } else { meta.artist.replace(['\r', '\n'], " ") }
    );
    for line in lines {
        if line.text.trim().is_empty() {
            continue;
        }
        let ts = crate::model::lrc::format_timestamp_ms(line.start_ms);
        out.push_str(&format!("# 原文: {}\n", line.text.replace(['\r', '\n'], " ")));
        let existing = line.translation.as_deref().unwrap_or("").trim();
        out.push_str(&format!("[{}]{}\n", ts, existing.replace(['\r', '\n'], " ")));
    }
    atomic_write(&path, &out).map_err(|e| format!("导出翻译模板失败: {e}"))?;
    Ok((path, out))
}
