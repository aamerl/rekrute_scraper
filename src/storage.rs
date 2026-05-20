use std::path::Path;
use crate::models::JobOffer;
use tracing::{info, warn};

/// Sauvegarde les offres en JSON
/// file_path vient de la config maintenant
pub fn save(offers: &[JobOffer], file_path: &str) {
    match serde_json::to_string_pretty(offers) {
        Ok(json) => {
            match std::fs::write(file_path, &json) {
                Ok(_) => info!("💾 {} offres sauvegardées dans {}", offers.len(), file_path),
                Err(e) => warn!("⚠️  Erreur écriture fichier : {}", e),
            }
        }
        Err(e) => warn!("⚠️  Erreur sérialisation : {}", e),
    }
}

/// Charge les offres depuis le fichier JSON
pub fn load(file_path: &str) -> Vec<JobOffer> {
    let path = Path::new(file_path);

    if !path.exists() {
        info!("📂 Pas de fichier existant, première exécution");
        return Vec::new();
    }

    match std::fs::read_to_string(path) {
        Ok(json) => {
            match serde_json::from_str::<Vec<JobOffer>>(&json) {
                Ok(offers) => {
                    info!("📂 {} offres chargées depuis {}", offers.len(), file_path);
                    offers
                }
                Err(e) => {
                    warn!("⚠️  Fichier corrompu : {}", e);
                    Vec::new()
                }
            }
        }
        Err(e) => {
            warn!("⚠️  Erreur lecture : {}", e);
            Vec::new()
        }
    }
}