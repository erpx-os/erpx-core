use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_loop::{
    GraphLoop, GraphLoopAdvance, GraphLoopComplete, GraphLoopScope, LoopOperation, LoopStatus,
    PgGraphLoopStore,
};

use erpx_workflow_server::public::graph_loop::{AddLoopArgs, AdvanceLoopArgs, CompleteLoopArgs};
type Error = PgTransactionError<BusinessError>;

const MAX_ID_CHARS: usize = 128;
const MAX_ITERATIONS: u32 = 100_000;
const MAX_SEQ: u64 = 9_007_199_254_740_991;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_INVALID",
        "A scoped graph loop with a valid owner, loop, key, limit, and time is required.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn ok_token(value: &str) -> bool {
    (16..=200).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

fn check_scope(scope: &GraphLoopScope) -> Result<(), Error> {
    scope.validate()?;
    Ok(())
}

fn check_loop(loop_id: &str) -> Result<(), Error> {
    if ok_id(loop_id) {
        Ok(())
    } else {
        Err(invalid().into())
    }
}

fn check_add(
    owner_token: &str,
    expected_revision: u64,
    loop_id: &str,
    limit: u32,
    now: i64,
) -> Result<(), Error> {
    if ok_token(owner_token)
        && ok_id(loop_id)
        && (1..=MAX_ITERATIONS).contains(&limit)
        && now > 0
        && expected_revision <= MAX_SEQ
    {
        Ok(())
    } else {
        Err(invalid().into())
    }
}

fn check_step(
    owner_token: &str,
    expected_revision: u64,
    loop_id: &str,
    key: &str,
    now: i64,
) -> Result<(), Error> {
    if ok_token(owner_token)
        && ok_id(loop_id)
        && ok_id(key)
        && now > 0
        && expected_revision <= MAX_SEQ
    {
        Ok(())
    } else {
        Err(invalid().into())
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_LOOP_NOT_FOUND",
        "The graph loop does not exist in this scope.",
    )
}

fn stale_revision() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_LOOP_REVISION_CONFLICT",
        "The graph loop changed; reload the persisted loop and retry the transition.",
    )
}

fn cursor_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_LOOP_CURSOR_MISMATCH",
        "The expected node is not the persisted current node; arbitrary advance is rejected.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_TERMINATED",
        "The graph run or loop has already finished.",
    )
}

fn pin_ok(
    persisted: &GraphLoop,
    expected_revision: u64,
    expected_node: Option<&str>,
    operation: LoopOperation,
    key: &str,
) -> Result<(), Error> {
    if persisted.iteration > persisted.limit {
        return Err(terminated().into());
    }
    let same_key = persisted.last_key.as_deref() == Some(key);
    let replay = same_key && persisted.last_operation == Some(operation);
    let run_terminal = matches!(
        persisted.run_status.as_str(),
        "completed" | "failed" | "cancelled"
    );
    if run_terminal {
        if persisted.run_revision != expected_revision {
            return Err(stale_revision().into());
        }
        if replay {
            return Ok(());
        }
        if persisted.cursor_node.as_deref() != expected_node {
            return Err(cursor_mismatch().into());
        }
        return Err(terminated().into());
    }
    if replay {
        return Ok(());
    }
    if same_key {
        return Err(stale_revision().into());
    }
    if persisted.run_revision != expected_revision {
        return Err(stale_revision().into());
    }
    if persisted.cursor_node.as_deref() != expected_node {
        return Err(cursor_mismatch().into());
    }
    if persisted.status != LoopStatus::Active || persisted.remaining() == 0 {
        return Err(terminated().into());
    }
    Ok(())
}

#[derive(Clone)]
pub struct GraphLoopAdapter {
    unit: PgUnitOfWork,
    store: PgGraphLoopStore,
}

impl GraphLoopAdapter {
    pub fn new(unit: PgUnitOfWork) -> Self {
        Self {
            unit,
            store: PgGraphLoopStore::new(),
        }
    }

