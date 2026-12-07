# 🔍 Rekrute Scraper

Scraper d'offres d'emploi [rekrute.com](https://www.rekrute.com) (Maroc) avec scoring IA local.

## Ce que ça fait

- Scrape rekrute.com avec plusieurs mots-clés et pagination automatique
- Déduplique les offres entre keywords
- Filtre selon un profil technique (mots-clés inclus / exclus insensibles aux accents, type de contrat, niveau d'expérience)
- Détecte les nouvelles offres entre chaque exécution
- Score chaque offre avec un LLM local (Ollama) en comparant avec le CV complet (`cv.txt`) :
  sortie JSON structurée (score, verdict GO / NO GO, compétences qui matchent / à préparer, raison, **accroche de candidature**)
- Une offre déjà notée n'est jamais re-notée, sauf si le système de notation change (modèle ou méthode) ou avec `force_rescore = true`
- Suit les candidatures (`status` : `todo`, `applied`, `interview`, `rejected`, `ignored`), conservé entre les exécutions
- Stocke tout dans une base **SQLite** (`rekrute.db`) : offres, descriptions, statuts, historique des évaluations ;
  chaque évaluation est enregistrée immédiatement (un arrêt en cours de route ne perd rien)
- Génère une **shortlist Markdown** (`shortlist.md`) et sert une **interface web locale**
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
db_file = "rekrute.db"              # base SQLite
output_file = "offers.json"         # importé au 1er lancement ; cible de `export`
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

[location]                          # ajouté au score d'adéquation CV
home_cities = ["Casablanca", "Casa"]
nearby_cities = ["Mohammedia", "Bouskoura"]
full_remote_bonus = 10
home_bonus = 5
nearby_bonus = 0
far_hybrid_penalty = -5
far_onsite_penalty = -10
```

[scoring]                           # barème, recalculé à l'affichage (pas besoin de relancer l'IA)
stack_weight = 0.55                 # note IA : couverture des compétences exigées
role_weight = 0.45                  # catégorie de poste choisie par l'IA → points
dealbreaker_penalty = 15

[scoring.role_points]
architecte_data = 10
data_engineer = 9
chef_de_projet = 4
# …
```

## Notation

L'IA ne donne pas directement un score : elle liste les compétences exigées par l'offre, celles présentes ou
absentes du CV, les points rédhibitoires, note la couverture de la stack (0-10) et classe le poste dans une
catégorie (`architecte_data`, `data_engineer`, `chef_de_projet`…). Le score est calculé par le programme :

```
adéquation = (0.55 × stack + 0.45 × points du rôle) × 10 − 15 par rédhibitoire
score final = adéquation + ajustement localisation
```

## Commandes

```bash
cargo run --release                       # scraping + évaluation + shortlist
cargo run --release -- serve [port]       # interface web (http://127.0.0.1:3000)
cargo run --release -- export [fichier]   # export JSON de la base
sqlite3 rekrute.db                        # requêtes libres sur la base
```

## Workflow de candidature

1. `cargo run --release` → scrape, évalue et génère `offers.json` + `shortlist.md`
2. `cargo run --release -- serve` → ouvre http://127.0.0.1:3000 (port au choix : `-- serve 8080`)
   - offres triées par score, recherche, filtres (statut, score minimal, offres expirées)
   - détails de l'évaluation et accroche copiable en un clic
   - statut de candidature modifiable directement (enregistré dans `offers.json`)
3. Les exécutions suivantes ne scorent que les nouvelles offres (ou toutes si le modèle / la méthode de notation change, ou avec `force_rescore = true`)

## Structure du projet

```
src/
├── main.rs        # Orchestration + commandes
├── db.rs          # Base SQLite
├── config.rs      # Chargement config.toml
├── client.rs      # HTTP + pagination
├── parser.rs      # HTML → offres
├── filter.rs      # Filtrage par profil
├── ai.rs          # Scoring structuré avec Ollama
├── location.rs    # Ajustement du score selon ville / télétravail
├── report.rs      # Shortlist Markdown
├── web.rs         # Interface web locale (axum)
├── storage.rs     # Import / export JSON
├── stats.rs       # Métriques de performance
└── logger.rs      # Logs (tracing)
static/
└── index.html     # Page de l'interface web (embarquée dans le binaire)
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