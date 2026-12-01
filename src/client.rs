use reqwest::Client;
use std::time::Duration;
use tracing::{info, warn};
use crate::stats;

pub fn build_client() -> Result<Client, reqwest::Error> {
    info!("🔧 Construction du client HTTP");
    Client::builder()
        .user_agent(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
             AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/120.0.0.0 Safari/537.36"
        )
        .timeout(Duration::from_secs(30))
        .build()
}

/// Fetch une seule page
pub async fn fetch_page(client: &Client, url: &str) -> Result<String, reqwest::Error> {
    info!("🌐 Fetch: {}", url);
    let response = client
        .get(url)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "fr-FR,fr;q=0.9")
        .send()
        .await?
        .text()
        .await?;

    info!("✅ {} caractères récupérés", response.len());
    stats::add_request(response.len());
    Ok(response)
}

/// Fetch TOUTES les pages d'un mot-clé avec pagination
/// Retourne un Vec<String> = liste de HTML (un par page)
///
/// Le loop {} en Rust = boucle infinie (comme while True en Python)
/// On sort avec break
pub async fn fetch_all_pages(client: &Client, keyword: &str, delay: Duration) -> Vec<String> {
    let mut pages: Vec<String> = Vec::new();
    let mut page_num = 1;

    loop {
        if page_num > 1 {
            tokio::time::sleep(delay).await;
        }
        // Construire l'URL avec le numéro de page
        // format!() = comme f"..." en Python
        let url = format!(
            "https://www.rekrute.com/offres.html?p={}&s=1&o=1&query={}&keyword={}&countryId%5B0%5D=134&st=d&jobLocation=RK",
            page_num, keyword, keyword
        );

        match fetch_page(client, &url).await {
            Ok(html) => {
                // Vérifier si la page contient des offres
                // .contains() = comme "in" en Python
                if html.contains("li class=\"post-id\"") {
                    info!("📄 Page {} : OK", page_num);
                    pages.push(html);
                    page_num += 1;
                    stats::add_page();
                } else {
                    info!("🏁 Page {} vide, pagination terminée", page_num);
                    break;  // Sort de la boucle (comme break en Python)
                }
            }
            Err(e) => {
                warn!("⚠️  Erreur page {} : {}", page_num, e);
                break;
            }
        }
    }

    info!("📚 {} pages récupérées pour '{}'", pages.len(), keyword);
    pages
}