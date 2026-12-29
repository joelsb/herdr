//! Who or what a workspace waits for, as the sidebar shows it: waits on the
//! user form one group above every machine, any other wait stays in place.
//! Both draw their mark where the status goes, and the reason underneath while
//! the workspace is selected.
//!
//! A wait is the workspace metadata tokens `waiting` (me, close, other or date),
//! `waiting_for` and `waiting_why`, which the server already carries.

use super::render::{display_width, put_right_text, put_text, workspace_entries};
use super::*;
use crate::protocol::ClientShellAgent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WaitKind {
    /// The user has to answer.
    Me,
    /// The session is finished, the user only has to close it.
    Close,
    /// Somebody else has to answer.
    Other,
    /// Something is scheduled.
    Date,
}

impl WaitKind {
    fn on_user(self) -> bool {
        matches!(self, Self::Me | Self::Close)
    }
}

pub(super) struct Wait<'a> {
    pub(super) kind: WaitKind,
    who: Option<&'a str>,
    why: Option<&'a str>,
}

impl<'a> Wait<'a> {
    fn from_tokens(tokens: &'a [(String, String)]) -> Option<Self> {
        let get = |name: &str| {
            tokens
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        Some(Self {
            kind: match get("waiting")? {
                "me" => WaitKind::Me,
                "close" => WaitKind::Close,
                "other" => WaitKind::Other,
                "date" => WaitKind::Date,
                _ => return None,
            },
            who: get("waiting_for"),
            why: get("waiting_why"),
        })
    }

    /// `Saul: the exact error`, or whichever half is known.
    fn reason(&self) -> Option<String> {
        match (self.who, self.why) {
            (Some(who), Some(why)) => Some(format!("{who}: {why}")),
            (Some(text), None) | (None, Some(text)) => Some(text.to_owned()),
            (None, None) => None,
        }
    }
}

/// The sessions of a workspace. A subagent names the pane that started it in
/// its `parent_pane` token, and its work counts as that session's.
fn sessions<'a>(
    agents: &'a [ClientShellAgent],
    workspace: &'a ClientShellWorkspace,
) -> impl Iterator<Item = &'a ClientShellAgent> {
    agents.iter().filter(|agent| {
        agent.workspace_id == workspace.workspace_id && parent_pane(agent).is_none()
    })
}

fn parent_pane(agent: &ClientShellAgent) -> Option<&str> {
    agent
        .tokens
        .iter()
        .find(|(key, _)| key == "parent_pane")
        .map(|(_, value)| value.as_str())
}

/// Whether one session of the workspace stopped while another one still works.
fn stopped_beside_working(agents: &[ClientShellAgent], workspace: &ClientShellWorkspace) -> bool {
    use crate::api::schema::AgentStatus;
    sessions(agents, workspace).any(|agent| agent.agent_status == AgentStatus::Working)
        && sessions(agents, workspace)
            .any(|agent| matches!(agent.agent_status, AgentStatus::Idle | AgentStatus::Done))
}

/// What a workspace shows for its agents. A session whose subagents still work
/// is working, unless the workspace waits on the user. A finished session shows
/// as done next to one that works. `None` without agents.
pub(super) fn workspace_status(
    agents: &[ClientShellAgent],
    workspace: &ClientShellWorkspace,
) -> Option<crate::api::schema::AgentStatus> {
    use crate::api::schema::AgentStatus;
    let here = || {
        agents
            .iter()
            .filter(|agent| agent.workspace_id == workspace.workspace_id)
    };
    if here().any(|agent| agent.agent_status == AgentStatus::Blocked) {
        return Some(AgentStatus::Blocked);
    }
    let asks_user = Wait::from_tokens(&workspace.tokens).is_some_and(|wait| wait.kind.on_user());
    if asks_user && stopped_beside_working(agents, workspace) {
        return Some(AgentStatus::Done);
    }
    // The panes whose subagents work, with everything above them.
    let mut busy = HashSet::new();
    for agent in here().filter(|agent| agent.agent_status == AgentStatus::Working) {
        let mut parent = parent_pane(agent);
        while let Some(pane) = parent.filter(|pane| busy.insert(*pane)) {
            parent = here()
                .find(|agent| agent.pane_id == pane)
                .and_then(parent_pane);
        }
    }
    sessions(agents, workspace)
        .map(|agent| {
            if !asks_user && busy.contains(agent.pane_id.as_str()) {
                AgentStatus::Working
            } else {
                agent.agent_status
            }
        })
        .max_by_key(|status| status_priority(*status))
        // Subagents whose session is gone.
        .or_else(|| {
            here()
                .map(|agent| agent.agent_status)
                .max_by_key(|status| status_priority(*status))
        })
}

