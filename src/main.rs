mod domain;
mod models;
#[path = "integrations/specials.rs"]
mod specials;
/// Internal storage primitives; no additional HTTP exposure.
pub mod storage;
use crate::{manual_grab::*, radarr_search::*, specials::*};
#[path = "integrations/manual_grab.rs"]
mod manual_grab;
#[path = "integrations/prowlarr_verification.rs"]
mod prowlarr_verification;
#[cfg(test)]
use prowlarr_verification::*;
mod release_validation;
#[cfg(test)]
use release_validation::*;
#[path = "integrations/radarr_search.rs"]
mod radarr_search;
#[path = "integrations/search.rs"]
mod search;
use search::*;
#[path = "integrations/arr_client.rs"]
mod arr_client;
mod integration_settings;
#[path = "integrations/service.rs"]
mod service;
#[path = "integrations/sonarr_catalog.rs"]
mod sonarr_catalog;
use sonarr_catalog::*;
#[path = "integrations/radarr_catalog.rs"]
mod radarr_catalog;
use radarr_catalog::*;
mod dashboard;
#[path = "integrations/downloads.rs"]
mod downloads;
#[path = "integrations/rdt.rs"]
mod rdt;
use dashboard::*;
mod objectives;
use objectives::*;
mod account;
use account::*;
mod http;
mod i18n;
use http::static_assets::*;
mod app;
mod security;
use app::build_router;
mod dependencies;
#[path = "integrations/gotify.rs"]
mod gotify;
#[path = "integrations/jellyfin.rs"]
mod jellyfin;
#[path = "integrations/plex.rs"]
mod plex;
#[path = "integrations/quven.rs"]
mod quven;
#[path = "integrations/seerr.rs"]
mod seerr;
#[path = "integrations/tdarr.rs"]
mod tdarr;
use dependencies::*;
mod gateway;
mod monitoring;
mod startup;
#[tokio::main]
async fn main() {
    startup::run().await;
}
#[cfg(test)]
mod release_eligibility_tests;
#[cfg(test)]
mod router_tests;
#[cfg(test)]
mod search_identity_tests;
#[cfg(test)]
mod security_regression_tests;
#[cfg(test)]
mod special_search_tests;
