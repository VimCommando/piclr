use crate::app::AppContext;
use crate::domain::state::{AppStateInner, ApplyResultSummary, DecisionOutcome};
use crate::domain::undo::{UndoAction, UndoEntry};
use crate::domain::{ActionConfig, DecisionSide, ModalView};
use crate::fs::{FsConfig, apply_action, apply_action_with_undo};
use std::path::PathBuf;
#[cfg(test)]
use std::sync::{Arc, OnceLock};
use tracing::warn;

use super::run_scan;
use super::sse::{UiPatch, broadcast_navigation, broadcast_patch, patch_stack_card_if_visible};

#[cfg(test)]
static APPLY_DECISION_BEFORE_FS_BARRIER: OnceLock<
    tokio::sync::Mutex<Option<Arc<tokio::sync::Barrier>>>,
> = OnceLock::new();

#[derive(Default)]
pub(super) struct ApplySummary {
    total: usize,
    completed: usize,
    failed: usize,
    errors: Vec<String>,
}

pub(super) async fn apply_queue(ctx: &AppContext) -> ApplySummary {
    let (root_dir, destructive) = {
        let guard = ctx.state.read().await;
        (
            guard.state().root_dir.clone(),
            ctx.config.destructive_delete,
        )
    };

    let Some(root_dir) = root_dir else {
        return ApplySummary::default();
    };

    let config = FsConfig::new(root_dir, destructive);
    let queued_actions = {
        let guard = ctx.state.read().await;
        guard.state().queued_actions_for_apply()
    };
    let mut summary = ApplySummary::default();
    for (path, action, rename_sequence) in queued_actions {
        summary.total += 1;
        if let Err(err) = apply_action(&config, &path, &action, rename_sequence).await {
            summary.failed += 1;
            summary.errors.push(format!("{}: {}", path.display(), err));
            warn!(%err, path = %path.display(), "Failed to apply queued action");
        } else {
            summary.completed += 1;
        }
    }
    let mut guard = ctx.state.write().await;
    guard.state_mut().clear_queued_actions();
    summary
}

pub(super) async fn finalize_apply_result(ctx: &AppContext, summary: ApplySummary) {
    refresh_images_after_apply(ctx).await;
    {
        let mut guard = ctx.state.write().await;
        let state = guard.state_mut();
        state.last_apply_result = Some(ApplyResultSummary {
            completed: summary.completed,
            total: summary.total,
            failed: summary.failed,
            errors: summary.errors,
        });
        state.show_view(ModalView::ApplyResult);
    }
    broadcast_patch(ctx, UiPatch::VIEWER_MODALS_AND_SIGNALS).await;
}

async fn refresh_images_after_apply(ctx: &AppContext) {
    let current_dir = {
        let guard = ctx.state.read().await;
        guard.state().current_dir.clone()
    };
    if let Some(path) = current_dir {
        run_scan(ctx, path).await;
    }
}

pub(super) async fn apply_decision(ctx: AppContext, side: DecisionSide) {
    let Some((mut undo, immediate_action)) = prepare_decision(&ctx, side).await else {
        broadcast_navigation(&ctx).await;
        return;
    };

    if let Some(action) = immediate_action {
        undo.undo_action = action.apply().await;
    }

    let image_id = undo.image_id;
    ctx.state.write().await.state_mut().record_undo(undo);
    broadcast_navigation(&ctx).await;
    patch_stack_card_if_visible(&ctx, image_id).await;
}

async fn prepare_decision(
    ctx: &AppContext,
    side: DecisionSide,
) -> Option<(UndoEntry, Option<ImmediateAction>)> {
    let root_dir = ctx.state.read().await.state().root_dir.clone();
    let mut guard = ctx.state.write().await;
    let state = guard.state_mut();
    let outcome = state.apply_decision(side)?;
    let immediate_action =
        ImmediateAction::for_decision(state, &outcome, root_dir, ctx.config.destructive_delete);
    let undo = UndoEntry {
        image_id: outcome.image_id,
        previous_decision: outcome.previous_decision,
        previous_queue: outcome.previous_queue,
        previous_cursor: outcome.cursor_before,
        undo_action: None,
    };
    Some((undo, immediate_action))
}

struct ImmediateAction {
    config: FsConfig,
    path: PathBuf,
    action: ActionConfig,
    rename_sequence: Option<u64>,
}

impl ImmediateAction {
    fn for_decision(
        state: &AppStateInner,
        outcome: &DecisionOutcome,
        root_dir: Option<PathBuf>,
        destructive: bool,
    ) -> Option<Self> {
        if !outcome.immediate {
            return None;
        }
        let root_dir = root_dir?;
        let image = state
            .images
            .iter()
            .find(|image| image.id == outcome.image_id)?;
        Some(Self {
            config: FsConfig::new(root_dir, destructive),
            path: image.path.clone(),
            action: outcome.action.clone(),
            rename_sequence: image.rename_sequence,
        })
    }

    async fn apply(self) -> Option<UndoAction> {
        #[cfg(test)]
        wait_for_apply_decision_test_hook().await;
        match apply_action_with_undo(&self.config, &self.path, &self.action, self.rename_sequence)
            .await
        {
            Ok(action) => action,
            Err(err) => {
                warn!(%err, path = %self.path.display(), "Failed to apply action");
                None
            }
        }
    }
}

#[cfg(test)]
pub(super) async fn set_apply_decision_test_barrier(barrier: Option<Arc<tokio::sync::Barrier>>) {
    let hook = APPLY_DECISION_BEFORE_FS_BARRIER.get_or_init(|| tokio::sync::Mutex::new(None));
    let mut guard = hook.lock().await;
    *guard = barrier;
}

#[cfg(test)]
async fn wait_for_apply_decision_test_hook() {
    let hook = APPLY_DECISION_BEFORE_FS_BARRIER.get_or_init(|| tokio::sync::Mutex::new(None));
    let barrier = { hook.lock().await.clone() };
    if let Some(barrier) = barrier {
        barrier.wait().await;
    }
}
