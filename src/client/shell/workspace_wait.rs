//! How a workspace's wait is laid out in the sidebar (FORK.md F10): waits on
//! the user form a group on top, any other wait shows its reason in place.

use super::render::{display_width, put_right_text, put_text, workspace_entries};
use super::*;
use crate::workspace_wait::{Wait, WaitKind};

/// The wait to show. A working agent hides it: nothing is waiting right now.
/// A blocked agent needs the user, so it hides a wait on anything else.
pub(super) fn shown_wait(workspace: &ClientShellWorkspace) -> Option<Wait<'_>> {
    use crate::api::schema::AgentStatus;
    Wait::from_tokens(&workspace.tokens).filter(|wait| match workspace.agent_status {
        AgentStatus::Working => false,
        AgentStatus::Blocked => wait.kind == WaitKind::Me,
        _ => true,
    })
}

pub(super) fn waits_on_user(workspace: &ClientShellWorkspace) -> bool {
    shown_wait(workspace).is_some_and(|wait| wait.kind == WaitKind::Me)
}

pub(super) fn has_wait(workspace: &ClientShellWorkspace) -> bool {
    Wait::from_tokens(&workspace.tokens).is_some()
}

/// The status glyph and colour of a workspace row, or its wait's.
pub(super) fn workspace_indicator(
    workspace: &ClientShellWorkspace,
    status: crate::api::schema::AgentStatus,
    style: crate::config::StatusIndicatorStyle,
    palette: &Palette,
) -> (&'static str, ratatui::style::Color) {
    use crate::api::schema::AgentStatus;
    let wait = (!matches!(status, AgentStatus::Working | AgentStatus::Blocked))
        .then(|| shown_wait(workspace))
        .flatten();
    match wait.map(|wait| wait.kind) {
        Some(WaitKind::Me) => ("?", palette.peach),
        Some(WaitKind::Other) => ("…", palette.blue),
        Some(WaitKind::Date) => ("@", palette.mauve),
        None => (status_icon(status, style), status_color(status, palette)),
    }
}

/// Workspaces for the group on top, folded worktree groups included.
pub(super) fn group_entries(snapshot: &ClientShellSnapshot) -> Vec<WorkspaceEntry> {
    snapshot
        .workspaces
        .iter()
        .enumerate()
        .filter(|(_, workspace)| waits_on_user(workspace))
        .map(|(index, _)| WorkspaceEntry {
            index,
            indented: false,
            last_child: false,
            wait_group: true,
        })
        .collect()
}

/// The regular list without the workspaces shown on top. A worktree parent
/// stays, because its children hang from it.
pub(super) fn remaining_entries(
    snapshot: &ClientShellSnapshot,
    collapsed_groups: &HashSet<String>,
) -> Vec<WorkspaceEntry> {
    let mut kept = workspace_entries(snapshot, collapsed_groups);
    kept.retain(|entry| {
        !waits_on_user(&snapshot.workspaces[entry.index])
            || super::sidebar::parent_group_key(snapshot, entry.index).is_some()
    });
    for position in 0..kept.len() {
        if kept[position].indented {
            kept[position].last_child = kept.get(position + 1).is_none_or(|next| !next.indented);
        }
    }
    kept
}

/// Fits a workspace's configured rows to where it is drawn.
pub(super) fn decorate_rows(
    workspace: &ClientShellWorkspace,
    entry: &WorkspaceEntry,
    focused: bool,
    rows: &mut Vec<Vec<crate::ui::ResolvedToken>>,
) {
    let Some(wait) = shown_wait(workspace) else {
        return;
    };
    if entry.wait_group {
        rows.truncate(1);
    }
    if wait.kind == WaitKind::Me && !(entry.wait_group && focused) {
        return;
    }
    if let Some(reason) = wait.reason() {
        rows.insert(
            rows.len().min(1),
            vec![crate::ui::ResolvedToken::text(reason)],
        );
    }
}

pub(super) fn render_group_header(buffer: &mut Buffer, rect: Rect, count: usize, p: &Palette) {
    put_text(
        buffer,
        rect.x,
        rect.y,
        rect.width,
        &format!(" waiting on you ({count})"),
        Style::default().fg(p.peach).add_modifier(Modifier::BOLD),
    );
}

/// Names the machine at the right edge of a group row. Returns the width taken
/// from the workspace name.
pub(super) fn render_machine_label(
    buffer: &mut Buffer,
    area: Rect,
    label: &str,
    palette: &Palette,
) -> u16 {
    let width = display_width(label).min(area.width * 2 / 5);
    let style = Style::default().fg(palette.overlay0);
    let area = Rect::new(area.right().saturating_sub(width + 1), area.y, width, 1);
    put_right_text(buffer, area, area.y, label, style);
    width
}

pub(super) fn report_method(
    workspace_id: String,
    kind: Option<WaitKind>,
    text: &str,
) -> crate::api::schema::Method {
    crate::api::schema::Method::WorkspaceReportMetadata(
        crate::api::schema::WorkspaceReportMetadataParams {
            workspace_id,
            source: crate::workspace_wait::MANUAL_SOURCE.into(),
            tokens: crate::workspace_wait::token_patch(kind, text),
            seq: None,
            ttl_ms: None,
        },
    )
}
