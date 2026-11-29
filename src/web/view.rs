use crate::app::AppContext;
use crate::domain::{
    ActionConfig, DecisionSide, ImageEntry, ModalView, NavEntryKind, SortDirection, SortKey,
    SortMode,
};
use askama::Template;
use axum::response::Html;
use std::path::PathBuf;

pub(super) async fn render_full_page(ctx: &AppContext) -> Html<String> {
    let view = build_view(ctx).await;
    let template = MainTemplate { view };
    Html(template.render().unwrap_or_default())
}

pub(super) async fn build_view(ctx: &AppContext) -> AppView {
    let guard = ctx.state.read().await;
    let state = guard.state();
    let projection = state.projection();
    let total = state.order.len();
    let index = state.cursor + 1;
    let current = state.current();
    let active_modal = state.active_modal;
    let last_apply_result = state.last_apply_result.clone();
    let current_path_label = state
        .current_dir
        .as_ref()
        .and_then(|path| {
            state
                .root_dir
                .as_ref()
                .and_then(|root| path.strip_prefix(root).ok())
                .map(|relative| {
                    if relative.as_os_str().is_empty() {
                        "/".to_string()
                    } else {
                        relative.display().to_string()
                    }
                })
        })
        .unwrap_or_else(|| "No directory selected".to_string());
    let sidebar_selected_id = if state.queue_focus {
        None
    } else {
        state.selected_entry_id
    };
    let queue_selected_id = if state.queue_focus {
        state.selected_queue_image_id
    } else {
        None
    };

    let queue_items = build_queue_items(state, queue_selected_id);
    let sidebar_items = build_sidebar_items(state, sidebar_selected_id);
    let image_stack = ImageStackProjection {
        cards: build_stack_cards_in_range(state, projection.stack_start, projection.stack_end),
        cursor: state.cursor,
    };
    AppView {
        tauri_window_chrome: cfg!(feature = "tauri"),
        active_modal,
        image_stack,
        sidebar_items,
        selected_sort_mode: sort_mode_label(state.sort_mode),
        selected_sidebar_entry: state.selected_entry_id.unwrap_or(0),
        sidebar_expanded: state.sidebar_expanded,
        queue_sidebar_visible: state.queue_sidebar_visible,
        queue_selected: state.queue_is_selected(),
        selected_queue_item: state.selected_queue_image_id.unwrap_or(0),
        current_image_id: current.map(|entry| entry.id).unwrap_or(0),
        current_path_label,
        left_action_label: action_config_label(&state.action_mapping.left),
        right_action_label: action_config_label(&state.action_mapping.right),
        left_action_count: projection.left_action_count,
        right_action_count: projection.right_action_count,
        index,
        total,
        queue_count: projection.queue_count,
        apply_completed: last_apply_result.as_ref().map(|r| r.completed).unwrap_or(0),
        apply_total: last_apply_result.as_ref().map(|r| r.total).unwrap_or(0),
        apply_failed: last_apply_result.as_ref().map(|r| r.failed).unwrap_or(0),
        apply_errors: last_apply_result.map(|r| r.errors).unwrap_or_default(),
        queue_items,
    }
}

fn build_queue_items(
    state: &crate::domain::state::AppStateInner,
    queue_selected_id: Option<u64>,
) -> Vec<QueueItem> {
    let current_id = state.current().map(|image| image.id);
    let mut queue_items: Vec<QueueItem> = state
        .queued_ids
        .iter()
        .filter_map(|queued_id| state.images.iter().find(|image| image.id == *queued_id))
        .filter_map(|image| {
            image.queued_action.as_ref()?;
            Some(queue_item_from_action(
                image,
                decision_side(image),
                state.root_dir.as_ref(),
            ))
        })
        .collect();
    for item in &mut queue_items {
        item.selected = Some(item.image_id) == queue_selected_id;
        item.peer_active =
            !item.selected && !state.queue_focus && Some(item.image_id) == current_id;
    }
    queue_items
}

