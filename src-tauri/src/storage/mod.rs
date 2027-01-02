pub(crate) mod transaction;
pub(crate) use transaction::ensure_regular;
pub use transaction::atomic_write;
mod settings;
pub use settings::*;
mod migration;
pub use migration::*;
mod library;
pub use library::*;
mod song;
pub use song::*;
mod calibration;
pub use calibration::*;
mod cover_cache;
pub use cover_cache::*;
mod export;
pub use export::*;
mod search_log;
pub use search_log::*;

pub const LYRIC_FILE: &str = "lyric.lrc";
pub const TRANS_FILE: &str = "trans.lrc";
pub const RUBY_FILE: &str = "ruby.lrc";
pub const ROMA_FILE: &str = "roma.lrc";
pub const META_FILE: &str = "meta.json";
pub const INDEX_FILE: &str = "index.json";
pub const CUSTOM_READINGS_FILE: &str = "custom_readings.toml";

/// Accept UTF-8 files saved with a BOM, without altering non-leading text.
pub(crate) fn strip_bom(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

#[cfg(test)]
use crate::model::lrc::parse_lrc;
#[cfg(test)]
use chrono::Utc;
#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_folder_number_parsing_and_formatting() {
        assert_eq!(parse_folder_number("00001"), Some(1));
        assert_eq!(parse_folder_number("00218"), Some(218));
        assert_eq!(parse_folder_number("100000"), Some(100000));
        assert_eq!(parse_folder_number("001 - YOASOBI - 夜に駆ける"), Some(1));
        assert_eq!(parse_folder_number("YOASOBI - 夜に駆ける"), None);
        assert_eq!(parse_folder_number("00000"), None);

        assert!(is_pure_numeric_folder("00001"));
        assert!(is_pure_numeric_folder("100000"));
        assert!(!is_pure_numeric_folder("001"));
        assert!(!is_pure_numeric_folder("001 - YOASOBI - 夜に駆ける"));

        assert_eq!(format_numbered_folder(7), "00007");
        assert_eq!(format_numbered_folder(218), "00218");
        assert_eq!(format_numbered_folder(100000), "100000");
    }

    #[test]
    fn test_numeric_folder_migration_and_index_lookup() {
        let base =
            std::env::temp_dir().join(format!("lrcstudio_test_index_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // 1. Interim numbered folder `001 - YOASOBI - 夜に駆ける`
        let f1 = base.join("001 - YOASOBI - 夜に駆ける");
        fs::create_dir_all(&f1).unwrap();
        fs::write(
            f1.join(LYRIC_FILE),
            "[ti:]\n[ar:]\n[00:01.00]test\n",
        )
        .unwrap();

        // 2. Legacy unnumbered folder `Ado - 唱`
        let f2 = base.join("Ado - 唱");
        fs::create_dir_all(&f2).unwrap();
        fs::write(f2.join(LYRIC_FILE), "[00:02.00]Na-na-na-na-na\n").unwrap();
        fs::write(f2.join(TRANS_FILE), "[00:02.00]唱吧\n").unwrap();

        // Trigger migration & index build
        let songs = list_local_songs(&base);
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].folder_name, "00001");
        assert_eq!(songs[0].song_number, Some(1));
        assert_eq!(songs[0].artist, "YOASOBI");
        assert_eq!(songs[0].title, "夜に駆ける");

        assert_eq!(songs[1].folder_name, "00002");
        assert_eq!(songs[1].song_number, Some(2));
        assert_eq!(songs[1].artist, "Ado");
        assert_eq!(songs[1].title, "唱");

        // Verify index.json exists and records companion files accurately
        let idx_text = fs::read_to_string(base.join(INDEX_FILE)).unwrap();
        let idx: BTreeMap<String, LibraryIndexEntry> = serde_json::from_str(&idx_text).unwrap();
        assert_eq!(idx.len(), 2);
        assert_eq!(idx["00001"].title, "夜に駆ける");
        assert!(!idx["00001"].has_trans);
        assert_eq!(idx["00002"].title, "唱");
        assert!(idx["00002"].has_trans);

        // Verify fast lookup via index.json
        let found = find_local_song_folder(&base, "Ado", "唱").unwrap();
        assert_eq!(found.file_name().unwrap().to_str().unwrap(), "00002");

        let _ = fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod safety_tests;
