//! Pure state machine, identity validation, and redacted picker model for Codex account switching.
use serde_json::Value;
use std::collections::HashSet;

/// Exact login + workspace pair. Never matched by email, display name, or row order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionKey {
    pub session_id: String,
    pub workspace_account_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceKind {
    Personal,
    Workspace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub account_id: String,
    pub name: Option<String>,
    pub kind: Option<WorkspaceKind>,
    pub accessible: bool,
    pub deactivated: bool,
    pub fedramp: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub session_id: String,
    pub is_active: bool,
    pub selected_workspace_account_id: Option<String>,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub workspaces: Vec<WorkspaceInfo>,
    pub last_used_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotIssue {
    Unsupported,
    NoSessions,
    SingleLoginOnly,
    AmbiguousActive,
    MissingActiveWorkspace,
    DuplicateKey,
    Malformed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnavailableReason {
    Active,
    Deactivated,
    AccessDenied,
    AccessUncertain,
    Indistinguishable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerEntry {
    pub handle: usize,
    pub key: SessionKey,
    pub login_index: usize,
    pub private_label: String,
    pub detail_label: String,
    pub is_active: bool,
    pub eligible: bool,
    pub reason: Option<UnavailableReason>,
    pub ambiguous_label: bool,
}

/// Redacted view row passed to the UI (no raw session IDs, workspace IDs, or full emails).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerRow {
    pub handle: usize,
    pub generation: u64,
    pub private_label: String,
    pub detail_label: String,
    pub is_active: bool,
    pub eligible: bool,
    pub reason: Option<UnavailableReason>,
    pub ambiguous_label: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionSnapshot {
    pub generation: u64,
    pub supports_switching: bool,
    pub active_session_id: Option<String>,
    pub sessions: Vec<SessionInfo>,
    pub entries: Vec<PickerEntry>,
    pub active: Option<SessionKey>,
    pub active_error: Option<SnapshotIssue>,
}

impl SessionSnapshot {
    pub fn can_switch(&self) -> bool {
        self.supports_switching && self.active.is_some() && self.active_error.is_none() && self.sessions.len() >= 2
    }

    pub fn redact_rows(&self) -> Vec<PickerRow> {
        self.entries
            .iter()
            .map(|e| PickerRow {
                handle: e.handle,
                generation: self.generation,
                private_label: e.private_label.clone(),
                detail_label: e.detail_label.clone(),
                is_active: e.is_active,
                eligible: e.eligible,
                reason: e.reason,
                ambiguous_label: e.ambiguous_label,
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListFailure {
    Missing,
    Unsupported,
    Failed,
    Timeout,
    Malformed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchReply {
    Ok,
    Challenge,
    Error,
    Uncertain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryIssue {
    StillSource,
    WrongAccount,
    Unverified,
    ChallengeRejected,
    RpcFailed,
    TimedOut,
    DriftChanged,
    LimitsUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreflightDeny {
    Unsupported,
    AlreadyActive,
    NoActiveSession,
    AmbiguousActive,
    TargetMissing,
    TargetUnavailable(UnavailableReason),
    DuplicateTarget,
    Indistinguishable,
    RecoveryRequired,
    Busy,
    StaleGeneration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow { source: SessionKey, target: SessionKey },
    Deny { reason: PreflightDeny },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verification {
    Confirmed { target: SessionKey },
    StillSource { source: SessionKey },
    WrongAccount { observed: SessionKey },
    Unknown(SnapshotIssue),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingOp {
    pub id: u64,
    pub generation: u64,
    pub source: SessionKey,
    pub target: SessionKey,
    pub consumed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchPhase {
    Idle,
    Loading,
    Ready,
    Confirming { op: PendingOp, source_label: String, target_label: String },
    Checking { op_id: u64, source: SessionKey, target: SessionKey },
    Switching { op_id: u64, source: SessionKey, target: SessionKey },
    Verifying { op_id: u64, source: SessionKey, target: SessionKey },
    Refreshing { target: SessionKey },
    RecoveryRequired { expected: SessionKey, observed: Option<SessionKey>, issue: RecoveryIssue },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Unsupported,
    SingleLoginOnly,
    AlreadyActive,
    Unavailable(UnavailableReason),
    DriftChanged,
    Switched,
    StillSource,
    WrongAccount,
    UnableToVerify,
    ChallengeRejected,
    LimitsUnavailable,
    ListFailed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AllowedActions {
    pub can_select: bool,
    pub can_confirm: bool,
    pub can_cancel: bool,
    pub can_recheck: bool,
    pub can_toggle_details: bool,
    pub can_close: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchEvent {
    Open,
    Close,
    ToggleDetails,
    Loaded(Result<SessionSnapshot, ListFailure>),
    Select { generation: u64, handle: usize },
    Cancel,
    Confirm { op_id: u64 },
    Precheck(Result<SessionSnapshot, ListFailure>),
    SwitchReplied(SwitchReply),
    Verified(Result<SessionSnapshot, ListFailure>),
    LimitsRefreshed(bool),
    Recheck,
    Disable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    ListSessions,
    PrecheckList { source: SessionKey, target: SessionKey },
    InvalidateLimits,
    DispatchSwitch { target: SessionKey },
    VerifyList { expected: SessionKey },
    RefreshLimits { expected: SessionKey },
    ClearDetails,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchState {
    pub open: bool,
    pub phase: SwitchPhase,
    pub snapshot: Option<SessionSnapshot>,
    pub show_details: bool,
    pub notice: Option<Notice>,
    pub limits_unavailable: bool,
    pub supported: bool,
    next_op_id: u64,
    next_gen: u64,
}

impl Default for SwitchState {
    fn default() -> Self {
        Self { open: false, phase: SwitchPhase::Idle, snapshot: None, show_details: false, notice: None, limits_unavailable: false, supported: false, next_op_id: 1, next_gen: 1 }
    }
}

impl SwitchState {
    pub fn alloc_gen(&mut self) -> u64 {
        let g = self.next_gen;
        self.next_gen = self.next_gen.saturating_add(1);
        g
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.phase, SwitchPhase::Loading | SwitchPhase::Checking { .. } | SwitchPhase::Switching { .. } | SwitchPhase::Verifying { .. } | SwitchPhase::Refreshing { .. })
    }

    pub fn needs_recovery(&self) -> bool {
        matches!(self.phase, SwitchPhase::RecoveryRequired { .. })
    }

    pub fn allowed_actions(&self) -> AllowedActions {
        match &self.phase {
            SwitchPhase::Idle => AllowedActions { can_close: true, ..Default::default() },
            SwitchPhase::Loading => AllowedActions { can_close: true, ..Default::default() },
            SwitchPhase::Ready => AllowedActions {
                can_select: self.snapshot.as_ref().is_some_and(SessionSnapshot::can_switch),
                can_toggle_details: self.snapshot.as_ref().is_some_and(|s| !s.entries.is_empty()),
                can_recheck: true,
                can_close: true,
                ..Default::default()
            },
            SwitchPhase::Confirming { op, .. } => AllowedActions { can_confirm: !op.consumed, can_cancel: true, can_toggle_details: true, can_close: true, ..Default::default() },
            SwitchPhase::Checking { .. } | SwitchPhase::Switching { .. } | SwitchPhase::Verifying { .. } | SwitchPhase::Refreshing { .. } => AllowedActions { can_close: true, ..Default::default() },
            SwitchPhase::RecoveryRequired { .. } => AllowedActions { can_recheck: true, can_close: true, ..Default::default() },
        }
    }
}

/// Mask an email or display name so personal identifiers stay abbreviated even when details are toggled.
pub fn mask_label(email: Option<&str>, display_name: Option<&str>, index: usize) -> String {
    if let Some(mail) = email.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((local, domain)) = mail.split_once('@') {
            let l = mask_piece(local);
            let d = domain.split('.').map(mask_piece).collect::<Vec<_>>().join(".");
            return format!("{l}@{d}");
        }
        return mask_piece(mail);
    }
    if let Some(name) = display_name.map(str::trim).filter(|s| !s.is_empty()) {
        return name.split_whitespace().map(mask_piece).collect::<Vec<_>>().join(" ");
    }
    format!("Account {index}")
}

fn mask_piece(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else { return String::new() };
    if chars.next().is_none() {
        format!("{first}*")
    } else {
        format!("{first}***")
    }
}

fn mask_workspace(name: Option<&str>, kind: Option<WorkspaceKind>, index: usize) -> String {
    match name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => {
            let masked = n.split_whitespace().map(mask_piece).collect::<Vec<_>>().join(" ");
            if matches!(kind, Some(WorkspaceKind::Personal)) {
                format!("{masked} (personal)")
            } else {
                masked
            }
        }
        None if matches!(kind, Some(WorkspaceKind::Personal)) => "Personal".into(),
        None => format!("Workspace {index}"),
    }
}

fn non_empty(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Parse an `accountSession/list` (or `accountSession/switch` session-list) JSON `result` payload.
pub fn parse_snapshot(result: &Value, generation: u64) -> Result<SessionSnapshot, SnapshotIssue> {
    let Some(obj) = result.as_object() else { return Err(SnapshotIssue::Malformed) };
    let supports_switching = obj.get("supportsChatgptAccountSwitching").and_then(Value::as_bool).unwrap_or(false);
    let active_session_id = match obj.get("activeSessionId") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(_) => return Err(SnapshotIssue::Malformed),
    };
    let Some(raw_sessions) = obj.get("sessions").and_then(Value::as_array) else { return Err(SnapshotIssue::Malformed) };

    let mut sessions = Vec::with_capacity(raw_sessions.len());
    let mut seen_sessions = HashSet::new();
    let mut seen_keys = HashSet::new();

    for raw in raw_sessions {
        let Some(s) = raw.as_object() else { return Err(SnapshotIssue::Malformed) };
        let Some(session_id) = non_empty(s.get("sessionId")) else { return Err(SnapshotIssue::Malformed) };
        if !seen_sessions.insert(session_id.clone()) {
            return Err(SnapshotIssue::DuplicateKey);
        }
        let Some(is_active) = s.get("isActive").and_then(Value::as_bool) else { return Err(SnapshotIssue::Malformed) };
        let last_used_at = s.get("lastUsedAt").and_then(Value::as_i64).unwrap_or(0);
        let selected_workspace_account_id = match s.get("selectedWorkspaceAccountId") {
            None | Some(Value::Null) => None,
            Some(Value::String(w)) if !w.trim().is_empty() => Some(w.trim().to_string()),
            Some(_) => return Err(SnapshotIssue::Malformed),
        };
        let display_name = non_empty(s.get("displayName"));
        let email = non_empty(s.get("email"));
        let Some(raw_ws) = s.get("workspaces").and_then(Value::as_array) else { return Err(SnapshotIssue::Malformed) };

        let mut workspaces = Vec::with_capacity(raw_ws.len());
        for w in raw_ws {
            let Some(wo) = w.as_object() else { return Err(SnapshotIssue::Malformed) };
            let Some(account_id) = non_empty(wo.get("accountId")) else { return Err(SnapshotIssue::Malformed) };
            if !seen_keys.insert((session_id.clone(), account_id.clone())) {
                return Err(SnapshotIssue::DuplicateKey);
            }
            let access = match wo.get("canAccessWithSession") {
                Some(Value::Bool(b)) => Some(*b),
                None | Some(Value::Null) => None,
                Some(_) => return Err(SnapshotIssue::Malformed),
            };
            let deactivated = wo.get("isDeactivated").and_then(Value::as_bool).unwrap_or(false);
            let fedramp = wo.get("isFedrampCompliantWorkspace").and_then(Value::as_bool).unwrap_or(false);
            let kind = match wo.get("kind").and_then(Value::as_str) {
                Some("personal") => Some(WorkspaceKind::Personal),
                Some("workspace") => Some(WorkspaceKind::Workspace),
                _ => None,
            };
            let name = non_empty(wo.get("name"));
            // Treat missing/uncertain access as unavailable.
            workspaces.push(WorkspaceInfo { account_id, name, kind, accessible: access == Some(true), deactivated, fedramp });
        }

        sessions.push(SessionInfo { session_id, is_active, selected_workspace_account_id, display_name, email, workspaces, last_used_at });
    }

    // Validate active marker consistency.
    let active_flags: Vec<&SessionInfo> = sessions.iter().filter(|s| s.is_active).collect();
    let mut active_error = None;
    let mut active = None;

    if !supports_switching {
        active_error = Some(SnapshotIssue::Unsupported);
    } else if sessions.is_empty() {
        active_error = Some(SnapshotIssue::NoSessions);
    } else if active_flags.len() > 1 {
        active_error = Some(SnapshotIssue::AmbiguousActive);
    } else {
        match (active_session_id.as_deref(), active_flags.first().copied()) {
            (Some(id), Some(flag)) if id == flag.session_id => {
                if let Some(ws_id) = flag.selected_workspace_account_id.as_deref() {
                    if flag.workspaces.iter().any(|w| w.account_id == ws_id) {
                        active = Some(SessionKey { session_id: flag.session_id.clone(), workspace_account_id: ws_id.to_string() });
                    } else {
                        active_error = Some(SnapshotIssue::MissingActiveWorkspace);
                    }
                } else {
                    active_error = Some(SnapshotIssue::MissingActiveWorkspace);
                }
            }
            (None, None) => active_error = Some(SnapshotIssue::AmbiguousActive),
            _ => active_error = Some(SnapshotIssue::AmbiguousActive),
        }
    }

    if active_error.is_none() && sessions.len() < 2 {
        active_error = Some(SnapshotIssue::SingleLoginOnly);
    }

    // Build picker entries with private numbering and masked detail labels.
    let mut entries = Vec::new();
    let mut handle = 0usize;
    for (s_idx, s) in sessions.iter().enumerate() {
        let login_index = s_idx + 1;
        let login_detail = mask_label(s.email.as_deref(), s.display_name.as_deref(), login_index);
        for (w_idx, w) in s.workspaces.iter().enumerate() {
            let key = SessionKey { session_id: s.session_id.clone(), workspace_account_id: w.account_id.clone() };
            let is_active = active.as_ref().is_some_and(|a| a == &key);
            let reason = if is_active {
                Some(UnavailableReason::Active)
            } else if w.deactivated {
                Some(UnavailableReason::Deactivated)
            } else if !w.accessible {
                let raw_access = raw_sessions[s_idx]["workspaces"][w_idx].get("canAccessWithSession");
                if matches!(raw_access, Some(Value::Bool(false))) {
                    Some(UnavailableReason::AccessDenied)
                } else {
                    Some(UnavailableReason::AccessUncertain)
                }
            } else {
                None
            };
            let ws_detail = mask_workspace(w.name.as_deref(), w.kind, w_idx + 1);
            let private_label = if s.workspaces.len() > 1 { format!("Account {login_index}.{}", w_idx + 1) } else { format!("Account {login_index}") };
            entries.push(PickerEntry {
                handle,
                key,
                login_index,
                private_label,
                detail_label: format!("{login_detail} — {ws_detail}"),
                is_active,
                eligible: reason.is_none(),
                reason,
                ambiguous_label: false,
            });
            handle += 1;
        }
    }

    // Block indistinguishable eligible targets until they can be told apart.
    let labels: Vec<String> = entries.iter().map(|e| e.detail_label.clone()).collect();
    for entry in &mut entries {
        if entry.eligible && labels.iter().filter(|l| **l == entry.detail_label).count() > 1 {
            entry.eligible = false;
            entry.ambiguous_label = true;
            entry.reason = Some(UnavailableReason::Indistinguishable);
        }
    }

    Ok(SessionSnapshot { generation, supports_switching, active_session_id, sessions, entries, active, active_error })
}

/// Pure preflight check before confirmation and immediately before dispatch.
pub fn preflight(snapshot: &SessionSnapshot, target: &SessionKey) -> Decision {
    if !snapshot.supports_switching {
        return Decision::Deny { reason: PreflightDeny::Unsupported };
    }
    match snapshot.active_error {
        Some(SnapshotIssue::Unsupported) => return Decision::Deny { reason: PreflightDeny::Unsupported },
        Some(SnapshotIssue::SingleLoginOnly) => return Decision::Deny { reason: PreflightDeny::Unsupported },
        Some(SnapshotIssue::NoSessions) | Some(SnapshotIssue::MissingActiveWorkspace) => return Decision::Deny { reason: PreflightDeny::NoActiveSession },
        Some(SnapshotIssue::AmbiguousActive) | Some(SnapshotIssue::Malformed) => return Decision::Deny { reason: PreflightDeny::AmbiguousActive },
        Some(SnapshotIssue::DuplicateKey) => return Decision::Deny { reason: PreflightDeny::DuplicateTarget },
        None => {}
    }
    let Some(source) = snapshot.active.clone() else {
        return Decision::Deny { reason: PreflightDeny::NoActiveSession };
    };
    if &source == target {
        return Decision::Deny { reason: PreflightDeny::AlreadyActive };
    }
    let matches: Vec<&PickerEntry> = snapshot.entries.iter().filter(|e| &e.key == target).collect();
    match matches.as_slice() {
        [] => Decision::Deny { reason: PreflightDeny::TargetMissing },
        [entry] if entry.ambiguous_label => Decision::Deny { reason: PreflightDeny::Indistinguishable },
        [entry] if !entry.eligible => Decision::Deny { reason: PreflightDeny::TargetUnavailable(entry.reason.unwrap_or(UnavailableReason::AccessUncertain)) },
        [_] => Decision::Allow { source, target: target.clone() },
        _ => Decision::Deny { reason: PreflightDeny::DuplicateTarget },
    }
}

/// Verify a fresh snapshot against the expected destination pair.
pub fn verify(snapshot: &SessionSnapshot, expected: &SessionKey) -> Verification {
    if let Some(issue) = snapshot.active_error {
        // SingleLoginOnly can still carry a valid active key, other errors cannot.
        if issue != SnapshotIssue::SingleLoginOnly {
            return Verification::Unknown(issue);
        }
    }
    let Some(observed) = snapshot.active.clone() else {
        return Verification::Unknown(SnapshotIssue::AmbiguousActive);
    };
    if &observed == expected {
        Verification::Confirmed { target: observed }
    } else {
        Verification::WrongAccount { observed }
    }
}

/// Pure reducer implementing the SwitchCoordinator state machine.
/// Guarantees one consumed operation ID emits at most one `Effect::DispatchSwitch`.
pub fn reduce(state: &mut SwitchState, event: SwitchEvent) -> Vec<Effect> {
    let mut effects = vec![];
    match event {
        SwitchEvent::Disable => {
            state.open = false;
            state.supported = false;
            state.snapshot = None;
            state.show_details = false;
            state.notice = None;
            state.limits_unavailable = false;
            if !matches!(state.phase, SwitchPhase::Switching { .. } | SwitchPhase::Verifying { .. }) {
                state.phase = SwitchPhase::Idle;
            }
            effects.push(Effect::ClearDetails);
        }
        SwitchEvent::Open => {
            state.open = true;
            state.show_details = false;
            if state.needs_recovery() || matches!(state.phase, SwitchPhase::Switching { .. } | SwitchPhase::Verifying { .. } | SwitchPhase::Refreshing { .. }) {
                return effects;
            }
            if state.phase == SwitchPhase::Idle {
                state.phase = SwitchPhase::Loading;
                state.notice = None;
                effects.push(Effect::ListSessions);
            }
        }
        SwitchEvent::Close => {
            state.open = false;
            state.show_details = false;
            effects.push(Effect::ClearDetails);
            // Before dispatch, closing cancels pending approval. After dispatch, verification continues.
            if matches!(state.phase, SwitchPhase::Confirming { .. }) {
                state.phase = SwitchPhase::Ready;
            } else if matches!(state.phase, SwitchPhase::Loading) {
                state.phase = SwitchPhase::Idle;
            }
        }
        SwitchEvent::ToggleDetails => {
            if state.allowed_actions().can_toggle_details {
                state.show_details = !state.show_details;
            }
        }
        SwitchEvent::Loaded(res) => match res {
            Ok(snap) => {
                state.supported = snap.supports_switching && snap.sessions.len() >= 2 && snap.active_error.is_none();
                state.notice = match snap.active_error {
                    Some(SnapshotIssue::Unsupported) => Some(Notice::Unsupported),
                    Some(SnapshotIssue::SingleLoginOnly) => Some(Notice::SingleLoginOnly),
                    Some(SnapshotIssue::AmbiguousActive | SnapshotIssue::MissingActiveWorkspace | SnapshotIssue::DuplicateKey | SnapshotIssue::Malformed) => Some(Notice::UnableToVerify),
                    Some(SnapshotIssue::NoSessions) | None => None,
                };
                state.snapshot = Some(snap);
                if matches!(state.phase, SwitchPhase::Loading | SwitchPhase::Idle | SwitchPhase::Ready) {
                    state.phase = SwitchPhase::Ready;
                }
            }
            Err(ListFailure::Unsupported) => {
                state.supported = false;
                state.snapshot = None;
                state.notice = Some(Notice::Unsupported);
                if !matches!(state.phase, SwitchPhase::Switching { .. } | SwitchPhase::Verifying { .. }) {
                    state.phase = SwitchPhase::Ready;
                }
            }
            Err(_) => {
                state.supported = false;
                state.notice = Some(Notice::ListFailed);
                if !matches!(state.phase, SwitchPhase::Switching { .. } | SwitchPhase::Verifying { .. }) {
                    state.phase = SwitchPhase::Ready;
                }
            }
        },
        SwitchEvent::Select { generation, handle } => {
            if !matches!(state.phase, SwitchPhase::Ready) {
                return effects;
            }
            let Some(snap) = state.snapshot.as_ref() else { return effects };
            if snap.generation != generation {
                return effects;
            }
            let Some(entry) = snap.entries.iter().find(|e| e.handle == handle) else { return effects };
            match preflight(snap, &entry.key) {
                Decision::Allow { source, target } => {
                    let source_label = snap.entries.iter().find(|e| e.key == source).map(|e| e.private_label.clone()).unwrap_or_default();
                    let target_label = entry.private_label.clone();
                    let id = state.next_op_id;
                    state.next_op_id = state.next_op_id.saturating_add(1);
                    state.notice = None;
                    state.phase = SwitchPhase::Confirming { op: PendingOp { id, generation, source, target, consumed: false }, source_label, target_label };
                }
                Decision::Deny { reason } => {
                    state.notice = match reason {
                        PreflightDeny::AlreadyActive => Some(Notice::AlreadyActive),
                        PreflightDeny::Unsupported => Some(Notice::Unsupported),
                        PreflightDeny::TargetUnavailable(r) => Some(Notice::Unavailable(r)),
                        PreflightDeny::Indistinguishable => Some(Notice::Unavailable(UnavailableReason::Indistinguishable)),
                        _ => Some(Notice::UnableToVerify),
                    };
                }
            }
        }
        SwitchEvent::Cancel => {
            if matches!(state.phase, SwitchPhase::Confirming { .. }) {
                state.phase = SwitchPhase::Ready;
                state.notice = None;
            }
        }
        SwitchEvent::Confirm { op_id } => {
            let SwitchPhase::Confirming { op, .. } = &mut state.phase else { return effects };
            if op.id != op_id || op.consumed {
                return effects;
            }
            // Consume single-use op ID before any I/O.
            op.consumed = true;
            let source = op.source.clone();
            let target = op.target.clone();
            state.phase = SwitchPhase::Checking { op_id, source: source.clone(), target: target.clone() };
            effects.push(Effect::PrecheckList { source, target });
        }
        SwitchEvent::Precheck(res) => {
            let SwitchPhase::Checking { op_id, source, target } = state.phase.clone() else { return effects };
            match res {
                Ok(snap) => {
                    let drift = snap.active.as_ref() != Some(&source) || !matches!(preflight(&snap, &target), Decision::Allow { .. });
                    state.supported = snap.supports_switching && snap.sessions.len() >= 2 && snap.active_error.is_none();
                    state.snapshot = Some(snap);
                    if drift {
                        state.phase = SwitchPhase::Ready;
                        state.notice = Some(Notice::DriftChanged);
                    } else {
                        state.limits_unavailable = false;
                        state.phase = SwitchPhase::Switching { op_id, source, target: target.clone() };
                        effects.push(Effect::InvalidateLimits);
                        effects.push(Effect::DispatchSwitch { target });
                    }
                }
                Err(_) => {
                    state.phase = SwitchPhase::Ready;
                    state.notice = Some(Notice::ListFailed);
                }
            }
        }
        SwitchEvent::SwitchReplied(reply) => {
            let SwitchPhase::Switching { op_id, source, target } = state.phase.clone() else { return effects };
            // Always verify with a fresh list — even on timeout, error, or challenge.
            if reply == SwitchReply::Challenge {
                state.notice = Some(Notice::ChallengeRejected);
            }
            state.phase = SwitchPhase::Verifying { op_id, source, target: target.clone() };
            effects.push(Effect::VerifyList { expected: target });
        }
        SwitchEvent::Verified(res) => {
            let (source, expected) = match state.phase.clone() {
                SwitchPhase::Verifying { source, target, .. } => (Some(source), target),
                SwitchPhase::RecoveryRequired { expected, .. } => (None, expected),
                _ => return effects,
            };
            match res {
                Ok(snap) => {
                    let v = verify(&snap, &expected);
                    state.supported = snap.supports_switching && snap.sessions.len() >= 2 && snap.active_error.is_none();
                    state.snapshot = Some(snap);
                    match v {
                        Verification::Confirmed { target } => {
                            state.notice = Some(Notice::Switched);
                            state.phase = SwitchPhase::Refreshing { target: target.clone() };
                            effects.push(Effect::RefreshLimits { expected: target });
                        }
                        Verification::StillSource { source: observed } => {
                            state.limits_unavailable = true;
                            state.notice = Some(Notice::StillSource);
                            state.phase = SwitchPhase::RecoveryRequired { expected, observed: Some(observed), issue: RecoveryIssue::StillSource };
                        }
                        Verification::WrongAccount { observed } if source.as_ref() == Some(&observed) => {
                            state.limits_unavailable = true;
                            state.notice = Some(Notice::StillSource);
                            state.phase = SwitchPhase::RecoveryRequired { expected, observed: Some(observed), issue: RecoveryIssue::StillSource };
                        }
                        Verification::WrongAccount { observed } => {
                            state.limits_unavailable = true;
                            state.notice = Some(Notice::WrongAccount);
                            state.phase = SwitchPhase::RecoveryRequired { expected, observed: Some(observed), issue: RecoveryIssue::WrongAccount };
                        }
                        Verification::Unknown(_) => {
                            state.limits_unavailable = true;
                            state.notice = Some(Notice::UnableToVerify);
                            state.phase = SwitchPhase::RecoveryRequired { expected, observed: None, issue: RecoveryIssue::Unverified };
                        }
                    }
                }
                Err(_) => {
                    state.limits_unavailable = true;
                    state.notice = Some(Notice::UnableToVerify);
                    state.phase = SwitchPhase::RecoveryRequired { expected, observed: None, issue: RecoveryIssue::Unverified };
                }
            }
        }
        SwitchEvent::LimitsRefreshed(ok) => {
            if !matches!(state.phase, SwitchPhase::Refreshing { .. }) {
                return effects;
            }
            state.limits_unavailable = !ok;
            if !ok {
                state.notice = Some(Notice::LimitsUnavailable);
            }
            state.phase = SwitchPhase::Ready;
        }
        SwitchEvent::Recheck => match state.phase.clone() {
            SwitchPhase::RecoveryRequired { expected, .. } => {
                effects.push(Effect::VerifyList { expected });
            }
            SwitchPhase::Ready | SwitchPhase::Idle => {
                state.phase = SwitchPhase::Loading;
                effects.push(Effect::ListSessions);
            }
            _ => {}
        },
    }
    effects
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key(s: &str, w: &str) -> SessionKey {
        SessionKey { session_id: s.into(), workspace_account_id: w.into() }
    }

    fn two_login_json(active_sid: &str, active_ws: &str) -> Value {
        json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": active_sid,
            "sessions": [
                {
                    "sessionId": "login-A",
                    "isActive": active_sid == "login-A",
                    "lastUsedAt": 100,
                    "selectedWorkspaceAccountId": if active_sid == "login-A" { json!(active_ws) } else { json!("ws-A1") },
                    "displayName": "Alice Example",
                    "email": "alice@example.invalid",
                    "workspaces": [
                        { "accountId": "ws-A1", "name": "Alice Personal", "kind": "personal", "canAccessWithSession": true, "isDeactivated": false }
                    ]
                },
                {
                    "sessionId": "login-B",
                    "isActive": active_sid == "login-B",
                    "lastUsedAt": 90,
                    "selectedWorkspaceAccountId": if active_sid == "login-B" { json!(active_ws) } else { json!("ws-B1") },
                    "displayName": "Bob Example",
                    "email": "bob@example.invalid",
                    "workspaces": [
                        { "accountId": "ws-B1", "name": "Team Beta", "kind": "workspace", "canAccessWithSession": true, "isDeactivated": false }
                    ]
                }
            ]
        })
    }

    #[test]
    fn rejects_missing_capability_empty_and_workspace_only_servers() {
        let missing_cap = json!({ "sessions": [] });
        let s = parse_snapshot(&missing_cap, 1).unwrap();
        assert!(!s.supports_switching && !s.can_switch() && s.active_error == Some(SnapshotIssue::Unsupported));

        let empty = json!({ "supportsChatgptAccountSwitching": true, "activeSessionId": null, "sessions": [] });
        let s = parse_snapshot(&empty, 2).unwrap();
        assert_eq!(s.active_error, Some(SnapshotIssue::NoSessions));
        assert!(!s.can_switch());

        let single_login_two_ws = json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": "login-A",
            "sessions": [{
                "sessionId": "login-A",
                "isActive": true,
                "lastUsedAt": 1,
                "selectedWorkspaceAccountId": "ws-1",
                "workspaces": [
                    { "accountId": "ws-1", "canAccessWithSession": true },
                    { "accountId": "ws-2", "canAccessWithSession": true }
                ]
            }]
        });
        let s = parse_snapshot(&single_login_two_ws, 3).unwrap();
        assert_eq!(s.active_error, Some(SnapshotIssue::SingleLoginOnly));
        assert!(!s.can_switch());
    }

    #[test]
    fn rejects_malformed_duplicate_ambiguous_and_inactive_workspaces() {
        let bad_id = json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": "",
            "sessions": []
        });
        assert_eq!(parse_snapshot(&bad_id, 1), Err(SnapshotIssue::Malformed));

        let dup_session = json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": "a",
            "sessions": [
                { "sessionId": "a", "isActive": true, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w1", "workspaces": [{ "accountId": "w1", "canAccessWithSession": true }] },
                { "sessionId": "a", "isActive": false, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w2", "workspaces": [{ "accountId": "w2", "canAccessWithSession": true }] }
            ]
        });
        assert_eq!(parse_snapshot(&dup_session, 1), Err(SnapshotIssue::DuplicateKey));

        let both_active = json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": "a",
            "sessions": [
                { "sessionId": "a", "isActive": true, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w1", "workspaces": [{ "accountId": "w1", "canAccessWithSession": true }] },
                { "sessionId": "b", "isActive": true, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w2", "workspaces": [{ "accountId": "w2", "canAccessWithSession": true }] }
            ]
        });
        let s = parse_snapshot(&both_active, 1).unwrap();
        assert_eq!(s.active_error, Some(SnapshotIssue::AmbiguousActive));
        assert!(!s.can_switch());

        let mismatch_active = json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": "b",
            "sessions": [
                { "sessionId": "a", "isActive": true, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w1", "workspaces": [{ "accountId": "w1", "canAccessWithSession": true }] },
                { "sessionId": "b", "isActive": false, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w2", "workspaces": [{ "accountId": "w2", "canAccessWithSession": true }] }
            ]
        });
        let s = parse_snapshot(&mismatch_active, 1).unwrap();
        assert_eq!(s.active_error, Some(SnapshotIssue::AmbiguousActive));

        // Deactivated, denied, and null (uncertain) access are all unavailable.
        let mixed = json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": "a",
            "sessions": [
                { "sessionId": "a", "isActive": true, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w1", "workspaces": [{ "accountId": "w1", "canAccessWithSession": true }] },
                { "sessionId": "b", "isActive": false, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w2", "workspaces": [
                    { "accountId": "w2", "name": "Dead", "canAccessWithSession": true, "isDeactivated": true },
                    { "accountId": "w3", "name": "Denied", "canAccessWithSession": false },
                    { "accountId": "w4", "name": "Unknown", "canAccessWithSession": null }
                ] }
            ]
        });
        let s = parse_snapshot(&mixed, 1).unwrap();
        assert_eq!(s.entries[1].reason, Some(UnavailableReason::Deactivated));
        assert_eq!(s.entries[2].reason, Some(UnavailableReason::AccessDenied));
        assert_eq!(s.entries[3].reason, Some(UnavailableReason::AccessUncertain));
        assert!(s.entries[1..].iter().all(|e| !e.eligible));
    }

    #[test]
    fn blocks_indistinguishable_duplicate_labels() {
        let dup_labels = json!({
            "supportsChatgptAccountSwitching": true,
            "activeSessionId": "a",
            "sessions": [
                { "sessionId": "a", "isActive": true, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w1", "email": "alice@example.invalid", "workspaces": [{ "accountId": "w1", "name": "Shared", "canAccessWithSession": true }] },
                { "sessionId": "b", "isActive": false, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w2", "email": "same@example.invalid", "workspaces": [{ "accountId": "w2", "name": "Shared", "canAccessWithSession": true }] },
                { "sessionId": "c", "isActive": false, "lastUsedAt": 1, "selectedWorkspaceAccountId": "w3", "email": "same@example.invalid", "workspaces": [{ "accountId": "w3", "name": "Shared", "canAccessWithSession": true }] }
            ]
        });
        let s = parse_snapshot(&dup_labels, 1).unwrap();
        assert!(s.entries[1].ambiguous_label && !s.entries[1].eligible);
        assert!(s.entries[2].ambiguous_label && !s.entries[2].eligible);
        assert_eq!(preflight(&s, &key("b", "w2")), Decision::Deny { reason: PreflightDeny::Indistinguishable });
    }

    #[test]
    fn privacy_labels_and_details_reset_on_close() {
        let mut st = SwitchState::default();
        assert_eq!(reduce(&mut st, SwitchEvent::Open), [Effect::ListSessions]);
        let snap = parse_snapshot(&two_login_json("login-A", "ws-A1"), st.alloc_gen()).unwrap();
        let rows = snap.redact_rows();
        assert_eq!(rows.iter().map(|r| r.private_label.as_str()).collect::<Vec<_>>(), ["Account 1", "Account 2"]);
        assert!(!rows[0].detail_label.contains("alice@example.invalid"));
        reduce(&mut st, SwitchEvent::Loaded(Ok(snap)));
        assert!(!st.show_details);
        reduce(&mut st, SwitchEvent::ToggleDetails);
        assert!(st.show_details);
        assert_eq!(reduce(&mut st, SwitchEvent::Close), [Effect::ClearDetails]);
        assert!(!st.show_details && !st.open);
    }

    #[test]
    fn denied_preflight_and_already_active_emit_no_switch() {
        let mut st = SwitchState::default();
        reduce(&mut st, SwitchEvent::Open);
        let snap = parse_snapshot(&two_login_json("login-A", "ws-A1"), 1).unwrap();
        reduce(&mut st, SwitchEvent::Loaded(Ok(snap)));
        let fx = reduce(&mut st, SwitchEvent::Select { generation: 1, handle: 0 });
        assert!(fx.is_empty());
        assert_eq!(st.notice, Some(Notice::AlreadyActive));
        assert_eq!(st.phase, SwitchPhase::Ready);
        // Stale generation selection is ignored.
        let fx_stale = reduce(&mut st, SwitchEvent::Select { generation: 99, handle: 1 });
        assert!(fx_stale.is_empty() && st.phase == SwitchPhase::Ready);
    }

    #[test]
    fn single_use_operation_blocks_double_click_and_rechecks_drift() {
        let mut st = SwitchState::default();
        reduce(&mut st, SwitchEvent::Open);
        let snap = parse_snapshot(&two_login_json("login-A", "ws-A1"), 1).unwrap();
        reduce(&mut st, SwitchEvent::Loaded(Ok(snap.clone())));
        assert!(reduce(&mut st, SwitchEvent::Select { generation: 1, handle: 1 }).is_empty());
        let SwitchPhase::Confirming { op, .. } = &st.phase else { panic!("expected confirming") };
        let op_id = op.id;

        // First confirm consumes op_id and requests precheck.
        let fx1 = reduce(&mut st, SwitchEvent::Confirm { op_id });
        assert_eq!(fx1, [Effect::PrecheckList { source: key("login-A", "ws-A1"), target: key("login-B", "ws-B1") }]);
        // Rapid second confirm is ignored.
        assert!(reduce(&mut st, SwitchEvent::Confirm { op_id }).is_empty());
        // Drift aborts before dispatch.
        let drifted = parse_snapshot(&two_login_json("login-B", "ws-B1"), 2).unwrap();
        let fx_drift = reduce(&mut st, SwitchEvent::Precheck(Ok(drifted)));
        assert!(fx_drift.is_empty());
        assert_eq!(st.phase, SwitchPhase::Ready);
        assert_eq!(st.notice, Some(Notice::DriftChanged));
        // Old op_id cannot authorize a new switch.
        assert!(reduce(&mut st, SwitchEvent::Confirm { op_id }).is_empty());

        // Fresh selection + matching precheck emits InvalidateLimits + single DispatchSwitch.
        reduce(&mut st, SwitchEvent::Loaded(Ok(snap.clone())));
        reduce(&mut st, SwitchEvent::Select { generation: 1, handle: 1 });
        let SwitchPhase::Confirming { op, .. } = &st.phase else { panic!("expected confirming") };
        let op2 = op.id;
        assert_ne!(op_id, op2);
        reduce(&mut st, SwitchEvent::Confirm { op_id: op2 });
        let fx_ok = reduce(&mut st, SwitchEvent::Precheck(Ok(snap)));
        assert_eq!(fx_ok, [Effect::InvalidateLimits, Effect::DispatchSwitch { target: key("login-B", "ws-B1") }]);
    }

    #[test]
    fn full_a_to_b_to_a_round_trip_and_limits_failure_never_retries() {
        let mut st = SwitchState::default();
        reduce(&mut st, SwitchEvent::Open);
        let a = parse_snapshot(&two_login_json("login-A", "ws-A1"), 1).unwrap();
        let b = parse_snapshot(&two_login_json("login-B", "ws-B1"), 2).unwrap();
        reduce(&mut st, SwitchEvent::Loaded(Ok(a.clone())));

        // A -> B
        reduce(&mut st, SwitchEvent::Select { generation: 1, handle: 1 });
        let SwitchPhase::Confirming { op, .. } = &st.phase else { panic!() };
        let op_id = op.id;
        reduce(&mut st, SwitchEvent::Confirm { op_id });
        let fx = reduce(&mut st, SwitchEvent::Precheck(Ok(a.clone())));
        assert_eq!(fx.iter().filter(|e| matches!(e, Effect::DispatchSwitch { .. })).count(), 1);
        assert_eq!(reduce(&mut st, SwitchEvent::SwitchReplied(SwitchReply::Ok)), [Effect::VerifyList { expected: key("login-B", "ws-B1") }]);
        assert_eq!(reduce(&mut st, SwitchEvent::Verified(Ok(b.clone()))), [Effect::RefreshLimits { expected: key("login-B", "ws-B1") }]);
        // Failed limits refresh keeps switched state, sets unavailable, never replays switch.
        assert!(reduce(&mut st, SwitchEvent::LimitsRefreshed(false)).is_empty());
        assert_eq!(st.phase, SwitchPhase::Ready);
        assert!(st.limits_unavailable);

        // B -> A
        reduce(&mut st, SwitchEvent::Select { generation: 2, handle: 0 });
        let SwitchPhase::Confirming { op, .. } = &st.phase else { panic!() };
        let op_id = op.id;
        reduce(&mut st, SwitchEvent::Confirm { op_id });
        reduce(&mut st, SwitchEvent::Precheck(Ok(b)));
        reduce(&mut st, SwitchEvent::SwitchReplied(SwitchReply::Ok));
        reduce(&mut st, SwitchEvent::Verified(Ok(a)));
        reduce(&mut st, SwitchEvent::LimitsRefreshed(true));
        assert_eq!(st.phase, SwitchPhase::Ready);
        assert!(!st.limits_unavailable);
        assert_eq!(st.notice, Some(Notice::Switched));
    }

    #[test]
    fn mismatch_timeout_challenge_and_dismiss_only_offer_read_only_recovery() {
        let mut st = SwitchState::default();
        reduce(&mut st, SwitchEvent::Open);
        let a = parse_snapshot(&two_login_json("login-A", "ws-A1"), 1).unwrap();
        reduce(&mut st, SwitchEvent::Loaded(Ok(a.clone())));
        reduce(&mut st, SwitchEvent::Select { generation: 1, handle: 1 });
        let SwitchPhase::Confirming { op, .. } = &st.phase else { panic!() };
        let op_id = op.id;
        reduce(&mut st, SwitchEvent::Confirm { op_id });
        reduce(&mut st, SwitchEvent::Precheck(Ok(a.clone())));

        // Dismiss while switching still allows verification.
        assert_eq!(reduce(&mut st, SwitchEvent::Close), [Effect::ClearDetails]);
        assert!(matches!(st.phase, SwitchPhase::Switching { .. }));

        // Challenge/timeout never relaunch switch; they verify read-only.
        let fx = reduce(&mut st, SwitchEvent::SwitchReplied(SwitchReply::Challenge));
        assert_eq!(fx, [Effect::VerifyList { expected: key("login-B", "ws-B1") }]);
        assert_eq!(st.notice, Some(Notice::ChallengeRejected));

        // Source still active -> RecoveryRequired, read-only actions only.
        assert!(reduce(&mut st, SwitchEvent::Verified(Ok(a))).is_empty());
        assert!(st.needs_recovery());
        assert_eq!(st.notice, Some(Notice::StillSource));
        let acts = st.allowed_actions();
        assert!(acts.can_recheck && !acts.can_select && !acts.can_confirm);

        // Reopen preserves recovery state; recheck only lists (never switches).
        assert!(reduce(&mut st, SwitchEvent::Open).is_empty());
        assert_eq!(reduce(&mut st, SwitchEvent::Recheck), [Effect::VerifyList { expected: key("login-B", "ws-B1") }]);
    }

    #[test]
    fn verify_rejects_wrong_account_without_automatic_rollback() {
        let snap_c = parse_snapshot(
            &json!({
                "supportsChatgptAccountSwitching": true,
                "activeSessionId": "login-C",
                "sessions": [
                    { "sessionId": "login-A", "isActive": false, "lastUsedAt": 1, "selectedWorkspaceAccountId": "ws-A1", "workspaces": [{ "accountId": "ws-A1", "canAccessWithSession": true }] },
                    { "sessionId": "login-C", "isActive": true, "lastUsedAt": 2, "selectedWorkspaceAccountId": "ws-C1", "workspaces": [{ "accountId": "ws-C1", "canAccessWithSession": true }] }
                ]
            }),
            3,
        )
        .unwrap();
        assert_eq!(verify(&snap_c, &key("login-B", "ws-B1")), Verification::WrongAccount { observed: key("login-C", "ws-C1") });
    }
}
