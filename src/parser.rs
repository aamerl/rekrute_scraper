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
            location_bonus: 0,
            location_label: String::new(),
            first_seen: None,
            last_seen: None,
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

/// Extrait la description du poste (missions + profil recherché) depuis la page détail.
/// Retourne une chaîne vide si la structure de la page n'est pas reconnue :
/// mieux vaut ne pas noter une offre que la noter sur du bruit.
pub fn parse_job_description(html: &str) -> String {
    let document = Html::parse_document(html);

    // Mise en page actuelle de rekrute : tout le contenu est dans #BlocDetailAnnonce
    let bloc_sel = Selector::parse("#BlocDetailAnnonce").unwrap();
    if let Some(bloc) = document.select(&bloc_sel).next() {
        // Joindre les nœuds texte par un espace : sinon les <br> / <li> collent les mots
        let text = clean(&bloc.text().collect::<Vec<_>>().join(" "));
        // On saute la présentation de l'entreprise et on coupe le pied de bloc (test de personnalité, liens)
        let start = text.find("Poste :").unwrap_or(0);
        let end = text
            .find("Découvre si ce poste")
            .filter(|&e| e > start)
            .unwrap_or(text.len());
        let description = text[start..end].trim();
        if description.len() > 100 {
            return description.to_string();
        }
    }

    // Ancienne mise en page : sections introduites par des <h2>/<h3> "Poste" / "Profil recherché"
    let heading_sel = Selector::parse("h2, h3").unwrap();
    let mut description = String::new();
    for heading in document.select(&heading_sel) {
        let title = heading.text().collect::<String>();
        if title.contains("Poste") || title.contains("Profil recherché") {
            if let Some(parent) = heading.parent_element() {
                if !description.is_empty() {
                    description.push_str("\n\n");
                }
                description.push_str(&clean(&parent.text().collect::<String>()));
            }
        }
    }
    if description.len() > 100 {
        return description;
    }

    warn!("⚠️  Description de l'offre introuvable (structure de page inconnue)");
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_description_from_current_layout() {
        let html = r#"<html><body>
            <h2>Connectez-vous pour ne manquer aucune opportunité</h2>
            <div class="jo-card" id="BlocDetailAnnonce">
              <h3 class="jo-secTitle">ENTREPRISE :</h3><div><p>Présentation de la société.</p></div>
              <h3 class="jo-secTitle">Poste :</h3>
              <p class="jo-posteIntro"><p>Rejoignez l'équipe en tant que <strong>Tech Lead Apriso</strong>
                pour piloter des projets industriels.</p></p>
              <h3 class="jo-secTitle">Profil recherché :</h3>
              <p class="jo-posteIntro"><p>&bull; 5 ans minimum sur <strong>Delmia Apriso</strong></p></p>
              <p>Découvre si ce poste est fait pour toi. Passer le test</p>
            </div></body></html>"#;
        let desc = parse_job_description(html);
        assert!(desc.starts_with("Poste :"), "{desc}");
        assert!(desc.contains("Delmia Apriso"));
        assert!(!desc.contains("Présentation de la société"));
        assert!(!desc.contains("Connectez-vous"));
        assert!(!desc.contains("Passer le test"));
    }

    #[test]
    fn returns_empty_when_layout_unknown() {
        assert_eq!(parse_job_description("<html><body><p>Rien ici</p></body></html>"), "");
    }

    /// Vérification manuelle sur une vraie page :
    /// REKRUTE_PAGE=page.html cargo test real_page -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_page() {
        let path = std::env::var("REKRUTE_PAGE").expect("REKRUTE_PAGE");
        let desc = parse_job_description(&std::fs::read_to_string(path).unwrap());
        println!("{} caractères\n{}", desc.len(), desc);
        assert!(!desc.is_empty());
    }
}
