mod ai;
mod client;
mod config;
mod db;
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
use std::collections::HashSet;
use std::time::Duration;
use tracing::{error, info, warn};

#[tokio::main]
async fn main() {
    logger::init();

    let config = match config::Config::load() {
        Some(c) => c,
        None => return,
    };

    let mut db = match db::Db::open(&config.scraper.db_file) {
        Ok(db) => db,
        Err(e) => {
            error!("❌ Impossible d'ouvrir la base {} : {}", config.scraper.db_file, e);
            return;
        }
    };
    // Premier lancement : reprise de l'ancien offers.json (statuts + évaluations)
    if let Err(e) = db.import_json_if_empty(&config.scraper.output_file) {
        error!("❌ Import de {} impossible : {}", config.scraper.output_file, e);
        return;
    }

    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        // `cargo run -- serve [port]` → interface web
        Some("serve") => {
            let port = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(3000);
            drop(db);
            web::serve(web::WebConfig {
                db_file: config.scraper.db_file.clone(),
                location: config.location.clone(),
                scoring: config.scoring.clone(),
                min_score: config.ai.min_score,
            }, port)
            .await;
            return;
        }
        // `cargo run -- export [fichier.json]` → export JSON de la base
        Some("export") => {
            let path = args.get(2).cloned().unwrap_or_else(|| config.scraper.output_file.clone());
            match db.export_json(&path) {
                Ok(n) => info!("📤 {} offres exportées dans {}", n, path),
                Err(e) => error!("❌ Export impossible : {}", e),
            }
            return;
        }
        Some(other) => {
            error!("❌ Commande inconnue '{}'. Commandes : (aucune) | serve [port] | export [fichier]", other);
            return;
        }
        None => {}
    }

    if let Err(e) = run_scraper(&config, &db).await {
        error!("❌ Erreur base de données : {}", e);
    }
}

async fn run_scraper(config: &config::Config, db: &db::Db) -> db::Result<()> {
    let cv = match config.ai.cv_text() {
        Some(cv) => cv,
        None => return Ok(()),
    };
    let eval_hash = ai::evaluation_hash(&config.ai);

    let total_timer = stats::Timer::new();

    let http_client = match client::build_client() {
        Ok(c) => c,
        Err(e) => {
            error!("Erreur création client : {}", e);
            return Ok(());
        }
    };
    let delay = Duration::from_millis(config.scraper.delay_ms);

    info!("🔍 Scraping rekrute.com (Maroc) — {} keywords", config.scraper.keywords.len());

    let run_start = db.now()?;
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

    let matched = filter::filter_offers(all_offers, &config.filter);
    let offers_matched = matched.len();

    // Enregistrer les offres vues ; les autres deviennent inactives (conservées pour l'historique)
    let mut offers_new = 0;
    for offer in &matched {
        if db.upsert_seen(offer)? {
            offers_new += 1;
        }
    }
    // Si le scraping n'a rien renvoyé (site injoignable…), on ne désactive pas tout
    if !matched.is_empty() {
        let n = db.mark_unseen_inactive(&run_start)?;
        if n > 0 {
            info!("💤 {} offre(s) n'apparaissent plus → inactives", n);
        }
    }

    let ollama_ok = ai::is_available(&http_client, &config.ai).await;
    if !ollama_ok {
        warn!(
            "⚠️  Ollama injoignable sur {} — scoring IA désactivé pour cette exécution",
            config.ai.ollama_url
        );
    }

    // Offres à (ré)évaluer : jamais notées, ou notées avec un autre système de notation (modèle / méthode)
    let mut to_score = Vec::new();
    for offer in &matched {
        let up_to_date = db.latest_eval_hash(&offer.url)?.as_deref() == Some(eval_hash.as_str());
        if config.ai.force_rescore || !up_to_date {
            to_score.push(offer);
        }
    }
    info!("🧮 {} offre(s) à évaluer sur {}", to_score.len(), offers_matched);

    let ai_timer = stats::Timer::new();
    let mut offers_scored: usize = 0;

    if ollama_ok {
        for (idx, offer) in to_score.iter().enumerate() {
            info!("━━━ Scoring {}/{} ━━━", idx + 1, to_score.len());
            info!("📌 {} | 🏢 {}", offer.title, offer.company);

            // Description : en base si déjà récupérée, sinon téléchargée puis stockée
            let description = match db.description(&offer.url)? {
                Some(d) => d,
                None => {
                    tokio::time::sleep(delay).await;
                    match client::fetch_page(&http_client, &offer.url).await {
                        Ok(html) => {
                            let d = parser::parse_job_description(&html);
                            if !d.is_empty() {
                                db.set_description(&offer.url, &d)?;
                            }
                            d
                        }
                        Err(e) => {
                            warn!("⚠️  Impossible de charger le détail : {}", e);
                            continue;
                        }
                    }
                }
            };
            if description.is_empty() {
                warn!("⚠️  Offre non notée (description introuvable) : {}", offer.url);
                continue;
            }

            if let Some(eval) =
                ai::score_offer(&http_client, offer, &description, &cv, &config.ai, &config.scoring).await
            {
                // Enregistrée immédiatement : un arrêt en cours de route ne perd rien
                db.save_evaluation(&offer.url, &config.ai.model, &eval_hash, &eval)?;
                offers_scored += 1;
            }
        }
    }
    let ai_secs = ai_timer.elapsed_secs();

    // Shortlist à partir de l'état complet de la base
    let mut offers = db.load_offers()?;
    for offer in &mut offers {
        ai::apply_scoring(offer, &config.scoring, config.ai.min_score);
        location::apply(offer, &config.location);
    }
    report::save(&offers, config.ai.min_score, &config.scraper.report_file);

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
    Ok(())
}
