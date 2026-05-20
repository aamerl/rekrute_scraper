use crate::models::JobOffer;
use crate::config::FilterConfig;
use tracing::{info, debug};

pub fn matches_profile(offer: &JobOffer, config: &FilterConfig) -> bool {
    let title_lower = offer.title.to_lowercase();

    let keyword_match = config.profile_keywords
        .iter()
        .any(|kw| title_lower.contains(kw.as_str()));

    let experience_ok = offer.experience.is_empty()
        || config.valid_experience.iter().any(|lvl| offer.experience.contains(lvl.as_str()));

    if keyword_match && !experience_ok {
        debug!("⏭️  Bon titre mais expérience incompatible : {} ({})",
            offer.title, offer.experience);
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