mod cache;
mod catalog;
mod download;
mod probe;
mod urls;
mod variants;

pub use cache::*;
pub use catalog::*;
pub use download::*;
pub use probe::*;
pub use urls::*;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CoverSearchCandidate {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverResolutionInfo {
    pub cover_url: String,
    pub hd_url: String,
    pub width: u32,
    pub height: u32,
}
