use reqwest::Client;
use serde::{Deserialize, Serialize};
use crate::models::JobOffer;
use crate::config::AiConfig;
use tracing::{info, warn};

#[derive(Serialize)]
struct OllamaRequest {
    model: String,
    prompt: String,
    stream: bool,
}

#[derive(Deserialize)]
struct OllamaResponse {
    response: String,
}

/// Score une offre avec Ollama — utilise la config au lieu du hardcodé
pub async fn score_offer(client: &Client, offer: &JobOffer, job_description: &str, config: &AiConfig) -> Option<String> {
    let short_desc: String = job_description.chars().take(1500).collect();

    let prompt = format!(
        "Tu es un expert en recrutement tech. Compare ce CV avec cette offre d'emploi.\n\n\
         === CV ===\n{}\n\n\
         === OFFRE ===\n\
         Titre: {}\n\
         Entreprise: {}\n\
         Expérience demandée: {}\n\
         Contrat: {}\n\
         Description:\n{}\n\n\
         Réponds UNIQUEMENT dans ce format (3 lignes max) :\n\
         SCORE: XX/100\n\
         MATCH: les compétences qui matchent\n\
         AVIS: GO ou NO GO + raison courte",
        config.cv_summary,       // depuis la config
        offer.title,
        offer.company,
        offer.experience,
        offer.contract,
        short_desc
    );

    let request = OllamaRequest {
        model: config.model.clone(),  // depuis la config
        prompt,
        stream: false,
    };

    match client
        .post("http://localhost:11434/api/generate")
        .json(&request)
        .send()
        .await
    {
        Ok(resp) => {
            match resp.json::<OllamaResponse>().await {
                Ok(data) => {
                    info!("🤖 Score reçu pour : {}", offer.title);
                    Some(data.response)
                }
                Err(e) => {
                    warn!("⚠️  Erreur parsing réponse Ollama : {}", e);
                    None
                }
            }
        }
        Err(e) => {
            warn!("⚠️  Ollama injoignable : {} — est-ce qu'il tourne ?", e);
            None
        }
    }
}