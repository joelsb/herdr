# Fork features (joelsb/herdr)

What this fork adds on top of upstream `herdrdev/herdr`, why each thing exists, how it actually works, and what a future agent must redo when merging a newer upstream.
Fork-local file. Upstream has no `FORK.md`, so it never conflicts.

## Run this first

```bash
export PATH=/var/tmp/xcrun-shim:$PATH      # see Build environment
export ZIG=/opt/homebrew/bin/zig           # Zig 0.16.0; PATH zig is 0.15.2 and too old
cargo nextest run fork_contract            # includes the F10 set
```

Green means every fork feature in this file survived. A red test names the feature in its own doc comment; come back here, read that `## F<n>` section, and the replication hazard that most likely caused the loss.

The tests live in two **fork-owned** files that upstream does not have: `tests/fork_contract.rs` (drives the real binary, the CLI and the client socket) and `src/fork_contract_tests.rs` (crate internals, included from `src/main.rs`). **Never move a fork assertion into an upstream-owned test file.** Upstream owns `src/integration/tests.rs`, `src/detect/mod.rs`, `src/terminal/state.rs`, `src/client/shell/tests/*`, `src/persist/restore.rs`; a merge can delete a hunk inside one of those and take a fork assertion with it, unnoticed. That is not hypothetical - it is how this fork lost a feature's rendering for three weeks.

## Ground truth

| Fact | Value |
|---|---|
| origin | https://github.com/joelsb/herdr (our fork, branch `master`) |
| upstream | https://github.com/herdrdev/herdr |
| upstream point we sit on | `2ecf19a9` stable `v0.9.5`, 2026-10-14 |
| our commits not in upstream | 55, including the `v0.9.5` merge commit |
| full suite | 3901 passed / 2 failed / 13 skipped; both failures predate the port (`cross_area_agent_process_survives_detach_and_reattach`, `api_ping pane_info_and_subscriptions_expose_done_agent_status`) |
| verified | 2026-10-26, by running the commands in this file |

Recompute any time: `git merge-base master upstream/master`, `git log --oneline $(git merge-base master upstream/master)..master`, `git diff --stat $(git merge-base master upstream/master)..master -- . ':(exclude)vendor'`.

## Commit map

| Commit | Feature |
|---|---|
| `46d8d3f3` | F1 jcode integration (hook asset, config editing, registry, detect gating) - **retired 2026-09-28, do not port** |
| `e87abeb4` | F1 session anchoring before the first state report + `scripts/verify_jcode_hook.py` - **retired 2026-09-28, do not port** |
| `b284249d` | F1 re-anchor on `jcode --resume` - **retired 2026-09-28, do not port** |
| `04278c88` | F2 `close_pane_if_idle` keybinding - **removed 2026-09-29** |
| `61587c39` | F3 pane titles survive a live handoff |
| `d6b82f42` `c54e7920` `276e8c91` `e5d4df50` | F4 idle aging (buckets, settings, API field, docs) |
| `9611e6b7` | F5 agents above spaces (**reverted 2026-09-28**, see below) + subagent nesting (server-side data, kept) |
| `860e418d` | F5 nest subagent rows under their parent with more than one machine (multi-endpoint fix) |
| `b94e4ffd` `e39543ce` `18794fbb` | v0.9.0 merge, compile/test repair, nesting re-done client-side |
| `bafc4c59` `2f41a6bc` | 2026-09-27 port: merge of upstream `fff6c820`, 11 conflicts, merge fallout |
| `a421888d` | F4 glyphs finally rendered from the client snapshot |
| `ffe76393` | F4 a seen pane ages from the look clock on the wire too |
| `b6d876ba` | fork-owned rebless of the frozen endpoint-shape fixture - **removed 2026-09-29** with F1 |
| `b9566910` `fa6d5fab` `a830597f` `eb1e9149` | the fork contract test set |
| `e065db16` | F6 a moved pane's old public id survives a live handoff |
| (this branch) | F7 accept moved off the main loop (JSB-17) |
| (this branch) | F8 predictive local echo (mosh-style) |
| (this branch) | F9 a parent with a working subagent is not done (JSB-86) |
| `d01c5b0e` + `11bab7a0` | F10 workspace waits (JSB-238) |
| `13f67ffb` | removed F1 jcode integration |
| `9b7844de` | removed F2 `close_pane_if_idle` keybinding |
| (this branch) | merge stable `v0.9.5`, preserve F3-F8, and retain control polling needed for prompt shutdown |

---

## Removed features

- **F1 jcode integration** - removed 2026-09-29. Joel no longer uses jcode; retired 2026-09-28, deleted the next day with Joel's approval. Removed the jcode hook asset, all `IntegrationTarget::Jcode`/`Agent::Jcode` wiring (registry, actions, types, API schema, CLI, detect gating, `full_lifecycle_hook_authority`), the `herdr:jcode` resume/restore paths, `scripts/verify_jcode_hook.py`, the F1 fork_contract tests, and the fork-owned re-bless of the frozen endpoint-shape fixture (the fixture and `src/server/client_commands.rs` both returned to upstream's `fff6c820` content). Last commit with it: `ddb578a2`.
- **F2 `close_pane_if_idle` keybinding** - removed 2026-09-29, Joel approved. One bare chord (unbound by default) that closed the focused pane only when the client's cached snapshot had no agent entry for it. Removed the `BindingConfig`, the keybind wiring, `ClientShellState::close_focused_pane_if_idle` and its call site, the keybind-help entry, the config-reference doc entry, and its fork tests including the `#[ignore]`d fidelity-gap end-to-end test. Last commit with it: `ddb578a2`.

---

## F3 - pane titles survive a live handoff

**Purpose.** After a live handoff every pane lost its sidebar name until the program inside emitted a new title. Nine jcode agents went nameless while their sessions stayed intact.

**How it works.** `src/app/mod.rs::new_from_handoff` collects every imported pane id and calls `sync_terminal_titles` once. That function normally only reads panes the parser marked dirty, and an imported pane is never dirty: its title came from an OSC sequence the *previous* server consumed, so the seeded value sat in the runtime with nothing to publish it into `TerminalState`.

**Verify.** `fork_contract_live_handoff_keeps_pane_terminal_titles` - sets a title with a real OSC 2 sequence, performs a real handoff, requires the title after. Delete the sync line and it fails with `left: None`, the exact observed defect.

---

## F4 - idle aging (stale and parked)

**Purpose.** One idle indicator could not tell "finished result you have not read" from "pane you already dealt with". With many agents that is the difference between a useful sidebar and wallpaper.