    pub async fn load(
        &self,
        scope: &GraphLoopScope,
        loop_id: &str,
    ) -> Result<Option<GraphLoop>, Error> {
        check_scope(scope)?;
        check_loop(loop_id)?;
        let store = self.store;
        let scope = scope.clone();
        let loop_id = loop_id.to_owned();
        self.unit
            .run(TransactionOptions::default(), move |connection| {
                let scope = scope.clone();
                let loop_id = loop_id.clone();
                Box::pin(async move { store.load_loop(connection, &scope, &loop_id).await })
            })
            .await
    }

    pub async fn list(&self, scope: &GraphLoopScope) -> Result<Option<Vec<GraphLoop>>, Error> {
        check_scope(scope)?;
        let store = self.store;
        let scope = scope.clone();
        self.unit
            .run(TransactionOptions::default(), move |connection| {
                let scope = scope.clone();
                Box::pin(async move { store.list_loops(connection, &scope).await })
            })
            .await
    }

    pub async fn resume(
        &self,
        scope: &GraphLoopScope,
        loop_id: &str,
    ) -> Result<Option<GraphLoop>, Error> {
        self.load(scope, loop_id).await
    }

    pub async fn add(
        &self,
        scope: &GraphLoopScope,
        owner_token: &str,
        expected_revision: u64,
        loop_id: &str,
        limit: u32,
        now: i64,
    ) -> Result<GraphLoop, Error> {
        check_scope(scope)?;
        check_add(owner_token, expected_revision, loop_id, limit, now)?;
        let store = self.store;
        let scope = scope.clone();
        let owner_token = owner_token.to_owned();
        let loop_id = loop_id.to_owned();
        self.unit
            .run(TransactionOptions::default(), move |connection| {
                let scope = scope.clone();
                let owner_token = owner_token.clone();
                let loop_id = loop_id.clone();
                Box::pin(async move {
                    store
                        .add_loop(
                            connection,
                            AddLoopArgs {
                                scope: &scope,
                                owner_token: &owner_token,
                                expected_revision,
                                loop_id: &loop_id,
                                limit,
                                now,
                            },
                        )
                        .await
                })
            })
            .await
    }

    pub async fn advance(
        &self,
        scope: &GraphLoopScope,
        owner_token: &str,
        expected_revision: u64,
        expected_node: Option<&str>,
        loop_id: &str,
        key: &str,
        now: i64,
    ) -> Result<(GraphLoop, GraphLoopAdvance), Error> {
        self.transition(
            scope,
            owner_token,
            expected_revision,
            expected_node,
            loop_id,
            key,
            LoopOperation::Advance,
            now,
        )
        .await
        .map(|(loop_, replayed)| {
            let outcome = if replayed {
                GraphLoopAdvance::Replayed
            } else {
                GraphLoopAdvance::Advanced
            };
            (loop_, outcome)
        })
    }

    pub async fn complete(
        &self,
        scope: &GraphLoopScope,
        owner_token: &str,
        expected_revision: u64,
        expected_node: Option<&str>,
        loop_id: &str,
        key: &str,
        now: i64,
    ) -> Result<(GraphLoop, GraphLoopComplete), Error> {
        self.transition(
            scope,
            owner_token,
            expected_revision,
            expected_node,
            loop_id,
            key,
            LoopOperation::Complete,
            now,
        )
        .await
        .map(|(loop_, replayed)| {
            let outcome = if replayed {
                GraphLoopComplete::Replayed
            } else {
                GraphLoopComplete::Completed
            };
            (loop_, outcome)
        })
    }

