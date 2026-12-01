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
    /// Empreinte du CV utilisé pour l'évaluation → re-scoring si le CV change
    #[serde(default)]
    pub cv_hash: Option<String>,
    #[serde(default)]
    pub status: ApplicationStatus,
    /// false si l'offre n'apparaît plus dans les résultats rekrute
    #[serde(default = "default_true")]
    pub active: bool,
}

fn default_true() -> bool {
    true
}

impl JobOffer {
    /// Score numérique (nouveau format JSON, sinon parsing de l'ancien texte libre)
    pub fn score(&self) -> u32 {
        if let Some(eval) = &self.evaluation {
            return eval.score;
        }
        self.ai_score.as_deref().map(legacy_score).unwrap_or(0)
    }

    /// Vrai si l'offre a déjà été évaluée avec ce CV
    pub fn is_scored_with(&self, cv_hash: &str) -> bool {
        self.evaluation.is_some() && self.cv_hash.as_deref() == Some(cv_hash)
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
        assert_eq!(offer.status, ApplicationStatus::Todo);
        assert!(offer.active);
        assert!(!offer.is_scored_with("abc"));
    }
}
