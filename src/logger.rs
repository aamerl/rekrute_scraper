// logger.rs — Initialisation du système de logs
//
// En Python tu ferais :
//   import logging
//   logging.basicConfig(level=logging.INFO)
//
// En Rust, tracing = le standard moderne
// tracing-subscriber = le "handler" qui affiche les logs

use tracing_subscriber::EnvFilter;

pub fn init() {
    tracing_subscriber::fmt()
        .with_target(false)
        .with_level(true)
        .with_env_filter(
            // try_from_default_env() = essaie de lire RUST_LOG
            // unwrap_or_else = si pas défini, utilise "info" par défaut
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info"))
        )
        .init();
}