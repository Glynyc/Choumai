//! VNDB integration (API v2 "Kana"). Phase 3a: metadata, releases, characters,
//! staff and images, cached locally so the detail view works offline.

pub mod bbcode;
pub mod client;
pub mod filters;
pub mod fetch;
pub mod friends;
pub mod account;
pub mod images;
pub mod sync;
pub mod writeback;
