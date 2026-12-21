use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BRANCHES: usize = 512;
pub const MAX_ID_CHARS: usize = 128;

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_INPUT_INVALID",
        "Provide a valid tenant, run, node, branch, and receipt key.",
    )
}

fn invalid_limit() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_LIMIT_INVALID",
        "Provide between 1 and 512 fork branches.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_REVISION_CONFLICT",
        "Reload the join state and retry the receipt.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_SCOPE_MISMATCH",
        "Provide a receipt for this tenant, run, node, and iteration.",
    )
}

fn unknown_branch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_BRANCH_UNKNOWN",
        "Provide a receipt for a forked branch of this join.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid("GRAPH_JOIN_TERMINATED", "The join has already fired.")
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_OVERFLOW",
        "The join revision cannot advance further.",
    )
}

fn corrupt() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_STATE_INVALID",
        "Provide a valid persisted join state.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JoinScope {
    tenant_id: String,
    run_id: String,
    node_id: String,
    iteration: u32,
}

impl JoinScope {
    pub fn new(
        tenant_id: &str,
        run_id: &str,
        node_id: &str,
        iteration: u32,
    ) -> Result<Self, BusinessError> {
        if !valid_id(tenant_id) || !valid_id(run_id) || !valid_id(node_id) {
            return Err(invalid_input());
        }
        Ok(Self {
            tenant_id: tenant_id.to_owned(),
            run_id: run_id.to_owned(),
            node_id: node_id.to_owned(),
            iteration,
        })
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn iteration(&self) -> u32 {
        self.iteration
    }

    fn validate(&self) -> bool {
        valid_id(&self.tenant_id) && valid_id(&self.run_id) && valid_id(&self.node_id)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JoinStatus {
    Pending,
    Joined,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BranchReceipt {
    branch: String,
    key: String,
}

impl BranchReceipt {
    pub fn branch(&self) -> &str {
        &self.branch
    }

    pub fn key(&self) -> &str {
        &self.key
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawJoinState")]
pub struct JoinState {
    version: u32,
    scope: JoinScope,
    expected: Vec<String>,
    receipts: Vec<BranchReceipt>,
    revision: u64,
    status: JoinStatus,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawJoinState {
    version: u32,
    scope: JoinScope,
    expected: Vec<String>,
    receipts: Vec<BranchReceipt>,
    revision: u64,
    status: JoinStatus,
}

impl TryFrom<RawJoinState> for JoinState {
    type Error = BusinessError;

    fn try_from(raw: RawJoinState) -> Result<Self, BusinessError> {
        let mut expected = raw.expected;
        expected.sort();
        let mut receipts = raw.receipts;
        receipts.sort_by(|left, right| left.branch.cmp(&right.branch));
        let state = Self {
            version: raw.version,
            scope: raw.scope,
            expected,
            receipts,
            revision: raw.revision,
            status: raw.status,
        };
        state.resume()
    }
}

impl JoinState {
    pub fn fork(scope: JoinScope, branches: &[&str]) -> Result<Self, BusinessError> {
        if !scope.validate() {
            return Err(invalid_input());
        }
        if branches.is_empty() || branches.len() > MAX_BRANCHES {
            return Err(invalid_limit());
        }
        if branches.iter().any(|branch| !valid_id(branch)) {
            return Err(invalid_input());
        }
        let mut expected: Vec<String> =
            branches.iter().map(|branch| (*branch).to_owned()).collect();
        expected.sort();
        if expected.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(invalid_input());
        }
        Ok(Self {
            version: SCHEMA_VERSION,
            scope,
            expected,
            receipts: Vec::new(),
            revision: 0,
            status: JoinStatus::Pending,
        })
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        let raw: RawJoinState = serde_json::from_str(json).map_err(|_| corrupt())?;
        Self::try_from(raw)
    }

    pub fn resume(&self) -> Result<Self, BusinessError> {
        self.validate()?;
        let mut next = self.clone();
        next.status = next.derived_status();
        Ok(next)
    }

    fn derived_status(&self) -> JoinStatus {
        if self.receipts.len() == self.expected.len() {
            JoinStatus::Joined
        } else {
            JoinStatus::Pending
        }
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        let expected_ok = !self.expected.is_empty()
            && self.expected.len() <= MAX_BRANCHES
            && self.expected.iter().all(|branch| valid_id(branch))
            && self.expected.windows(2).all(|pair| pair[0] < pair[1]);
        let receipts_ok = self.receipts.len() <= self.expected.len()
            && self
                .receipts
                .windows(2)
                .all(|pair| pair[0].branch < pair[1].branch)
            && self
                .receipts
                .iter()
                .all(|receipt| valid_id(&receipt.branch) && valid_id(&receipt.key))
            && self
                .receipts
                .iter()
                .all(|receipt| self.expected.binary_search(&receipt.branch).is_ok());
        let keys_unique = {
            let mut keys: Vec<&str> = self
                .receipts
                .iter()
                .map(|receipt| receipt.key.as_str())
                .collect();
            keys.sort_unstable();
            keys.windows(2).all(|pair| pair[0] != pair[1])
        };
        let revision_ok = self.revision == self.receipts.len() as u64;
        if !self.scope.validate() || !expected_ok || !receipts_ok || !keys_unique || !revision_ok {
            return Err(corrupt());
        }
        Ok(())
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn scope(&self) -> &JoinScope {
        &self.scope
    }

    pub fn expected(&self) -> &[String] {
        &self.expected
    }

    pub fn receipts(&self) -> &[BranchReceipt] {
        &self.receipts
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn status(&self) -> JoinStatus {
        self.status
    }

    pub fn is_joined(&self) -> bool {
        self.status == JoinStatus::Joined
    }

    pub fn remaining(&self) -> usize {
        self.expected.len().saturating_sub(self.receipts.len())
    }

    pub fn branch_received(&self, branch: &str) -> bool {
        self.receipts.iter().any(|receipt| receipt.branch == branch)
    }

    pub fn pending_branches(&self) -> Vec<&str> {
        self.expected
            .iter()
            .filter(|branch| !self.branch_received(branch))
            .map(String::as_str)
            .collect()
    }

    pub fn receive(
        &self,
        expected_revision: u64,
        scope: &JoinScope,
        branch: &str,
        key: &str,
    ) -> Result<Self, BusinessError> {
        let state = self.resume()?;
        if !valid_id(branch) || !valid_id(key) {
            return Err(invalid_input());
        }
        if scope != &state.scope {
            return Err(scope_mismatch());
        }
        if let Some(existing) = state
            .receipts
            .iter()
            .find(|receipt| receipt.branch == branch)
        {
            return if existing.key == key {
                Ok(state)
            } else {
                Err(conflict())
            };
        }
        if state.receipts.iter().any(|receipt| receipt.key == key) {
            return Err(conflict());
        }
        if expected_revision != state.revision {
            return Err(conflict());
        }
        if state.status == JoinStatus::Joined {
            return Err(terminated());
        }
        if state
            .expected
            .binary_search_by(|candidate| candidate.as_str().cmp(branch))
            .is_err()
        {
            return Err(unknown_branch());
        }
        let revision = state.revision.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.receipts.push(BranchReceipt {
            branch: branch.to_owned(),
            key: key.to_owned(),
        });
        next.receipts
            .sort_by(|left, right| left.branch.cmp(&right.branch));
        next.revision = revision;
        next.status = next.derived_status();
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> JoinScope {
        JoinScope::new("tenant-1", "run-1", "join-1", 0).unwrap()
    }

    fn forked() -> JoinState {
        JoinState::fork(scope(), &["c", "a", "b"]).unwrap()
    }

    fn receipt(branch: &str, key: &str) -> BranchReceipt {
        BranchReceipt {
            branch: branch.to_owned(),
            key: key.to_owned(),
        }
    }

    fn state(
        expected: &[&str],
        receipts: Vec<BranchReceipt>,
        revision: u64,
        status: JoinStatus,
    ) -> JoinState {
        JoinState {
            version: SCHEMA_VERSION,
            scope: scope(),
            expected: expected.iter().map(|branch| (*branch).to_owned()).collect(),
            receipts,
            revision,
            status,
        }
    }

    fn code(result: Result<JoinState, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn apply(state: &JoinState, order: &[(&str, &str)]) -> JoinState {
        let mut current = state.clone();
        for (index, (branch, key)) in order.iter().enumerate() {
            current = current
                .receive(index as u64, &scope(), branch, key)
                .unwrap();
        }
        current
    }

    #[test]
    fn fork_sorts_branches_and_starts_pending_at_revision_zero() {
        let state = forked();
        assert_eq!(state.version(), SCHEMA_VERSION);
        assert_eq!(state.scope(), &scope());
        assert_eq!(state.expected(), ["a", "b", "c"]);
        assert!(state.receipts().is_empty());
        assert_eq!(state.revision(), 0);
        assert_eq!(state.status(), JoinStatus::Pending);
        assert!(!state.is_joined());
        assert_eq!(state.remaining(), 3);
        assert_eq!(state.pending_branches(), ["a", "b", "c"]);
    }

    #[test]
    fn fork_rejects_empty_excessive_and_duplicate_branches() {
        assert_eq!(
            code(JoinState::fork(scope(), &[])),
            "GRAPH_JOIN_LIMIT_INVALID"
        );
        let many: Vec<String> = (0..MAX_BRANCHES + 1)
            .map(|index| format!("b{index}"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            code(JoinState::fork(scope(), &refs)),
            "GRAPH_JOIN_LIMIT_INVALID"
        );
        let exact: Vec<String> = (0..MAX_BRANCHES).map(|index| format!("b{index}")).collect();
        let exact_refs: Vec<&str> = exact.iter().map(String::as_str).collect();
        assert_eq!(
            JoinState::fork(scope(), &exact_refs).unwrap().remaining(),
            MAX_BRANCHES
        );
        assert_eq!(
            code(JoinState::fork(scope(), &["a", "b", "a"])),
            "GRAPH_JOIN_INPUT_INVALID"
        );
    }

    #[test]
    fn fork_rejects_invalid_branch_and_scope_ids() {
        for branch in ["", "has space", "tab\tbranch"] {
            assert_eq!(
                code(JoinState::fork(scope(), &[branch])),
                "GRAPH_JOIN_INPUT_INVALID",
                "{branch:?}"
            );
        }
        let long = "x".repeat(MAX_ID_CHARS + 1);
        assert_eq!(
            code(JoinState::fork(scope(), &[&long])),
            "GRAPH_JOIN_INPUT_INVALID"
        );
        for bad in [
            JoinScope::new("", "run-1", "join-1", 0),
            JoinScope::new("tenant-1", "has space", "join-1", 0),
            JoinScope::new("tenant-1", "run-1", "", 0),
        ] {
            assert_eq!(bad.unwrap_err().code, "GRAPH_JOIN_INPUT_INVALID");
        }
    }

    #[test]
    fn receive_joins_only_after_last_expected_branch() {
        let start = forked();
        let first = start.receive(0, &scope(), "b", "k2").unwrap();
        assert_eq!(first.revision(), 1);
        assert_eq!(first.status(), JoinStatus::Pending);
        assert_eq!(first.remaining(), 2);
        assert_eq!(first.pending_branches(), ["a", "c"]);
        assert!(first.branch_received("b"));
        assert!(!first.branch_received("a"));
        assert_eq!(first.receipts()[0].branch(), "b");
        assert_eq!(first.receipts()[0].key(), "k2");
        let second = first.receive(1, &scope(), "a", "k1").unwrap();
        assert_eq!(second.revision(), 2);
        assert_eq!(second.status(), JoinStatus::Pending);
        assert_eq!(second.pending_branches(), ["c"]);
        let joined = second.receive(2, &scope(), "c", "k3").unwrap();
        assert_eq!(joined.revision(), 3);
        assert_eq!(joined.status(), JoinStatus::Joined);
        assert!(joined.is_joined());
        assert_eq!(joined.remaining(), 0);
        assert!(joined.pending_branches().is_empty());
        let branches: Vec<&str> = joined.receipts().iter().map(|item| item.branch()).collect();
        assert_eq!(branches, ["a", "b", "c"]);
    }

    #[test]
    fn parallel_receipt_permutations_converge_to_identical_state() {
        let orders: [[(&str, &str); 3]; 6] = [
            [("a", "k1"), ("b", "k2"), ("c", "k3")],
            [("a", "k1"), ("c", "k3"), ("b", "k2")],
            [("b", "k2"), ("a", "k1"), ("c", "k3")],
            [("b", "k2"), ("c", "k3"), ("a", "k1")],
            [("c", "k3"), ("a", "k1"), ("b", "k2")],
            [("c", "k3"), ("b", "k2"), ("a", "k1")],
        ];
        let expected_final = apply(&forked(), &orders[0]);
        assert_eq!(expected_final.revision(), 3);
        assert!(expected_final.is_joined());
        for order in &orders[1..] {
            assert_eq!(apply(&forked(), order), expected_final);
        }
    }

    #[test]
    fn duplicate_receipt_replays_idempotently_pending_and_joined() {
        let start = forked();
        let applied = start.receive(0, &scope(), "a", "k1").unwrap();
        assert_eq!(applied.receive(0, &scope(), "a", "k1").unwrap(), applied);
        assert_eq!(applied.receive(999, &scope(), "a", "k1").unwrap(), applied);
        let joined = applied
            .receive(1, &scope(), "b", "k2")
            .unwrap()
            .receive(2, &scope(), "c", "k3")
            .unwrap();
        assert!(joined.is_joined());
        assert_eq!(joined.receive(0, &scope(), "a", "k1").unwrap(), joined);
        assert_eq!(joined.receive(2, &scope(), "c", "k3").unwrap(), joined);
        assert_eq!(joined.revision(), 3);
    }

    #[test]
    fn stale_duplicate_after_later_receipts_replays_without_change() {
        let stepped = apply(&forked(), &[("a", "k1"), ("b", "k2")]);
        assert_eq!(stepped.receive(0, &scope(), "a", "k1").unwrap(), stepped);
        assert_eq!(stepped.receive(1, &scope(), "b", "k2").unwrap(), stepped);
        assert_eq!(stepped.revision(), 2);
    }

    #[test]
    fn duplicate_branch_or_key_with_different_counterpart_conflicts() {
        let applied = forked().receive(0, &scope(), "a", "k1").unwrap();
        assert_eq!(
            code(applied.receive(1, &scope(), "a", "k9")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(999, &scope(), "a", "k9")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(1, &scope(), "b", "k1")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(999, &scope(), "b", "k1")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
    }

    #[test]
    fn wrong_scope_rejected_for_each_component() {
        let wrong_scopes = [
            JoinScope::new("tenant-2", "run-1", "join-1", 0).unwrap(),
            JoinScope::new("tenant-1", "run-2", "join-1", 0).unwrap(),
            JoinScope::new("tenant-1", "run-1", "join-2", 0).unwrap(),
            JoinScope::new("tenant-1", "run-1", "join-1", 1).unwrap(),
        ];
        let start = forked();
        for wrong in &wrong_scopes {
            assert_eq!(
                code(start.receive(0, wrong, "a", "k1")),
                "GRAPH_JOIN_SCOPE_MISMATCH"
            );
        }
        let applied = start.receive(0, &scope(), "a", "k1").unwrap();
        for wrong in &wrong_scopes {
            assert_eq!(
                code(applied.receive(0, wrong, "a", "k1")),
                "GRAPH_JOIN_SCOPE_MISMATCH"
            );
        }
        assert_eq!(applied.revision(), 1);
        assert_eq!(applied.pending_branches(), ["b", "c"]);
    }

    #[test]
    fn scopes_are_isolated_between_iterations() {
        let first_scope = JoinScope::new("tenant-1", "run-1", "join-1", 0).unwrap();
        let second_scope = JoinScope::new("tenant-1", "run-1", "join-1", 1).unwrap();
        let first = JoinState::fork(first_scope.clone(), &["a"]).unwrap();
        let second = JoinState::fork(second_scope.clone(), &["a"]).unwrap();
        assert_eq!(
            code(first.receive(0, &second_scope, "a", "k1")),
            "GRAPH_JOIN_SCOPE_MISMATCH"
        );
        let first_done = first.receive(0, &first_scope, "a", "k1").unwrap();
        assert!(first_done.is_joined());
        assert_eq!(second.revision(), 0);
        assert!(!second.is_joined());
        assert!(
            second
                .receive(0, &second_scope, "a", "k1")
                .unwrap()
                .is_joined()
        );
    }

    #[test]
    fn unknown_branch_rejected_before_join_and_terminated_after_join() {
        let start = forked();
        assert_eq!(
            code(start.receive(0, &scope(), "ghost", "k9")),
            "GRAPH_JOIN_BRANCH_UNKNOWN"
        );
        let joined = apply(&start, &[("a", "k1"), ("b", "k2"), ("c", "k3")]);
        assert_eq!(
            code(joined.receive(3, &scope(), "ghost", "k9")),
            "GRAPH_JOIN_TERMINATED"
        );
    }

    #[test]
    fn receive_with_stale_or_future_revision_conflicts() {
        let start = forked();
        assert_eq!(
            code(start.receive(9, &scope(), "a", "k1")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        let applied = start.receive(0, &scope(), "a", "k1").unwrap();
        assert_eq!(
            code(applied.receive(0, &scope(), "b", "k2")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(5, &scope(), "b", "k2")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
    }

    #[test]
    fn receive_rejects_invalid_branch_and_key_ids() {
        let start = forked();
        for bad in ["", "has space", "tab\tid"] {
            assert_eq!(
                code(start.receive(0, &scope(), bad, "k1")),
                "GRAPH_JOIN_INPUT_INVALID",
                "{bad:?}"
            );
            assert_eq!(
                code(start.receive(0, &scope(), "a", bad)),
                "GRAPH_JOIN_INPUT_INVALID",
                "{bad:?}"
            );
        }
    }

    #[test]
    fn restart_round_trip_mid_join_preserves_receipts_and_replay() {
        let start = forked();
        let partial = apply(&start, &[("b", "k2"), ("a", "k1")]);
        let json = serde_json::to_string(&partial).unwrap();
        let restored = JoinState::parse(&json).unwrap();
        assert_eq!(restored, partial);
        assert_eq!(restored.resume().unwrap(), partial);
        assert_eq!(restored.pending_branches(), ["c"]);
        assert_eq!(restored.receive(0, &scope(), "b", "k2").unwrap(), restored);
        let finished = restored.receive(2, &scope(), "c", "k3").unwrap();
        let uninterrupted = apply(&start, &[("b", "k2"), ("a", "k1"), ("c", "k3")]);
        assert_eq!(finished, uninterrupted);
        assert!(finished.is_joined());
        assert_eq!(finished.revision(), 3);
    }

    #[test]
    fn parse_round_trips_every_stage() {
        let start = forked();
        assert_eq!(
            JoinState::parse(&serde_json::to_string(&start).unwrap()).unwrap(),
            start
        );
        let joined = apply(&start, &[("a", "k1"), ("b", "k2"), ("c", "k3")]);
        let json = serde_json::to_string(&joined).unwrap();
        assert_eq!(JoinState::parse(&json).unwrap(), joined);
        assert_eq!(JoinState::parse(&json).unwrap().resume().unwrap(), joined);
    }

    #[test]
    fn restart_normalizes_forged_status_and_unsorted_lists() {
        let complete_pending = r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["b","a"],"receipts":[{"branch":"b","key":"k2"},{"branch":"a","key":"k1"}],"revision":2,"status":"pending"}"#;
        let parsed = JoinState::parse(complete_pending).unwrap();
        assert_eq!(parsed.expected(), ["a", "b"]);
        assert_eq!(parsed.status(), JoinStatus::Joined);
        let branches: Vec<&str> = parsed.receipts().iter().map(|item| item.branch()).collect();
        assert_eq!(branches, ["a", "b"]);
        let incomplete_joined = r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"}],"revision":1,"status":"joined"}"#;
        let parsed = JoinState::parse(incomplete_joined).unwrap();
        assert_eq!(parsed.status(), JoinStatus::Pending);
        assert_eq!(parsed.pending_branches(), ["b"]);
    }

    #[test]
    fn receive_rejects_forged_states() {
        let duplicate_branch = state(
            &["a", "b"],
            vec![receipt("a", "k1"), receipt("a", "k2")],
            2,
            JoinStatus::Pending,
        );
        assert_eq!(code(duplicate_branch.resume()), "GRAPH_JOIN_STATE_INVALID");
        assert_eq!(
            code(duplicate_branch.receive(2, &scope(), "b", "k2")),
            "GRAPH_JOIN_STATE_INVALID"
        );
        let duplicate_key = state(
            &["a", "b"],
            vec![receipt("a", "k1"), receipt("b", "k1")],
            2,
            JoinStatus::Joined,
        );
        assert_eq!(code(duplicate_key.resume()), "GRAPH_JOIN_STATE_INVALID");
        let stranger = state(&["a"], vec![receipt("ghost", "k1")], 1, JoinStatus::Joined);
        assert_eq!(code(stranger.resume()), "GRAPH_JOIN_STATE_INVALID");
        let unsorted = state(&["b", "a"], vec![], 0, JoinStatus::Pending);
        assert_eq!(code(unsorted.resume()), "GRAPH_JOIN_STATE_INVALID");
        let max_revision = state(
            &["a", "b"],
            vec![receipt("a", "k1")],
            u64::MAX,
            JoinStatus::Pending,
        );
        assert_eq!(code(max_revision.resume()), "GRAPH_JOIN_STATE_INVALID");
        assert_eq!(
            code(max_revision.receive(u64::MAX, &scope(), "b", "k2")),
            "GRAPH_JOIN_STATE_INVALID"
        );
    }

    #[test]
    fn receive_rejects_unsupported_version() {
        let mut stale = forked();
        stale.version = SCHEMA_VERSION + 1;
        assert_eq!(code(stale.resume()), "GRAPH_VERSION_UNSUPPORTED");
        assert_eq!(
            code(stale.receive(0, &scope(), "a", "k1")),
            "GRAPH_VERSION_UNSUPPORTED"
        );
    }

    #[test]
    fn parse_rejects_forged_states() {
        let forged = [
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"},{"branch":"a","key":"k2"}],"revision":2,"status":"pending"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"},{"branch":"b","key":"k1"}],"revision":2,"status":"joined"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a"],"receipts":[{"branch":"ghost","key":"k1"}],"revision":1,"status":"joined"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a"],"receipts":[{"branch":"a","key":"k1"},{"branch":"b","key":"k2"}],"revision":2,"status":"joined"}"#,
            r#"{"version":1,"scope":{"tenantId":"has space","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a"],"receipts":[],"revision":0,"status":"pending"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":[],"receipts":[],"revision":0,"status":"joined"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a"],"receipts":[],"revision":0,"status":"pending","surprise":true}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0,"surprise":true},"expected":["a"],"receipts":[],"revision":0,"status":"pending"}"#,
            "{}",
            "not json",
        ];
        for json in forged {
            assert!(serde_json::from_str::<JoinState>(json).is_err(), "{json}");
            assert_eq!(
                code(JoinState::parse(json)),
                "GRAPH_JOIN_STATE_INVALID",
                "{json}"
            );
        }
        let future = r#"{"version":99,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a"],"receipts":[],"revision":0,"status":"pending"}"#;
        assert_eq!(code(JoinState::parse(future)), "GRAPH_VERSION_UNSUPPORTED");
    }

    #[test]
    fn revision_must_equal_receipt_count() {
        for mismatched in [
            state(&["a", "b"], vec![receipt("a", "k1")], 5, JoinStatus::Pending),
            state(&["a", "b"], vec![receipt("a", "k1")], 0, JoinStatus::Pending),
            state(&["a", "b"], vec![], 1, JoinStatus::Pending),
            state(
                &["a", "b", "c"],
                vec![receipt("a", "k1"), receipt("b", "k2")],
                3,
                JoinStatus::Pending,
            ),
        ] {
            assert_eq!(code(mismatched.resume()), "GRAPH_JOIN_STATE_INVALID");
        }
        let forged = state(&["a", "b"], vec![receipt("a", "k1")], 5, JoinStatus::Pending);
        assert_eq!(
            code(forged.receive(5, &scope(), "b", "k2")),
            "GRAPH_JOIN_STATE_INVALID"
        );
        let json = r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"}],"revision":5,"status":"pending"}"#;
        assert!(serde_json::from_str::<JoinState>(json).is_err());
        assert_eq!(code(JoinState::parse(json)), "GRAPH_JOIN_STATE_INVALID");
        let matched = state(&["a", "b"], vec![receipt("a", "k1")], 1, JoinStatus::Pending);
        assert_eq!(matched.resume().unwrap(), matched);
    }

    #[test]
    fn persisted_json_matches_1138_trigger_keys_and_denies_foreign_identities() {
        let partial = apply(&forked(), &[("b", "k2")]);
        let value = serde_json::to_value(&partial).unwrap();
        let top: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
        let mut sorted_top = top.clone();
        sorted_top.sort_unstable();
        assert_eq!(
            sorted_top,
            ["expected", "receipts", "revision", "scope", "status", "version"]
        );
        assert_eq!(value["version"], serde_json::json!(1));
        assert_eq!(value["status"], serde_json::json!("pending"));
        assert_eq!(value["revision"], serde_json::json!(1));
        let scope_value = value["scope"].as_object().unwrap();
        let mut scope_keys: Vec<&str> = scope_value.keys().map(String::as_str).collect();
        scope_keys.sort_unstable();
        assert_eq!(scope_keys, ["iteration", "nodeId", "runId", "tenantId"]);
        assert_eq!(value["scope"]["tenantId"], serde_json::json!("tenant-1"));
        assert_eq!(value["scope"]["runId"], serde_json::json!("run-1"));
        assert_eq!(value["scope"]["nodeId"], serde_json::json!("join-1"));
        assert_eq!(value["scope"]["iteration"], serde_json::json!(0));
        assert_eq!(value["expected"], serde_json::json!(["a", "b", "c"]));
        assert_eq!(
            value["receipts"],
            serde_json::json!([{"branch": "b", "key": "k2"}])
        );
        let receipt_keys: Vec<&str> = value["receipts"][0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut sorted_receipt_keys = receipt_keys;
        sorted_receipt_keys.sort_unstable();
        assert_eq!(sorted_receipt_keys, ["branch", "key"]);
        assert_eq!(partial.expected(), ["a", "b", "c"]);
        assert!(partial.branch_received("b"));
        assert!(!partial.branch_received("a"));
        assert_eq!(partial.pending_branches(), ["a", "c"]);
        let persisted = r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"b","key":"k2"}],"revision":1,"status":"pending"}"#;
        assert_eq!(JoinState::parse(persisted).unwrap(), partial);
        for drifted in [
            r#"{"version":1,"scope":{"tenant_id":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"b","key":"k2"}],"revision":1,"status":"pending"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1"},"expected":["a","b","c"],"receipts":[{"branch":"b","key":"k2"}],"revision":1,"status":"pending"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"b","key":"k2"}],"revision":1,"Status":"pending"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"b","key":"k2","extra":1}],"revision":1,"status":"pending"}"#,
            r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"ghost","key":"k9"}],"revision":1,"status":"pending"}"#,
        ] {
            assert_eq!(code(JoinState::parse(drifted)), "GRAPH_JOIN_STATE_INVALID", "{drifted}");
        }
        let before = partial.clone();
        for foreign in [
            JoinScope::new("tenant-2", "run-1", "join-1", 0).unwrap(),
            JoinScope::new("tenant-1", "run-2", "join-1", 0).unwrap(),
            JoinScope::new("tenant-1", "run-1", "join-2", 0).unwrap(),
            JoinScope::new("tenant-1", "run-1", "join-1", 1).unwrap(),
        ] {
            assert_eq!(
                code(partial.receive(1, &foreign, "a", "k1")),
                "GRAPH_JOIN_SCOPE_MISMATCH"
            );
        }
        assert_eq!(code(partial.receive(1, &scope(), "ghost", "k9")), "GRAPH_JOIN_BRANCH_UNKNOWN");
        assert_eq!(partial, before);
        assert_eq!(partial.revision(), 1);
        assert_eq!(partial.receipts().len(), 1);
        assert_eq!(partial.receipts()[0].branch(), "b");
        assert_eq!(partial.receipts()[0].key(), "k2");
    }
}
