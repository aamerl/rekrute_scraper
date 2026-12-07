// web.rs — Petit service web local pour consulter les offres et suivre les candidatures
//
//   cargo run --release -- serve          → http://127.0.0.1:3000
//   cargo run --release -- serve 8080     → autre port

use crate::ai;
use crate::config::{LocationConfig, ScoringConfig};
use crate::db::Db;
use crate::location;
use crate::models::{ApplicationStatus, JobOffer};
use axum::{
    extract::State,
    http::StatusCode,
    response::Html,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use std::sync::Arc;
use tracing::{error, info};

/// Paramètres du serveur web
pub struct WebConfig {
    pub db_file: String,
    pub location: LocationConfig,
    pub scoring: ScoringConfig,
    pub min_score: u32,
}

#[derive(Clone)]
struct AppState(Arc<WebConfig>);

impl AppState {
    /// Une connexion par requête : SQLite (WAL) gère les accès concurrents avec le scraper
    fn db(&self) -> Result<Db, StatusCode> {
        Db::open(&self.0.db_file).map_err(|e| {
            error!("❌ Base inaccessible : {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })
    }
}

#[derive(Deserialize)]
struct StatusUpdate {
    url: String,
    status: ApplicationStatus,
}

pub async fn serve(config: WebConfig, port: u16) {
    let state = AppState(Arc::new(config));

    let app = Router::new()
        .route("/", get(index))
        .route("/api/offers", get(list_offers))
        .route("/api/offers/status", post(update_status))
        .with_state(state);

    // Uniquement en local : pas d'exposition sur le réseau
    let addr = format!("127.0.0.1:{}", port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            error!("❌ Impossible d'écouter sur {} : {}", addr, e);
            return;
        }
    };
    info!("🌐 Interface disponible sur http://{}", addr);
    if let Err(e) = axum::serve(listener, app).await {
        error!("❌ Serveur arrêté : {}", e);
    }
}

async fn index() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

async fn list_offers(State(state): State<AppState>) -> Result<Json<Vec<JobOffer>>, StatusCode> {
    let mut offers = state.db()?.load_offers().map_err(|e| {
        error!("❌ Lecture des offres impossible : {}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    // Toujours refléter le barème [scoring] et la config [location] actuels
    for offer in &mut offers {
        ai::apply_scoring(offer, &state.0.scoring, state.0.min_score);
        location::apply(offer, &state.0.location);
    }
    Ok(Json(offers))
}

async fn update_status(
    State(state): State<AppState>,
    Json(update): Json<StatusUpdate>,
) -> StatusCode {
    let db = match state.db() {
        Ok(db) => db,
        Err(code) => return code,
    };
    match db.set_status(&update.url, update.status) {
        Ok(true) => {
            info!("✏️  {:?} → {}", update.status, update.url);
            StatusCode::NO_CONTENT
        }
        Ok(false) => StatusCode::NOT_FOUND,
        Err(e) => {
            error!("❌ Mise à jour du statut impossible : {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}
