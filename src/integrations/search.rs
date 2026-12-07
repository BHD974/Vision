#[path = "search/clues.rs"]
mod clues;
#[path = "search/prowlarr_episode.rs"]
mod prowlarr_episode;
#[path = "search/prowlarr_season.rs"]
mod prowlarr_season;
#[path = "search/prowlarr_special.rs"]
mod prowlarr_special;
#[path = "search/sonarr.rs"]
mod sonarr;

pub(crate) use clues::*;
pub(crate) use prowlarr_episode::*;
pub(crate) use prowlarr_season::*;
pub(crate) use prowlarr_special::*;
pub(crate) use sonarr::*;