    async fn transition(
        &self,
        scope: &GraphLoopScope,
        owner_token: &str,
        expected_revision: u64,
        expected_node: Option<&str>,
        loop_id: &str,
        key: &str,
        operation: LoopOperation,
        now: i64,
    ) -> Result<(GraphLoop, bool), Error> {
        check_scope(scope)?;
        check_step(owner_token, expected_revision, loop_id, key, now)?;
        let store = self.store;
        let scope = scope.clone();
        let owner_token = owner_token.to_owned();
        let loop_id = loop_id.to_owned();
        let key = key.to_owned();
        let expected_node = expected_node.map(str::to_owned);
        self.unit
            .run(TransactionOptions::default(), move |connection| {
                let scope = scope.clone();
                let owner_token = owner_token.clone();
                let loop_id = loop_id.clone();
                let key = key.clone();
                let expected_node = expected_node.clone();
                Box::pin(async move {
                    let persisted = store
                        .load_loop(connection, &scope, &loop_id)
                        .await?
                        .ok_or_else(|| Error::Business(not_found()))?;
                    pin_ok(
                        &persisted,
                        expected_revision,
                        expected_node.as_deref(),
                        operation,
                        &key,
                    )?;
                    match operation {
                        LoopOperation::Advance => {
                            let (restored, outcome) = store
                                .advance_loop(
                                    connection,
                                    AdvanceLoopArgs {
                                        scope: &scope,
                                        owner_token: &owner_token,
                                        expected_revision,
                                        loop_id: &loop_id,
                                        key: &key,
                                        now,
                                    },
                                )
                                .await?;
                            Ok((restored, outcome == GraphLoopAdvance::Replayed))
                        }
                        LoopOperation::Complete => {
                            let (restored, outcome) = store
                                .complete_loop(
                                    connection,
                                    CompleteLoopArgs {
                                        scope: &scope,
                                        owner_token: &owner_token,
                                        expected_revision,
                                        loop_id: &loop_id,
                                        key: &key,
                                        now,
                                    },
                                )
                                .await?;
                            Ok((restored, outcome == GraphLoopComplete::Replayed))
                        }
                    }
                })
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use erpx_workflow_server::public::graph_loop::LoopStatus;

    fn sample() -> GraphLoop {
        GraphLoop {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-key-1".to_owned(),
            loop_id: "loop-1".to_owned(),
            iteration: 2,
            limit: 3,
            revision: 2,
            status: LoopStatus::Active,
            last_key: Some("k2".to_owned()),
            last_operation: Some(LoopOperation::Advance),
            run_revision: 7,
            cursor_node: Some("review".to_owned()),
            lease_fence: 4,
            run_status: "running".to_owned(),
            updated_at: 200,
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, Error>) -> &'static str {
        match result.unwrap_err() {
            Error::Business(error) => error.code,
            Error::Persistence(_) => "PERSISTENCE",
        }
    }

    #[test]
    fn pin_accepts_exact_revision_and_node_from_persisted_budget() {
        let persisted = sample();
        assert_eq!(persisted.remaining(), 1);
        pin_ok(&persisted, 7, Some("review"), LoopOperation::Advance, "k3").unwrap();
    }

    #[test]
    fn pin_rejects_stale_revision_and_arbitrary_node() {
        let persisted = sample();
        assert_eq!(
            code(pin_ok(
                &persisted,
                6,
                Some("review"),
                LoopOperation::Advance,
                "k3"
            )),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        assert_eq!(
            code(pin_ok(
                &persisted,
                7,
                Some("ship"),
                LoopOperation::Advance,
                "k3"
            )),
            "GRAPH_LOOP_CURSOR_MISMATCH"
        );
        assert_eq!(
            code(pin_ok(&persisted, 7, None, LoopOperation::Advance, "k3")),
            "GRAPH_LOOP_CURSOR_MISMATCH"
        );
    }

    #[test]
    fn pin_preserves_replay_with_same_key_and_operation() {
        let persisted = sample();
        pin_ok(
            &persisted,
            6,
            Some("elsewhere"),
            LoopOperation::Advance,
            "k2",
        )
        .unwrap();
        assert_eq!(
            code(pin_ok(
                &persisted,
                7,
                Some("ship"),
                LoopOperation::Complete,
                "k2"
            )),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
    }

    #[test]
    fn pin_denies_prior_iteration_key_reused_for_other_operation() {
        let persisted = sample();
        for revision in [6, 7] {
            assert_eq!(
                code(pin_ok(
                    &persisted,
                    revision,
                    Some("review"),
                    LoopOperation::Complete,
                    "k2"
                )),
                "GRAPH_LOOP_REVISION_CONFLICT",
                "{revision}"
            );
        }
        pin_ok(
            &persisted,
            6,
            Some("review"),
            LoopOperation::Advance,
            "k2",
        )
        .unwrap();
        assert_eq!(persisted.iteration, 2);
        assert_eq!(persisted.limit, 3);
        assert_eq!(persisted.remaining(), 1);
    }

    #[test]
    fn pin_at_limit_preserves_budget_and_denies_new_effects() {
        let mut persisted = sample();
        persisted.iteration = 3;
        persisted.status = LoopStatus::Exhausted;
        persisted.validate().unwrap();
        assert_eq!(persisted.remaining(), 0);
        for operation in [LoopOperation::Advance, LoopOperation::Complete] {
            assert_eq!(
                code(pin_ok(&persisted, 7, Some("review"), operation, "k3")),
                "GRAPH_LOOP_TERMINATED"
            );
        }
        pin_ok(
            &persisted,
            6,
            Some("review"),
            LoopOperation::Advance,
            "k2",
        )
        .unwrap();
        assert_eq!(
            code(pin_ok(
                &persisted,
                7,
                Some("review"),
                LoopOperation::Complete,
                "k2"
            )),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        assert_eq!(persisted.iteration, 3);
        assert_eq!(persisted.limit, 3);
    }

    #[test]
    fn step_rejects_invalid_key_or_owner_before_reads() {
        let owner = "owner-token-123456";
        assert_eq!(owner.chars().count(), 18);
        check_step(owner, 7, "loop-1", "k3", 300).unwrap();
        for key in ["", "has space", "tab\tkey", "line\nkey"] {
            assert_eq!(
                code(check_step(owner, 7, "loop-1", key, 300)),
                "GRAPH_LOOP_INVALID"
            );
        }
        assert_eq!(
            code(check_step(owner, 7, "loop-1", &"x".repeat(129), 300)),
            "GRAPH_LOOP_INVALID"
        );
        check_step(owner, 7, "loop-1", &"x".repeat(128), 300).unwrap();
        let short = "x".repeat(15);
        let long = "x".repeat(201);
        for bad_owner in ["short-owner", short.as_str(), long.as_str()] {
            assert_eq!(
                code(check_step(bad_owner, 7, "loop-1", "k3", 300)),
                "GRAPH_LOOP_INVALID"
            );
        }
        assert_eq!(
            code(check_step("owner-token-12345\u{7}", 7, "loop-1", "k3", 300)),
            "GRAPH_LOOP_INVALID"
        );
        check_step(&"o".repeat(16), 7, "loop-1", "k3", 300).unwrap();
        check_step(&"o".repeat(200), 7, "loop-1", "k3", 300).unwrap();
        assert_eq!(
            code(check_step(owner, 7, "", "k3", 300)),
            "GRAPH_LOOP_INVALID"
        );
        assert_eq!(
            code(check_step(owner, 7, "loop-1", "k3", 0)),
            "GRAPH_LOOP_INVALID"
        );
        assert_eq!(
            code(check_step(owner, MAX_SEQ + 1, "loop-1", "k3", 300)),
            "GRAPH_LOOP_INVALID"
        );
        check_step(owner, MAX_SEQ, "loop-1", "k3", 300).unwrap();
    }

    #[test]
    fn add_rejects_invalid_owner_loop_limit_or_time_before_reads() {
        let owner = "owner-token-123456";
        check_add(owner, 7, "loop-1", 3, 300).unwrap();
        check_add(owner, 7, "loop-1", MAX_ITERATIONS, 300).unwrap();
        let long = "x".repeat(201);
        for bad_owner in ["short-owner", long.as_str()] {
            assert_eq!(
                code(check_add(bad_owner, 7, "loop-1", 3, 300)),
                "GRAPH_LOOP_INVALID"
            );
        }
        assert_eq!(
            code(check_add(owner, 7, "bad loop", 3, 300)),
            "GRAPH_LOOP_INVALID"
        );
        assert_eq!(
            code(check_add(owner, 7, "loop-1", 0, 300)),
            "GRAPH_LOOP_INVALID"
        );
        assert_eq!(
            code(check_add(owner, 7, "loop-1", MAX_ITERATIONS + 1, 300)),
            "GRAPH_LOOP_INVALID"
        );
        assert_eq!(
            code(check_add(owner, 7, "loop-1", 3, 0)),
            "GRAPH_LOOP_INVALID"
        );
        assert_eq!(
            code(check_add(owner, MAX_SEQ + 1, "loop-1", 3, 300)),
            "GRAPH_LOOP_INVALID"
        );
    }

    #[test]
    fn load_rejects_invalid_loop_id_before_reads() {
        check_loop("loop-1").unwrap();
        let long = "x".repeat(129);
        for bad in ["", "has space", long.as_str()] {
            assert_eq!(code(check_loop(bad)), "GRAPH_LOOP_INVALID");
        }
        check_loop(&"x".repeat(128)).unwrap();
    }

    #[test]
    fn pin_rejects_new_effect_on_terminal_run_and_stale_terminal_replay() {
        for status in ["completed", "failed", "cancelled"] {
            let mut persisted = sample();
            persisted.run_status = status.to_owned();
            assert_eq!(
                code(pin_ok(
                    &persisted,
                    7,
                    Some("review"),
                    LoopOperation::Advance,
                    "k3"
                )),
                "GRAPH_LOOP_TERMINATED",
                "{status}"
            );
            assert_eq!(
                code(pin_ok(
                    &persisted,
                    6,
                    Some("review"),
                    LoopOperation::Advance,
                    "k2"
                )),
                "GRAPH_LOOP_REVISION_CONFLICT",
                "{status}"
            );
            pin_ok(&persisted, 7, Some("review"), LoopOperation::Advance, "k2").unwrap();
        }
    }

    #[test]
    fn pin_rejects_new_effect_on_exhausted_or_completed_loop() {
        let mut exhausted = sample();
        exhausted.iteration = 3;
        exhausted.status = LoopStatus::Exhausted;
        assert_eq!(exhausted.remaining(), 0);
        for operation in [LoopOperation::Advance, LoopOperation::Complete] {
            assert_eq!(
                code(pin_ok(&exhausted, 7, Some("review"), operation, "k3")),
                "GRAPH_LOOP_TERMINATED"
            );
        }
        let mut completed = sample();
        completed.status = LoopStatus::Completed;
        completed.last_key = Some("k-done".to_owned());
        completed.last_operation = Some(LoopOperation::Complete);
        assert_eq!(
            code(pin_ok(
                &completed,
                7,
                Some("review"),
                LoopOperation::Advance,
                "k3"
            )),
            "GRAPH_LOOP_TERMINATED"
        );
        assert_eq!(
            code(pin_ok(
                &completed,
                7,
                Some("review"),
                LoopOperation::Complete,
                "k-other"
            )),
            "GRAPH_LOOP_TERMINATED"
        );
        pin_ok(
            &completed,
            7,
            Some("review"),
            LoopOperation::Complete,
            "k-done",
        )
        .unwrap();
        let mut at_limit = sample();
        at_limit.iteration = 3;
        assert_eq!(
            code(pin_ok(
                &at_limit,
                7,
                Some("review"),
                LoopOperation::Advance,
                "k3"
            )),
            "GRAPH_LOOP_TERMINATED"
        );
    }

    #[test]
    fn pin_rejects_replay_when_persisted_counter_exceeds_limit() {
        let mut persisted = sample();
        persisted.iteration = 4;
        assert_eq!(persisted.limit, 3);
        assert_eq!(
            code(pin_ok(
                &persisted,
                7,
                Some("review"),
                LoopOperation::Advance,
                "k2"
            )),
            "GRAPH_LOOP_TERMINATED"
        );
        assert_eq!(
            code(pin_ok(
                &persisted,
                7,
                Some("review"),
                LoopOperation::Advance,
                "k3"
            )),
            "GRAPH_LOOP_TERMINATED"
        );
        assert_eq!(persisted.iteration, 4);
    }

    #[test]
    fn resume_shape_keeps_persisted_budget_and_node() {
        let persisted = sample();
        persisted.validate().unwrap();
        assert_eq!(persisted.cursor_node.as_deref(), Some("review"));
        assert_eq!(persisted.remaining(), 1);
        assert_eq!(persisted.scope().run_key, "run-key-1");
    }
}
