use scraper::{Html, Selector, Element};
use crate::models::JobOffer;
use tracing::{info, warn};

/// Remplace toute suite d'espaces / retours à la ligne par un seul espace
fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_text(element: &scraper::ElementRef, selector: &Selector) -> Option<String> {
    element
        .select(selector)
        .next()
        .map(|el| el.text().collect::<String>().trim().to_string())
}

fn extract_attr(element: &scraper::ElementRef, selector: &Selector, attr: &str) -> Option<String> {
    element
        .select(selector)
        .next()
        .and_then(|el| el.value().attr(attr))
        .map(|val| val.to_string())
}

pub fn parse_offers(html: &str) -> Vec<JobOffer> {
    let document = Html::parse_document(html);

    let offer_sel = Selector::parse("li.post-id").unwrap();
    let title_sel = Selector::parse("a.titreJob").unwrap();
    let logo_sel = Selector::parse("img.photo").unwrap();
    let date_sel = Selector::parse("em.date span").unwrap();
    let info_sel = Selector::parse("div.info li").unwrap();

    let mut offers = Vec::new();

    for element in document.select(&offer_sel) {
        let title = extract_text(&element, &title_sel)
            .unwrap_or_default();

        let url = extract_attr(&element, &title_sel, "href")
            .map(|href| format!("https://www.rekrute.com{}", href))
            .unwrap_or_default();

        let company = extract_attr(&element, &logo_sel, "alt")
            .map(|c| clean(&c))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "Confidentiel".to_string());

        let dates: Vec<String> = element
            .select(&date_sel)
            .map(|el| el.text().collect::<String>().trim().to_string())
            .collect();

        let date_pub = dates.first().cloned().unwrap_or_default();

        let mut experience = String::new();
        let mut contract = String::new();
        let mut remote = String::new();

        for info_el in element.select(&info_sel) {
            let text: String = info_el.text().collect();
            let text = text.trim();

            if text.contains("Expérience") {
                experience = text
                    .split(':')
                    .last()
                    .unwrap_or("")
                    .trim()
                    .to_string();
            } else if text.contains("Type de contrat") {
                let parts: Vec<&str> = text.split("- Télétravail").collect();
                contract = parts
                    .first()
                    .unwrap_or(&"")
                    .replace("Type de contrat proposé :", "")
                    .trim()
                    .to_string();
                remote = parts
                    .get(1)
                    .unwrap_or(&"")
                    .replace(":", "")
                    .trim()
                    .to_string();
            }
        }

        offers.push(JobOffer {
            title: clean(&title),
            url,
            company,
            date_pub,
            experience: clean(&experience),
            contract: clean(&contract),
            remote: clean(&remote),
            ai_score: None,
            evaluation: None,
            cv_hash: None,
            status: Default::default(),
            active: true,
        });
    }

    info!("📋 {} offres parsées", offers.len());

    for offer in &offers {
        if offer.company == "Confidentiel" {
            warn!("⚠️  Offre sans entreprise : {}", offer.title);
        }
    }

    offers
}

/// Extrait la description du poste + profil recherché depuis la page détail
pub fn parse_job_description(html: &str) -> String {
    let document = Html::parse_document(html);

    // On cherche tous les <h2> pour trouver "Poste" et "Profil recherché"
    let h2_selector = Selector::parse("h2").unwrap();
    let mut description = String::new();

    // Parcourir tous les <h2>
    for h2 in document.select(&h2_selector) {
        let h2_text = h2.text().collect::<String>();
        let h2_text = h2_text.trim();

        // On veut "Poste :" et "Profil recherché :"
        if h2_text.contains("Poste") || h2_text.contains("Profil recherché") {
            // Le contenu est dans le div PARENT du h2
            // En scraper, on remonte au parent avec .parent_element()
            if let Some(parent) = h2.parent_element() {
                let parent_text: String = parent.text().collect();
                let parent_text = parent_text.trim();

                // Ajouter un séparateur entre les sections
                if !description.is_empty() {
                    description.push_str("\n\n");
                }
                description.push_str(parent_text);
            }
        }
    }

    // Si on a trouvé du contenu, on le retourne (limité à 2000 chars pour Ollama)
    if description.len() > 100 {
        return description.chars().take(2000).collect();
    }

    // Fallback : si rien trouvé, prendre le body tronqué
    let body_sel = Selector::parse("body").unwrap();
    document
        .select(&body_sel)
        .next()
        .map(|el| {
            let text: String = el.text().collect();
            text.chars().take(2000).collect()
        })
        .unwrap_or_default()
}