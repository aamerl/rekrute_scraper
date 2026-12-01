# 🔍 Rekrute Scraper

Scraper d'offres d'emploi [rekrute.com](https://www.rekrute.com) (Maroc) avec scoring IA local.

## Ce que ça fait

- Scrape rekrute.com avec plusieurs mots-clés et pagination automatique
- Déduplique les offres entre keywords
- Filtre selon un profil technique (mots-clés inclus / exclus insensibles aux accents, type de contrat, niveau d'expérience)
- Détecte les nouvelles offres entre chaque exécution
- Score chaque offre avec un LLM local (Ollama) en comparant avec le CV complet (`cv.txt`) :
  sortie JSON structurée (score, verdict GO / NO GO, compétences qui matchent / à préparer, raison, **accroche de candidature**)
- Ré-évalue automatiquement les offres quand le CV change
- Suit les candidatures (`status` : `todo`, `applied`, `interview`, `rejected`, `ignored`), conservé entre les exécutions
- Sauvegarde les résultats dans un JSON trié par score et génère une **shortlist Markdown** (`shortlist.md`)
- Affiche des métriques de performance (temps, RAM, réseau)

## Prérequis

- [Rust](https://rustup.rs/) (édition 2021)
- [Ollama](https://ollama.com/) avec un modèle installé (par défaut `gemma3:12b`)

```bash
# Installer Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Installer Ollama + modèle
curl -fsSL https://ollama.com/install.sh | sh
ollama pull gemma3:12b
```

## Lancement

```bash
# Cloner le projet
git clone https://github.com/<ton-username>/rekrute_scraper.git
cd rekrute_scraper

# Mettre ton CV en texte brut (non versionné)
nano cv.txt

# Éditer la config (keywords, profil, modèle IA)
nano config.toml

# Lancer
cargo run

# Mode debug (logs détaillés)
RUST_LOG=debug cargo run
```

## Configuration

Tout est dans `config.toml` :

```toml
[scraper]
output_file = "offers.json"
report_file = "shortlist.md"
delay_ms = 300                      # pause entre requêtes
keywords = ["data+engineer", "architecte+data", "tech+lead"]

[filter]
profile_keywords = ["data engineer", "ingenieur data", "architecte data", "tech lead"]
exclude_keywords = ["stage", "junior", "data analyst"]
exclude_contracts = ["Stage", "Alternance"]
valid_experience = ["Confirmé (5 à 10 ans)", "Expert (10 à 20 ans)"]

[ai]
model = "gemma3:12b"
ollama_url = "http://localhost:11434"
cv_file = "cv.txt"                  # CV complet ; fallback : cv_summary
min_score = 70                      # seuil de la shortlist
num_ctx = 8192
force_rescore = false
```

## Workflow de candidature

1. `cargo run --release` → génère `offers.json` et `shortlist.md`
2. Ouvre `shortlist.md` : offres triées par score, avec points forts, points à préparer et une accroche prête à adapter
3. Après avoir postulé, passe `"status": "applied"` sur l'offre dans `offers.json` (ou `ignored` pour la masquer)
4. Les exécutions suivantes ne scorent que les nouvelles offres (ou toutes si `cv.txt` change)

## Structure du projet

```
src/
├── main.rs        # Orchestration
├── config.rs      # Chargement config.toml
├── client.rs      # HTTP + pagination
├── parser.rs      # HTML → offres
├── filter.rs      # Filtrage par profil
├── ai.rs          # Scoring structuré avec Ollama
├── report.rs      # Shortlist Markdown
├── storage.rs     # Persistance JSON
├── stats.rs       # Métriques de performance
└── logger.rs      # Logs (tracing)
```

## Exemple de sortie

```
📊 STATS DU SCRAPER
───────────────────
⏱️  Temps total       : 19m 13s
⏱️  Scraping          : 6.2s
⏱️  Scoring IA        : 19m 7s
🧠 RAM utilisée      : 22.5 Mo
🌐 Requêtes HTTP     : 61
📋 Offres brutes     : 215
🎯 Matchées          : 24
🆕 Nouvelles         : 24
🤖 Scorées par IA    : 24
```

## Service systemd (optionnel)

Pour lancer automatiquement chaque matin à 8h, voir les fichiers `rekrute-scraper.service` et `rekrute-scraper.timer` dans le repo.

## Stack

Rust, reqwest, scraper, serde, tokio, tracing, Ollama (gemma3:12b)