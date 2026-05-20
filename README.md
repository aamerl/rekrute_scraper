# 🔍 Rekrute Scraper

Scraper d'offres d'emploi [rekrute.com](https://www.rekrute.com) (Maroc) avec scoring IA local.

## Ce que ça fait

- Scrape rekrute.com avec plusieurs mots-clés et pagination automatique
- Déduplique les offres entre keywords
- Filtre selon un profil technique (mots-clés + niveau d'expérience)
- Détecte les nouvelles offres entre chaque exécution
- Score chaque nouvelle offre avec un LLM local (Ollama) en comparant avec un CV
- Sauvegarde les résultats dans un JSON trié par score
- Affiche des métriques de performance (temps, RAM, réseau)

## Prérequis

- [Rust](https://rustup.rs/) (édition 2021)
- [Ollama](https://ollama.com/) avec un modèle installé (par défaut `gemma3:4b`)

```bash
# Installer Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Installer Ollama + modèle
curl -fsSL https://ollama.com/install.sh | sh
ollama pull gemma3:4b
```

## Lancement

```bash
# Cloner le projet
git clone https://github.com/<ton-username>/rekrute_scraper.git
cd rekrute_scraper

# Éditer la config (keywords, profil, CV, modèle IA)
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
keywords = ["python", "data+engineer", "tech+lead", "devops"]

[filter]
profile_keywords = ["data engineer", "tech lead", "python", "spark", "kafka"]
valid_experience = ["Confirmé (5 à 10 ans)", "Expert (10 à 20 ans)"]

[ai]
model = "gemma3:4b"
cv_summary = "Ton CV résumé ici..."
```

## Structure du projet

```
src/
├── main.rs        # Orchestration
├── config.rs      # Chargement config.toml
├── client.rs      # HTTP + pagination
├── parser.rs      # HTML → offres
├── filter.rs      # Filtrage par profil
├── ai.rs          # Scoring avec Ollama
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

Rust, reqwest, scraper, serde, tokio, tracing, Ollama (gemma3:4b)