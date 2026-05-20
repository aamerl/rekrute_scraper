// stats.rs — Métriques de performance du scraper
//
// Centralise tous les compteurs et timers du script
// À la fin, affiche un joli tableau récap

use std::time::Instant;
use std::sync::atomic::{AtomicUsize, Ordering};
use tracing::info;

// AtomicUsize = compteur thread-safe (incrémentable de partout)
// static = variable globale (vit toute la durée du programme)
static HTTP_REQUESTS: AtomicUsize = AtomicUsize::new(0);
static BYTES_DOWNLOADED: AtomicUsize = AtomicUsize::new(0);
static PAGES_SCRAPED: AtomicUsize = AtomicUsize::new(0);

/// Incrémente le compteur de requêtes HTTP
pub fn add_request(bytes: usize) {
    HTTP_REQUESTS.fetch_add(1, Ordering::Relaxed);
    BYTES_DOWNLOADED.fetch_add(bytes, Ordering::Relaxed);
}

/// Incrémente le compteur de pages scrapées
pub fn add_page() {
    PAGES_SCRAPED.fetch_add(1, Ordering::Relaxed);
}

/// Chronomètre réutilisable
pub struct Timer {
    start: Instant,
}

impl Timer {
    pub fn new() -> Self {
        Timer { start: Instant::now() }
    }

    /// Retourne les secondes écoulées
    pub fn elapsed_secs(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Formate le temps joliment
    pub fn format(&self) -> String {
        let secs = self.elapsed_secs();
        if secs < 1.0 {
            format!("{:.0}ms", secs * 1000.0)
        } else if secs < 60.0 {
            format!("{:.1}s", secs)
        } else {
            let mins = (secs / 60.0).floor() as u32;
            let remaining = secs - (mins as f64 * 60.0);
            format!("{}m {:.0}s", mins, remaining)
        }
    }
}

/// RAM utilisée par le process (Linux : /proc/self/status)
fn memory_usage_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|content| {
            content
                .lines()
                .find(|line| line.starts_with("VmRSS:"))
                .and_then(|line| {
                    line.split_whitespace()
                        .nth(1)
                        .and_then(|s| s.parse::<f64>().ok())
                })
        })
        .map(|kb| kb / 1024.0)
        .unwrap_or(0.0)
}

/// Temps CPU utilisé par notre process (en secondes)
fn cpu_usage_secs() -> f64 {
    // /proc/self/stat contient les stats du process
    // Champs 14 et 15 = temps CPU en user mode et kernel mode (en clock ticks)
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|content| {
            let fields: Vec<&str> = content.split_whitespace().collect();
            // field 13 = utime (user), field 14 = stime (kernel)
            // indexés à 0, donc 13 et 14
            let utime = fields.get(13)?.parse::<f64>().ok()?;
            let stime = fields.get(14)?.parse::<f64>().ok()?;
            // clock ticks → secondes (100 ticks/sec sur Linux)
            Some((utime + stime) / 100.0)
        })
        .unwrap_or(0.0)
}

/// Affiche le tableau récap
pub fn print_summary(
    total_timer: &Timer,
    scrape_timer_secs: f64,
    ai_timer_secs: f64,
    offers_total: usize,
    offers_dedup: usize,
    offers_matched: usize,
    offers_new: usize,
    offers_scored: usize,
) {
    let reqs = HTTP_REQUESTS.load(Ordering::Relaxed);
    let bytes = BYTES_DOWNLOADED.load(Ordering::Relaxed);
    let pages = PAGES_SCRAPED.load(Ordering::Relaxed);
    let mb = bytes as f64 / (1024.0 * 1024.0);

    info!("");
    info!("╔══════════════════════════════════════════╗");
    info!("║           📊 STATS DU SCRAPER            ║");
    info!("╠══════════════════════════════════════════╣");
    info!("║                                          ║");
    info!("║  ⏱️  Temps total       : {:>15}  ║", total_timer.format());
    info!("║  ⏱️  Scraping          : {:>15}  ║", format_secs(scrape_timer_secs));
    info!("║  ⏱️  Scoring IA        : {:>15}  ║", format_secs(ai_timer_secs));
    if offers_scored > 0 {
        let avg = ai_timer_secs / offers_scored as f64;
        info!("║  ⏱️  Moyenne/offre     : {:>15}  ║", format_secs(avg));
    }
    info!("║                                          ║");
    info!("║  🧠 RAM utilisée      : {:>12.1} Mo  ║", memory_usage_mb());
    info!("║  💻 CPU utilisé       : {:>12.1} s   ║", cpu_usage_secs());
    info!("║                                          ║");
    info!("║  🌐 Requêtes HTTP     : {:>15}  ║", reqs);
    info!("║  📥 Données reçues    : {:>12.1} Mo  ║", mb);
    info!("║  📄 Pages scrapées    : {:>15}  ║", pages);
    info!("║                                          ║");
    info!("║  📋 Offres brutes     : {:>15}  ║", offers_total);
    info!("║  🔀 Après dédup       : {:>15}  ║", offers_dedup);
    info!("║  🎯 Matchées          : {:>15}  ║", offers_matched);
    info!("║  🆕 Nouvelles         : {:>15}  ║", offers_new);
    info!("║  🤖 Scorées par IA    : {:>15}  ║", offers_scored);
    info!("║                                          ║");
    info!("╚══════════════════════════════════════════╝");
}

fn format_secs(secs: f64) -> String {
    if secs < 1.0 {
        format!("{:.0}ms", secs * 1000.0)
    } else if secs < 60.0 {
        format!("{:.1}s", secs)
    } else {
        let mins = (secs / 60.0).floor() as u32;
        let remaining = secs - (mins as f64 * 60.0);
        format!("{}m {:.0}s", mins, remaining)
    }
}