fn build_sidebar_items(
    state: &crate::domain::state::AppStateInner,
    sidebar_selected_id: Option<u64>,
) -> Vec<SidebarItem> {
    state
        .nav_entries
        .iter()
        .map(|entry| match entry.kind {
            NavEntryKind::Directory => SidebarItem {
                entry_id: entry.id,
                entry_kind: "directory".to_string(),
                status_kind: "none".to_string(),
                action_tone: "neutral".to_string(),
                file_label: entry.label.clone(),
                selected: sidebar_selected_id == Some(entry.id),
                peer_active: false,
                is_parent_link: entry.is_parent_link,
                path_hint: entry.rel_path.to_string_lossy().to_string(),
            },
            NavEntryKind::File => {
                let image = state
                    .images
                    .iter()
                    .find(|image| Some(image.id) == entry.image_id)
                    .expect("nav file entry must reference image");
                let queue_item = match &image.decision {
                    crate::domain::DecisionState::Decided { side, .. } => {
                        queue_item_from_action(image, Some(*side), state.root_dir.as_ref())
                    }
                    crate::domain::DecisionState::Undecided => {
                        queue_item_none(image, state.root_dir.as_ref())
                    }
                };
                SidebarItem {
                    entry_id: entry.id,
                    entry_kind: "file".to_string(),
                    status_kind: queue_item.status_kind,
                    action_tone: queue_item.action_tone,
                    file_label: entry.label.clone(),
                    selected: sidebar_selected_id == Some(entry.id),
                    peer_active: state.queue_focus
                        && sidebar_selected_id != Some(entry.id)
                        && state.selected_queue_image_id == Some(image.id),
                    is_parent_link: false,
                    path_hint: entry.rel_path.to_string_lossy().to_string(),
                }
            }
        })
        .collect::<Vec<_>>()
}

#[derive(Clone, Debug)]
pub struct AppView {
    pub tauri_window_chrome: bool,
    pub active_modal: Option<ModalView>,
    pub image_stack: ImageStackProjection,
    pub sidebar_items: Vec<SidebarItem>,
    pub selected_sort_mode: String,
    pub selected_sidebar_entry: u64,
    pub sidebar_expanded: bool,
    pub queue_sidebar_visible: bool,
    pub queue_selected: bool,
    pub selected_queue_item: u64,
    pub current_image_id: u64,
    pub current_path_label: String,
    pub left_action_label: String,
    pub right_action_label: String,
    pub left_action_count: usize,
    pub right_action_count: usize,
    pub index: usize,
    pub total: usize,
    pub queue_count: usize,
    pub apply_completed: usize,
    pub apply_total: usize,
    pub apply_failed: usize,
    pub apply_errors: Vec<String>,
    pub queue_items: Vec<QueueItem>,
}