/// The wait to show. A working agent hides it: nothing is waiting right now.
/// A blocked agent needs the user, so it hides a wait on anything else.
pub(super) fn shown_wait(workspace: &ClientShellWorkspace) -> Option<Wait<'_>> {
    use crate::api::schema::AgentStatus;
    Wait::from_tokens(&workspace.tokens).filter(|wait| match workspace.agent_status {
        AgentStatus::Working => false,
        AgentStatus::Blocked => wait.kind.on_user(),
        _ => true,
    })
}

pub(super) fn waits_on_user(workspace: &ClientShellWorkspace) -> bool {
    shown_wait(workspace).is_some_and(|wait| wait.kind.on_user())
}

/// Sorts the group on top: what needs an answer, then what only has to be closed.
pub(super) fn only_to_close(workspace: &ClientShellWorkspace) -> bool {
    shown_wait(workspace).is_some_and(|wait| wait.kind == WaitKind::Close)
}

/// The status glyph and colour of a workspace row, or its wait's.
pub(super) fn workspace_indicator(
    snapshot: &ClientShellSnapshot,
    workspace: &ClientShellWorkspace,
    status: crate::api::schema::AgentStatus,
    style: crate::config::StatusIndicatorStyle,
    palette: &Palette,
) -> (&'static str, ratatui::style::Color) {
    use crate::api::schema::AgentStatus;
    let wait = (!matches!(status, AgentStatus::Working | AgentStatus::Blocked)
        && !stopped_beside_working(&snapshot.agents, workspace))
    .then(|| shown_wait(workspace))
    .flatten();
    match wait.map(|wait| wait.kind) {
        Some(WaitKind::Me) => ("?", palette.peach),
        Some(WaitKind::Close) => ("■", palette.teal),
        Some(WaitKind::Other) => ("…", palette.blue),
        Some(WaitKind::Date) => ("@", palette.mauve),
        None => (status_icon(status, style), status_color(status, palette)),
    }
}

/// Workspaces for the group on top, folded worktree groups included.
pub(super) fn group_entries(snapshot: &ClientShellSnapshot) -> Vec<WorkspaceEntry> {
    let mut entries: Vec<_> = snapshot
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
        .collect();
    entries.sort_by_key(|entry| only_to_close(&snapshot.workspaces[entry.index]));
    entries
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

/// Whether the user is on this workspace: the row he walks to in the list, or
/// else the workspace open on screen. Each machine has an open one of its own.
pub(super) fn selected(
    walked_to: Option<&WorkspaceNavigationTarget>,
    active_endpoint: &ClientEndpointId,
    endpoint: &ClientEndpointId,
    workspace: &ClientShellWorkspace,
) -> bool {
    match walked_to {
        Some(target) => target.matches(endpoint, &workspace.workspace_id),
        None => workspace.focused && endpoint == active_endpoint,
    }
}

/// Puts the wait's reason under the name of the selected workspace. `width` is what the row's
/// text can take. The list on top shows nothing but the name and the reason.
pub(super) fn decorate_rows(
    workspace: &ClientShellWorkspace,
    entry: &WorkspaceEntry,
    selected: bool,
    width: u16,
    rows: &mut Vec<Vec<crate::ui::ResolvedToken>>,
) {
    let Some(wait) = shown_wait(workspace) else {
        return;
    };
    if entry.wait_group {
        rows.truncate(1);
    }
    let lines = wait
        .reason()
        .filter(|_| selected)
        .map_or_else(Vec::new, |reason| reason_lines(&reason, width));
    let below_name = rows.len().min(1);
    rows.splice(
        below_name..below_name,
        lines
            .into_iter()
            .map(|line| vec![crate::ui::ResolvedToken::text(line)]),
    );
}

/// At most two lines, broken between words. The renderer cuts the second one
/// with an ellipsis when the rest does not fit.
fn reason_lines(reason: &str, width: u16) -> Vec<String> {
    let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.is_empty() || width == 0 || display_width(&reason) <= width {
        return vec![reason];
    }
    let mut fits = 0;
    let mut word_end = None;
    for (index, character) in reason.char_indices() {
        if character == ' ' {
            word_end = Some(index);
        }
        let end = index + character.len_utf8();
        if display_width(&reason[..end]) > width {
            break;
        }
        fits = end;
    }
    let split = word_end.unwrap_or(fits);
    let (first, rest) = reason.split_at(split);
    if first.is_empty() {
        return vec![reason];
    }
    vec![first.to_owned(), rest.trim_start().to_owned()]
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

#[cfg(test)]
#[path = "workspace_wait_tests.rs"]
mod tests;
