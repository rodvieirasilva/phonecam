use axum::{Json, extract::State, http::StatusCode};

use super::handlers::{ApiError, ApiResult, json_err};
use super::{CameraSelectPayload, FacingPayload, RotationPayload, RouterState};
use crate::config::{AppConfig, validate_facing, validate_rotation};

async fn mutate_config<T, F>(state: &RouterState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&mut AppConfig) -> T + Send + 'static,
{
    let app = state.app.clone();
    tokio::task::spawn_blocking(move || {
        let mut mgr = app
            .stream_mgr
            .lock()
            .map_err(|_| anyhow::anyhow!("Stream manager state lock poisoned"))?;
        let mut out = None;
        mgr.update_config(|cfg| out = Some(f(cfg)))?;
        out.ok_or_else(|| anyhow::anyhow!("Config mutation produced no output"))
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

pub(crate) async fn toggle_flip_h(State(state): State<RouterState>) -> ApiResult {
    let new_val = mutate_config(&state, |cfg| {
        cfg.flip_h = !cfg.flip_h;
        cfg.flip_h
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "flip_h": new_val }),
    ))
}

pub(crate) async fn toggle_flip_v(State(state): State<RouterState>) -> ApiResult {
    let new_val = mutate_config(&state, |cfg| {
        cfg.flip_v = !cfg.flip_v;
        cfg.flip_v
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "flip_v": new_val }),
    ))
}

pub(crate) async fn toggle_torch(State(state): State<RouterState>) -> ApiResult {
    let new_val = mutate_config(&state, |cfg| {
        cfg.torch = !cfg.torch;
        cfg.torch
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "torch": new_val }),
    ))
}

pub(crate) async fn set_rotation(
    State(state): State<RouterState>,
    Json(payload): Json<RotationPayload>,
) -> ApiResult {
    if let Err(e) = validate_rotation(payload.rotation) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }
    let rot = payload.rotation;
    mutate_config(&state, move |cfg| {
        cfg.rotation = rot;
        cfg.flip_v = rot == 180;
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "rotation": rot }),
    ))
}

pub(crate) async fn toggle_invert(State(state): State<RouterState>) -> ApiResult {
    let new_val = mutate_config(&state, |cfg| {
        cfg.invert = !cfg.invert;
        cfg.invert
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "invert": new_val }),
    ))
}

pub(crate) async fn set_facing(
    State(state): State<RouterState>,
    Json(payload): Json<FacingPayload>,
) -> ApiResult {
    if let Err(e) = validate_facing(&payload.facing) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }
    let facing_clone = payload.facing.clone();
    mutate_config(&state, move |cfg| {
        cfg.facing = payload.facing;
        cfg.camera_id = None;
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "facing": facing_clone }),
    ))
}

pub(crate) async fn select_camera(
    State(state): State<RouterState>,
    Json(payload): Json<CameraSelectPayload>,
) -> ApiResult {
    if let Err(e) = validate_facing(&payload.facing) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }
    let id = payload.id;
    let facing = payload.facing.clone();
    mutate_config(&state, move |cfg| {
        cfg.camera_id = Some(payload.id);
        cfg.facing = payload.facing;
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "camera_id": id, "facing": facing }),
    ))
}
