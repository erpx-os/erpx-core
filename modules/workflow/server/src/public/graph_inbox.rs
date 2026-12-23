pub use crate::application::graph_inbox::{
    AuthorityPort, DecideArgs, Decided, InboxFuture, MAX_OPEN, ResumeArgs, decide,
    decide_and_resume, open, open_live, resolve, resume, suspend,
};
pub use crate::domain::graph_approval::EnterArgs;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::graph::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};
    use crate::public::graph_approval::{
        ApprovalDecision, ApprovalScope, ApprovalState, ApprovalStatus,
    };
    use crate::public::graph_run::{CheckpointScope, CheckpointState, GraphPin};
    use crate::public::task_decision::TaskDecisionAuthority;
    use erpx_platform_shared_server::public::BusinessError;

    struct Bound {
        user: &'static str,
    }

    impl AuthorityPort for Bound {
        fn current<'a>(
            &'a mut self,
            state: &'a ApprovalState,
            decider: &'a str,
        ) -> InboxFuture<'a, TaskDecisionAuthority> {
            Box::pin(async move { Ok(resolve(state, decider, self.user == decider)) })
        }
    }

    fn document() -> GraphDocument {
        GraphDocument::new(
            vec![
                GraphNode {
                    id: "s".into(),
                    kind: NodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "a".into(),
                    kind: NodeKind::Approval,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "e".into(),
                    kind: NodeKind::End,
                    label: None,
                    config: None,
                },
            ],
            vec![
                GraphEdge {
                    id: "e1".into(),
                    from: "s".into(),
                    to: "a".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "a".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn scope() -> ApprovalScope {
        ApprovalScope::new("tenant-1", "run-1", "a", 0).unwrap()
    }

    fn cp_scope() -> CheckpointScope {
        CheckpointScope::new("tenant-1", "run-1").unwrap()
    }

    fn waiting() -> CheckpointState {
        let pin = GraphPin::from_document("graph-1", 7, &document()).unwrap();
        CheckpointState::new(cp_scope(), pin, "a").unwrap()
    }

    fn suspended() -> ApprovalState {
        suspend(EnterArgs {
            scope: scope(),
            checkpoint: &waiting(),
            approver_user_id: "approver-1",
            approver_pool: &["pool-1"],
            requester_user_id: "requester-1",
            assignee_user_id: Some("assignee-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap()
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[tokio::test]
    async fn bound_port_decides_and_forged_decider_is_denied() {
        let mut port = Bound { user: "approver-1" };
        let state = decide(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(state.status(), ApprovalStatus::Approved);
        assert_eq!(state.decided_by(), Some("approver-1"));
        let mut forged = Bound { user: "attacker-1" };
        assert_eq!(
            code(
                decide(
                    &mut forged,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!resolve(&suspended(), "stranger-1", true).can_decide);
        assert!(!resolve(&suspended(), "approver-1", false).can_decide);
    }

    #[test]
    fn open_is_tenant_scoped_bounded_and_actionable_only() {
        assert_eq!(MAX_OPEN, 100);
        let states = vec![suspended()];
        let list = open(&states, "tenant-1", "approver-1", 150, MAX_OPEN).unwrap();
        assert_eq!(list.len(), 1);
        assert!(
            open(&states, "tenant-2", "approver-1", 150, MAX_OPEN)
                .unwrap()
                .is_empty()
        );
        assert!(
            open(&states, "tenant-1", "stranger-1", 150, MAX_OPEN)
                .unwrap()
                .is_empty()
        );
        assert!(
            open(&states, "tenant-1", "requester-1", 150, MAX_OPEN)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            code(open(&states, "tenant-1", "approver-1", 150, 0)),
            "GRAPH_INBOX_INVALID"
        );
        assert_eq!(
            code(open(&states, "tenant-1", "approver-1", 150, MAX_OPEN + 1)),
            "GRAPH_INBOX_INVALID"
        );
    }

    #[tokio::test]
    async fn decide_and_resume_returns_decided_with_completed_checkpoint() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        assert_eq!(
            code(resume(
                &suspended(),
                &running,
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_NOT_DECIDED"
        );
        let mut port = Bound { user: "pool-1" };
        let decided: Decided = decide_and_resume(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "pool-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &running,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(decided.approval.status(), ApprovalStatus::Approved);
        assert_eq!(decided.approval.decided_by(), Some("pool-1"));
        assert_eq!(decided.checkpoint.current_node(), Some("e"));
        assert!(decided.checkpoint.is_completed("a"));
        assert_eq!(decided.resume_error, None);
    }
}
