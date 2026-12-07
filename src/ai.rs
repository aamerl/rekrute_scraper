use crate::config::{AiConfig, ScoringConfig};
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
const SCORING_VERSION: &str = "v4-role-category";

/// Catégories de rôle proposées au LLM (clé, description). Les points sont dans [scoring.role_points].
pub const ROLE_CATEGORIES: &[(&str, &str)] = &[
    ("architecte_data", "architecte data / big data / cloud data, head of data, responsable plateforme data"),
    ("tech_lead_data", "tech lead ou lead developer d'une équipe data ou backend Python"),
    ("data_engineer", "data engineer, big data engineer, DataOps, ingénieur data platform"),
    ("data_scientist", "data scientist, ML engineer, ingénieur IA"),
    ("devops_cloud", "DevOps, SRE, cloud engineer, MLOps, administrateur Kubernetes"),
    ("dev_backend", "développeur backend senior (Python, Java, Scala…) hors lead"),
    ("tech_lead_autre", "tech lead d'une autre stack (Java Spring, front, mobile, ERP, produit éditeur…)"),
    ("chef_de_projet", "chef de projet, PMO, product owner, gouvernance des données, rôle de pilotage"),
    ("bi_analytics", "BI, reporting, data analyst, Power BI / Tableau"),
    ("autre", "tout autre rôle"),
];

/// Empreinte stable (FNV-1a)
fn fnv1a(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.trim().bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", hash)
}

/// Empreinte du système de notation (modèle + méthode) : une offre déjà notée n'est
/// ré-évaluée que si l'un des deux change (ou avec `force_rescore = true`).
/// Le CV n'en fait pas partie : le modifier ne relance pas la notation des offres existantes.
pub fn evaluation_hash(config: &AiConfig) -> String {
    fnv1a(&format!("{}\n{}", config.model, SCORING_VERSION))
}

/// Réponse brute attendue du LLM (le score final est calculé en Rust)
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
    role_category: String,
    stack: u32,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    pitch: String,
}

fn output_schema() -> serde_json::Value {
    let list = json!({ "type": "array", "items": { "type": "string" } });
    let roles: Vec<&str> = ROLE_CATEGORIES.iter().map(|(k, _)| *k).collect();
    // L'ordre compte : le modèle liste d'abord les faits, puis classe et note
    json!({
        "type": "object",
        "properties": {
            "required_skills": list,
            "matched_skills": list,
            "missing_skills": list,
            "dealbreakers": list,
            "role_category": { "type": "string", "enum": roles },
            "stack": { "type": "integer", "minimum": 0, "maximum": 10 },
            "reason": { "type": "string" },
            "pitch": { "type": "string" }
        },
        "required": ["required_skills", "matched_skills", "missing_skills", "dealbreakers",
                     "role_category", "stack", "reason", "pitch"]
    })
}

