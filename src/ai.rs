use crate::config::AiConfig;
use crate::filter::normalize;
use crate::models::{AiEvaluation, Criteria, JobOffer};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    think: Option<bool>,
}

#[derive(Deserialize)]
struct OllamaResponse {
    response: String,
}

/// Version de la méthode de notation : l'incrémenter force la ré-évaluation des offres
const SCORING_VERSION: &str = "v3-criteria-real-description";

/// Poids des critères dans le score final (somme = 1)
const W_STACK: f64 = 0.45;
const W_ROLE: f64 = 0.40;
const W_DOMAIN: f64 = 0.15;
/// Pénalité par point rédhibitoire (plafonnée)
const DEALBREAKER_PENALTY: u32 = 15;
const DEALBREAKER_MAX_PENALTY: u32 = 45;

/// Empreinte stable (FNV-1a)
fn fnv1a(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.trim().bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", hash)
}

/// Empreinte CV + modèle + méthode de notation : si l'un change, les offres sont ré-évaluées
pub fn evaluation_hash(cv: &str, config: &AiConfig) -> String {
    fnv1a(&format!("{}\n{}\n{}", cv.trim(), config.model, SCORING_VERSION))
}

/// Réponse brute attendue du LLM (les scores finaux sont calculés en Rust)
#[derive(Deserialize)]
struct LlmOutput {
    #[serde(default)]
    required_skills: Vec<String>,
    #[serde(default)]
    matched_skills: Vec<String>,
    #[serde(default)]
    missing_skills: Vec<String>,
    #[serde(default)]
    dealbreakers: Vec<String>,
    stack: u32,
    role: u32,
    domain: u32,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    pitch: String,
}

fn output_schema() -> serde_json::Value {
    let list = json!({ "type": "array", "items": { "type": "string" } });
    let note = json!({ "type": "integer", "minimum": 0, "maximum": 10 });
    // L'ordre compte : le modèle liste d'abord les faits, puis note
    json!({
        "type": "object",
        "properties": {
            "required_skills": list,
            "matched_skills": list,
            "missing_skills": list,
            "dealbreakers": list,
            "stack": note,
            "role": note,
            "domain": note,
            "reason": { "type": "string" },
            "pitch": { "type": "string" }
        },
        "required": ["required_skills", "matched_skills", "missing_skills", "dealbreakers",
                     "stack", "role", "domain", "reason", "pitch"]
    })
}

fn build_prompt(cv: &str, offer: &JobOffer, job_description: &str) -> String {
    let desc: String = job_description.chars().take(4000).collect();
    format!(
        "Tu es un recruteur tech senior, exigeant et précis. Évalue l'adéquation entre ce CV et cette offre.\n\n\
         === CV DU CANDIDAT ===\n{cv}\n\n\
         === OFFRE ===\n\
         Titre : {title}\n\
         Entreprise : {company}\n\
         Expérience demandée : {exp}\n\
         Contrat : {contract}\n\
         Description :\n{desc}\n\n\
         === CONSIGNES ===\n\
         1. required_skills : les technologies / compétences EXIGÉES par l'offre (pas les \"plus\").\n\
         2. matched_skills : celles de required_skills présentes dans le CV.\n\
         3. missing_skills : celles de required_skills ABSENTES du CV. Relis le CV avant de lister.\n\
         4. dealbreakers : uniquement des blocages nets, sinon liste vide. Exemples : techno ou produit CENTRAL \
         du poste absent du CV et non transférable (SAP, Apriso, ServiceNow, .NET, mobile, VoIP…), \
         poste junior ou stage, métier non technique.\n\
         5. Note chaque critère de 0 à 10 en utilisant toute l'échelle :\n\
         stack (couverture de required_skills) : 10 = quasiment tout est dans le CV ; 7 = l'essentiel, 1 ou 2 manques ; \
         5 = environ la moitié ; 3 = techno principale absente mais écosystème proche (ex : AWS au lieu de GCP) ; \
         0 = sans rapport.\n\
         role (rôle et séniorité) : 10 = architecte data, tech lead data, head of data ou data engineer senior ; \
         7 = rôle senior voisin (data scientist, devops / MLOps, développeur Python senior) ; \
         5 = rôle technique différent mais compatible (tech lead d'une autre stack, chef de projet technique data) ; \
         3 = rôle éloigné (BI / reporting pur, gouvernance non technique, support) ; 0 = junior ou non technique.\n\
         domain (contexte métier) : 10 = plateformes data à grande échelle, cloud, streaming, temps réel ; \
         5 = contexte neutre ; 0 = domaine exigeant une expertise métier absente du CV.\n\
         6. reason : 1 à 2 phrases factuelles.\n\
         7. pitch : 3 phrases maximum, en français, à la première personne, accroche du message de candidature, \
         citant une réalisation chiffrée du CV pertinente pour CETTE offre.\n\
         Réponds uniquement en JSON.",
        cv = cv,
        title = offer.title,
        company = offer.company,
        exp = offer.experience,
        contract = offer.contract,
        desc = desc,
    )
}

