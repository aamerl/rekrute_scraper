use crate::config::FilterConfig;
use crate::models::JobOffer;
use tracing::{debug, info};

/// Minuscules + suppression des accents courants en français
/// ("Ingénieur Données" → "ingenieur donnees")
pub fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            '-' | '_' | '/' | '|' => ' ',
            other => other,
        })
        .collect()
}

pub fn matches_profile(offer: &JobOffer, config: &FilterConfig) -> bool {
    let title = normalize(&offer.title);

    let keyword_match = config
        .profile_keywords
        .iter()
        .any(|kw| title.contains(&normalize(kw)));

    let excluded = config
        .exclude_keywords
        .iter()
        .find(|kw| title.contains(&normalize(kw)));

    if let Some(kw) = excluded {
        debug!("⏭️  Exclu ('{}') : {}", kw, offer.title);
        return false;
    }

    let contract = normalize(&offer.contract);
    if config
        .exclude_contracts
        .iter()
        .any(|c| contract.contains(&normalize(c)))
    {
        debug!("⏭️  Contrat exclu ({}) : {}", offer.contract, offer.title);
        return false;
    }

    let experience_ok = offer.experience.is_empty()
        || config
            .valid_experience
            .iter()
            .any(|lvl| offer.experience.contains(lvl.as_str()));

    if keyword_match && !experience_ok {
        debug!(
            "⏭️  Bon titre mais expérience incompatible : {} ({})",
            offer.title, offer.experience
        );
    }

    keyword_match && experience_ok
}

pub fn filter_offers(offers: Vec<JobOffer>, config: &FilterConfig) -> Vec<JobOffer> {
    let total = offers.len();

    let matched: Vec<JobOffer> = offers
        .into_iter()
        .filter(|offer| matches_profile(offer, config))
        .collect();

    info!(
        "🎯 Filtrage : {}/{} offres matchent ton profil",
        matched.len(),
        total
    );

    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(title: &str, exp: &str) -> JobOffer {
        serde_json::from_value(serde_json::json!({
            "title": title, "url": "u", "company": "c", "date_pub": "",
            "experience": exp, "contract": "", "remote": ""
        }))
        .unwrap()
    }

    fn cfg() -> FilterConfig {
        FilterConfig {
            profile_keywords: vec!["ingénieur data".into(), "architecte data".into()],
            exclude_keywords: vec!["stage".into()],
            exclude_contracts: vec!["Stage".into()],
            valid_experience: vec!["Confirmé (5 à 10 ans)".into()],
        }
    }

    #[test]
    fn matches_without_accents_and_separators() {
        let o = offer("Ingénieure/Ingenieur Data GCP Senior", "Confirmé (5 à 10 ans)");
        assert!(matches_profile(&o, &cfg()));
        let o = offer("Architecte DATA | Casablanca", "");
        assert!(matches_profile(&o, &cfg()));
    }

    #[test]
    fn excludes_and_checks_experience() {
        assert!(!matches_profile(&offer("Stage Ingénieur Data", ""), &cfg()));
        let mut o = offer("Ingénieur Data", "");
        o.contract = "Stage".into();
        assert!(!matches_profile(&o, &cfg()));
        assert!(!matches_profile(
            &offer("Ingénieur Data", "Débutant < 2 ans"),
            &cfg()
        ));
    }
}
