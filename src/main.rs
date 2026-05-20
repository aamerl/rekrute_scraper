mod models;
mod client;
mod parser;
mod filter;
mod storage;
mod logger;
mod ai;
mod stats;
mod config;

use tracing::{info, error};
use models::JobOffer;

#[tokio::main]
async fn main() {
    logger::init();

    // Charger la config — si ça échoue, on quitte
    let config = match config::Config::load() {
        Some(c) => c,
        None => return,
    };

    let total_timer = stats::Timer::new();

    let http_client = match client::build_client() {
        Ok(c) => c,
        Err(e) => {
            error!("Erreur création client : {}", e);
            return;
        }
    };

    let old_offers = storage::load(&config.scraper.output_file);

    info!("🔍 Scraping rekrute.com (Maroc) — {} keywords", config.scraper.keywords.len());

    let scrape_timer = stats::Timer::new();
    let mut all_offers: Vec<JobOffer> = Vec::new();

    for keyword in &config.scraper.keywords {
        info!("🔎 Recherche : '{}'", keyword);
        let pages = client::fetch_all_pages(&http_client, keyword).await;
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
    let mut seen = std::collections::HashSet::new();
    all_offers.retain(|offer| seen.insert(offer.url.clone()));
    let offers_dedup = all_offers.len();
    info!("📊 {} offres uniques", offers_dedup);

    // Filtrer — on passe la config du filtre
    let mut matched = filter::filter_offers(all_offers, &config.filter);
    let offers_matched = matched.len();

    // Nouvelles offres
    let old_urls: std::collections::HashSet<String> = old_offers
        .iter()
        .map(|o| o.url.clone())
        .collect();

    // Scoring IA
    let ai_timer = stats::Timer::new();
    let mut offers_new: usize = 0;
    let mut offers_scored: usize = 0;

    for i in 0..matched.len() {
        if old_urls.contains(&matched[i].url) {
            continue;
        }

        offers_new += 1;
        info!("━━━ Offre {}/{} ━━━", offers_new, matched.len());
        info!("📌 {} | 🏢 {}", matched[i].title, matched[i].company);

        match client::fetch_page(&http_client, &matched[i].url).await {
            Ok(detail_html) => {
                let description = parser::parse_job_description(&detail_html);

                // DEBUG : voir ce qu'on envoie à Ollama
                // println!("=== DEBUG DESC ({} chars) ===", description.len());
                // let preview: String = description.chars().take(500).collect();
                // println!("{}\n=== FIN ===", preview);

                // On passe la config IA
                if let Some(score) = ai::score_offer(&http_client, &matched[i], &description, &config.ai).await {
                    info!("🤖 {}\n", score);
                    matched[i].ai_score = Some(score);
                    offers_scored += 1;
                } else {
                    info!("⚠️  Pas de score IA disponible\n");
                }
            }
            Err(e) => info!("⚠️  Impossible de charger le détail : {}\n", e),
        }
    }
    let ai_secs = ai_timer.elapsed_secs();

    // Fusionner + trier
    let mut all_known = old_offers;
    for offer in &matched {
        if !all_known.iter().any(|o| o.url == offer.url) {
            all_known.push(offer.clone());
        }
    }

    all_known.sort_by(|a, b| {
        let score_a = extract_score(&a.ai_score);
        let score_b = extract_score(&b.ai_score);
        score_b.cmp(&score_a)
    });

    storage::save(&all_known, &config.scraper.output_file);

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

fn extract_score(ai_score: &Option<String>) -> u32 {
    match ai_score {
        Some(text) => {
            text.split("/100")
                .next()
                .and_then(|s| {
                    s.chars()
                        .rev()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>()
                        .parse::<u32>()
                        .ok()
                })
                .unwrap_or(0)
        }
        None => 0,
    }
}