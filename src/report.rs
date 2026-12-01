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
        "> Pour suivre une candidature, passe le champ `status` de l'offre à \
         `applied`, `interview`, `rejected` ou `ignored` dans le JSON : il est conservé entre les exécutions.\n"
    );

    let _ = writeln!(md, "| Score | Poste | Entreprise | Expérience | Contrat | Télétravail | Statut |");
    let _ = writeln!(md, "|---:|---|---|---|---|---|---|");
    for o in &shortlist {
        let _ = writeln!(
            md,
            "| {} | [{}]({}) | {} | {} | {} | {} | {} |",
            o.score(),
            o.title.replace('|', "-"),
            o.url,
            o.company,
            o.experience,
            o.contract,
            o.remote,
            status_label(o.status)
        );
    }

    if !todo.is_empty() {
        let _ = writeln!(md, "\n## À postuler\n");
    }
    for o in &todo {
        let _ = writeln!(md, "### {}/100 — {} ({})\n", o.score(), o.title, o.company);
        let _ = writeln!(md, "🔗 {}\n", o.url);
        match &o.evaluation {
            Some(e) => {
                let _ = writeln!(md, "- **Pourquoi** : {}", e.reason);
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
