// config.rs — Chargement de la configuration depuis config.toml

use serde::Deserialize;
use tracing::{error, info, warn};

#[derive(Deserialize)]
pub struct Config {
    pub scraper: ScraperConfig,
    pub filter: FilterConfig,
    pub ai: AiConfig,
    #[serde(default)]
    pub location: LocationConfig,
    #[serde(default)]
    pub scoring: ScoringConfig,
}

/// Barème du score d'adéquation CV (recalculé à l'affichage : pas besoin de relancer l'IA)
#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct ScoringConfig {
    pub stack_weight: f64,
    pub role_weight: f64,
    pub dealbreaker_penalty: u32,
    pub dealbreaker_max_penalty: u32,
    /// Points (0-10) par catégorie de rôle (voir ai::ROLE_CATEGORIES)
    pub role_points: std::collections::HashMap<String, u32>,
}

impl Default for ScoringConfig {
    fn default() -> Self {
        let role_points = [
            ("architecte_data", 10),
            ("tech_lead_data", 10),
            ("data_engineer", 9),
            ("data_scientist", 6),
            ("devops_cloud", 6),
            ("dev_backend", 6),
            ("tech_lead_autre", 5),
            ("chef_de_projet", 4),
            ("bi_analytics", 3),
            ("autre", 1),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        ScoringConfig {
            stack_weight: 0.55,
            role_weight: 0.45,
            dealbreaker_penalty: 15,
            dealbreaker_max_penalty: 45,
            role_points,
        }
    }
}

/// Ajustement du score selon la localisation (ajouté au score d'adéquation du LLM)
#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct LocationConfig {
    pub home_cities: Vec<String>,
    pub nearby_cities: Vec<String>,
    /// Villes acceptables uniquement en hybride (traitées comme "proches"), pénalisées si 100 % sur site
    pub hybrid_ok_cities: Vec<String>,
    pub full_remote_bonus: i32,
    pub home_bonus: i32,
    pub nearby_bonus: i32,
    pub far_hybrid_penalty: i32,
    pub far_onsite_penalty: i32,
}

impl Default for LocationConfig {
    fn default() -> Self {
        let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect();
        LocationConfig {
            home_cities: v(&["Casablanca", "Casa"]),
            nearby_cities: v(&["Mohammedia", "Bouskoura", "Berrechid", "Nouaceur", "Dar Bouazza"]),
            hybrid_ok_cities: v(&["Rabat"]),
            full_remote_bonus: 10,
            home_bonus: 5,
            nearby_bonus: 0,
            far_hybrid_penalty: -5,
            far_onsite_penalty: -10,
        }
    }
}

#[derive(Deserialize)]
pub struct ScraperConfig {
    /// Base SQLite (offres, statuts, historique des évaluations)
    #[serde(default = "default_db_file")]
    pub db_file: String,
    /// Ancien fichier JSON : importé au premier lancement, cible par défaut de `export`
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
    /// Mode "réflexion" des modèles qui le supportent (qwen3…). false = plus rapide.
    /// Laisser absent pour les modèles sans ce mode (gemma, mistral).
    #[serde(default)]
    pub think: Option<bool>,
    /// Ignorer les offres déjà évaluées et les ré-évaluer toutes
    #[serde(default)]
    pub force_rescore: bool,
}

fn default_db_file() -> String {
    "rekrute.db".into()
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
