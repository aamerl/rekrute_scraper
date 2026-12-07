// models.rs — Définition des structures de données

use serde::{Deserialize, Serialize};

/// Évaluation structurée renvoyée par le LLM
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AiEvaluation {
    /// Score d'adéquation CV / offre (0-100)
    pub score: u32,
    /// "GO" ou "NO GO"
    pub verdict: String,
    /// Compétences du CV qui matchent l'offre
    #[serde(default)]
    pub matched_skills: Vec<String>,
    /// Compétences demandées absentes du CV
    #[serde(default)]
    pub missing_skills: Vec<String>,
    /// Justification courte
    #[serde(default)]
    pub reason: String,
    /// Accroche personnalisée à réutiliser dans la candidature
    #[serde(default)]
    pub pitch: String,
    /// Détail des critères (absent pour les évaluations de l'ancienne méthode)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criteria: Option<Criteria>,
}

/// Critères donnés par le LLM ; le score final est calculé dans ai::compute_score
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Criteria {
    pub stack: u32,
    /// Catégorie du poste (voir ai::ROLE_CATEGORIES) — convertie en points via [scoring.role_points]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_category: Option<String>,
    /// Ancienne méthode (v2/v3) : notes rôle et domaine données directement par le LLM
    #[serde(default)]
    pub role: u32,
    #[serde(default)]
    pub domain: u32,
    #[serde(default)]
    pub dealbreakers: Vec<String>,
    #[serde(default)]
    pub required_skills: Vec<String>,
}

/// Statut de candidature — modifiable à la main dans le JSON, conservé entre les exécutions
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationStatus {
    #[default]
    Todo,
    Applied,
    Interview,
    Rejected,
    Ignored,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobOffer {
    pub title: String,
    pub url: String,
    pub company: String,
    pub date_pub: String,
    pub experience: String,
    pub contract: String,
    pub remote: String,
    /// Ancien format texte libre (conservé pour compatibilité avec les anciens JSON)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_score: Option<String>,
    #[serde(default)]
    pub evaluation: Option<AiEvaluation>,
    /// Empreinte CV + modèle + méthode de notation → re-scoring si l'un d'eux change
    #[serde(default)]
    pub cv_hash: Option<String>,
    #[serde(default)]
    pub status: ApplicationStatus,
    /// false si l'offre n'apparaît plus dans les résultats rekrute
    #[serde(default = "default_true")]
    pub active: bool,
    /// Ajustement du score lié à la localisation / au télétravail (voir location.rs)
    #[serde(default)]
    pub location_bonus: i32,
    #[serde(default)]
    pub location_label: String,
    /// Dates (UTC) de première et dernière apparition dans les résultats rekrute
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_seen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<String>,
}

fn default_true() -> bool {
    true
}

impl JobOffer {
    /// Adéquation CV / offre selon le LLM (nouveau format JSON, sinon ancien texte libre)
    pub fn fit_score(&self) -> Option<u32> {
        if let Some(eval) = &self.evaluation {
            return Some(eval.score);
        }
        self.ai_score.as_deref().map(legacy_score)
    }

    /// Score final = adéquation CV + ajustement localisation, borné à 0..=100
    pub fn score(&self) -> u32 {
        match self.fit_score() {
            Some(fit) => (fit as i32 + self.location_bonus).clamp(0, 100) as u32,
            None => 0,
        }
    }
}

/// Extrait "XX" de "SCORE: XX/100"
fn legacy_score(text: &str) -> u32 {
    text.split("/100")
        .next()
        .map(|s| {
            let digits: String = s
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.chars().rev().collect::<String>()
        })
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_score() {
        assert_eq!(legacy_score("SCORE: 85/100\nMATCH: x"), 85);
        assert_eq!(legacy_score("rien"), 0);
    }

    #[test]
    fn loads_legacy_json() {
        let json = r#"{"title":"t","url":"u","company":"c","date_pub":"d",
            "experience":"e","contract":"CDI","remote":"","ai_score":"SCORE: 70/100"}"#;
        let offer: JobOffer = serde_json::from_str(json).unwrap();
        assert_eq!(offer.score(), 70);
        let mut remote = offer.clone();
        remote.location_bonus = 10;
        assert_eq!(remote.score(), 80);
        remote.ai_score = Some("SCORE: 95/100".into());
        assert_eq!(remote.score(), 100);
        assert_eq!(offer.status, ApplicationStatus::Todo);
        assert!(offer.active);
    }
}
