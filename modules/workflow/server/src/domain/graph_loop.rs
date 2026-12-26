use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_ITERATIONS: u32 = 100_000;
pub const MAX_ID_CHARS: usize = 128;

fn invalid_limit() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_LIMIT_INVALID",
        "Provide a loop iteration limit between 1 and 100000.",
    )
}

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_INPUT_INVALID",
        "Provide a valid loop id and transition key.",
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
        "GRAPH_LOOP_REVISION_CONFLICT",
        "Reload the loop state and retry the transition.",
    )
}

fn limit_reached() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_LIMIT_REACHED",
        "The loop iteration budget is exhausted.",
    )
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_OVERFLOW",
        "The loop counter cannot advance further.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid("GRAPH_LOOP_TERMINATED", "The loop has already finished.")
}

fn corrupt() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_STATE_INVALID",
        "Provide a valid persisted loop state.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopStatus {
    Active,
    Completed,
    Exhausted,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopOperation {
    Advance,
    Complete,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawLoopState")]
pub struct LoopState {
    version: u32,
    loop_id: String,
    iteration: u32,
    limit: u32,
    revision: u64,
    status: LoopStatus,
    last_key: Option<String>,
    last_operation: Option<LoopOperation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawLoopState {
    version: u32,
    loop_id: String,
    iteration: u32,
    limit: u32,
    revision: u64,
    status: LoopStatus,
    last_key: Option<String>,
    last_operation: Option<LoopOperation>,
}

impl TryFrom<RawLoopState> for LoopState {
    type Error = BusinessError;

    fn try_from(raw: RawLoopState) -> Result<Self, BusinessError> {
        let state = Self {
            version: raw.version,
            loop_id: raw.loop_id,
            iteration: raw.iteration,
            limit: raw.limit,
            revision: raw.revision,
            status: raw.status,
            last_key: raw.last_key,
            last_operation: raw.last_operation,
        };
        state.resume()
    }
}

impl LoopState {
    pub fn new(loop_id: &str, limit: u32) -> Result<Self, BusinessError> {
        if !valid_id(loop_id) {
            return Err(invalid_input());
        }
        if limit == 0 || limit > MAX_ITERATIONS {
            return Err(invalid_limit());
        }
        Ok(Self {
            version: SCHEMA_VERSION,
            loop_id: loop_id.to_owned(),
            iteration: 0,
            limit,
            revision: 0,
            status: LoopStatus::Active,
            last_key: None,
            last_operation: None,
        })
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        let raw: RawLoopState = serde_json::from_str(json).map_err(|_| corrupt())?;
        Self::try_from(raw)
    }

    pub fn resume(&self) -> Result<Self, BusinessError> {
        self.validate()?;
        let mut next = self.clone();
        if next.status == LoopStatus::Active && next.iteration >= next.limit {
            next.status = LoopStatus::Exhausted;
        }
        Ok(next)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        let paired = match (self.last_key.as_deref(), self.last_operation, self.status) {
            (None, None, _) => true,
            (
                Some(key),
                Some(LoopOperation::Advance),
                LoopStatus::Active | LoopStatus::Exhausted,
            ) => valid_id(key),
            (Some(key), Some(LoopOperation::Complete), LoopStatus::Completed) => valid_id(key),
            _ => false,
        };
        if !paired
            || !valid_id(&self.loop_id)
            || !(1..=MAX_ITERATIONS).contains(&self.limit)
            || self.iteration > self.limit
        {
            return Err(corrupt());
        }
        Ok(())
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn loop_id(&self) -> &str {
        &self.loop_id
    }

    pub fn iteration(&self) -> u32 {
        self.iteration
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn status(&self) -> LoopStatus {
        self.status
    }

    pub fn last_key(&self) -> Option<&str> {
        self.last_key.as_deref()
    }

    pub fn last_operation(&self) -> Option<LoopOperation> {
        self.last_operation
    }

    pub fn remaining(&self) -> u32 {
        self.limit.saturating_sub(self.iteration)
    }

    pub fn advance(&self, expected_revision: u64, key: &str) -> Result<Self, BusinessError> {
        let state = self.resume()?;
        if state.guard(LoopOperation::Advance, expected_revision, key)? {
            return Ok(state);
        }
        let iteration = state.iteration.checked_add(1).ok_or_else(overflow)?;
        if state.iteration >= state.limit {
            return Err(limit_reached());
        }
        let revision = state.revision.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.iteration = iteration;
        next.revision = revision;
        next.status = if iteration >= state.limit {
            LoopStatus::Exhausted
        } else {
            LoopStatus::Active
        };
        next.last_key = Some(key.to_owned());
        next.last_operation = Some(LoopOperation::Advance);
        Ok(next)
    }

    pub fn complete(&self, expected_revision: u64, key: &str) -> Result<Self, BusinessError> {
        let state = self.resume()?;
        if state.guard(LoopOperation::Complete, expected_revision, key)? {
            return Ok(state);
        }
        let revision = state.revision.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.revision = revision;
        next.status = LoopStatus::Completed;
        next.last_key = Some(key.to_owned());
        next.last_operation = Some(LoopOperation::Complete);
        Ok(next)
    }

    fn guard(
        &self,
        operation: LoopOperation,
        expected_revision: u64,
        key: &str,
    ) -> Result<bool, BusinessError> {
        if !valid_id(key) {
            return Err(invalid_input());
        }
        if self.last_key.as_deref() == Some(key) {
            return if self.last_operation == Some(operation) {
                Ok(true)
            } else {
                Err(conflict())
            };
        }
        if expected_revision != self.revision {
            return Err(conflict());
        }
        if self.status != LoopStatus::Active {
            return Err(terminated());
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(iteration: u32, limit: u32, revision: u64, status: LoopStatus) -> LoopState {
        LoopState {
            version: SCHEMA_VERSION,
            loop_id: "loop-1".to_owned(),
            iteration,
            limit,
            revision,
            status,
            last_key: None,
            last_operation: None,
        }
    }

    fn code(result: Result<LoopState, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[test]
    fn new_rejects_zero_and_excessive_limits() {
        assert_eq!(
            code(LoopState::new("loop-1", 0)),
            "GRAPH_LOOP_LIMIT_INVALID"
        );
        assert_eq!(
            code(LoopState::new("loop-1", MAX_ITERATIONS + 1)),
            "GRAPH_LOOP_LIMIT_INVALID"
        );
        assert_eq!(
            code(LoopState::new("loop-1", u32::MAX)),
            "GRAPH_LOOP_LIMIT_INVALID"
        );
    }

    #[test]
    fn new_accepts_limit_bounds() {
        let single = LoopState::new("loop-1", 1).unwrap();
        assert_eq!(single.version(), SCHEMA_VERSION);
        assert_eq!(single.loop_id(), "loop-1");
        assert_eq!(single.iteration(), 0);
        assert_eq!(single.limit(), 1);
        assert_eq!(single.revision(), 0);
        assert_eq!(single.status(), LoopStatus::Active);
        assert_eq!(single.last_key(), None);
        assert_eq!(single.last_operation(), None);
        assert_eq!(single.remaining(), 1);
        let wide = LoopState::new("loop-1", MAX_ITERATIONS).unwrap();
        assert_eq!(wide.remaining(), MAX_ITERATIONS);
    }

    #[test]
    fn new_rejects_invalid_loop_ids() {
        for id in ["", "has space", "tab\tid", "new\nline"] {
            assert_eq!(
                code(LoopState::new(id, 3)),
                "GRAPH_LOOP_INPUT_INVALID",
                "{id:?}"
            );
        }
        let long = "x".repeat(MAX_ID_CHARS + 1);
        assert_eq!(code(LoopState::new(&long, 3)), "GRAPH_LOOP_INPUT_INVALID");
        let exact = "x".repeat(MAX_ID_CHARS);
        assert!(LoopState::new(&exact, 3).is_ok());
    }

    #[test]
    fn advance_spends_budget_and_exhausts_at_limit() {
        let start = LoopState::new("loop-1", 2).unwrap();
        let first = start.advance(0, "k1").unwrap();
        assert_eq!(first.iteration, 1);
        assert_eq!(first.revision, 1);
        assert_eq!(first.status, LoopStatus::Active);
        assert_eq!(first.remaining(), 1);
        assert_eq!(first.last_key(), Some("k1"));
        assert_eq!(first.last_operation(), Some(LoopOperation::Advance));
        let second = first.advance(1, "k2").unwrap();
        assert_eq!(second.iteration, 2);
        assert_eq!(second.revision, 2);
        assert_eq!(second.status, LoopStatus::Exhausted);
        assert_eq!(second.remaining(), 0);
        assert_eq!(code(second.advance(2, "k3")), "GRAPH_LOOP_TERMINATED");
    }

    #[test]
    fn advance_on_active_state_at_limit_is_terminated() {
        let at_limit = state(2, 2, 7, LoopStatus::Active);
        assert_eq!(code(at_limit.advance(7, "k1")), "GRAPH_LOOP_TERMINATED");
        assert_eq!(code(at_limit.complete(7, "k1")), "GRAPH_LOOP_TERMINATED");
    }

    #[test]
    fn advance_replay_with_same_key_returns_same_state() {
        let start = LoopState::new("loop-1", 10).unwrap();
        let applied = start.advance(0, "k1").unwrap();
        let replayed = applied.advance(0, "k1").unwrap();
        assert_eq!(replayed, applied);
        assert_eq!(replayed.iteration, 1);
        assert_eq!(replayed.revision, 1);
    }

    #[test]
    fn replay_after_persisted_release_preserves_consumed_budget() {
        let start = LoopState::new("loop-1", 3).unwrap();
        let first = start.advance(0, "k1").unwrap();
        let persisted = LoopState::parse(&serde_json::to_string(&first).unwrap()).unwrap();
        assert_eq!(persisted, first);
        assert_eq!(persisted.advance(0, "k1").unwrap(), first);
        let second = persisted.advance(1, "k2").unwrap();
        assert_eq!(second.iteration(), 2);
        assert_eq!(second.remaining(), 1);
        let third = second.advance(2, "k3").unwrap();
        assert_eq!(third.status(), LoopStatus::Exhausted);
        let persisted_final =
            LoopState::parse(&serde_json::to_string(&third).unwrap()).unwrap();
        assert_eq!(persisted_final, third);
        let replayed_final = persisted_final.advance(2, "k3").unwrap();
        assert_eq!(replayed_final, third);
        assert_eq!(replayed_final.iteration(), 3);
        assert_eq!(replayed_final.revision(), 3);
        assert_eq!(replayed_final.remaining(), 0);
        assert_eq!(
            code(persisted_final.advance(3, "k4")),
            "GRAPH_LOOP_TERMINATED"
        );
        let done = second.complete(2, "k-done").unwrap();
        let persisted_done = LoopState::parse(&serde_json::to_string(&done).unwrap()).unwrap();
        assert_eq!(persisted_done.complete(2, "k-done").unwrap(), done);
        assert_eq!(persisted_done.iteration(), 2);
        assert_eq!(persisted_done.remaining(), 1);
    }

    #[test]
    fn replay_key_from_other_operation_conflicts() {
        let start = LoopState::new("loop-1", 10).unwrap();
        let stepped = start.advance(0, "k1").unwrap();
        assert_eq!(
            code(stepped.complete(999, "k1")),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        assert_eq!(
            code(stepped.complete(1, "k1")),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        let done = stepped.complete(1, "k2").unwrap();
        assert_eq!(done.last_operation(), Some(LoopOperation::Complete));
        assert_eq!(
            code(done.advance(999, "k2")),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        assert_eq!(code(done.advance(2, "k2")), "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(done.complete(1, "k2").unwrap(), done);
    }

    #[test]
    fn stale_replay_after_later_transition_conflicts_without_reset() {
        let start = LoopState::new("loop-1", 10).unwrap();
        let first = start.advance(0, "k1").unwrap();
        let second = first.advance(1, "k2").unwrap();
        assert_eq!(
            code(second.advance(0, "k1")),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        let third = second.advance(2, "k3").unwrap();
        assert_eq!(third.iteration, 3);
        assert_eq!(third.revision, 3);
        assert_eq!(third.remaining(), 7);
    }

    #[test]
    fn advance_with_stale_or_future_revision_conflicts() {
        let start = LoopState::new("loop-1", 10).unwrap();
        assert_eq!(code(start.advance(9, "k1")), "GRAPH_LOOP_REVISION_CONFLICT");
        let applied = start.advance(0, "k1").unwrap();
        assert_eq!(
            code(applied.advance(0, "k2")),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.advance(5, "k2")),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
    }

    #[test]
    fn complete_terminates_and_replays_idempotently() {
        let start = LoopState::new("loop-1", 10).unwrap();
        let stepped = start.advance(0, "k1").unwrap();
        let done = stepped.complete(1, "k2").unwrap();
        assert_eq!(done.status, LoopStatus::Completed);
        assert_eq!(done.iteration, 1);
        assert_eq!(done.revision, 2);
        assert_eq!(done.complete(1, "k2").unwrap(), done);
        assert_eq!(code(done.advance(2, "k3")), "GRAPH_LOOP_TERMINATED");
        assert_eq!(code(done.complete(2, "k3")), "GRAPH_LOOP_TERMINATED");
    }

    #[test]
    fn transitions_reject_invalid_keys() {
        let start = LoopState::new("loop-1", 10).unwrap();
        for key in ["", "has space", "tab\tkey"] {
            assert_eq!(
                code(start.advance(0, key)),
                "GRAPH_LOOP_INPUT_INVALID",
                "{key:?}"
            );
            assert_eq!(
                code(start.complete(0, key)),
                "GRAPH_LOOP_INPUT_INVALID",
                "{key:?}"
            );
        }
    }

    #[test]
    fn advance_rejects_unsupported_version() {
        let mut stale = state(0, 10, 0, LoopStatus::Active);
        stale.version = SCHEMA_VERSION + 1;
        assert_eq!(code(stale.advance(0, "k1")), "GRAPH_VERSION_UNSUPPORTED");
        assert_eq!(code(stale.complete(0, "k1")), "GRAPH_VERSION_UNSUPPORTED");
    }

    #[test]
    fn advance_overflow_is_rejected_without_wrapping() {
        let forged = state(0, u32::MAX, 0, LoopStatus::Active);
        assert_eq!(code(forged.advance(0, "k1")), "GRAPH_LOOP_STATE_INVALID");
        assert_eq!(code(forged.complete(0, "k1")), "GRAPH_LOOP_STATE_INVALID");
        let max_revision = state(0, 10, u64::MAX, LoopStatus::Active);
        assert_eq!(
            code(max_revision.advance(u64::MAX, "k1")),
            "GRAPH_LOOP_OVERFLOW"
        );
        assert_eq!(
            code(max_revision.complete(u64::MAX, "k1")),
            "GRAPH_LOOP_OVERFLOW"
        );
    }

    #[test]
    fn resume_normalizes_active_at_limit_and_is_idempotent() {
        let at_limit = state(3, 3, 4, LoopStatus::Active);
        let resumed = at_limit.resume().unwrap();
        assert_eq!(resumed.status, LoopStatus::Exhausted);
        assert_eq!(resumed.iteration, 3);
        assert_eq!(resumed.revision, 4);
        assert_eq!(resumed.resume().unwrap(), resumed);
    }

    #[test]
    fn resume_preserves_iteration_revision_and_budget() {
        let start = LoopState::new("loop-1", 10).unwrap();
        let stepped = start.advance(0, "k1").unwrap().advance(1, "k2").unwrap();
        let resumed = stepped.resume().unwrap();
        assert_eq!(resumed, stepped);
        assert_eq!(resumed.iteration, 2);
        assert_eq!(resumed.revision, 2);
        assert_eq!(resumed.remaining(), 8);
        assert_eq!(resumed.last_key(), Some("k2"));
        assert_eq!(resumed.last_operation(), Some(LoopOperation::Advance));
        let finished = resumed.complete(2, "k3").unwrap();
        assert_eq!(finished.resume().unwrap(), finished);
    }

    #[test]
    fn resume_rejects_corrupt_states() {
        let mut cases = vec![
            state(4, 3, 0, LoopStatus::Active),
            state(0, 0, 0, LoopStatus::Active),
            state(0, MAX_ITERATIONS + 1, 0, LoopStatus::Active),
            state(0, 3, 0, LoopStatus::Active),
            state(0, 3, 0, LoopStatus::Active),
        ];
        cases[3].loop_id = "has space".to_owned();
        cases[4].last_key = Some("has space".to_owned());
        cases[4].last_operation = Some(LoopOperation::Advance);
        for case in cases {
            assert_eq!(code(case.resume()), "GRAPH_LOOP_STATE_INVALID");
        }
    }

    #[test]
    fn transitions_reject_forged_states() {
        for forged in [
            state(0, 0, 0, LoopStatus::Active),
            state(0, MAX_ITERATIONS + 1, 0, LoopStatus::Active),
            state(0, u32::MAX, 0, LoopStatus::Active),
            state(4, 3, 0, LoopStatus::Active),
        ] {
            assert_eq!(code(forged.resume()), "GRAPH_LOOP_STATE_INVALID");
            assert_eq!(code(forged.advance(0, "k1")), "GRAPH_LOOP_STATE_INVALID");
            assert_eq!(code(forged.complete(0, "k1")), "GRAPH_LOOP_STATE_INVALID");
        }
        let mut bad_id = state(0, 3, 0, LoopStatus::Active);
        bad_id.loop_id = "has space".to_owned();
        assert_eq!(code(bad_id.advance(0, "k1")), "GRAPH_LOOP_STATE_INVALID");
        let mut orphan = state(0, 3, 0, LoopStatus::Active);
        orphan.last_operation = Some(LoopOperation::Advance);
        assert_eq!(code(orphan.advance(0, "k1")), "GRAPH_LOOP_STATE_INVALID");
        assert_eq!(code(orphan.complete(0, "k1")), "GRAPH_LOOP_STATE_INVALID");
    }

    #[test]
    fn resume_rejects_conflicting_operation_state() {
        let mut completed = state(1, 3, 1, LoopStatus::Completed);
        completed.last_key = Some("k1".to_owned());
        completed.last_operation = Some(LoopOperation::Advance);
        assert_eq!(code(completed.resume()), "GRAPH_LOOP_STATE_INVALID");
        assert_eq!(code(completed.advance(1, "k1")), "GRAPH_LOOP_STATE_INVALID");
        assert_eq!(
            code(completed.complete(1, "k1")),
            "GRAPH_LOOP_STATE_INVALID"
        );
        let mut active = state(1, 3, 1, LoopStatus::Active);
        active.last_key = Some("k1".to_owned());
        active.last_operation = Some(LoopOperation::Complete);
        assert_eq!(code(active.resume()), "GRAPH_LOOP_STATE_INVALID");
        let mut key_only = state(1, 3, 1, LoopStatus::Active);
        key_only.last_key = Some("k1".to_owned());
        assert_eq!(code(key_only.resume()), "GRAPH_LOOP_STATE_INVALID");
    }

    #[test]
    fn deserialize_rejects_forged_states() {
        let forged_limit = r#"{"version":1,"loopId":"loop-1","iteration":0,"limit":4294967295,"revision":0,"status":"active","lastKey":null,"lastOperation":null}"#;
        assert!(serde_json::from_str::<LoopState>(forged_limit).is_err());
        assert_eq!(
            code(LoopState::parse(forged_limit)),
            "GRAPH_LOOP_STATE_INVALID"
        );
        for json in [
            r#"{"version":1,"loopId":"loop-1","iteration":1,"limit":3,"revision":1,"status":"completed","lastKey":"k1","lastOperation":"advance"}"#,
            r#"{"version":1,"loopId":"loop-1","iteration":1,"limit":3,"revision":1,"status":"active","lastKey":"k1","lastOperation":"complete"}"#,
            r#"{"version":1,"loopId":"loop-1","iteration":1,"limit":3,"revision":1,"status":"active","lastKey":"k1","lastOperation":null}"#,
            r#"{"version":1,"loopId":"loop-1","iteration":0,"limit":3,"revision":0,"status":"active","lastKey":null,"lastOperation":"advance"}"#,
            r#"{"version":1,"loopId":"loop-1","iteration":1,"limit":3,"revision":1,"status":"active","lastKey":"k1"}"#,
        ] {
            assert!(serde_json::from_str::<LoopState>(json).is_err(), "{json}");
            assert_eq!(
                code(LoopState::parse(json)),
                "GRAPH_LOOP_STATE_INVALID",
                "{json}"
            );
        }
    }

    #[test]
    fn resume_rejects_unsupported_version() {
        let mut stale = state(0, 3, 0, LoopStatus::Active);
        stale.version = SCHEMA_VERSION + 1;
        assert_eq!(code(stale.resume()), "GRAPH_VERSION_UNSUPPORTED");
    }

    #[test]
    fn remaining_saturates_on_corrupt_counts() {
        assert_eq!(state(5, 3, 0, LoopStatus::Active).remaining(), 0);
        assert_eq!(state(3, 3, 0, LoopStatus::Active).remaining(), 0);
    }

    #[test]
    fn parse_round_trips_through_resume() {
        let start = LoopState::new("loop-1", 10).unwrap();
        let stepped = start.advance(0, "k1").unwrap();
        let json = serde_json::to_string(&stepped).unwrap();
        assert_eq!(LoopState::parse(&json).unwrap(), stepped);
    }

    #[test]
    fn parse_normalizes_active_at_limit() {
        let json = r#"{"version":1,"loopId":"loop-1","iteration":3,"limit":3,"revision":4,"status":"active","lastKey":"k9","lastOperation":"advance"}"#;
        let parsed = LoopState::parse(json).unwrap();
        assert_eq!(parsed.status, LoopStatus::Exhausted);
        assert_eq!(parsed.iteration, 3);
        assert_eq!(parsed.revision, 4);
    }

    #[test]
    fn parse_rejects_malformed_unknown_and_future_states() {
        assert_eq!(code(LoopState::parse("{}")), "GRAPH_LOOP_STATE_INVALID");
        assert_eq!(
            code(LoopState::parse("not json")),
            "GRAPH_LOOP_STATE_INVALID"
        );
        let extra = r#"{"version":1,"loopId":"loop-1","iteration":0,"limit":3,"revision":0,"status":"active","lastKey":null,"lastOperation":null,"surprise":true}"#;
        assert_eq!(code(LoopState::parse(extra)), "GRAPH_LOOP_STATE_INVALID");
        let future = r#"{"version":99,"loopId":"loop-1","iteration":0,"limit":3,"revision":0,"status":"active","lastKey":null,"lastOperation":null}"#;
        assert_eq!(code(LoopState::parse(future)), "GRAPH_VERSION_UNSUPPORTED");
        let over_limit = r#"{"version":1,"loopId":"loop-1","iteration":9,"limit":3,"revision":0,"status":"active","lastKey":null,"lastOperation":null}"#;
        assert_eq!(
            code(LoopState::parse(over_limit)),
            "GRAPH_LOOP_STATE_INVALID"
        );
    }
}
