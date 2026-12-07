// report.rs — Génère une shortlist Markdown des offres auxquelles postuler

use crate::models::{ApplicationStatus, JobOffer};
use std::fmt::Write;
use tracing::{info, warn};

fn status_label(status: ApplicationStatus) -> &'static str {
    match status {
        ApplicationStatus::Todo => "à postuler",
        ApplicationStatus::Applied => "postulé",
        ApplicationStatus::Interview => "entretien",
        ApplicationStatus::Rejected => "refusé",
        ApplicationStatus::Ignored => "ignoré",
    }
}

pub fn build(offers: &[JobOffer], min_score: u32) -> String {
    let mut shortlist: Vec<&JobOffer> = offers
        .iter()
        .filter(|o| o.active && o.score() >= min_score)
        .filter(|o| !matches!(o.status, ApplicationStatus::Rejected | ApplicationStatus::Ignored))
        .collect();
    shortlist.sort_by(|a, b| b.score().cmp(&a.score()));

    let todo: Vec<&&JobOffer> = shortlist
        .iter()
        .filter(|o| o.status == ApplicationStatus::Todo)
        .collect();
    let in_progress: Vec<&&JobOffer> = shortlist
        .iter()
        .filter(|o| o.status != ApplicationStatus::Todo)
        .collect();

    let mut md = String::new();
    let _ = writeln!(md, "# 🎯 Shortlist rekrute.com\n");
    let _ = writeln!(
        md,
        "{} offres actives avec un score ≥ {} — {} à postuler, {} en cours.\n",
        shortlist.len(),
        min_score,
        todo.len(),
        in_progress.len()
    );
    let _ = writeln!(
        md,
        "> Pour suivre une candidature : `cargo run --release -- serve` puis http://127.0.0.1:3000 \
         (statut conservé dans la base entre les exécutions).\n"
    );

    let _ = writeln!(md, "| Score | Adéquation CV | Localisation | Poste | Entreprise | Expérience | Contrat | Statut |");
    let _ = writeln!(md, "|---:|---:|---|---|---|---|---|---|");
    for o in &shortlist {
        let _ = writeln!(
            md,
            "| {} | {} | {} ({:+}) | [{}]({}) | {} | {} | {} | {} |",
            o.score(),
            o.fit_score().unwrap_or(0),
            o.location_label,
            o.location_bonus,
            o.title.replace('|', "-"),
            o.url,
            o.company,
            o.experience,
            o.contract,
            status_label(o.status)
        );
    }

    if !todo.is_empty() {
        let _ = writeln!(md, "\n## À postuler\n");
    }
    for o in &todo {
        let _ = writeln!(md, "### {}/100 — {} ({})\n", o.score(), o.title, o.company);
        let _ = writeln!(md, "🔗 {}\n", o.url);
        let _ = writeln!(
            md,
            "📍 {} ({:+}) — adéquation CV : {}/100\n",
            o.location_label,
            o.location_bonus,
            o.fit_score().unwrap_or(0)
        );
        match &o.evaluation {
            Some(e) => {
                let _ = writeln!(md, "- **Pourquoi** : {}", e.reason);
                if let Some(c) = &e.criteria {
                    match &c.role_category {
                        Some(role) => {
                            let _ = writeln!(md, "- **Critères** : stack {}/10 · rôle : {}", c.stack, role);
                        }
                        None => {
                            let _ = writeln!(
                                md,
                                "- **Critères** : stack {}/10 · rôle {}/10 · domaine {}/10",
                                c.stack, c.role, c.domain
                            );
                        }
                    }
                    if !c.dealbreakers.is_empty() {
                        let _ = writeln!(md, "- **⛔ Rédhibitoire** : {}", c.dealbreakers.join(", "));
                    }
                }
                if !e.matched_skills.is_empty() {
                    let _ = writeln!(md, "- **Points forts** : {}", e.matched_skills.join(", "));
                }
                if !e.missing_skills.is_empty() {
                    let _ = writeln!(md, "- **À préparer** : {}", e.missing_skills.join(", "));
                }
                if !e.pitch.is_empty() {
                    let _ = writeln!(md, "\n**Accroche suggérée :**\n\n> {}", e.pitch);
                }
            }
            None => {
                if let Some(legacy) = &o.ai_score {
                    let _ = writeln!(md, "```\n{}\n```", legacy);
                }
            }
        }
        let _ = writeln!(md);
    }

    md
}

pub fn save(offers: &[JobOffer], min_score: u32, file_path: &str) {
    match std::fs::write(file_path, build(offers, min_score)) {
        Ok(_) => info!("📝 Shortlist écrite dans {}", file_path),
        Err(e) => warn!("⚠️  Erreur écriture shortlist : {}", e),
    }
}