fn sort_mode_label(mode: SortMode) -> String {
    match (mode.key, mode.direction) {
        (SortKey::Alphabetical, SortDirection::Asc) => "name-asc".to_string(),
        (SortKey::Alphabetical, SortDirection::Desc) => "name-desc".to_string(),
        (SortKey::LastModified, SortDirection::Asc) => "modified-asc".to_string(),
        (SortKey::LastModified, SortDirection::Desc) => "modified-desc".to_string(),
        (SortKey::Size, SortDirection::Asc) => "size-asc".to_string(),
        (SortKey::Size, SortDirection::Desc) => "size-desc".to_string(),
        _ => "modified-asc".to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct SidebarItem {
    pub entry_id: u64,
    pub entry_kind: String,
    pub status_kind: String,
    pub action_tone: String,
    pub file_label: String,
    pub selected: bool,
    pub peer_active: bool,
    pub is_parent_link: bool,
    pub path_hint: String,
}

#[derive(Clone, Debug)]
pub struct ImageStackProjection {
    pub cards: Vec<StackCard>,
    pub cursor: usize,
}

#[derive(Clone, Debug)]
pub struct QueueItem {
    pub image_id: u64,
    pub status_kind: String,
    pub action_tone: String,
    pub file_label: String,
    pub selected: bool,
    pub peer_active: bool,
}

#[derive(Clone, Debug)]
pub struct StackCard {
    pub image_id: u64,
    pub image_src: String,
    pub alignment: String,
    pub action_item: QueueItem,
    pub stack_index: usize,
}

fn decision_side(image: &ImageEntry) -> Option<DecisionSide> {
    match &image.decision {
        crate::domain::DecisionState::Decided { side, .. } => Some(*side),
        _ => None,
    }
}

fn image_alignment_for(image: &ImageEntry) -> String {
    match decision_side(image) {
        Some(DecisionSide::Left) => "left".to_string(),
        Some(DecisionSide::Right) => "right".to_string(),
        None => "center".to_string(),
    }
}

fn queue_item_for_image(image: &ImageEntry, root_dir: Option<&PathBuf>) -> QueueItem {
    match &image.decision {
        crate::domain::DecisionState::Decided { side, .. } => {
            queue_item_from_action(image, Some(*side), root_dir)
        }
        crate::domain::DecisionState::Undecided => queue_item_none(image, root_dir),
    }
}

fn action_config_label(action: &ActionConfig) -> String {
    match action {
        ActionConfig::Keep => "Keep".to_string(),
        ActionConfig::Delete => "Delete".to_string(),
        ActionConfig::Move { target } => target.display().to_string(),
        ActionConfig::Rename { .. } => "Rename".to_string(),
        ActionConfig::MetadataEdit { .. } => "Metadata".to_string(),
    }
}

pub(super) fn build_stack_cards_in_range(
    state: &crate::domain::state::AppStateInner,
    start: usize,
    end: usize,
) -> Vec<StackCard> {
    if state.order.is_empty() {
        return Vec::new();
    }
    let bounded_start = start.min(state.order.len().saturating_sub(1));
    let bounded_end = end.min(state.order.len().saturating_sub(1));
    if bounded_start > bounded_end {
        return Vec::new();
    }
    (bounded_start..=bounded_end)
        .filter_map(|pos| {
            let idx = *state.order.get(pos)?;
            let image = state.images.get(idx)?;
            let action_item = queue_item_for_image(image, state.root_dir.as_ref());
            Some(StackCard {
                image_id: image.id,
                image_src: image_src_for(image, state.root_dir.as_ref()),
                alignment: image_alignment_for(image),
                action_item,
                stack_index: pos,
            })
        })
        .collect()
}

fn image_src_for(image: &ImageEntry, root_dir: Option<&PathBuf>) -> String {
    let rel = root_dir
        .and_then(|root| image.path.strip_prefix(root).ok())
        .unwrap_or(&image.path)
        .to_string_lossy()
        .to_string();
    format!("/image/{}", urlencoding::encode(&rel))
}

fn file_label_for_image(image: &ImageEntry, root_dir: Option<&PathBuf>) -> String {
    root_dir
        .and_then(|root| image.path.strip_prefix(root).ok())
        .unwrap_or(&image.path)
        .to_string_lossy()
        .to_string()
}

fn queue_item_from_action(
    image: &ImageEntry,
    side: Option<DecisionSide>,
    root_dir: Option<&PathBuf>,
) -> QueueItem {
    let action_tone = match side {
        Some(DecisionSide::Left) => "left".to_string(),
        Some(DecisionSide::Right) => "right".to_string(),
        None => "neutral".to_string(),
    };
    let status_kind = match side {
        Some(DecisionSide::Left) => "left".to_string(),
        Some(DecisionSide::Right) => "right".to_string(),
        None => "none".to_string(),
    };
    QueueItem {
        image_id: image.id,
        status_kind,
        action_tone,
        file_label: file_label_for_image(image, root_dir),
        selected: false,
        peer_active: false,
    }
}

fn queue_item_none(image: &ImageEntry, root_dir: Option<&PathBuf>) -> QueueItem {
    QueueItem {
        image_id: image.id,
        status_kind: "none".to_string(),
        action_tone: "neutral".to_string(),
        file_label: file_label_for_image(image, root_dir),
        selected: false,
        peer_active: false,
    }
}

#[cfg(test)]
pub(super) fn preload_window_paths(
    state: &crate::domain::state::AppStateInner,
    radius: usize,
) -> std::collections::VecDeque<PathBuf> {
    if state.order.is_empty() {
        return std::collections::VecDeque::new();
    }
    let start = state.cursor.saturating_sub(radius);
    let end = (state.cursor + radius).min(state.order.len().saturating_sub(1));
    let mut window = std::collections::VecDeque::new();
    for pos in start..=end {
        if let Some(path) = state
            .order
            .get(pos)
            .and_then(|idx| state.images.get(*idx))
            .map(|entry| entry.path.clone())
        {
            window.push_back(path);
        }
    }
    window
}

#[derive(Template)]
#[template(path = "index.html")]
struct MainTemplate {
    view: AppView,
}

#[derive(Template)]
#[template(path = "elements/header.html")]
pub(super) struct HeaderTemplate<'a> {
    pub(super) view: &'a AppView,
}

#[derive(Template)]
#[template(path = "elements/sidebar.html")]
pub(super) struct SidebarTemplate<'a> {
    pub(super) view: &'a AppView,
}