fn build_prompt(cv: &str, offer: &JobOffer, job_description: &str) -> String {
    let desc: String = job_description.chars().take(4000).collect();
    let roles: String = ROLE_CATEGORIES
        .iter()
        .map(|(k, d)| format!("   - {} : {}\n", k, d))
        .collect();
    format!(
        "Tu es un recruteur tech senior, exigeant et précis. Analyse l'offre ci-dessous par rapport au CV.\n\n\
         === CV DU CANDIDAT ===\n{cv}\n\n\
         === OFFRE ===\n\
         Titre : {title}\n\
         Entreprise : {company}\n\
         Expérience demandée : {exp}\n\
         Contrat : {contract}\n\
         Description :\n{desc}\n\n\
         === CONSIGNES ===\n\
         1. required_skills : les technologies / compétences EXIGÉES par l'OFFRE (lis la description, pas le CV ; \
         pas les \"plus\").\n\
         2. matched_skills : celles de required_skills présentes dans le CV.\n\
         3. missing_skills : celles de required_skills ABSENTES du CV. Relis le CV avant de lister.\n\
         4. dealbreakers : uniquement des blocages nets, sinon liste vide. Exemples : techno ou produit CENTRAL \
         du poste absent du CV et non transférable (SAP, Apriso, ServiceNow, .NET, mobile, VoIP…), \
         poste junior ou stage, métier non technique.\n\
         5. role_category : la catégorie qui décrit le MIEUX le poste de l'offre (pas le candidat), d'après \
         les missions réelles plus que le titre :\n{roles}\
         6. stack (0 à 10) : couverture de required_skills par le CV. 10 = quasiment tout ; 7 = l'essentiel, \
         1 ou 2 manques ; 5 = environ la moitié ; 3 = techno principale absente mais écosystème proche \
         (ex : AWS au lieu de GCP) ; 0 = sans rapport.\n\
         7. reason : 1 à 2 phrases factuelles.\n\
         8. pitch : 3 phrases maximum, en français, à la première personne, accroche du message de candidature, \
         citant une réalisation chiffrée du CV pertinente pour CETTE offre.\n\
         Réponds uniquement en JSON.",
        cv = cv,
        title = offer.title,
        company = offer.company,
        exp = offer.experience,
        contract = offer.contract,
        desc = desc,
        roles = roles,
    )
}

/// Score d'adéquation calculé de façon déterministe à partir des critères et du barème
pub fn compute_score(c: &Criteria, cfg: &ScoringConfig) -> Option<u32> {
    let category = c.role_category.as_deref()?;
    let role = cfg.role_points.get(category).copied().unwrap_or(0).min(10) as f64;
    let total_weight = cfg.stack_weight + cfg.role_weight;
    if total_weight <= 0.0 {
        return None;
    }
    let base = (cfg.stack_weight * c.stack.min(10) as f64 + cfg.role_weight * role) / total_weight;
    let penalty = (cfg.dealbreaker_penalty * c.dealbreakers.len() as u32).min(cfg.dealbreaker_max_penalty);
    Some(((base * 10.0).round() as u32).saturating_sub(penalty).min(100))
}

/// Recalcule score et verdict avec le barème actuel (sans rappeler le LLM).
/// Les évaluations des anciennes méthodes (sans catégorie de rôle) gardent leur score stocké.
pub fn apply_scoring(offer: &mut JobOffer, cfg: &ScoringConfig, go_threshold: u32) {
    if let Some(eval) = offer.evaluation.as_mut() {
        if let Some(criteria) = &eval.criteria {
            if let Some(score) = compute_score(criteria, cfg) {
                eval.score = score;
                eval.verdict = if score >= go_threshold && criteria.dealbreakers.is_empty() {
                    "GO".into()
                } else {
                    "NO GO".into()
                };
            }
        }
    }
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
fn to_evaluation(out: LlmOutput, cv: &str, cfg: &ScoringConfig, go_threshold: u32) -> AiEvaluation {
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
        role_category: Some(out.role_category),
        dealbreakers: out.dealbreakers.into_iter().filter(|d| !d.trim().is_empty()).collect(),
        required_skills: out.required_skills,
        ..Default::default()
    };
    let mut offer_eval = AiEvaluation {
        matched_skills: out.matched_skills,
        missing_skills: missing,
        reason: out.reason,
        pitch: out.pitch,
        criteria: Some(criteria),
        ..Default::default()
    };
    if let Some(c) = &offer_eval.criteria {
        let score = compute_score(c, cfg).unwrap_or(0);
        offer_eval.score = score;
        offer_eval.verdict =
            if score >= go_threshold && c.dealbreakers.is_empty() { "GO" } else { "NO GO" }.into();
    }
    offer_eval
}