**Intent.** Four idle presentations from **two clocks**, because the halves ask different questions.

| Bucket | Clock | Meaning | Dots / Symbols | Label |
|---|---|---|---|---|
| FreshUnseen | terminal `state_entered_at` | result just landed, unread | `●` / `✓` | done |
| StaleUnseen | terminal `state_entered_at` | unread past threshold | `◉` / `!` | stale |
| FreshSeen | pane `seen_at` | looked at recently | `○` / `○` | idle |
| ParkedSeen | pane `seen_at` | deliberately parked | `◌` / `◌` | parked |

**How it works.**

- `src/terminal/state.rs` - private `state_entered_at: Instant` + getter, advancing only on a *real* transition, because detection re-reports the same state on every screen scan.
- `src/pane/state.rs` - `seen_at`, `stale_notified`, `mark_seen(now)`. Every `pane.seen = true` write routes through `mark_seen`. Re-focusing an already-seen pane is still a look, so the clock moves and the pane stays out of parked.
- `src/workspace/aggregate.rs` - `AggregateStatus { state, seen, aged_from }` and `pane_aged_from`, which picks the clock: `seen_at` when seen, `state_entered_at` when not.
- `src/ui/status.rs` - `IdleAge`, `idle_age_for(seen, elapsed, threshold)`, and the glyph / label / colour tables.
- `src/app/actions.rs` - `next_idle_age_expiry()` and `alert_stale_unread_panes_at()`. An unread result crossing the threshold raises the existing needs-attention notification at most once per idle episode (`stale_notified`), reusing `agent_notification_delivery`. Parking stays silent.
- `src/app/runtime.rs` - `idle_age_deadline` + `repaint_due_idle_age(now)`: one wake per crossing, no polling, nothing mutated.
- **The wire carries two ages, and the difference matters.** `state_age_seconds` is time in the agent state; `idle_age_seconds` is `pane_aged_from`'s answer, i.e. the two-clock rule. `src/app/creation.rs` fills both on `PaneInfo`; `src/app/agents.rs` and `src/server/client_shell.rs` put them on `AgentInfo` / `ClientShellAgent`. Both are additive and optional, so no `PROTOCOL_VERSION` bump. The glyph classifies from `idle_age_seconds`; classifying from `state_age_seconds` is the bug fixed in `ffe76393`, where a pane you had just looked at drew as parked and disagreed with the server's own alert.
- `src/client/shell/agent_sidebar.rs` - `render_agent_row` calls `idle_age_for` with the wire age and draws the bucket's glyph and label. This is the half the v0.9.0 port dropped; it was dead code until `a421888d`.
- `src/config/model.rs` - `ui.idle_stale_after_seconds`, default 300, plus `IDLE_STALE_CHOICES` (2/5/10/30 minutes); `src/client/shell/settings*.rs` - the "idle aging" settings section.

**Verify.** `fork_contract_state_entered_at_*`, `fork_contract_mark_seen_*`, `fork_contract_unread_result_alerts_once_*`, `fork_contract_idle_age_glyph_renders_from_wire_state_age_seconds`, `fork_contract_pane_reports_idle_age_seconds_from_the_look_clock` (a real pane, a real report, a real look, the real `render_agent_row`), `fork_contract_pane_info_reports_state_age_seconds_over_the_api`, and the settings-section test that drives real Tab keystrokes.

**Deadline must be in the future (2026-09-28).** `next_idle_age_expiry` (`src/app/actions.rs`) returns only crossings still ahead. Before, one idle pane already past the threshold pinned `idle_age_deadline` to that past instant: every main-loop pass found it due, `repaint_due_idle_age` recomputed the same instant, and the server never slept - 99.5% of a core on Joel's Mac, main thread busy in 4115 of 4116 samples. A fresh throwaway session hides it because no pane has aged yet; reproduce with a pane idle longer than `ui.idle_stale_after_seconds`. Test: `fork_contract_idle_age_deadline_never_lies_in_the_past`. Finding 0042 in `~/MYNE/Projects/tools/docs/findings/`.

**`idle_age_at` and the `AgentPanelEntry`/`PaneDetail` `aged_from` fields were deleted 2026-09-29** (`src/ui/status.rs`, `src/ui/sidebar.rs`, `src/workspace/aggregate.rs`): confirmed unreferenced outside their own definition, so there was nothing left to wire. If a future `AppState`-side render path needs a server-side idle age again, reintroduce it from `crate::workspace::pane_aged_from` and `crate::ui::idle_age_for` directly rather than re-adding a dead wrapper; do not assume its presence would mean the glyph path works - check `render_agent_row` instead, which classifies from the wire (`idle_age_seconds`), not from `AppState`.

**`nest_subagent_entries`, `entry_public_pane_id`, and `AgentPanelEntry::nested` (`src/ui/sidebar.rs`) were reviewed for deletion 2026-09-29 and kept.** The client never reads `.nested` off the wire (`ClientShellAgent` has no such field) and re-derives nesting itself from `parent_pane` tokens (F5 below), so the field looked dead. It is not fully provable dead: `nest_subagent_entries` also reorders the entries `agent_panel_entries_from` produces, and that order feeds `agent_order` on the wire, which the client's `flat_agent_pane_ids` (`src/client/shell/agent_sidebar.rs`) respects for root ordering when a filtered agent view (`agent_view_label.is_some()`) is active, before the client's own `nest()` re-groups children under parents. Whether that root-order dependency is ever client-visible in practice was not proven either way in the time available - see FORK.md F5's own "Replication hazard, the big one" for why this feature has broken silently before. Keeping it is the safe default until someone traces the filtered-view path end to end with a planted case.

**`SUBAGENT_PARENT_TOKEN`** (`src/ui.rs`) stays regardless: the client reads it directly to build nesting (F5 below).

---

## F5 - subagent nesting