#[derive(Template)]
#[template(path = "elements/queue-sidebar.html")]
pub(super) struct QueueSidebarTemplate<'a> {
    pub(super) view: &'a AppView,
}

#[derive(Template)]
#[template(path = "elements/image-viewer.html")]
pub(super) struct ImageViewerTemplate {}

#[derive(Template)]
#[template(path = "elements/image-viewer-empty.html")]
pub(super) struct ImageViewerEmptyTemplate {}

#[derive(Template)]
#[template(path = "elements/modal/confirm.html")]
struct ConfirmModalTemplate {}

#[derive(Template)]
#[template(path = "elements/modal/apply-confirm.html")]
struct ApplyConfirmModalTemplate {}

#[derive(Template)]
#[template(path = "elements/modal/queue-not-empty.html")]
struct QueueNotEmptyModalTemplate {}

#[derive(Template)]
#[template(path = "elements/modal/directory-delete-confirm.html")]
struct DirectoryDeleteConfirmModalTemplate {}

#[derive(Template)]
#[template(path = "elements/modal/help.html")]
struct HelpModalTemplate {}

#[derive(Template)]
#[template(path = "elements/modal/result.html")]
struct ResultModalTemplate<'a> {
    view: &'a AppView,
}

#[derive(Template)]
#[template(path = "elements/image-card.html")]
struct ImageCardTemplate<'a> {
    card: &'a StackCard,
}

pub(super) fn render_image_card(card: &StackCard) -> String {
    ImageCardTemplate { card }.render().unwrap_or_default()
}

pub(super) fn render_active_modal(view: &AppView) -> String {
    match view.active_modal {
        Some(ModalView::Queue) => "<modal-none id=\"modal\"></modal-none>".to_string(),
        Some(ModalView::ApplyConfirm) => ApplyConfirmModalTemplate {}.render().unwrap_or_default(),
        Some(ModalView::DeleteConfirm) => ConfirmModalTemplate {}.render().unwrap_or_default(),
        Some(ModalView::QueueNotEmptyConfirm) => {
            QueueNotEmptyModalTemplate {}.render().unwrap_or_default()
        }
        Some(ModalView::DirectoryDeleteConfirm) => DirectoryDeleteConfirmModalTemplate {}
            .render()
            .unwrap_or_default(),
        Some(ModalView::Help) => HelpModalTemplate {}.render().unwrap_or_default(),
        Some(ModalView::ApplyResult) => ResultModalTemplate { view }.render().unwrap_or_default(),
        None => "<modal-none id=\"modal\"></modal-none>".to_string(),
    }
}