/// Évalue une offre avec Ollama
pub async fn score_offer(
    client: &Client,
    offer: &JobOffer,
    job_description: &str,
    cv: &str,
    config: &AiConfig,
    scoring: &ScoringConfig,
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
            let eval = to_evaluation(out, cv, scoring, config.min_score);
            if let Some(c) = &eval.criteria {
                info!(
                    "🤖 {}/100 {} (stack {}, rôle {}, rédhibitoires {}) — {}",
                    eval.score,
                    eval.verdict,
                    c.stack,
                    c.role_category.as_deref().unwrap_or("?"),
                    c.dealbreakers.len(),
                    offer.title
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

    fn criteria(stack: u32, role: &str, dealbreakers: usize) -> Criteria {
        Criteria {
            stack,
            role_category: Some(role.into()),
            dealbreakers: vec!["x".into(); dealbreakers],
            ..Default::default()
        }
    }

    #[test]
    fn hash_changes_only_with_scoring_system() {
        let mut cfg: AiConfig = toml::from_str("model = \"a\"").unwrap();
        let h = evaluation_hash(&cfg);
        assert_eq!(h, evaluation_hash(&cfg));
        cfg.model = "b".into();
        assert_ne!(h, evaluation_hash(&cfg));
    }

    #[test]
    fn every_category_has_points() {
        let cfg = ScoringConfig::default();
        for (key, _) in ROLE_CATEGORIES {
            assert!(cfg.role_points.contains_key(*key), "points manquants pour {key}");
        }
    }

    #[test]
    fn computes_score_from_criteria() {
        let cfg = ScoringConfig::default(); // stack 0.55, rôle 0.45
        assert_eq!(compute_score(&criteria(10, "architecte_data", 0), &cfg), Some(100));
        // 0.55*8 + 0.45*4 = 6.2 → 62
        assert_eq!(compute_score(&criteria(8, "chef_de_projet", 0), &cfg), Some(62));
        assert_eq!(compute_score(&criteria(8, "chef_de_projet", 1), &cfg), Some(47));
        assert_eq!(compute_score(&criteria(2, "autre", 5), &cfg), Some(0)); // pas de négatif
        assert_eq!(compute_score(&criteria(9, "inconnue", 0), &cfg), Some(50)); // catégorie inconnue = 0 pt
        let old = Criteria { stack: 9, ..Default::default() }; // ancienne méthode
        assert_eq!(compute_score(&old, &cfg), None);
    }

    #[test]
    fn parses_and_cleans_output() {
        let raw = "Voici :\n{\"required_skills\": [\"Spark\", \"AWS\"], \"matched_skills\": [\"Spark\"], \
                   \"missing_skills\": [\"AWS\", \"Spark\"], \"dealbreakers\": [], \
                   \"role_category\": \"data_engineer\", \"stack\": 7, \"reason\": \"r\", \"pitch\": \"p\"}\nFin";
        let eval = to_evaluation(parse_output(raw).unwrap(), "Je fais du Spark", &ScoringConfig::default(), 70);
        assert_eq!(eval.score, 79); // 0.55*7 + 0.45*9 = 7.9
        assert_eq!(eval.verdict, "GO");
        assert_eq!(eval.missing_skills, vec!["AWS"]); // Spark retiré : présent dans le CV
    }

    #[test]
    fn dealbreaker_forces_no_go_and_rescoring_follows_config() {
        let raw = r#"{"stack": 10, "role_category": "tech_lead_autre", "dealbreakers": ["Apriso"]}"#;
        let cfg = ScoringConfig::default();
        let eval = to_evaluation(parse_output(raw).unwrap(), "cv", &cfg, 70);
        assert_eq!(eval.verdict, "NO GO");

        let mut offer: JobOffer = serde_json::from_value(serde_json::json!({
            "title": "t", "url": "u", "company": "c", "date_pub": "",
            "experience": "", "contract": "", "remote": ""
        }))
        .unwrap();
        offer.evaluation = Some(eval);
        let mut generous = ScoringConfig::default();
        generous.dealbreaker_penalty = 0;
        generous.role_points.insert("tech_lead_autre".into(), 10);
        apply_scoring(&mut offer, &generous, 70);
        let e = offer.evaluation.unwrap();
        assert_eq!(e.score, 100);
        assert_eq!(e.verdict, "NO GO"); // un rédhibitoire empêche toujours le GO
    }
}