/// Score final calculé de façon déterministe à partir des critères
pub fn compute_score(c: &Criteria) -> u32 {
    let base = W_STACK * c.stack as f64 + W_ROLE * c.role as f64 + W_DOMAIN * c.domain as f64;
    let penalty = (DEALBREAKER_PENALTY * c.dealbreakers.len() as u32).min(DEALBREAKER_MAX_PENALTY);
    ((base * 10.0).round() as u32).saturating_sub(penalty).min(100)
}

/// Parse la réponse du LLM ; tolère du texte autour du JSON
fn parse_output(raw: &str) -> Option<LlmOutput> {
    if let Ok(out) = serde_json::from_str::<LlmOutput>(raw) {
        return Some(out);
    }
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    serde_json::from_str(&raw[start..=end]).ok()
}

/// Convertit la sortie du LLM en évaluation (nettoyage + calcul du score)
fn to_evaluation(out: LlmOutput, cv: &str, go_threshold: u32) -> AiEvaluation {
    // Les petits modèles listent parfois en "manquant" des compétences présentes dans le CV
    let cv_norm = normalize(cv);
    let mut missing = out.missing_skills;
    let before = missing.len();
    missing.retain(|skill| !cv_norm.contains(&normalize(skill.trim())));
    let removed = before - missing.len();
    if removed > 0 {
        info!("🧹 {} compétence(s) « manquante(s) » retirée(s) car présentes dans le CV", removed);
    }

    let criteria = Criteria {
        stack: out.stack.min(10),
        role: out.role.min(10),
        domain: out.domain.min(10),
        dealbreakers: out.dealbreakers.into_iter().filter(|d| !d.trim().is_empty()).collect(),
        required_skills: out.required_skills,
    };
    let score = compute_score(&criteria);
    let verdict = if score >= go_threshold && criteria.dealbreakers.is_empty() { "GO" } else { "NO GO" };

    AiEvaluation {
        score,
        verdict: verdict.into(),
        matched_skills: out.matched_skills,
        missing_skills: missing,
        reason: out.reason,
        pitch: out.pitch,
        criteria: Some(criteria),
    }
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
        think: config.think,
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

    match parse_output(&data.response) {
        Some(out) => {
            let eval = to_evaluation(out, cv, config.min_score);
            if let Some(c) = &eval.criteria {
                info!(
                    "🤖 {}/100 {} (stack {}, rôle {}, domaine {}, rédhibitoires {}) — {}",
                    eval.score, eval.verdict, c.stack, c.role, c.domain, c.dealbreakers.len(), offer.title
                );
            }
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

    fn criteria(stack: u32, role: u32, domain: u32, dealbreakers: usize) -> Criteria {
        Criteria {
            stack,
            role,
            domain,
            dealbreakers: vec!["x".into(); dealbreakers],
            required_skills: vec![],
        }
    }

    #[test]
    fn hash_changes_with_cv_and_model() {
        let mut cfg: AiConfig = toml::from_str("model = \"a\"").unwrap();
        let h = evaluation_hash("cv", &cfg);
        assert_eq!(h, evaluation_hash("  cv\n", &cfg));
        assert_ne!(h, evaluation_hash("cv2", &cfg));
        cfg.model = "b".into();
        assert_ne!(h, evaluation_hash("cv", &cfg));
    }

    #[test]
    fn computes_score_from_criteria() {
        assert_eq!(compute_score(&criteria(10, 10, 10, 0)), 100);
        assert_eq!(compute_score(&criteria(7, 10, 5, 0)), 79); // 31.5 + 40 + 7.5
        assert_eq!(compute_score(&criteria(7, 10, 5, 1)), 64);
        assert_eq!(compute_score(&criteria(2, 2, 2, 5)), 0); // pénalité plafonnée, pas de négatif
    }

    #[test]
    fn parses_and_cleans_output() {
        let raw = "Voici :\n{\"required_skills\": [\"Spark\", \"AWS\"], \"matched_skills\": [\"Spark\"], \
                   \"missing_skills\": [\"AWS\", \"Spark\"], \"dealbreakers\": [], \
                   \"stack\": 7, \"role\": 10, \"domain\": 5, \"reason\": \"r\", \"pitch\": \"p\"}\nFin";
        let eval = to_evaluation(parse_output(raw).unwrap(), "Je fais du Spark", 70);
        assert_eq!(eval.score, 79);
        assert_eq!(eval.verdict, "GO");
        assert_eq!(eval.missing_skills, vec!["AWS"]); // Spark retiré : présent dans le CV
    }

    #[test]
    fn dealbreaker_forces_no_go() {
        let raw = r#"{"stack": 10, "role": 10, "domain": 10, "dealbreakers": ["Apriso"]}"#;
        let eval = to_evaluation(parse_output(raw).unwrap(), "cv", 70);
        assert_eq!(eval.score, 85);
        assert_eq!(eval.verdict, "NO GO");
    }
}