**Agents-above-spaces reverted 2026-09-28.** Joel wants upstream's sidebar order back: spaces/machines on top, agents at the bottom, in both the single-endpoint sidebar and the multi-endpoint (machines) sidebar. `sidebar_section_heights`, `expanded_sidebar_sections` and `sidebar_section_divider_rect` in `src/ui/sidebar.rs` are reverted to upstream's exact code (`split_ratio` is the *workspace/spaces'* share again, section rects return `(workspace, detail)` = `(spaces, agents)` top to bottom). The footer-collision clamp (`.min(area.bottom() - 2)` on `footer_y` in `src/client/shell/sidebar.rs` and `endpoint_sidebar.rs`) existed only because spaces sat at the bottom; with spaces back on top it is dead weight and is reverted too, back to upstream's plain `workspace_area.bottom().saturating_sub(1)`. **Persisted `sidebar_section_split` note:** the field's meaning flips back (spaces' share, not agents'); an old saved ratio still lands inside the same `0.1..=0.9` clamp so it can never produce a broken or zero-height layout, just an inverted split for anyone who had manually dragged the divider under the old meaning. Joel's own `~/.config/herdr/session.json` carries `sidebar_section_split: null` (never manually resized), so this has no practical effect on his daily session; no migration was written for the general case - not worth it for a single-user cosmetic preference (YAGNI). Subagent nesting below is untouched by this revert.

**Purpose.** A coordinator's subagents belong under the coordinator, not scattered.

**How it works.**

- `src/ui.rs` - `SUBAGENT_PARENT_TOKEN = "parent_pane"`, a plain metadata token so nesting needs no wire, protocol or persistence change and a dead parent degrades to a flat row. Reported by the spawning agent: `herdr pane report-metadata <child> --source <id> --token parent_pane=<parent public pane id>`. herdr overwrites `HERDR_PANE_ID` in every pane it launches, so only the splitting parent can report the link.
- `src/client/shell/agent_sidebar.rs` - `nested_agent_pane_ids` returns `(pane_id, is_child)` and `ordered_agent_pane_ids` delegates to it, so hit map, keyboard navigation and drawn rows cannot disagree. Children keep incoming order, descendants flatten to one indent level, a cycle or missing parent stays flat, child rows draw `├─`/`└─`.
- `src/ui/sidebar.rs::nest_subagent_entries` - the same ordering on the server-side `AgentPanelEntry` list.

**Multi-endpoint nesting (more than one machine connected).** The single-endpoint path above only ever saw one endpoint's snapshot, so it was never the broken half. The federated path was: `endpoint_agents::agent_rows` built every row up front via `agent_sidebar::agent_row` with `nested` hardcoded to `false` (it also fed `AgentTokenContext.nested`, which changes which tokens a row shows, not just its indentation - a child row drops its Workspace/Tab tokens), and `aggregate_navigation::aggregate_agent_rows`, the one place that decides the cross-endpoint row order every consumer (drawn rows, the hit map, keyboard navigation) reads, did no parent grouping at all. So a subagent pane rendered as a flat sibling the moment a second machine connected, even though `herdr agent list` reported the correct `parent_pane` token on both machines. Fixed by:
  - `src/client/shell/agent_sidebar.rs::nest` - the tree walk extracted out of `nested_agent_pane_ids` into a generic `fn nest<K: Eq + Clone>(flat: Vec<K>, parent_of: impl Fn(&K) -> Option<K>) -> Vec<(K, bool)>`, so there is exactly one implementation of "children keep incoming order, descendants flatten to one indent level, a missing parent or a cycle stays flat" for both paths to share, not two copies to drift.
  - `src/client/shell/aggregate_navigation.rs::nest_endpoint_rows` - calls `nest` on `aggregate_agent_rows`'s already filtered/sorted output, keyed by row index so a row's `parent_pane` token only matches another row from the *same* endpoint - pane ids are unique per endpoint, not across all of them. Runs unconditionally at the end of `aggregate_agent_rows`, after whichever branch (a custom agent view, priority sort, or the plain per-endpoint order) produced the rows, the same way the single-endpoint path always nests after `flat_agent_pane_ids` regardless of sort mode. `AggregateAgentRow` grew a `nested: bool` field to carry the result.
  - `src/client/shell/agent_sidebar.rs::agent_row` and `src/client/shell/endpoint_agents.rs::agent_rows` - `agent_row` now takes `nested: bool` instead of hardcoding it, and the federated `agent_rows` computes the aggregate order (and its `nested` flags) *before* rendering any row content, then calls `agent_row` once per row in that order - it cannot build content first and reorder after the way the old two-phase hashmap lookup did, because `nested` changes what a row's tokens show.

**Verify.** `fork_contract_subagent_panes_render_indented_under_their_parent` asserts the single-endpoint drawn rows; `fork_contract_subagent_panes_nest_under_their_parent_with_two_endpoints` does the same with a second (SSH) endpoint connected, using an unrelated agent on the second endpoint that reuses the first endpoint's parent pane id to prove the parent lookup is scoped per endpoint, and also asserts `ClientShellState::online_agent_order_for_test` (a `#[cfg(test)]`-only accessor added for this, since `aggregate_navigation` is private outside `client::shell`) agrees with the drawn order. `fork_contract_sidebar_renders_spaces_header_above_agents_header` asserts the composed frame shows the spaces header above the agents header (renamed and flipped 2026-09-28 from the old agents-above-spaces assertion); the matching footer-clamp test was deleted since the clamp no longer exists.

**Observed.** 2026-09-28: Joel's own client, local plus the saved SSH machine `ssh-joel`, drew every subagent flat; `ssh-joel`'s `herdr agent list` did carry `parent_pane` tokens. After installing `860e418d` and reattaching (client started 18:53:57), Joel confirmed the children render nested under their parent. Diagnosis and proof: finding 0040, `2026-09-28-herdr-nesting-flat-with-two-machines.md` in `~/MYNE/Projects/tools/docs/findings/`.

**Replication hazard, the big one.** This feature was written twice, then broken a third way. v0.9.0 moved agent-row *rendering* into the client shell and kept only the half that computes the hierarchy, so panes rendered flat with nothing failing. Then the federated (multi-endpoint) sidebar path turned out to be a *third* implementation that had never grown nesting at all. After any upstream merge, check all three: the single-endpoint entry data, the single-endpoint row rendering, and the federated path's `aggregate_agent_rows`/`agent_row` wiring. The contract tests now cover all three, which is why none of them may ever move into an upstream-owned file.

---

## F6 - moved pane's old id survives a live handoff

**Purpose.** `pane.move` across workspaces gives a pane a new public id and
records `old -> new` in `App::state.public_pane_id_aliases`, so an agent
still reporting to its baked-in `HERDR_PANE_ID` keeps resolving. Before this
fix, a live handoff after such a move dropped the alias map: the old id came
back `pane_not_found` and the agent's every subsequent report was silently
unroutable. Observed live in a throwaway session with herdr 0.9.1: before
handoff `env=w1:p2 resolves="pane_id":"w2:p2"`, after handoff `env=w1:p2
resolves="code":"pane_not_found"`. Diagnosed and left deferred in finding
`2026-09-28-moved-pane-alias-lost-on-live-handoff.md` (0038) in
`~/MYNE/Projects/tools/docs/findings/`.

**How it works.**

- `src/server/handoff.rs::HandoffManifest` - `#[serde(default)] public_pane_id_aliases: HashMap<String, String>`, old public id -> the pane's current public id at export time, mirroring the `api_window_title` field right above it for old-manifest compatibility.
- `src/app/fork_pane_aliases.rs` (new fork-owned file) - `App::export_public_pane_id_aliases` (state's `PaneId`-keyed map -> public-id-keyed map, dropping dead aliases) and `App::import_public_pane_id_aliases` (public-id-keyed map -> state's `PaneId`-keyed map, skipping an alias whose `old` id already resolves on its own so a stale alias never shadows a real one). Public ids are the wire format because handoff import can renumber raw `PaneId`s; a stringly-keyed map survives that renumbering the same way `PaneId` itself cannot.
- `src/server/headless/lifecycle.rs` - one line after `manifest_for(...)`: `manifest.public_pane_id_aliases = self.app.export_public_pane_id_aliases();`.
- `src/server/headless/bootstrap.rs` - one line after `App::new_from_handoff(...)`: `app.import_public_pane_id_aliases(&received.manifest.public_pane_id_aliases);`.

**Verify.** `fork_contract_moved_pane_old_id_resolves_after_live_handoff` (`tests/fork_contract.rs`) drives a real cross-workspace move then a real live handoff and requires the old id still resolves. `fork_contract_a_manifest_written_before_public_pane_id_aliases_still_loads` (`src/fork_contract_tests.rs`) requires a manifest missing the field still deserialises, for a handoff between two herdr builds that straddle this change.

**Replication hazard.** Upstream owns `handoff.rs`, `lifecycle.rs`, and `bootstrap.rs`; after any merge, re-check that all three hook lines above still exist verbatim, since a conflict resolution that regenerates `manifest_for`'s call site or `new_from_handoff`'s binding can silently drop them without a compile error (`manifest.public_pane_id_aliases` defaults to empty, `app.import_public_pane_id_aliases` not being called just means the map stays empty - both compile fine and only `fork_contract_moved_pane_old_id_resolves_after_live_handoff` catches it).

---

## F7 - accept moved off the main loop (JSB-17)

**Purpose.** The headless server main loop burned CPU and answered client input late. `docs/next/known-issues/2026-09-28-main-loop-cpu-spin.md` diagnosed the first half (a non-blocking `accept()` called on every pass) and half of the second (F4's idle-age repaint deadline, ruled out below). This closes JSB-17.

**What was actually happening, measured 2026-09-28 with `HERDR_RENDER_PROF=1` on a throwaway session (`.agents/skills/herdr-throwaway-repro/SKILL.md`), never Joel's own session.** The known-issues doc's own "idle server spins at max speed" framing does not hold on this build: a truly idle server (no panes producing output, no API traffic) already woke only ~5-6 times/second, capped correctly by `CLIENT_ACCEPT_POLL_INTERVAL` (250ms). The real cost showed up under load that looks nothing like raw byte volume: six panes each writing a few bytes every 200ms (an agent spinner's shape, not a stress test) drove the main loop to ~73-77 passes/second. `render_prof` counters (`loop.wake.*`, added in this fix) broke that down: `render_notify` wakes tracked real PTY output 1:1 (correct), but `ServerEvent::ClientWriterDrained` - sent once per render frame handed to the client-writer thread purely to release backpressure - fired on *another* ~14-16 passes/second that did no new work at all. Every one of those ~73-77 passes still called `accept_client_connections()` unconditionally, so ~73-77 real `accept()` syscalls/second returned `EWOULDBLOCK` for nothing. On a quiet Mac each such syscall costs low single-digit microseconds and the effect is invisible in `ps` CPU time; the known-issues doc's own `strace` capture on Joel's real (CPU-saturated, load 6-8 on 8 cores) Linux box measured 300-800us per syscall under contention, which is where this became visible as burned CPU and late input.

**F4 idle-age is ruled out, not fixed here.** The known-issues doc named `repaint_due_idle_age`/`sync_idle_age_deadline` (`src/app/runtime.rs`) as a second suspect. Measurement did not support it: `next_idle_age_expiry` only returns a near-term deadline when a pane is actually close to crossing the stale/parked threshold (minutes, from `ui.idle_stale_after_seconds`), not on every pass, and the idle-age counters never dominated a profiler window in either the idle or the busy-render capture. If a future capture shows otherwise, treat it as a new finding, not a re-opening of this one.

**The fix, in preference order from the task.** Accept moved off the main loop entirely, mirroring the Windows path (`spawn_windows_client_accept_thread`, unaffected by this change) rather than throttling readlinks or patching a spurious wake source, because the wake sources above are legitimate (they still fire after this fix) and the waste was specifically the accept4 call riding along on all of them for free.

- `src/server/client_accept.rs::spawn_unix_client_accept_thread` - a dedicated thread that blocks in `poll(2)` (`wait_for_listener_readable`, using the already-a-dependency `libc` crate, not a new one) on the listener's raw fd with a 250ms timeout (to recheck `should_quit` on the same cadence the old poll interval offered), and only calls `accept_pending_client_connections` / `reject_pending_client_connections` - both unchanged - when the fd actually reports readable. The listener stays non-blocking (`ListenerNonblockingMode::Accept`) so those two functions keep their exact `WouldBlock`-terminated batch-drain behavior; only *when* they run changed, not what they do.
- `HeadlessServer::accept_client_connections` (both the unix polling variant and the windows no-op) is deleted outright, along with its call in the main loop's "4. Accept new client connections" step. Windows already accepted off the main loop; unix now does too, so there is nothing left for the main loop to do here on either platform.
- **Handoff/reject semantics, preserved exactly.** The old code read `self.handoff_in_progress: bool` (main-thread-only) inside `accept_client_connections` to decide accept vs. reject; the accept thread cannot read that field, so a new `handoff_reject_new_clients: Arc<AtomicBool>` field mirrors it, written at the same three call sites `handoff_in_progress` already was (`src/server/headless/lifecycle.rs`: entering handoff, the early `bind_listener` failure, and `rollback_handoff_before_commit`). The old code additionally did one *synchronous* `reject_pending_client_connections` call at the instant handoff began, to flush anything already queued before the next main-loop pass got to it; that call is deleted as redundant, since the accept thread now polls independently of the main loop's pace and will reject on its own next wake (within the same 250ms bound) with no dependency on the main loop reaching anything.
- `restore_public_sockets_after_failed_handoff` (the rare path where a handoff attempt fails and the old server must resume public service) used to store the freshly bound listener back into `self.client_listener` for the main loop to keep polling. There is no more `client_listener` field to store it in; it spawns a fresh `spawn_unix_client_accept_thread` for the new listener instead. The old thread (if any) exits on its own the next time its now-invalid fd errors out of `poll(2)` - the same "dies when its fd goes bad" pattern already used elsewhere for background IO threads, no explicit stop signal needed.
- `next_client_id: u64` moved from a `HeadlessServer` field to a local inside the accept thread (mirroring how `spawn_windows_client_accept_thread` already owned its own counter); nothing outside the thread ever read it.

**Measured before/after, same throwaway session, same six-panes-at-200ms load, `HERDR_RENDER_PROF=1`:** `loop.tick` ~73-77/s -> ~25/s; `accept.attempt` (new counter, fires on every real call to `accept_pending_client_connections` regardless of caller) ~82-125/s -> 0 (never printed - `render_prof::counter` skips zero values). `ps -o time=` CPU-seconds over a 60s window on this quiet, uncontended Mac showed no measurable difference (~0.4% of a core both before and after) - expected, since the syscalls this removes are cheap when uncontended; the payoff is in the syscall *count*, which is what turns into real CPU under the contention the known-issues doc measured on Joel's box, not in an idle Mac's `ps` output. See `docs/next/known-issues/2026-09-28-main-loop-cpu-spin.md` for the corrected baseline this entry supersedes.

**Confirmed under real contention on `ssh-joel`** (load 6-8 on 8 cores, the box the known-issues doc's original capture came from), same throwaway-session method, `c417b6da` vs this branch's `ac96d43c`, both built there: `strace -qq -c -p <main thread>` for 5s went from `accept4` 237 calls/errors=237 (14.7% of traced syscall time) to **zero `accept4` calls at all** - not reduced, gone from the main thread's syscall profile, because it now runs on the dedicated accept thread instead. `ps -o time=` CPU-seconds over the same 30s window: ~7s (23% of a core) before, ~4s (13% of a core) after. `futex` stayed the dominant cost on both sides (this fix does not touch it - see the F4 ruled-out note above), so this is not a full fix for the box's overall CPU picture, only for the accept-spin half of it named in the known-issues doc's title.

(Throwaway binaries and session artifacts from the `ssh-joel` measurement were left at `/root/herdr-baseline`, `/root/herdr-fixed` and `/root/jsb17-remote/` - harmless, not installed, no process left running - because this session's `rm` guard blocks absolute-path deletes on a remote host the same as a local one; delete them by hand or leave them as reference.)

**Verify.** `fork_contract_busy_render_loop_does_not_drive_per_pass_accept_calls` (`tests/fork_contract.rs`) drives a real spawned server with one real attached client and one real pane in a busy write loop, then asserts from the real `herdr-server.log` that `loop.tick` was clearly elevated (proving the busy-render scenario actually happened) while `accept.attempt` stayed near zero (proving accept did not ride along on those passes). Reverting just this fix (keeping the counter) reproduces `loop.tick=83 accept.attempt=82` and fails the assertion; this is the exact RED observed while developing the fix, kept here as the regression signature to look for if this is ever undone.

**Replication hazard.** This fix touches upstream-owned `src/server/headless.rs`, `src/server/client_accept.rs` and `src/server/headless/lifecycle.rs`. On the next upstream merge: **check whether upstream fixed this differently first** - `accept_client_connections`'s unix/windows split and the main-loop control poll are exactly the kind of thing upstream might solve on their own (they already solved accept for Windows). If upstream ships its own accept fix, prefer it and drop this patch rather than carrying two solutions to the same problem; if not, re-apply this same shape (dedicated poll-gated accept thread, `handoff_reject_new_clients` atomic mirroring `handoff_in_progress`) after resolving whatever the merge conflict looks like. Keep `SERVER_CONTROL_POLL_INTERVAL` or replace it with a real wake signal: after `v0.9.5`, `server.stop` sets a shared flag and an idle loop without either mechanism waits indefinitely. If `accept_client_connections` or `next_client_id` come back from a conflict resolution that took upstream's side wholesale, that is the sign this patch was silently dropped rather than merged - `fork_contract_busy_render_loop_does_not_drive_per_pass_accept_calls` catches it under load, while `unavailable_restored_pane_keeps_saved_cwd_in_server` catches a dropped control wake because server shutdown misses its 10-second bound.

---

## F8 - predictive local echo (mosh-style)

**Purpose.** On a slow or lossy remote endpoint, every typed character waits a full round trip before it shows up. Mosh solved this for SSH shells by guessing the next screen state locally and drawing it before the server confirms. F8 brings the same idea to a herdr pane on a remote endpoint: the client draws a guessed character dim at the cursor, then either the server's real frame confirms it (drawing becomes solid - in practice the overlay just stops, since real content already matches) or the guess is dropped. Approved by Joel 2026-09-29 from a live demo; the product decisions below are locked, not open to reinterpretation on the next port.

**Rules (do not relax these without a new demo and Joel's sign-off).**

- Only panes on a REMOTE endpoint ever predict. `ClientShellState::active_endpoint_id` is always the endpoint the currently composed snapshot/pane surface belongs to, so `!active_endpoint_id.is_local()` is sufficient gating - a pane on the local endpoint is never even considered.
- Only a printable, single-width character (checked via `unicode_width::UnicodeWidthChar`, wide/combining chars are refused and clear the pane) or a Backspace popping the last pending guess are ever guessed. Everything else - Enter, Tab, arrows, any ctrl/alt/super/hyper/meta chord, Paste, Mouse - clears every pending guess for the pane.
- **Password safety, the non-negotiable part.** Each pane carries a `PredictionEpoch` (`Unconfirmed` | `Confirmed`), default `Unconfirmed`. Guesses are always tracked while `Unconfirmed`, but the drawing step (`overlay_predictive_echo`) skips a pane entirely unless its epoch is `Confirmed`. The epoch only becomes `Confirmed` when a real server frame is observed to show a guessed character at its predicted cell; it resets to `Unconfirmed` the instant a pane's guesses are cleared for any reason (Enter, a chord, a content mismatch, or the 250ms timeout below). So the character right after Enter - which might be a password prompt with no echo - is guaranteed to have started this keystroke from a state that draws nothing, and stays that way until the server itself proves it is safe to draw again.
- A guess is only ever attempted when the real cursor sits at the end of text on its row (every cell from the cursor to the pane's right edge blank) with room left before the pane's width; continuing a run only checks the bound, not blankness again, since the run's own guessed chars occupy what would otherwise still be blank.
- Confirmation and mismatch are both **plain content comparison against the pane's real surface**, resolved strictly from the front of each pane's guess list (a later guess cannot be known-good while an earlier one on the same row is still unresolved-blank): the front cell matching the guessed character confirms and drops it (and flips the epoch to `Confirmed` if it was not already); the front cell holding different non-blank content is a mismatch and drops every guess for the pane. An unconfirmed guess older than `PREDICTIVE_ECHO_TIMEOUT` (250ms, `src/client/shell/predict.rs`) is also dropped, on the same tick that runs at the top of every `compose()`. No wire or protocol change of any kind backs this - it is exactly as fallible as that description implies, which is why the constant carries a `ponytail:` comment naming the real fix (a per-key server input ack) this is a placeholder for.

**How it works, by file.**

- `src/client/shell/predict.rs` (new, fork-owned) - every type (`PredictionEpoch`, `PredictedGuess`, `PanePrediction`) and every piece of logic, as `impl ClientShellState` methods: `record_pane_prediction` (the single event-shaped choke point), `record_predicted_key`/`record_predicted_text`/`clear_predictions`/`guess_char`/`guess_backspace`/`next_guess_position` (recording), `reconcile_predictions`/`reconcile_pane` (confirm/mismatch), `tick_predictive_echo`/`next_predictive_echo_expiry` (timeout), `overlay_predictive_echo` (the only piece that touches the composed frame, and the only piece that is read-only over prediction state - everything else runs earlier, in `compose()`'s existing mutating prep phase, so render stays pure).
- `src/client/shell/state.rs` - `pane_predictions: HashMap<String, predict::PanePrediction>` field on `ClientShellState`, plus `next_predictive_echo_expiry()` folded into `timer_delay()`'s deadline chain so the client wakes to prune a stale guess near the 250ms mark even with no other input. No cleanup-on-snapshot-update `retain()` line was added the way the other per-pane maps (`pane_scroll_*`) have one: `reconcile_predictions`/mismatch handling already drops a pane's entry the moment its surface disagrees, and a pane that vanishes from the snapshot simply stops receiving events, so a stale entry is harmless dead weight bounded by "however many panes are open", not workspace-wide.
- `src/client/shell/input.rs` - `push_pane_key` and `push_focused_pane_event` (both now `&mut self`) each call `self.record_pane_prediction(pane_id, &event)` once, before forwarding the event unchanged. This is the ONLY choke point for every key and text-commit headed to a pane; a popup target is skipped (predictions are keyed by pane id, popups have no entry in `snapshot.panes` so `predictive_echo_eligible` already refuses them, but the explicit `ClientInputTarget::Pane` match in `push_pane_key` skips the lookup entirely for a popup).
- `src/client/shell/composition.rs` - `compose()` calls `self.reconcile_predictions()` and `self.tick_predictive_echo(now)` right after setting `last_composed_at` (the mutating prep phase), and `self.overlay_predictive_echo(&mut frame, layout.pane_surface)` right after `blit_pane_surface` copies the pane surface into the composed screen frame - the overlay reuses `blit_pane_surface`'s own `area` offset, since guess coordinates are stored in the same local surface coordinate system `blit_pane_surface` already translates.
- `src/config/model.rs` / `src/client/shell/config.rs` - `ui.predictive_echo: bool`, default `true`, threaded through `ClientShellConfig::from_config` the same way every other `[ui]` toggle is. Documented in `docs/next/website/src/data/config-reference.json`.

**Cursor.** `overlay_predictive_echo` moves the composed frame's cursor to the cell after the guessed run, but only when the real cursor sits where that run started (so it is this pane's cursor) and the next cell is inside the frame. Test: `guessed_run_moves_the_cursor_past_the_last_guess`.

**A confirmed epoch belongs to a spot.** `PanePrediction::resume_at` is the cell right after the last guess the server confirmed; a new run starting anywhere else resets the epoch to `Unconfirmed`. Without it, text echoed as type-ahead during a command confirmed the epoch, and the password prompt that followed drew typed characters (no Enter in between). Backspace over confirmed text steps `resume_at` left with the server's cursor. Test: `confirmed_epoch_does_not_carry_to_a_new_prompt_position`.

**Three wiring points the first cut missed, each invisible to tests that call `compose()` themselves (found 2026-09-29, live median stayed 50-54 ms with the feature on):**
1. The client loop (`src/client/mod.rs`) composes after input only when `outcome.repaint` is set; `record_pane_prediction` returns whether what is drawn changed and `input.rs` ORs it into `outcome.repaint`. Tests: `typing_a_drawn_guess_requests_a_repaint`, `typing_an_undrawn_guess_does_not_request_a_repaint`.
2. Echoes arrive as surface patches presented straight to the terminal without `compose()`, so confirmation also runs in `apply_pane_surface_patch` (`surface_patch.rs`, via `finish_patch_predictions`), and while any guess was or is drawn the patch returns `Applied(None)` to force a full compose. Tests: `server_patch_confirms_the_epoch_without_a_compose`, `patch_while_a_guess_is_drawn_falls_back_to_a_full_compose`.
3. The client timer path (`ClientLoopEvent::Timer` in `src/client/mod.rs`) calls `tick_predictive_echo` next to the other ticks, so a timed-out guess is erased without waiting for another frame. No test: the timer loop has none; covered by the live check.

**Live check, 2026-09-29, federated client with an isolated `XDG_STATE_HOME` whose saved machine `ssh-joel` points at a throwaway remote session (never `default`), scripts `/var/tmp/repro-alias/fed.py` and `pw.py`:** remote shell pane median 50 ms before, 15 ms after; pi's editor on the server 59 ms before, 16 ms after (local pane: 10 ms). A `read -s` password prompt and a password prompt shown after echoed type-ahead: no typed character ever on screen (the same detector on a visible `read -p` reports the leak, so it can fail). Note `herdr --remote <host>` treats the single server as the local endpoint, so it never predicts; measure through a saved machine.

**Verify.** `client::shell::tests::predict::*` (`src/client/shell/tests/predict.rs`), thirteen tests, including `local_endpoint_pane_never_predicts` (#4 in the spec), `printable_key_in_confirmed_remote_pane_draws_dim_before_any_frame` (#1), `server_frame_confirming_guess_drops_it_and_stops_drawing_dim` (#2), `password_prompt_after_enter_never_draws_and_pauses` (#3), `real_input_dispatch_reaches_predictive_echo` (wiring, not in the numbered spec list but see the hazard below), `enter_and_arrow_clear_pending_guesses` (#5), `unconfirmed_guess_older_than_250ms_is_dropped` (#6). Every one of the six spec behaviours, plus the wiring test, was confirmed RED by temporarily reverting the exact mechanism it depends on (documented in the implementation plan, `.local/prd/2026-09-29-predictive-echo.md`, gitignored) before being confirmed GREEN again - not merely observed to pass once.

**Replication hazard.** This feature touches five upstream-owned files with minimal hunks: `input.rs` (`push_pane_key`/`push_focused_pane_event` signature change plus one `outcome.repaint |=` call each), `composition.rs` (two one-line calls inside `compose()`), `state.rs` (one field, one initializer, one line folded into `timer_delay()`), `surface_patch.rs` (`drawn_before` at the top of `apply_pane_surface_patch`, `finish_patch_predictions` at the end), `src/client/mod.rs` (one `tick_predictive_echo` in the timer tick chain). `src/client/shell/predict.rs` and `src/client/shell/tests/predict.rs` are new, fork-owned files immune to upstream conflicts by construction. The real hazard is a merge conflict resolution in one of the three touched files silently dropping its hook line: the code would still compile (predict.rs's methods would just go unused, at most a dead-code warning), and every test that calls `record_pane_prediction` or seeds `pane_predictions` directly would still pass, because they bypass the dropped wiring entirely. Only `real_input_dispatch_reaches_predictive_echo` (drives the real `handle_raw_events` -> `handle_key` -> `push_pane_key` path) would catch a dropped `input.rs` hook; nothing in this file's own tests would catch a dropped `composition.rs` or `timer_delay` hook (a manual live check, per the LIVE CHECK section of the task this shipped under, is the only thing that would surface those). After any upstream merge that touches `input.rs`, `composition.rs`, or `state.rs::timer_delay`, re-check these three hunks by hand, not just by running the suite. Also note: `cargo nextest run fork_contract` (the file's own "run this first" recipe) does **not** cover this feature - its tests are named `client::shell::tests::predict::*`, not `fork_contract_*`, because the feature's own new files make it immune to the specific merge-conflict class that convention protects against; use `cargo nextest run fork_contract client::shell` (as this feature's own verification did) to also cover it.

---

## F9 - a parent with a working subagent is not done (JSB-86)

**Purpose.** A coordinator that finishes its own turn while a subagent it spawned still runs showed its tab and space as `done`, because upstream ranks an unread result (`Idle` + unseen, priority 3) above `Working` (2). The work was not done, so the tab must say `working`.

**How it works.** `has_working_subagent` (`src/workspace/aggregate.rs`) takes `(pane id, parent_pane token, working)` per pane and marks every ancestor of a working pane, walking F5's `parent_pane` links with a bounded loop so a cycle cannot hang. A marked pane that is `Idle` (seen or unseen) counts as `Working` in the aggregate; `Blocked` still wins. Two callers, because status is aggregated twice:

- Server: `Workspace::aggregate_panes` backs both `aggregate_state` (space) and `tab_aggregate_state` (tab); `tab_info` (`src/app/creation.rs`) now calls `tab_aggregate_state` instead of its own copy of the max-by-priority loop. Feeds the API (`herdr tab list`, `workspace list`) and the client snapshot.
- Client: `project_aggregate_status` (`src/client/shell/endpoint_agent_state.rs`) re-projects tab and space status from the agent list after the client's own seen/unseen projection, so it applies the same rule or the tab bar would say `done` again.

Only linked panes change: two unrelated panes, one done and one working, still show `done`. Only the aggregate changes: the parent's own agent row keeps its real state. A parent in another tab than its subagent is not promoted at tab level (the space still is); `pi-interactive-subagents` splits in the same tab.

**Verify.** `fork_contract_working_subagent_keeps_tab_and_space_working` (server) and `fork_contract_client_projection_keeps_tab_working_while_subagent_runs` (client, includes the unlinked and blocked cases). Live: on an isolated server, `pane report-agent` both panes working, focus another space, report the parent idle, `pane report-metadata <child> --source pi.subagents --token parent_pane=<parent>`; `herdr tab list` says `working`, and `done` once the child reports idle. The pre-fix binary says `done` with the link.

**Replication hazard.** `tab_info` and `project_aggregate_status` are upstream-owned. A merge that restores upstream's inline loop in `tab_info` or upstream's `project_aggregate_status` body compiles cleanly and drops the rule for that half only; each half has its own fork test so the red one names it.

## F10 - a workspace says who or what it waits for (JSB-238)

**Purpose.** An idle workspace did not say whether it waits on Joel, on somebody else or on a date, so he reopened each one to find out.

**How it works.** A wait is four workspace metadata tokens, sent through upstream's `workspace.report_metadata`, so there is no protocol change:

| Token | Value |
|---|---|
| `waiting` | `me`, `other` or `date` |
| `waiting_for` | the person, or the date |
| `waiting_why` | the short reason |
| `waiting_by` | `manual` or `agent`, always stamped by the server from the source |

- `src/workspace_wait.rs` (fork-owned) holds the rules. A report from source `user:menu` is manual, and any other source is then refused with `wait_set_by_user` until the user clears it. A new kind replaces the whole wait. Clearing `waiting` clears all four.
- The session file keeps only these tokens (`WorkspaceSnapshot::wait_tokens`). Every other metadata token stays runtime-only, and so does a wait reported with a TTL.
- `src/client/shell/workspace_wait.rs` (fork-owned) lays them out: `me` moves to a "waiting on you" group on top, across machines; the other two stay in place with their reason underneath. A working agent hides the wait without deleting it, and a blocked agent hides a wait on anyone but the user.
- The group changes only what is drawn. Workspace shortcuts, next/previous and drag order still follow the server's order, and a worktree parent with children stays in the list as well as in the group.
- An agent sets one with `herdr workspace report-metadata "$HERDR_WORKSPACE_ID" --source pi:wait --token waiting=other --token waiting_for=Saul --token waiting_why="the exact error"` and clears it with `--clear-token waiting`.

Not covered: the phone layout shows no wait, and the right-click menu opens only on the active machine's rows, as upstream has it.

**Verify.** `fork_contract_waiting_*`, `fork_contract_workspace_menu_sets_and_clears_a_wait`, `fork_contract_manual_wait_wins_over_agents`, `fork_contract_waits_survive_a_restart`.

**Replication hazard.** The single-machine and multi-machine sidebars are separate upstream renderers (`sidebar.rs`, `endpoint_sidebar.rs`): each needs the group, the header row in its height list and the glyph. The scroll position counts drawn rows, so `reveal_workspace` must build the same list.

---

## Fork-local docs and rules

- Diagnosed herdr bugs live in `~/MYNE/Projects/tools/docs/findings/` (index `README.md` there), never in this repo: `2026-09-28-moved-pane-alias-lost-on-live-handoff.md` (0038, stale `HERDR_PANE_ID`, fixed by F6) and `2026-08-28-suppression-latch-drops-agent-reports.md` (0039, drop reason now observable - fixed 2026-09-28, the latch's real exit is still open). Read both before confusing the two. Finding 0039 applies to every full-lifecycle-hook-authority source, not only the now-retired jcode (F1) - see `src/detect/mod.rs::full_lifecycle_hook_authority`, which also covers `herdr:pi`. As of the 2026-09-28 fix, a dropped report's reason is visible over `agent.explain`'s `skipped_update_reason` and as one `tracing::info!` line per drop in `herdr-server.log` (`src/terminal/fork_report_drops.rs`).
- `docs/next/known-issues/2026-09-28-main-loop-cpu-spin.md` - the server main loop spun on a non-blocking `accept()` called on every pass. Fixed by F7 (JSB-17): accept moved to a dedicated poll-gated thread, mirroring the existing Windows path. F4 idle-age was ruled out, not fixed - see F7 for why. Read F7 before touching `src/server/client_accept.rs`, `src/server/headless/` or `repaint_due_idle_age` again.
- `docs/findings/2026-09-27-debug-vt-lib-burns-a-core.md` - the installed binary built with the vt lib at `Debug` burned 64% of a core and queued every keystroke behind a page integrity check. Read it before rebuilding or reinstalling `~/.local/bin/herdr`.
- `AGENTS.md` - the "installing a tool or plugin" rule and the pointer to this file.
- `.agents/skills/herdr-throwaway-repro/SKILL.md` - `-u HERDR_ENV` is required in the launch command, or the nested session refuses to start.
- Code comments in `src/ui/sidebar.rs` still point at `.local/PORT-0.9.0.md`, which is gitignored and no longer on disk. Dangling; this file carries what mattered.

---

## Build environment on this Mac

Two overrides, both required, neither optional since the 2026-09-27 port:

```bash
export PATH=/var/tmp/xcrun-shim:$PATH      # zig cannot use the CommandLineTools 26 SDK
export ZIG=/opt/homebrew/bin/zig           # upstream now requires Zig 0.16.0
```

- **The SDK shim.** zig links `aarch64-macos`; the CommandLineTools 26.x SDK dropped plain `arm64-macos` from `libSystem.tbd`, so every libc symbol comes back undefined and the build dies in `build.rs`. `SDKROOT` does not help - zig shells out to `xcrun --show-sdk-path` and ignores the variable. Recreate the shim when `/var/tmp` is cleared:

```bash
mkdir -p /var/tmp/xcrun-shim
SDK=/Library/Developer/CommandLineTools/SDKs/MacOSX15.4.sdk
cat > /var/tmp/xcrun-shim/xcrun <<EOF
#!/bin/sh
for a in "\$@"; do
  case "\$a" in
    --show-sdk-path) echo "$SDK"; exit 0;;
    --show-sdk-version) echo "15.4"; exit 0;;
  esac
done
exec /usr/bin/xcrun "\$@"
EOF
chmod +x /var/tmp/xcrun-shim/xcrun
```

- **Zig 0.16.0.** Upstream `fff6c820` extracted the libghostty-vt binding into `crates/ghostty-vt` and raised the vendored minimum from 0.15.2 to 0.16.0. The zig on `PATH` here is still 0.15.2 and `build.rs` panics with `Building Herdr requires Zig 0.16.0`; Homebrew's 0.16.0 at `/opt/homebrew/bin/zig` satisfies it through the `ZIG` env var, with no patch to `build.rs`.

`cargo fmt --check` and parts of `cargo nextest run` pass without either override, which is what makes a missing shim confusing. The maintenance Python suites need python3.12 (`tomllib`); system `python3` is 3.9.

### The binary you install must have the vt lib at ReleaseFast

`build.rs:54` defaults `LIBGHOSTTY_VT_OPTIMIZE` to `ReleaseFast`, independently of the cargo profile - a cargo `--debug` build still gets a correct vt lib. Override it to `Debug` and the binary is unusable as a daily driver: `Screen.clearCells` then calls `Page.verifyIntegrity` on every `erase line`, which walks the whole page and builds two hashmaps while holding the pane's terminal mutex. Measured on the Sep 10 build: **64% of a core sustained** and every keystroke queued behind the check. Full diagnosis in `docs/findings/2026-09-27-debug-vt-lib-burns-a-core.md`.

Check any binary on disk before installing it. No running server and no load needed:

```bash
otool -tvV ~/.local/bin/herdr \
  | awk '/^_?terminal\.Screen\.clearCells/{f=1} f&&/^[a-zA-Z_]/&&!/clearCells/{f=0} f&&/bl\t/{print $NF}' \
  | sort -u | grep -ci integrity
```

`0` is a good binary. `2` is the bug, whatever the version string says. Do not verify this with `sample` on a running server: an idle server, or the wrong PID out of several, answers `0` regardless.

---

## Replication procedure onto a newer upstream

1. `git fetch upstream && git checkout -b port/<date> master`.
2. `git merge upstream/master`. Expect the conflicts to cluster exactly where upstream adds its own integrations and agents: `src/integration/*`, `src/detect/mod.rs`, `src/cli/integration.rs`, `src/agent_resume.rs`, `src/client/shell/agent_sidebar.rs`, and the translated `integrations.mdx` tables.
3. Resolve by taking upstream's structure and re-adding our entry. Never keep our copy of a file upstream moved or rewrote. Then fix the array-size annotations the compiler flags.
4. `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
5. **`cargo nextest run fork_contract`.** This is the whole point of the file: a green run means every feature above survived, and a red one names which did not. Do not go exploring the features by hand first.
6. Full `cargo nextest run`, compared against the numbers in Ground truth. The frozen endpoint-shape fixture needs re-blessing again (see above).
7. Update Ground truth and the commit map here, in the same commit.
8. A fork feature you had to re-implement differently gets its section rewritten here and its contract test strengthened in the same commit - a test that could not catch the loss you just repaired is the next port's silent failure.
