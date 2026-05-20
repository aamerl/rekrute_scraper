// models.rs — Définition des structures de données
//
// En Python tu ferais :
//   @dataclass
//   class JobOffer:
//       title: str
//       url: str
//       ...
//
// En Rust, #[derive(...)] ajoute des comportements automatiquement :
//   Debug  = permet println!("{:?}", offer)  — comme __repr__
//   Clone  = permet .clone() — copie profonde

use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobOffer {
    pub title: String,
    pub url: String,
    pub company: String,
    pub date_pub: String,
    pub experience: String,
    pub contract: String,
    pub remote: String,
    pub ai_score: Option<String>,
}

// "pub" = public (visible depuis les autres modules)
// Sans pub, c'est privé (comme _ en Python par convention, mais enforced par le compilateur)


