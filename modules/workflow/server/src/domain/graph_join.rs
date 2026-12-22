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

fn fingerprint(scope: &JoinScope, expected: &[String], branch: Option<&str>) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for part in [&scope.tenant_id, &scope.run_id, &scope.node_id] {
        mix(&(part.len() as u64).to_le_bytes());
        mix(part.as_bytes());
    }
    mix(&scope.iteration.to_le_bytes());
    mix(&(expected.len() as u64).to_le_bytes());
    for candidate in expected {
        mix(&(candidate.len() as u64).to_le_bytes());
        mix(candidate.as_bytes());
    }
    if let Some(branch) = branch {
        mix(&(branch.len() as u64).to_le_bytes());
        mix(branch.as_bytes());
    }
    format!("{hash:016x}")
}

fn instance_of(scope: &JoinScope, expected: &[String]) -> String {
    fingerprint(scope, expected, None)
}

fn token_of(scope: &JoinScope, expected: &[String], branch: &str) -> String {
    fingerprint(scope, expected, Some(branch))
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
    instance: String,
}

impl BranchReceipt {
    pub fn branch(&self) -> &str {
        &self.branch
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn instance(&self) -> &str {
        &self.instance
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
        if !self.expected.is_empty() && self.pending_branches().is_empty() {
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
                .all(|receipt| self.expected.binary_search(&receipt.branch).is_ok())
            && self.receipts.iter().all(|receipt| {
                receipt.key == token_of(&self.scope, &self.expected, &receipt.branch)
            });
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
        let instance = instance_of(&self.scope, &self.expected);
        let instance_ok = self
            .receipts
            .iter()
            .all(|receipt| receipt.instance == instance);
        if !self.scope.validate()
            || !expected_ok
            || !receipts_ok
            || !keys_unique
            || !revision_ok
            || !instance_ok
        {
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
        self.pending_branches().len()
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

    pub fn token(&self, branch: &str) -> String {
        token_of(&self.scope, &self.expected, branch)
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
        if key != token_of(&state.scope, &state.expected, branch) {
            return Err(scope_mismatch());
        }
        let revision = state.revision.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.receipts.push(BranchReceipt {
            branch: branch.to_owned(),
            key: key.to_owned(),
            instance: instance_of(&state.scope, &state.expected),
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

    fn receipt(expected: &[&str], branch: &str) -> BranchReceipt {
        let expected: Vec<String> = expected.iter().map(|branch| (*branch).to_owned()).collect();
        BranchReceipt {
            branch: branch.to_owned(),
            key: token_of(&scope(), &expected, branch),
            instance: instance_of(&scope(), &expected),
        }
    }

    fn tok(state: &JoinState, branch: &str) -> String {
        token_of(state.scope(), state.expected(), branch)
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

    fn apply(state: &JoinState, order: &[&str]) -> JoinState {
        let mut current = state.clone();
        for (index, branch) in order.iter().enumerate() {
            let key = tok(&current, branch);
            current = current
                .receive(index as u64, &scope(), branch, &key)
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
        let first = start.receive(0, &scope(), "b", &tok(&start, "b")).unwrap();
        assert_eq!(first.revision(), 1);
        assert_eq!(first.status(), JoinStatus::Pending);
        assert_eq!(first.remaining(), 2);
        assert_eq!(first.pending_branches(), ["a", "c"]);
        assert!(first.branch_received("b"));
        assert!(!first.branch_received("a"));
        assert_eq!(first.receipts()[0].branch(), "b");
        assert_eq!(first.receipts()[0].key(), tok(&first, "b").as_str());
        let second = first.receive(1, &scope(), "a", &tok(&first, "a")).unwrap();
        assert_eq!(second.revision(), 2);
        assert_eq!(second.status(), JoinStatus::Pending);
        assert_eq!(second.pending_branches(), ["c"]);
        let joined = second.receive(2, &scope(), "c", &tok(&second, "c")).unwrap();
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
        let orders: [[&str; 3]; 6] = [
            ["a", "b", "c"],
            ["a", "c", "b"],
            ["b", "a", "c"],
            ["b", "c", "a"],
            ["c", "a", "b"],
            ["c", "b", "a"],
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
        let applied = start.receive(0, &scope(), "a", &tok(&start, "a")).unwrap();
        assert_eq!(
            applied.receive(0, &scope(), "a", &tok(&applied, "a")).unwrap(),
            applied
        );
        assert_eq!(
            applied.receive(999, &scope(), "a", &tok(&applied, "a")).unwrap(),
            applied
        );
        let joined = applied
            .receive(1, &scope(), "b", &tok(&applied, "b"))
            .unwrap()
            .receive(2, &scope(), "c", &tok(&applied, "c"))
            .unwrap();
        assert!(joined.is_joined());
        assert_eq!(
            joined.receive(0, &scope(), "a", &tok(&joined, "a")).unwrap(),
            joined
        );
        assert_eq!(
            joined.receive(2, &scope(), "c", &tok(&joined, "c")).unwrap(),
            joined
        );
        assert_eq!(joined.revision(), 3);
    }

    #[test]
    fn stale_duplicate_after_later_receipts_replays_without_change() {
        let stepped = apply(&forked(), &["a", "b"]);
        assert_eq!(
            stepped.receive(0, &scope(), "a", &tok(&stepped, "a")).unwrap(),
            stepped
        );
        assert_eq!(
            stepped.receive(1, &scope(), "b", &tok(&stepped, "b")).unwrap(),
            stepped
        );
        assert_eq!(stepped.revision(), 2);
    }

    #[test]
    fn duplicate_branch_or_key_with_different_counterpart_conflicts() {
        let start = forked();
        let applied = start.receive(0, &scope(), "a", &tok(&start, "a")).unwrap();
        assert_eq!(
            code(applied.receive(1, &scope(), "a", "k9")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(999, &scope(), "a", "k9")),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(1, &scope(), "b", &tok(&applied, "a"))),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(999, &scope(), "b", &tok(&applied, "a"))),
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
        let applied = start.receive(0, &scope(), "a", &tok(&start, "a")).unwrap();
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
        let first_done = first.receive(0, &first_scope, "a", &tok(&first, "a")).unwrap();
        assert!(first_done.is_joined());
        assert_eq!(second.revision(), 0);
        assert!(!second.is_joined());
        assert!(
            second
                .receive(0, &second_scope, "a", &tok(&second, "a"))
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
        let joined = apply(&start, &["a", "b", "c"]);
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
        let applied = start.receive(0, &scope(), "a", &tok(&start, "a")).unwrap();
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
        let partial = apply(&start, &["b", "a"]);
        let json = serde_json::to_string(&partial).unwrap();
        let restored = JoinState::parse(&json).unwrap();
        assert_eq!(restored, partial);
        assert_eq!(restored.resume().unwrap(), partial);
        assert_eq!(restored.pending_branches(), ["c"]);
        assert_eq!(
            restored.receive(0, &scope(), "b", &tok(&restored, "b")).unwrap(),
            restored
        );
        let finished = restored.receive(2, &scope(), "c", &tok(&restored, "c")).unwrap();
        let uninterrupted = apply(&start, &["b", "a", "c"]);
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
        let joined = apply(&start, &["a", "b", "c"]);
        let json = serde_json::to_string(&joined).unwrap();
        assert_eq!(JoinState::parse(&json).unwrap(), joined);
        assert_eq!(JoinState::parse(&json).unwrap().resume().unwrap(), joined);
    }

    #[test]
    fn restart_normalizes_forged_status_and_unsorted_lists() {
        let pair = vec!["a".to_owned(), "b".to_owned()];
        let complete = apply(&JoinState::fork(scope(), &["a", "b"]).unwrap(), &["a", "b"]);
        let mut value = serde_json::to_value(&complete).unwrap();
        value["status"] = serde_json::json!("pending");
        value["expected"] = serde_json::json!(["b", "a"]);
        value["receipts"].as_array_mut().unwrap().reverse();
        let parsed = JoinState::parse(&value.to_string()).unwrap();
        assert_eq!(parsed.expected(), pair.as_slice());
        assert_eq!(parsed.status(), JoinStatus::Joined);
        let branches: Vec<&str> = parsed.receipts().iter().map(|item| item.branch()).collect();
        assert_eq!(branches, ["a", "b"]);
        let incomplete = apply(&JoinState::fork(scope(), &["a", "b"]).unwrap(), &["a"]);
        let mut value = serde_json::to_value(&incomplete).unwrap();
        value["status"] = serde_json::json!("joined");
        let parsed = JoinState::parse(&value.to_string()).unwrap();
        assert_eq!(parsed.status(), JoinStatus::Pending);
        assert_eq!(parsed.pending_branches(), ["b"]);
    }

    #[test]
    fn receive_rejects_forged_states() {
        let duplicate_branch = state(
            &["a", "b"],
            vec![receipt(&["a", "b"], "a"), receipt(&["a", "b"], "a")],
            2,
            JoinStatus::Pending,
        );
        assert_eq!(code(duplicate_branch.resume()), "GRAPH_JOIN_STATE_INVALID");
        assert_eq!(
            code(duplicate_branch.receive(2, &scope(), "b", "k2")),
            "GRAPH_JOIN_STATE_INVALID"
        );
        let mut duplicated = receipt(&["a", "b"], "b");
        duplicated.key = receipt(&["a", "b"], "a").key;
        let duplicate_key = state(
            &["a", "b"],
            vec![receipt(&["a", "b"], "a"), duplicated],
            2,
            JoinStatus::Joined,
        );
        assert_eq!(code(duplicate_key.resume()), "GRAPH_JOIN_STATE_INVALID");
        let stranger = state(&["a"], vec![receipt(&["a"], "ghost")], 1, JoinStatus::Joined);
        assert_eq!(code(stranger.resume()), "GRAPH_JOIN_STATE_INVALID");
        let unsorted = state(&["b", "a"], vec![], 0, JoinStatus::Pending);
        assert_eq!(code(unsorted.resume()), "GRAPH_JOIN_STATE_INVALID");
        let max_revision = state(
            &["a", "b"],
            vec![receipt(&["a", "b"], "a")],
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
            state(&["a", "b"], vec![receipt(&["a", "b"], "a")], 5, JoinStatus::Pending),
            state(&["a", "b"], vec![receipt(&["a", "b"], "a")], 0, JoinStatus::Pending),
            state(&["a", "b"], vec![], 1, JoinStatus::Pending),
            state(
                &["a", "b", "c"],
                vec![receipt(&["a", "b", "c"], "a"), receipt(&["a", "b", "c"], "b")],
                3,
                JoinStatus::Pending,
            ),
        ] {
            assert_eq!(code(mismatched.resume()), "GRAPH_JOIN_STATE_INVALID");
        }
        let forged = state(&["a", "b"], vec![receipt(&["a", "b"], "a")], 5, JoinStatus::Pending);
        assert_eq!(
            code(forged.receive(5, &scope(), "b", "k2")),
            "GRAPH_JOIN_STATE_INVALID"
        );
        let json = r#"{"version":1,"scope":{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"}],"revision":5,"status":"pending"}"#;
        assert!(serde_json::from_str::<JoinState>(json).is_err());
        assert_eq!(code(JoinState::parse(json)), "GRAPH_JOIN_STATE_INVALID");
        let matched = state(&["a", "b"], vec![receipt(&["a", "b"], "a")], 1, JoinStatus::Pending);
        assert_eq!(matched.resume().unwrap(), matched);
    }

    #[test]
    fn persisted_json_matches_1138_trigger_keys_and_denies_foreign_identities() {
        let partial = apply(&forked(), &["b"]);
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
        let instance = instance_of(partial.scope(), partial.expected());
        let token = tok(&partial, "b");
        assert_eq!(
            value["receipts"],
            serde_json::json!([{"branch": "b", "key": token.as_str(), "instance": instance}])
        );
        let receipt_keys: Vec<&str> = value["receipts"][0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut sorted_receipt_keys = receipt_keys;
        sorted_receipt_keys.sort_unstable();
        assert_eq!(sorted_receipt_keys, ["branch", "instance", "key"]);
        assert_eq!(partial.expected(), ["a", "b", "c"]);
        assert!(partial.branch_received("b"));
        assert!(!partial.branch_received("a"));
        assert_eq!(partial.pending_branches(), ["a", "c"]);
        let persisted = format!(r#"{{"version":1,"scope":{{"tenantId":"tenant-1","runId":"run-1","nodeId":"join-1","iteration":0}},"expected":["a","b","c"],"receipts":[{{"branch":"b","key":"{token}","instance":"{instance}"}}],"revision":1,"status":"pending"}}"#);
        assert_eq!(JoinState::parse(&persisted).unwrap(), partial);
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
        assert_eq!(partial.receipts()[0].key(), token.as_str());
    }

    #[test]
    fn receipts_from_different_split_instance_and_nested_run_never_satisfy_join() {
        let partial = apply(&forked(), &["a", "b"]);
        assert_eq!(partial.receipts().len(), 2);
        let others = [
            JoinScope::new("tenant-1", "run-1", "join-1", 1).unwrap(),
            JoinScope::new("tenant-2", "run-1", "join-1", 0).unwrap(),
            JoinScope::new("tenant-1", "run-nested-1", "join-1", 0).unwrap(),
            JoinScope::new("tenant-1", "run-1", "join-2", 0).unwrap(),
        ];
        for other in &others {
            let mut spliced = JoinState::fork(other.clone(), &["a", "b", "c"]).unwrap();
            spliced.receipts = partial.receipts().to_vec();
            spliced.revision = 2;
            assert_eq!(code(spliced.resume()), "GRAPH_JOIN_STATE_INVALID");
            assert_eq!(
                code(spliced.receive(2, other, "c", "k3")),
                "GRAPH_JOIN_STATE_INVALID"
            );
            let json = serde_json::to_string(&spliced).unwrap();
            assert_eq!(code(JoinState::parse(&json)), "GRAPH_JOIN_STATE_INVALID");
        }
        let mut smaller = JoinState::fork(scope(), &["a", "b"]).unwrap();
        smaller.receipts = partial.receipts().to_vec();
        smaller.revision = 2;
        assert_eq!(code(smaller.resume()), "GRAPH_JOIN_STATE_INVALID");
        let json = serde_json::to_string(&smaller).unwrap();
        assert_eq!(code(JoinState::parse(&json)), "GRAPH_JOIN_STATE_INVALID");
        assert_eq!(
            JoinState::parse(&serde_json::to_string(&partial).unwrap()).unwrap(),
            partial
        );
        for other in &others {
            let fresh = JoinState::fork(other.clone(), &["a", "b", "c"]).unwrap();
            assert_eq!(
                code(fresh.receive(0, other, "a", &tok(&partial, "a"))),
                "GRAPH_JOIN_SCOPE_MISMATCH"
            );
            assert_eq!(
                code(fresh.receive(0, other, "a", "k1")),
                "GRAPH_JOIN_SCOPE_MISMATCH"
            );
            assert_eq!(
                code(fresh.receive(0, other, "a", &tok(&fresh, "b"))),
                "GRAPH_JOIN_SCOPE_MISMATCH"
            );
        }
        let mut unstamped = partial.receipts()[0].clone();
        unstamped.instance = String::new();
        let mut blank = JoinState::fork(scope(), &["a", "b", "c"]).unwrap();
        blank.receipts = vec![unstamped];
        blank.revision = 1;
        assert_eq!(code(blank.resume()), "GRAPH_JOIN_STATE_INVALID");
        assert_eq!(
            code(blank.receive(1, &scope(), "b", &tok(&blank, "b"))),
            "GRAPH_JOIN_STATE_INVALID"
        );
        let mut value = serde_json::to_value(&partial).unwrap();
        value["receipts"][0]
            .as_object_mut()
            .unwrap()
            .remove("instance");
        assert_eq!(
            code(JoinState::parse(&value.to_string())),
            "GRAPH_JOIN_STATE_INVALID"
        );
        let nested = JoinScope::new("tenant-1", "run-nested-1", "join-1", 0).unwrap();
        let nested_state = JoinState::fork(nested.clone(), &["a", "b", "c"]).unwrap();
        let own = nested_state
            .receive(0, &nested, "a", &tok(&nested_state, "a"))
            .unwrap();
        assert_eq!(
            own.receipts()[0].instance,
            instance_of(own.scope(), own.expected())
        );
        assert_eq!(own.receipts()[0].key(), tok(&own, "a").as_str());
    }

    #[test]
    fn forged_arrival_from_other_split_generation_rejected_for_same_branch() {
        let other = JoinState::fork(scope(), &["a", "b"]).unwrap();
        let forged = tok(&other, "a");
        let start = forked();
        assert_eq!(
            code(start.receive(0, &scope(), "a", &forged)),
            "GRAPH_JOIN_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(other.receive(0, &scope(), "a", &tok(&start, "a"))),
            "GRAPH_JOIN_SCOPE_MISMATCH"
        );
        let applied = start.receive(0, &scope(), "a", &tok(&start, "a")).unwrap();
        assert_eq!(
            applied.receive(999, &scope(), "a", &tok(&applied, "a")).unwrap(),
            applied
        );
        assert_eq!(
            code(applied.receive(1, &scope(), "a", &forged)),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.receive(999, &scope(), "a", &forged)),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        assert_eq!(applied.revision(), 1);
        assert_eq!(applied.pending_branches(), ["b", "c"]);
    }

    #[test]
    fn restart_at_same_clock_tick_keeps_epoch_fencing_and_monotonic_revision() {
        let start = forked();
        let partial = apply(&start, &["a"]);
        let json = serde_json::to_string(&partial).unwrap();
        let restored = JoinState::parse(&json).unwrap();
        let restarted_again = JoinState::parse(&json).unwrap().resume().unwrap();
        assert_eq!(restored, partial);
        assert_eq!(restarted_again, partial);
        assert_eq!(serde_json::to_string(&restored).unwrap(), json);
        assert_eq!(tok(&restored, "b"), tok(&partial, "b"));
        assert_eq!(
            restored.receive(0, &scope(), "a", &tok(&restored, "a")).unwrap(),
            restored
        );
        assert_eq!(
            code(restored.receive(0, &scope(), "b", &tok(&restored, "b"))),
            "GRAPH_JOIN_REVISION_CONFLICT"
        );
        let next_scope = JoinScope::new("tenant-1", "run-1", "join-1", 1).unwrap();
        let next_epoch = JoinState::fork(next_scope, &["a", "b", "c"]).unwrap();
        assert_eq!(
            code(restored.receive(1, &scope(), "b", &tok(&next_epoch, "b"))),
            "GRAPH_JOIN_SCOPE_MISMATCH"
        );
        let stepped = restored
            .receive(1, &scope(), "b", &tok(&restored, "b"))
            .unwrap();
        assert_eq!(stepped.revision(), 2);
        let finished = stepped
            .receive(2, &scope(), "c", &tok(&stepped, "c"))
            .unwrap();
        assert!(finished.is_joined());
        assert_eq!(finished.revision(), 3);
        assert_eq!(finished, apply(&start, &["a", "b", "c"]));
    }

    #[test]
    fn persisted_duplicate_predecessor_receipts_never_parse_as_full_arrival() {
        let pair = JoinState::fork(scope(), &["a", "b"]).unwrap();
        let first = pair.receive(0, &scope(), "a", &tok(&pair, "a")).unwrap();
        let mut value = serde_json::to_value(&first).unwrap();
        value["receipts"] = serde_json::json!([
            value["receipts"][0].clone(),
            value["receipts"][0].clone()
        ]);
        value["revision"] = serde_json::json!(2);
        value["status"] = serde_json::json!("joined");
        let json = value.to_string();
        assert!(serde_json::from_str::<JoinState>(&json).is_err());
        assert_eq!(code(JoinState::parse(&json)), "GRAPH_JOIN_STATE_INVALID");
    }
}
