use crate::config::AiConfig;
use crate::filter::normalize;
use crate::models::{AiEvaluation, JobOffer};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;
use tracing::{info, warn};

#[derive(Serialize)]
struct OllamaRequest {
    model: String,
    prompt: String,
    stream: bool,
    /// Schéma JSON imposé à la sortie (structured outputs Ollama)
    format: serde_json::Value,
    options: serde_json::Value,
}

#[derive(Deserialize)]
struct OllamaResponse {
    response: String,
}

/// Empreinte stable (FNV-1a) du CV, pour savoir si une offre doit être ré-évaluée
pub fn cv_hash(cv: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in cv.trim().bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", hash)
}

fn output_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "score": { "type": "integer", "minimum": 0, "maximum": 100 },
            "verdict": { "type": "string", "enum": ["GO", "NO GO"] },
            "matched_skills": { "type": "array", "items": { "type": "string" } },
            "missing_skills": { "type": "array", "items": { "type": "string" } },
            "reason": { "type": "string" },
            "pitch": { "type": "string" }
        },
        "required": ["score", "verdict", "matched_skills", "missing_skills", "reason", "pitch"]
    })
}

fn build_prompt(cv: &str, offer: &JobOffer, job_description: &str) -> String {
    let desc: String = job_description.chars().take(4000).collect();
    format!(
        "Tu es un recruteur tech senior. Évalue objectivement l'adéquation entre ce CV et cette offre.\n\n\
         === CV DU CANDIDAT ===\n{cv}\n\n\
         === OFFRE ===\n\
         Titre : {title}\n\
         Entreprise : {company}\n\
         Expérience demandée : {exp}\n\
         Contrat : {contract}\n\
         Télétravail : {remote}\n\
         Description :\n{desc}\n\n\
         === BARÈME ===\n\
         - 85-100 : cœur de métier du candidat (data engineering / architecture data / tech lead data, stack proche).\n\
         - 70-84 : bon fit, quelques technologies ou un domaine à acquérir.\n\
         - 50-69 : fit partiel (rôle voisin, stack majoritairement différente).\n\
         - 0-49 : hors profil (poste junior, techno principale absente du CV : SAP, .NET, mobile, front-end pur, \
         support, commercial, data analyst/BI pur, etc.).\n\
         Pénalise un poste nettement moins senior que le profil (9 ans d'expérience, lead de 3 à 15 ingénieurs).\n\
         matched_skills : uniquement des compétences présentes À LA FOIS dans le CV et dans l'offre.\n\
         missing_skills : uniquement des compétences EXIGÉES par l'offre et ABSENTES du CV (vérifie le CV avant de lister).\n\
         verdict = \"GO\" si score >= 70, sinon \"NO GO\".\n\
         reason : 1 à 2 phrases.\n\
         pitch : 3 phrases maximum, en français, à la première personne, pour l'accroche du message de candidature, \
         en citant une réalisation chiffrée du CV pertinente pour CETTE offre.\n\
         Réponds uniquement en JSON.",
        cv = cv,
        title = offer.title,
        company = offer.company,
        exp = offer.experience,
        contract = offer.contract,
        remote = offer.remote,
        desc = desc,
    )
}

/// Parse la réponse du LLM ; tolère du texte autour du JSON
fn parse_evaluation(raw: &str) -> Option<AiEvaluation> {
    if let Ok(eval) = serde_json::from_str::<AiEvaluation>(raw) {
        return Some(eval);
    }
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    serde_json::from_str(&raw[start..=end]).ok()
}

/// Évalue une offre avec Ollama
pub async fn score_offer(
    client: &Client,
    offer: &JobOffer,
    job_description: &str,
    cv: &str,
    config: &AiConfig,
) -> Option<AiEvaluation> {
    let request = OllamaRequest {
        model: config.model.clone(),
        prompt: build_prompt(cv, offer, job_description),
        stream: false,
        format: output_schema(),
        options: json!({ "temperature": 0.2, "num_ctx": config.num_ctx }),
    };

    let url = format!("{}/api/generate", config.ollama_url.trim_end_matches('/'));
    let resp = match client
        .post(&url)
        .timeout(Duration::from_secs(300))
        .json(&request)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            warn!("⚠️  Ollama injoignable ({}) : {} — `ollama serve` tourne ?", url, e);
            return None;
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        warn!(
            "⚠️  Ollama a répondu {} : {} — modèle '{}' installé ? (`ollama pull {}`)",
            status, body, config.model, config.model
        );
        return None;
    }

    let data = match resp.json::<OllamaResponse>().await {
        Ok(d) => d,
        Err(e) => {
            warn!("⚠️  Réponse Ollama illisible : {}", e);
            return None;
        }
    };

    match parse_evaluation(&data.response) {
        Some(mut eval) => {
            eval.score = eval.score.min(100);
            // Les petits modèles listent parfois en "manquant" des compétences présentes dans le CV
            let cv_norm = normalize(cv);
            eval.missing_skills
                .retain(|skill| !cv_norm.contains(&normalize(skill.trim())));
            info!("🤖 {}/100 {} — {}", eval.score, eval.verdict, offer.title);
            Some(eval)
        }
        None => {
            warn!("⚠️  JSON invalide renvoyé par le modèle : {}", data.response);
            None
        }
    }
}

/// Vérifie qu'Ollama répond avant de lancer le scoring
pub async fn is_available(client: &Client, config: &AiConfig) -> bool {
    let url = format!("{}/api/tags", config.ollama_url.trim_end_matches('/'));
    client
        .get(&url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_trim_insensitive() {
        assert_eq!(cv_hash("abc"), cv_hash("  abc\n"));
        assert_ne!(cv_hash("abc"), cv_hash("abd"));
    }

    #[test]
    fn parses_json_with_noise() {
        let raw = "Voici :\n{\"score\": 82, \"verdict\": \"GO\", \"matched_skills\": [\"Spark\"], \
                   \"missing_skills\": [], \"reason\": \"r\", \"pitch\": \"p\"}\nFin";
        let eval = parse_evaluation(raw).unwrap();
        assert_eq!(eval.score, 82);
        assert_eq!(eval.matched_skills, vec!["Spark"]);
    }
}
