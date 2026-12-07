// db.rs — Persistance SQLite (offres + historique des évaluations)
//
// - offers      : une ligne par offre (métadonnées, statut de candidature, description du poste)
// - evaluations : historique de toutes les évaluations IA (la plus récente fait foi)
//
// Chaque écriture est immédiate : un arrêt en cours d'exécution ne perd rien.

use crate::models::{AiEvaluation, ApplicationStatus, JobOffer};
use crate::storage;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::time::Duration;
use tracing::{info, warn};

pub type Result<T> = rusqlite::Result<T>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS offers (
    url               TEXT PRIMARY KEY,
    title             TEXT NOT NULL,
    company           TEXT NOT NULL DEFAULT '',
    date_pub          TEXT NOT NULL DEFAULT '',
    experience        TEXT NOT NULL DEFAULT '',
    contract          TEXT NOT NULL DEFAULT '',
    remote            TEXT NOT NULL DEFAULT '',
    status            TEXT NOT NULL DEFAULT 'todo',
    status_updated_at TEXT,
    active            INTEGER NOT NULL DEFAULT 1,
    first_seen        TEXT NOT NULL DEFAULT (datetime('now')),
    last_seen         TEXT NOT NULL DEFAULT (datetime('now')),
    description       TEXT
);
CREATE TABLE IF NOT EXISTS evaluations (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    url        TEXT NOT NULL REFERENCES offers(url) ON DELETE CASCADE,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    model      TEXT,
    eval_hash  TEXT NOT NULL,
    score      INTEGER NOT NULL,
    verdict    TEXT NOT NULL DEFAULT '',
    data       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_evaluations_url ON evaluations(url, id);
";

pub struct Db {
    conn: Connection,
}

fn status_to_str(status: ApplicationStatus) -> String {
    serde_json::to_value(status)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "todo".into())
}

fn status_from_str(s: &str) -> ApplicationStatus {
    serde_json::from_value(serde_json::Value::String(s.into())).unwrap_or_default()
}

impl Db {
    pub fn open(path: &str) -> Result<Db> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // WAL : le serveur web peut lire pendant que le scraper écrit
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Db { conn })
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Db> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Db { conn })
    }

    pub fn now(&self) -> Result<String> {
        self.conn.query_row("SELECT datetime('now')", [], |r| r.get(0))
    }

    fn is_empty(&self) -> Result<bool> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM offers", [], |r| r.get(0))?;
        Ok(n == 0)
    }

    /// Au premier lancement, importe l'ancien fichier JSON (statuts et évaluations conservés)
    pub fn import_json_if_empty(&mut self, json_path: &str) -> Result<()> {
        if !self.is_empty()? || !Path::new(json_path).exists() {
            return Ok(());
        }
        let offers = storage::load(json_path);
        if offers.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        for o in &offers {
            tx.execute(
                "INSERT OR IGNORE INTO offers
                   (url, title, company, date_pub, experience, contract, remote, status, active)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![o.url, o.title, o.company, o.date_pub, o.experience, o.contract,
                        o.remote, status_to_str(o.status), o.active],
            )?;
            // Évaluation actuelle, ou ancienne évaluation en texte libre
            let eval = o.evaluation.clone().or_else(|| {
                o.ai_score.as_ref().map(|text| AiEvaluation {
                    score: o.fit_score().unwrap_or(0),
                    reason: text.clone(),
                    ..Default::default()
                })
            });
            if let Some(eval) = eval {
                let hash = o.cv_hash.clone().unwrap_or_else(|| "legacy".into());
                insert_evaluation(&tx, &o.url, None, &hash, &eval)?;
            }
        }
        tx.commit()?;
        info!("📥 {} offres importées depuis {} dans la base SQLite", offers.len(), json_path);
        Ok(())
    }

    /// Enregistre une offre vue lors du scraping. Retourne true si elle est nouvelle.
    pub fn upsert_seen(&self, o: &JobOffer) -> Result<bool> {
        let exists = self
            .conn
            .query_row("SELECT 1 FROM offers WHERE url = ?1", [&o.url], |_| Ok(()))
            .optional()?
            .is_some();
        self.conn.execute(
            "INSERT INTO offers (url, title, company, date_pub, experience, contract, remote)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(url) DO UPDATE SET
               title = excluded.title, company = excluded.company, date_pub = excluded.date_pub,
               experience = excluded.experience, contract = excluded.contract, remote = excluded.remote,
               active = 1, last_seen = datetime('now')",
            params![o.url, o.title, o.company, o.date_pub, o.experience, o.contract, o.remote],
        )?;
        Ok(!exists)
    }

    /// Marque inactives les offres non revues depuis `since` (début de l'exécution)
    pub fn mark_unseen_inactive(&self, since: &str) -> Result<usize> {
        self.conn.execute(
            "UPDATE offers SET active = 0 WHERE active = 1 AND last_seen < ?1",
            [since],
        )
    }

    pub fn latest_eval_hash(&self, url: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT eval_hash FROM evaluations WHERE url = ?1 ORDER BY id DESC LIMIT 1",
                [url],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn description(&self, url: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT description FROM offers WHERE url = ?1", [url], |r| {
                r.get::<_, Option<String>>(0)
            })
            .optional()?
            .flatten()
            .filter(|d| !d.is_empty()))
    }

    pub fn set_description(&self, url: &str, description: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE offers SET description = ?2 WHERE url = ?1",
            params![url, description],
        )?;
        Ok(())
    }

    pub fn save_evaluation(&self, url: &str, model: &str, hash: &str, eval: &AiEvaluation) -> Result<()> {
        insert_evaluation(&self.conn, url, Some(model), hash, eval)
    }

    /// Change le statut de candidature. Retourne false si l'offre est inconnue.
    pub fn set_status(&self, url: &str, status: ApplicationStatus) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE offers SET status = ?2, status_updated_at = datetime('now') WHERE url = ?1",
            params![url, status_to_str(status)],
        )?;
        Ok(n > 0)
    }

    /// Toutes les offres avec leur évaluation la plus récente
    pub fn load_offers(&self) -> Result<Vec<JobOffer>> {
        let mut stmt = self.conn.prepare(
            "SELECT o.url, o.title, o.company, o.date_pub, o.experience, o.contract, o.remote,
                    o.status, o.active, o.first_seen, o.last_seen, e.data, e.eval_hash
             FROM offers o
             LEFT JOIN evaluations e
               ON e.id = (SELECT MAX(id) FROM evaluations WHERE url = o.url)",
        )?;
        let rows = stmt.query_map([], |r| {
            let data: Option<String> = r.get(11)?;
            let status: String = r.get(7)?;
            Ok(JobOffer {
                url: r.get(0)?,
                title: r.get(1)?,
                company: r.get(2)?,
                date_pub: r.get(3)?,
                experience: r.get(4)?,
                contract: r.get(5)?,
                remote: r.get(6)?,
                status: status_from_str(&status),
                active: r.get(8)?,
                first_seen: r.get(9)?,
                last_seen: r.get(10)?,
                evaluation: data.and_then(|d| serde_json::from_str(&d).ok()),
                cv_hash: r.get(12)?,
                ai_score: None,
                location_bonus: 0,
                location_label: String::new(),
            })
        })?;
        rows.collect()
    }

    pub fn export_json(&self, path: &str) -> Result<usize> {
        let offers = self.load_offers()?;
        storage::save(&offers, path);
        Ok(offers.len())
    }
}

