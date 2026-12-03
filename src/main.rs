mod ai;
mod client;
mod config;
mod filter;
mod location;
mod logger;
mod models;
mod parser;
mod report;
mod stats;
mod storage;
mod web;

use models::JobOffer;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tracing::{error, info, warn};

#[tokio::main]
async fn main() {
    logger::init();

    let config = match config::Config::load() {
        Some(c) => c,
        None => return,
    };
    // `cargo run -- serve [port]` → interface web au lieu du scraping
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("serve") {
        let port = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(3000);
        web::serve(config.scraper.output_file.clone(), config.location.clone(), port).await;
        return;
    }

    let cv = match config.ai.cv_text() {
        Some(cv) => cv,
        None => return,
    };
    let cv_hash = ai::evaluation_hash(&cv, &config.ai);

    let total_timer = stats::Timer::new();

    let http_client = match client::build_client() {
        Ok(c) => c,
        Err(e) => {
            error!("Erreur création client : {}", e);
            return;
        }
    };
    let delay = Duration::from_millis(config.scraper.delay_ms);

    let old_offers = storage::load(&config.scraper.output_file);

    info!("🔍 Scraping rekrute.com (Maroc) — {} keywords", config.scraper.keywords.len());

    let scrape_timer = stats::Timer::new();
    let mut all_offers: Vec<JobOffer> = Vec::new();

    for keyword in &config.scraper.keywords {
        info!("🔎 Recherche : '{}'", keyword);
        let pages = client::fetch_all_pages(&http_client, keyword, delay).await;
        let offers: Vec<JobOffer> = pages
            .iter()
            .flat_map(|html| parser::parse_offers(html))
            .collect();
        info!("   → {} offres pour '{}'", offers.len(), keyword);
        all_offers.extend(offers);
    }
    let scrape_secs = scrape_timer.elapsed_secs();
    let offers_total = all_offers.len();

    // Dédupliquer
    let mut seen = HashSet::new();
    all_offers.retain(|offer| seen.insert(offer.url.clone()));
    let offers_dedup = all_offers.len();
    info!("📊 {} offres uniques", offers_dedup);

    let mut matched = filter::filter_offers(all_offers, &config.filter);
    let offers_matched = matched.len();

    // Index des offres connues : on conserve évaluation + statut de candidature
    let mut known: HashMap<String, JobOffer> = old_offers
        .into_iter()
        .map(|o| (o.url.clone(), o))
        .collect();

    let ollama_ok = ai::is_available(&http_client, &config.ai).await;
    if !ollama_ok {
        warn!(
            "⚠️  Ollama injoignable sur {} — scoring IA désactivé pour cette exécution",
            config.ai.ollama_url
        );
    }

    let ai_timer = stats::Timer::new();
    let mut offers_new: usize = 0;
    let mut offers_scored: usize = 0;
    let to_score = matched
        .iter()
        .filter(|o| {
            config.ai.force_rescore
                || !known.get(&o.url).is_some_and(|k| k.is_scored_with(&cv_hash))
        })
        .count();

    for (idx, offer) in matched.iter_mut().enumerate() {
        let previous = known.remove(&offer.url);
        if previous.is_none() {
            offers_new += 1;
        }

        // Reprendre ce qu'on sait déjà de l'offre
        if let Some(prev) = &previous {
            offer.status = prev.status;
            offer.evaluation = prev.evaluation.clone();
            offer.ai_score = prev.ai_score.clone();
            offer.cv_hash = prev.cv_hash.clone();
        }

        let up_to_date = !config.ai.force_rescore && offer.is_scored_with(&cv_hash);
        if up_to_date || !ollama_ok {
            continue;
        }

        info!("━━━ Scoring {}/{} (offre {}/{}) ━━━", offers_scored + 1, to_score, idx + 1, offers_matched);
        info!("📌 {} | 🏢 {}", offer.title, offer.company);

        tokio::time::sleep(delay).await;
        match client::fetch_page(&http_client, &offer.url).await {
            Ok(detail_html) => {
                let description = parser::parse_job_description(&detail_html);
                if description.is_empty() {
                    warn!("⚠️  Offre non notée (description introuvable) : {}", offer.url);
                    continue;
                }
                if let Some(eval) =
                    ai::score_offer(&http_client, offer, &description, &cv, &config.ai).await
                {
                    offer.evaluation = Some(eval);
                    offer.ai_score = None;
                    offer.cv_hash = Some(cv_hash.clone());
                    offers_scored += 1;
                }
            }
            Err(e) => warn!("⚠️  Impossible de charger le détail : {}", e),
        }
    }
    let ai_secs = ai_timer.elapsed_secs();

    // Les offres connues non retrouvées sont marquées inactives (mais conservées pour l'historique)
    let mut all_known: Vec<JobOffer> = matched;
    all_known.extend(known.into_values().map(|mut o| {
        o.active = false;
        o
    }));
    // Ajustement localisation (recalculé à chaque exécution, sans re-scoring IA)
    for offer in &mut all_known {
        location::apply(offer, &config.location);
    }
    all_known.sort_by(|a, b| b.active.cmp(&a.active).then(b.score().cmp(&a.score())));

    // Reprendre les statuts modifiés (ex : via l'interface web) pendant l'exécution
    let latest_status: HashMap<String, models::ApplicationStatus> =
        storage::load(&config.scraper.output_file)
            .into_iter()
            .map(|o| (o.url, o.status))
            .collect();
    for offer in &mut all_known {
        if let Some(status) = latest_status.get(&offer.url) {
            offer.status = *status;
        }
    }

    storage::save(&all_known, &config.scraper.output_file);
    report::save(&all_known, config.ai.min_score, &config.scraper.report_file);

    stats::print_summary(
        &total_timer,
        scrape_secs,
        ai_secs,
        offers_total,
        offers_dedup,
        offers_matched,
        offers_new,
        offers_scored,
    );
}
