mod import;
mod manual;
mod track;

pub use import::*;
pub use manual::*;
pub use track::*;

use std::path::PathBuf;

use crate::annotator::annotate_song_lines;
use crate::storage::load_custom_readings;

async fn annotate_off_thread(
    mut lines: Vec<crate::model::LyricLine>,
    dir: PathBuf,
    ruby: bool,
    roma: bool,
) -> Result<Vec<crate::model::LyricLine>, String> {
    tokio::task::spawn_blocking(move || {
        let readings = load_custom_readings(&dir);
        let _ = annotate_song_lines(&mut lines, &readings, false, ruby, roma, false);
        lines
    })
    .await
    .map_err(|e| e.to_string())
}
