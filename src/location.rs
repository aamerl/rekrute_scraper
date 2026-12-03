// location.rs — Ajuste le score selon la localisation et le télétravail
//
// Full remote > basé à Casablanca > proche de Casablanca > ailleurs (hybride) > ailleurs (sur site)

use crate::config::LocationConfig;
use crate::filter::normalize;
use crate::models::JobOffer;

/// Ville(s) de l'offre : partie du titre après le dernier "|"  ("… | Rabat/casa (Maroc)")
pub fn offer_location(title: &str) -> Option<&str> {
    title.rsplit_once('|').map(|(_, loc)| loc.trim()).filter(|l| !l.is_empty())
}

fn is_full_remote(remote: &str) -> bool {
    let r = normalize(remote);
    r.contains("100") || r.contains("full") || r.contains("total")
}

fn is_hybrid(remote: &str) -> bool {
    normalize(remote).contains("hybride")
}

/// Vrai si l'un des noms apparaît comme mot entier dans la localisation
fn mentions(location: &str, names: &[String]) -> bool {
    let words: String = normalize(location)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let padded = format!(" {} ", words.split_whitespace().collect::<Vec<_>>().join(" "));
    names
        .iter()
        .any(|n| padded.contains(&format!(" {} ", normalize(n).trim())))
}

/// Retourne (ajustement du score, libellé lisible)
pub fn assess(offer: &JobOffer, cfg: &LocationConfig) -> (i32, String) {
    let location = offer_location(&offer.title).unwrap_or("");

    if is_full_remote(&offer.remote) {
        return (cfg.full_remote_bonus, "Full remote".into());
    }
    if location.is_empty() {
        return (0, "Localisation inconnue".into());
    }
    let mode = if is_hybrid(&offer.remote) { "hybride" } else { "sur site" };
    if mentions(location, &cfg.home_cities) {
        return (cfg.home_bonus, format!("{} ({})", location, mode));
    }
    if mentions(location, &cfg.nearby_cities) {
        return (cfg.nearby_bonus, format!("{} — proche ({})", location, mode));
    }
    if is_hybrid(&offer.remote) && mentions(location, &cfg.hybrid_ok_cities) {
        return (cfg.nearby_bonus, format!("{} — OK en hybride", location));
    }
    let penalty = if is_hybrid(&offer.remote) {
        cfg.far_hybrid_penalty
    } else {
        cfg.far_onsite_penalty
    };
    (penalty, format!("{} — loin ({})", location, mode))
}

/// Calcule et stocke l'ajustement sur l'offre
pub fn apply(offer: &mut JobOffer, cfg: &LocationConfig) {
    let (bonus, label) = assess(offer, cfg);
    offer.location_bonus = bonus;
    offer.location_label = label;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(title: &str, remote: &str) -> JobOffer {
        serde_json::from_value(serde_json::json!({
            "title": title, "url": "u", "company": "c", "date_pub": "",
            "experience": "", "contract": "", "remote": remote
        }))
        .unwrap()
    }

    #[test]
    fn ranks_locations() {
        let cfg = LocationConfig::default();
        let b = |t: &str, r: &str| assess(&offer(t, r), &cfg).0;

        assert_eq!(b("Data | Fes (Maroc)", "Oui 100%"), cfg.full_remote_bonus);
        assert_eq!(b("Data | Casablanca (Maroc)", "Non"), cfg.home_bonus);
        assert_eq!(b("Data | Rabat/casa (Maroc)", "Hybride"), cfg.home_bonus);
        assert_eq!(b("Data | Mohammedia (Maroc)", "Non"), cfg.nearby_bonus);
        assert_eq!(b("Data | Rabat (Maroc)", "Hybride"), cfg.nearby_bonus);
        assert_eq!(b("Data | Rabat (Maroc)", "Non"), cfg.far_onsite_penalty);
        assert_eq!(b("Data | Tanger (Maroc)", "Hybride"), cfg.far_hybrid_penalty);
        assert_eq!(b("Data | Fes (Maroc)", "Non"), cfg.far_onsite_penalty);
        assert_eq!(b("Data sans ville", "Non"), 0);
        // "casa" ne doit pas matcher à l'intérieur d'un autre mot
        assert_eq!(b("Data | Casamance", "Non"), cfg.far_onsite_penalty);
    }
}
