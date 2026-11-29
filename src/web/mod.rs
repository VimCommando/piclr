use crate::app::AppContext;
use crate::domain::ModalView;
use crate::fs::{load_image_bytes, scan_directories, scan_images};
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header::CONTENT_TYPE};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{MethodRouter, get, patch, post};
use bytes::Bytes;
use mime_guess::MimeGuess;
use std::path::{Component, PathBuf};
use tracing::warn;

mod cmd;
mod decisions;
mod sse;
mod view;

use decisions::{apply_decision, apply_queue, finalize_apply_result};
use sse::{
    UiPatch, broadcast_navigation, broadcast_patch, broadcast_viewer_and_signals,
    patch_stack_card_if_visible,
};
use view::render_full_page;

pub use view::{AppView, ImageStackProjection, QueueItem, SidebarItem, StackCard};

#[derive(Clone)]
pub struct WebState {
    pub ctx: AppContext,
}

pub fn router(ctx: AppContext) -> Router {
    let state = WebState { ctx };
    Router::new()
        .route("/", get(index))
        .merge(asset_routes())
        .route("/cmd/apply", post(cmd::queue::apply))
        .route("/cmd/apply/confirm", post(cmd::queue::apply_confirm))
        .route("/cmd/apply/request", post(cmd::queue::apply_request))
        .route("/cmd/close", post(cmd::close))
        .route("/cmd/end", post(cmd::end))
        .route("/cmd/help", post(cmd::help))
        .route("/cmd/home", post(cmd::home))
        .route("/cmd/image/left", post(cmd::image::left))
        .route("/cmd/image/right", post(cmd::image::right))
        .route("/cmd/jump-next", post(cmd::jump_next))
        .route("/cmd/jump-prev", post(cmd::jump_prev))
        .route("/cmd/left", post(cmd::left))
        .route("/cmd/next", post(cmd::next))
        .route("/cmd/prev", post(cmd::prev))
        .route(
            "/cmd/queue/apply-selected",
            post(cmd::queue::apply_selected),
        )
        .route("/cmd/queue/next", post(cmd::queue::next))
        .route("/cmd/queue/prev", post(cmd::queue::prev))
        .route(
            "/cmd/queue/remove-selected",
            post(cmd::queue::remove_selected),
        )
        .route("/cmd/queue/reset", post(cmd::queue::reset))
        .route("/cmd/queue/select/{id}", post(cmd::queue::select))
        .route("/cmd/queue/show", post(cmd::queue::show))
        .route("/cmd/right", post(cmd::right))
        .route("/cmd/select/{id}", post(cmd::select))
        .route(
            "/cmd/files/change-directory/apply",
            post(cmd::files::change_directory_apply),
        )
        .route(
            "/cmd/files/change-directory/cancel",
            post(cmd::files::change_directory_cancel),
        )
        .route(
            "/cmd/files/change-directory/clear",
            post(cmd::files::change_directory_clear),
        )
        .route("/cmd/files/delete", post(cmd::files::delete_request))
        .route(
            "/cmd/files/delete/confirm",
            post(cmd::files::delete_confirm),
        )
        .route("/cmd/files/open", post(cmd::files::open))
        .route("/cmd/files/open-entry/{id}", post(cmd::files::open_entry))
        .route("/cmd/files/open-parent", post(cmd::files::open_parent))
        .route("/cmd/files/rename", patch(cmd::files::rename))
        .route("/cmd/files/root/select", post(cmd::files::root_select))
        .route("/cmd/files/sort/{mode}", post(cmd::files::sort))
        .route("/cmd/files/toggle", post(cmd::files::toggle))
        .route("/cmd/undo", post(cmd::undo))
        .route("/events", get(sse::events))
        .route("/image/{path}", get(image_by_path))
        .with_state(state)
}

async fn index(State(state): State<WebState>) -> Html<String> {
    let ctx = state.ctx.clone();
    render_full_page(&ctx).await
}

async fn run_scan(ctx: &AppContext, path: PathBuf) {
    run_scan_with_root(ctx, path, None).await;
}

