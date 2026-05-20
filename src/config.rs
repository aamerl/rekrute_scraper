// config.rs — Chargement de la configuration depuis config.toml
//
// En Python tu ferais :
//   import toml
//   config = toml.load("config.toml")
//   keywords = config["scraper"]["keywords"]
//
// En Rust, serde désérialise automatiquement le TOML vers des structs

use serde::Deserialize;
use tracing::{info, error};

// Chaque section [xxx] du TOML = une struct
// La struct principale contient les sous-structs

#[derive(Deserialize)]
pub struct Config {
    pub scraper: ScraperConfig,
    pub filter: FilterConfig,
    pub ai: AiConfig,
}

#[derive(Deserialize)]
pub struct ScraperConfig {
    pub output_file: String,
    pub keywords: Vec<String>,
}

#[derive(Deserialize)]
pub struct FilterConfig {
    pub profile_keywords: Vec<String>,
    pub valid_experience: Vec<String>,
}

#[derive(Deserialize)]
pub struct AiConfig {
    pub model: String,
    pub cv_summary: String,
}

impl Config {
    /// Charge la config depuis config.toml
    /// Retourne la Config ou crash avec un message clair
    /// (pas d'unwrap, mais on quitte proprement si pas de config)
    pub fn load() -> Option<Config> {
        let content = match std::fs::read_to_string("config.toml") {
            Ok(c) => c,
            Err(e) => {
                error!("❌ config.toml introuvable : {}", e);
                error!("   Crée un fichier config.toml à la racine du projet");
                return None;
            }
        };

        match toml::from_str(&content) {
            Ok(config) => {
                info!("⚙️  Config chargée depuis config.toml");
                Some(config)
            }
            Err(e) => {
                error!("❌ config.toml invalide : {}", e);
                None
            }
        }
    }
}