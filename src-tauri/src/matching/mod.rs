pub(crate) mod artist;
pub(crate) mod decision;
pub(crate) mod gate;
pub(crate) mod normalize;
pub(crate) mod scoring;
#[cfg(test)]
mod tests;
mod version;
pub(crate) use version::versions_agree;
