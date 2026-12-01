// config.rs — Chargement de la configuration depuis config.toml

use serde::Deserialize;
use tracing::{error, info, warn};

#[derive(Deserialize)]
pub struct Config {
    pub scraper: ScraperConfig,
    pub filter: FilterConfig,
    pub ai: AiConfig,
}

#[derive(Deserialize)]
pub struct ScraperConfig {
    pub output_file: String,
    #[serde(default = "default_report_file")]
    pub report_file: String,
    pub keywords: Vec<String>,
    /// Pause entre deux requêtes HTTP (politesse envers rekrute.com)
    #[serde(default = "default_delay_ms")]
    pub delay_ms: u64,
}

#[derive(Deserialize)]
pub struct FilterConfig {
    /// Au moins un de ces termes doit apparaître dans le titre (insensible casse/accents)
    pub profile_keywords: Vec<String>,
    /// Aucun de ces termes ne doit apparaître dans le titre
    #[serde(default)]
    pub exclude_keywords: Vec<String>,
    /// Types de contrat exclus (ex: "Stage")
    #[serde(default)]
    pub exclude_contracts: Vec<String>,
    pub valid_experience: Vec<String>,
}

#[derive(Deserialize)]
pub struct AiConfig {
    pub model: String,
    #[serde(default = "default_ollama_url")]
    pub ollama_url: String,
    /// Fichier contenant le CV complet (prioritaire sur cv_summary)
    #[serde(default)]
    pub cv_file: Option<String>,
    /// CV résumé en ligne (fallback si cv_file absent)
    #[serde(default)]
    pub cv_summary: String,
    /// Score minimal pour apparaître dans la shortlist
    #[serde(default = "default_min_score")]
    pub min_score: u32,
    /// Taille du contexte Ollama (le défaut d'Ollama tronque les longs prompts)
    #[serde(default = "default_num_ctx")]
    pub num_ctx: u32,
    /// Ignorer les offres déjà évaluées et les ré-évaluer toutes
    #[serde(default)]
    pub force_rescore: bool,
}

fn default_report_file() -> String {
    "shortlist.md".into()
}
fn default_delay_ms() -> u64 {
    300
}
fn default_ollama_url() -> String {
    "http://localhost:11434".into()
}
fn default_min_score() -> u32 {
    70
}
fn default_num_ctx() -> u32 {
    8192
}

impl AiConfig {
    /// Texte du CV envoyé au LLM : cv_file si présent, sinon cv_summary
    pub fn cv_text(&self) -> Option<String> {
        if let Some(path) = &self.cv_file {
            match std::fs::read_to_string(path) {
                Ok(text) if !text.trim().is_empty() => {
                    info!("📄 CV chargé depuis {} ({} caractères)", path, text.len());
                    return Some(text);
                }
                Ok(_) => warn!("⚠️  {} est vide", path),
                Err(e) => warn!("⚠️  Impossible de lire {} : {}", path, e),
            }
        }
        if self.cv_summary.trim().is_empty() {
            error!("❌ Aucun CV : renseigne ai.cv_file ou ai.cv_summary dans config.toml");
            None
        } else {
            info!("📄 CV chargé depuis cv_summary");
            Some(self.cv_summary.clone())
        }
    }
}

impl Config {
    pub fn load() -> Option<Config> {
        let content = match std::fs::read_to_string("config.toml") {
            Ok(c) => c,
            Err(e) => {
                error!("❌ config.toml introuvable : {}", e);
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