async fn run_scan_with_root(ctx: &AppContext, path: PathBuf, root_override: Option<PathBuf>) {
    let mut images = scan_images(&path).await;
    let root_dir = {
        let guard = ctx.state.read().await;
        root_override.unwrap_or_else(|| {
            guard
                .state()
                .root_dir
                .clone()
                .unwrap_or_else(|| path.clone())
        })
    };
    let directories = scan_directories(&path, &root_dir).await;

    let mut next_id = {
        let state = ctx.state.read().await;
        state
            .state()
            .images
            .iter()
            .map(|image| image.id)
            .max()
            .unwrap_or(0)
            + 1
    };
    for image in &mut images {
        image.id = next_id;
        image.decision = crate::domain::DecisionState::Undecided;
        image.queued_action = None;
        image.rename_sequence = None;
        next_id += 1;
    }

    let mut state = ctx.state.write().await;
    state
        .state_mut()
        .set_directory_snapshot(images, directories, Some(root_dir), Some(path));
}

async fn attempt_directory_change(ctx: &AppContext, target_path: PathBuf) {
    let queue_not_empty = {
        let mut guard = ctx.state.write().await;
        let app_state = guard.state_mut();
        app_state.close_directory_actions();
        if !app_state.queued_ids.is_empty() {
            app_state.pending_directory_path = Some(target_path.clone());
            app_state.active_modal = Some(ModalView::QueueNotEmptyConfirm);
            true
        } else {
            app_state.pending_directory_path = None;
            false
        }
    };

    if queue_not_empty {
        broadcast_patch(ctx, UiPatch::MODALS_ONLY).await;
    } else {
        run_scan(ctx, target_path).await;
        broadcast_patch(ctx, UiPatch::ALL).await;
    }
}

async fn image_by_path(State(state): State<WebState>, Path(path): Path<String>) -> Response {
    let decoded = match urlencoding::decode(&path) {
        Ok(value) => value.into_owned(),
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let rel_path = PathBuf::from(decoded);
    if rel_path.is_absolute()
        || rel_path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let root_dir = {
        let guard = state.ctx.state.read().await;
        guard.state().root_dir.clone()
    };
    let Some(root_dir) = root_dir else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = root_dir.join(rel_path);
    let bytes = match load_image_bytes(&path).await {
        Ok(bytes) => Bytes::from(bytes),
        Err(err) => {
            warn!(%err, path = %path.display(), "Failed to read image");
            return StatusCode::NOT_FOUND.into_response();
        }
    };
    bytes_response(&path, bytes)
}

fn asset_routes() -> Router<WebState> {
    Router::new()
        .route("/assets/app.css", get(app_css))
        .route(
            "/assets/datastar-rocket.js",
            javascript_asset(include_str!(
                "../../assets/vendor/datastar/datastar-rocket.js"
            )),
        )
        .route(
            "/assets/window-chrome.js",
            javascript_asset(include_str!("../../assets/window-chrome.js")),
        )
        .route(
            "/assets/app-ui.js",
            javascript_asset(include_str!("../../assets/app-ui.js")),
        )
        .route(
            "/assets/shortcuts.js",
            javascript_asset(include_str!("../../assets/shortcuts.js")),
        )
        .route("/favicon.ico", get(favicon_ico))
}

async fn app_css() -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("text/css"),
    );
    (headers, include_str!("../../assets/app.css")).into_response()
}

fn javascript_asset(source: &'static str) -> MethodRouter<WebState> {
    get(move || async move { ([(CONTENT_TYPE, "application/javascript")], source) })
}

async fn favicon_ico() -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("image/svg+xml"),
    );
    (headers, include_str!("../../assets/favicon.svg")).into_response()
}

fn bytes_response(path: &PathBuf, bytes: Bytes) -> Response {
    let mime = MimeGuess::from_path(path).first_or_octet_stream();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref())
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    (headers, bytes).into_response()
}

#[cfg(test)]
mod tests;
