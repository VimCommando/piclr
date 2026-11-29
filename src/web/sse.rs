use crate::app::AppContext;
use askama::Template;
use asynk_strim::{Yielder, stream_fn};
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive};
use axum::response::{IntoResponse, Sse};
use datastar::prelude::{ElementPatchMode, PatchElements, PatchSignals};
use std::collections::HashSet;
use std::convert::Infallible;
use tokio::sync::broadcast::error::RecvError;

use super::WebState;
use super::view::{
    AppView, HeaderTemplate, ImageViewerEmptyTemplate, ImageViewerTemplate, QueueSidebarTemplate,
    SidebarTemplate, StackCard, build_view, render_active_modal, render_image_card,
};

#[derive(Clone, Copy)]
pub(super) struct UiPatch {
    header: bool,
    viewer: bool,
    stack: bool,
    stack_reset: bool,
    sidebar: bool,
    queue: bool,
    modals: bool,
    signals: bool,
}

impl UiPatch {
    pub(super) const ALL: Self = Self {
        header: true,
        viewer: true,
        stack: true,
        stack_reset: true,
        sidebar: true,
        queue: true,
        modals: true,
        signals: true,
    };

    pub(super) const VIEWER_AND_SIGNALS: Self = Self {
        header: false,
        viewer: false,
        stack: true,
        stack_reset: false,
        sidebar: true,
        queue: true,
        modals: false,
        signals: true,
    };

    pub(super) const MODALS_ONLY: Self = Self {
        header: false,
        viewer: false,
        stack: false,
        stack_reset: false,
        sidebar: false,
        queue: false,
        modals: true,
        signals: false,
    };

    pub(super) const VIEWER_MODALS_AND_SIGNALS: Self = Self {
        header: false,
        viewer: false,
        stack: true,
        stack_reset: false,
        sidebar: true,
        queue: true,
        modals: true,
        signals: true,
    };

    pub(super) const RESET_QUEUE: Self = Self {
        header: false,
        viewer: false,
        stack: true,
        stack_reset: true,
        sidebar: true,
        queue: true,
        modals: true,
        signals: true,
    };
}

type EventYielder = Yielder<Result<Event, Infallible>>;

pub(super) async fn events(State(state): State<WebState>) -> impl IntoResponse {
    let ctx = state.ctx;
    let mut rx = ctx.sse_tx.subscribe();
    Sse::new(stream_fn(move |mut yielder: EventYielder| async move {
        yield_events(&mut yielder, build_full_resync_events(&ctx).await).await;

        loop {
            match rx.recv().await {
                Ok(event) => yielder.yield_item(Ok(event)).await,
                Err(err) => {
                    let Some(resync) = stream_recovery_events(&ctx, err).await else {
                        break;
                    };
                    yield_events(&mut yielder, resync).await;
                }
            }
        }
    }))
    .keep_alive(
        KeepAlive::new()
            .interval(std::time::Duration::from_secs(20))
            .text("keep-alive"),
    )
}

async fn yield_events(yielder: &mut EventYielder, events: Vec<Event>) {
    for event in events {
        yielder.yield_item(Ok(event)).await;
    }
}

pub(super) async fn broadcast_patch(ctx: &AppContext, patch: UiPatch) {
    let events = build_patch_events(ctx, patch).await;
    for event in events {
        let _ = ctx.sse_tx.send(event);
    }
}

pub(super) async fn broadcast_navigation(ctx: &AppContext) {
    let patch = navigation_patch(ctx).await;
    broadcast_patch(ctx, patch).await;
}

pub(super) async fn broadcast_viewer_and_signals(ctx: &AppContext) {
    broadcast_patch(ctx, UiPatch::VIEWER_AND_SIGNALS).await;
}

pub(super) async fn build_full_resync_events(ctx: &AppContext) -> Vec<Event> {
    build_patch_events(ctx, UiPatch::ALL).await
}

pub(super) async fn stream_recovery_events(ctx: &AppContext, err: RecvError) -> Option<Vec<Event>> {
    match err {
        RecvError::Lagged(_) => Some(build_full_resync_events(ctx).await),
        RecvError::Closed => None,
    }
}

async fn build_patch_events(ctx: &AppContext, patch: UiPatch) -> Vec<Event> {
    let view = build_view(ctx).await;
    let stack_is_empty = ctx.rendered_stack_ids.read().await.is_empty();
    let needs_viewer_swap = (view.total == 0) != stack_is_empty;
    let mut events = shell_patch_events(&view, patch, needs_viewer_swap);

    if patch.stack {
        events
            .extend(build_stack_patch_events(ctx, &view, patch.viewer || patch.stack_reset).await);
    }
    if patch.modals {
        events.push(element_event(
            "#modal",
            render_active_modal(&view),
            ElementPatchMode::Outer,
        ));
    }
    if patch.signals {
        events.push(PatchSignals::new(counter_signals_json(&view)).write_as_axum_sse_event());
    }
    events
}

