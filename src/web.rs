// web.rs — Petit service web local pour consulter les offres et suivre les candidatures
//
//   cargo run --release -- serve          → http://127.0.0.1:3000
//   cargo run --release -- serve 8080     → autre port

use crate::config::LocationConfig;
use crate::location;
use crate::models::{ApplicationStatus, JobOffer};
use crate::storage;
use axum::{
    extract::State,
    http::StatusCode,
    response::Html,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{error, info};

#[derive(Clone)]
struct AppState {
    file: Arc<String>,
    location: Arc<LocationConfig>,
    /// Sérialise les écritures concurrentes sur le fichier JSON
    write_lock: Arc<Mutex<()>>,
}

#[derive(Deserialize)]
struct StatusUpdate {
    url: String,
    status: ApplicationStatus,
}

pub async fn serve(file: String, location: LocationConfig, port: u16) {
    let state = AppState {
        file: Arc::new(file),
        location: Arc::new(location),
        write_lock: Arc::new(Mutex::new(())),
    };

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

async fn list_offers(State(state): State<AppState>) -> Json<Vec<JobOffer>> {
    let mut offers = storage::load(&state.file);
    // Toujours refléter la config [location] actuelle
    for offer in &mut offers {
        location::apply(offer, &state.location);
    }
    Json(offers)
}

async fn update_status(
    State(state): State<AppState>,
    Json(update): Json<StatusUpdate>,
) -> StatusCode {
    let _guard = state.write_lock.lock().await;
    let mut offers = storage::load(&state.file);
    match offers.iter_mut().find(|o| o.url == update.url) {
        Some(offer) => {
            offer.status = update.status;
            info!("✏️  {:?} → {}", update.status, offer.title);
            storage::save(&offers, &state.file);
            StatusCode::NO_CONTENT
        }
        None => StatusCode::NOT_FOUND,
    }
}