fn insert_evaluation(
    conn: &Connection,
    url: &str,
    model: Option<&str>,
    hash: &str,
    eval: &AiEvaluation,
) -> Result<()> {
    let data = serde_json::to_string(eval).unwrap_or_else(|e| {
        warn!("⚠️  Sérialisation de l'évaluation impossible : {}", e);
        "{}".into()
    });
    conn.execute(
        "INSERT INTO evaluations (url, model, eval_hash, score, verdict, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![url, model, hash, eval.score, eval.verdict, data],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(url: &str) -> JobOffer {
        serde_json::from_value(serde_json::json!({
            "title": "Data Engineer | Casablanca (Maroc)", "url": url, "company": "c",
            "date_pub": "01/12/2026", "experience": "", "contract": "CDI", "remote": "Hybride"
        }))
        .unwrap()
    }

    #[test]
    fn upsert_keeps_status_and_tracks_evaluations() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.upsert_seen(&offer("a")).unwrap());
        assert!(db.set_status("a", ApplicationStatus::Applied).unwrap());
        assert!(!db.upsert_seen(&offer("a")).unwrap()); // déjà connue
        assert!(!db.set_status("inconnue", ApplicationStatus::Applied).unwrap());

        let e1 = AiEvaluation { score: 60, ..Default::default() };
        let e2 = AiEvaluation { score: 80, ..Default::default() };
        db.save_evaluation("a", "m", "h1", &e1).unwrap();
        db.save_evaluation("a", "m", "h2", &e2).unwrap();
        assert_eq!(db.latest_eval_hash("a").unwrap().as_deref(), Some("h2"));

        let offers = db.load_offers().unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].status, ApplicationStatus::Applied);
        assert_eq!(offers[0].score(), 80); // l'évaluation la plus récente fait foi
        assert!(offers[0].first_seen.is_some());
    }

    #[test]
    fn description_roundtrip_and_inactive() {
        let db = Db::open_in_memory().unwrap();
        db.upsert_seen(&offer("a")).unwrap();
        assert_eq!(db.description("a").unwrap(), None);
        db.set_description("a", "Poste : data").unwrap();
        assert_eq!(db.description("a").unwrap().as_deref(), Some("Poste : data"));

        // Une offre non revue depuis le début d'exécution devient inactive
        db.conn.execute("UPDATE offers SET last_seen = '2000-01-01 00:00:00'", []).unwrap();
        let since = db.now().unwrap();
        assert_eq!(db.mark_unseen_inactive(&since).unwrap(), 1);
        assert!(!db.load_offers().unwrap()[0].active);
    }
}