fn shell_patch_events(view: &AppView, patch: UiPatch, needs_viewer_swap: bool) -> Vec<Event> {
    let mut events = Vec::new();
    if patch.header {
        let html = HeaderTemplate { view }.render().unwrap_or_default();
        events.push(element_event("#header", html, ElementPatchMode::Outer));
    }
    if patch.viewer || needs_viewer_swap {
        events.push(viewer_event(view.total > 0));
    }
    if patch.sidebar {
        let html = SidebarTemplate { view }.render().unwrap_or_default();
        events.push(element_event("#sidebar", html, ElementPatchMode::Outer));
    }
    if patch.queue {
        let html = QueueSidebarTemplate { view }.render().unwrap_or_default();
        events.push(element_event(
            "#queue-sidebar",
            html,
            ElementPatchMode::Outer,
        ));
    }
    events
}

fn viewer_event(has_images: bool) -> Event {
    let html = if has_images {
        ImageViewerTemplate {}.render().unwrap_or_default()
    } else {
        ImageViewerEmptyTemplate {}.render().unwrap_or_default()
    };
    element_event("#image-viewer", html, ElementPatchMode::Outer)
}

fn element_event(
    selector: impl Into<String>,
    html: impl Into<String>,
    mode: ElementPatchMode,
) -> Event {
    PatchElements::new(html.into())
        .selector(selector.into())
        .mode(mode)
        .write_as_axum_sse_event()
}

async fn build_stack_patch_events(
    ctx: &AppContext,
    view: &AppView,
    reset_rendered: bool,
) -> Vec<Event> {
    if view.total == 0 {
        ctx.rendered_stack_ids.write().await.clear();
        return Vec::new();
    }

    let cards = &view.image_stack.cards;
    let desired_ids: Vec<_> = cards.iter().map(|card| card.image_id).collect();
    let previous_ids = ctx.rendered_stack_ids.read().await.clone();
    let events = if reset_rendered {
        stack_reset_events(cards)
    } else {
        stack_delta_events(cards, &desired_ids, &previous_ids)
    };
    *ctx.rendered_stack_ids.write().await = desired_ids;
    events
}

fn stack_reset_events(cards: &[StackCard]) -> Vec<Event> {
    let reset_stack = element_event(
        "#image-stack",
        r#"<image-stack id="image-stack" data-attr:style="'--stack-cursor:' + $stackCursor"></image-stack>"#,
        ElementPatchMode::Outer,
    );
    std::iter::once(reset_stack)
        .chain(
            cards
                .iter()
                .map(|card| stack_card_event(card, ElementPatchMode::Append)),
        )
        .collect()
}

fn stack_delta_events(
    cards: &[StackCard],
    desired_ids: &[u64],
    previous_ids: &[u64],
) -> Vec<Event> {
    let desired: HashSet<_> = desired_ids.iter().copied().collect();
    let previous: HashSet<_> = previous_ids.iter().copied().collect();
    let mut events = Vec::new();

    for image_id in previous_ids.iter().filter(|id| !desired.contains(id)) {
        events.push(
            PatchElements::new_remove(format!("#image-card-{image_id}")).write_as_axum_sse_event(),
        );
    }

    let not_rendered = |card: &&StackCard| !previous.contains(&card.image_id);
    let prefix_len = cards.iter().take_while(not_rendered).count();
    let suffix_len = cards.iter().rev().take_while(not_rendered).count();
    events.extend(
        cards[..prefix_len]
            .iter()
            .rev()
            .map(|card| stack_card_event(card, ElementPatchMode::Prepend)),
    );
    events.extend(
        cards[cards.len() - suffix_len..]
            .iter()
            .map(|card| stack_card_event(card, ElementPatchMode::Append)),
    );
    events
}

fn stack_card_event(card: &StackCard, mode: ElementPatchMode) -> Event {
    element_event("#image-stack", render_image_card(card), mode)
}

pub(super) async fn patch_stack_card_if_visible(ctx: &AppContext, image_id: u64) {
    let view = build_view(ctx).await;
    let Some(card) = view
        .image_stack
        .cards
        .iter()
        .find(|card| card.image_id == image_id)
    else {
        return;
    };
    let event = element_event(
        format!("#image-card-{image_id}"),
        render_image_card(card),
        ElementPatchMode::Outer,
    );
    let _ = ctx.sse_tx.send(event);
}

fn counter_signals_json(view: &AppView) -> String {
    serde_json::json!({
        "counterLeftAction": view.left_action_count,
        "counterRightAction": view.right_action_count,
        "counterImageIndex": if view.total > 0 { view.index } else { 0 },
        "counterImageTotal": view.total,
        "counterQueueCount": view.queue_count,
        "stackCursor": view.image_stack.cursor,
        "selectedSidebarEntry": view.selected_sidebar_entry,
        "currentPath": view.current_path_label,
        "sidebarExpanded": view.sidebar_expanded,
        "queueSidebarVisible": view.queue_sidebar_visible,
        "queueSelected": view.queue_selected,
        "selectedQueueItem": view.selected_queue_item
    })
    .to_string()
}

async fn navigation_patch(ctx: &AppContext) -> UiPatch {
    let guard = ctx.state.read().await;
    let state = guard.state();
    if state.active_modal.is_some() {
        UiPatch::VIEWER_MODALS_AND_SIGNALS
    } else {
        UiPatch::VIEWER_AND_SIGNALS
    }
}
