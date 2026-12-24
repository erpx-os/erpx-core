//! Project twin of the shared worker-startup engine: delegates every
//! operation to `native_r3_learning_worker_startup::engine` with the
//! `projects` consumer (project capabilities, starter/placement
//! tables, proof kinds/markers and `PROJECT_WORKER_` error codes),
//! adapting only the actor/selection types and the proof-insert
//! store port. The orchestration itself lives once, owner-locally,
//! in the learning slice (`createWorkerStartup('projects')` in the
//! retained TypeScript is the same function as `'learn'`).

use super::application::{WorkerStartupEnginePort, WorkerStartupFuture, WorkerStartupStorePort};
use super::domain::{WorkerStartupActor, WorkerStartupSelection};
use crate::adapters::native_r3_learning_worker_startup::{
    LearningWorkerStartupActor, LearningWorkerStartupEnginePort, LearningWorkerStartupSelection,
    LearningWorkerStartupStorePort, WorkerStartupEngine, WsBackend,
};
use serde_json::Value;
use std::sync::Arc;

fn actor(actor: &WorkerStartupActor) -> LearningWorkerStartupActor {
    LearningWorkerStartupActor {
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        permissions: actor.permissions.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        authority: actor.authority.clone(),
        iam: actor.iam.clone(),
        assignment_scope_kind: actor.assignment_scope_kind.clone(),
        assignment_scope_node_id: actor.assignment_scope_node_id.clone(),
    }
}

fn selection(selection: &WorkerStartupSelection) -> LearningWorkerStartupSelection {
    LearningWorkerStartupSelection {
        account_id: selection.account_id.clone(),
        person_id: selection.person_id.clone(),
    }
}

/// Adapts the project proof-insert store onto the shared engine's
/// store port; the statement text itself stays the project twin's
/// (`people_project_worker_*` tables) via the engine's consumer SQL.
struct AdaptWrites(Arc<dyn WorkerStartupStorePort>);

impl LearningWorkerStartupStorePort for AdaptWrites {
    fn execute<'a>(
        &'a self,
        statement: &'a str,
        binds: &'a [Value],
    ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<'a, u64>
    {
        let store = self.0.clone();
        Box::pin(async move { store.execute(statement, binds).await })
    }
}

/// Production `WorkerStartupEnginePort` for the project consumer.
/// Composition mounts it via `WorkerStartupPorts` with the shared
/// `WsBackend` bound for `projects`.
pub struct ProjectWorkerStartupEngine<B: WsBackend + ?Sized> {
    inner: WorkerStartupEngine<B>,
}

impl<B: WsBackend + ?Sized> ProjectWorkerStartupEngine<B> {
    pub fn new(backend: Arc<B>, writes: Arc<dyn WorkerStartupStorePort>) -> Self {
        Self {
            inner: WorkerStartupEngine::projects(backend, Arc::new(AdaptWrites(writes))),
        }
    }
}

impl<B: WsBackend + ?Sized> WorkerStartupEnginePort for ProjectWorkerStartupEngine<B> {
    fn workspace<'a>(
        &'a self,
        who: &'a WorkerStartupActor,
        sel: &'a WorkerStartupSelection,
    ) -> WorkerStartupFuture<'a, Value> {
        let who = actor(who);
        let selection = selection(sel);
        let inner = &self.inner;
        Box::pin(async move { inner.workspace(&who, &selection).await })
    }

    fn accounts<'a>(
        &'a self,
        who: &'a WorkerStartupActor,
        query: &'a str,
    ) -> WorkerStartupFuture<'a, Value> {
        let who = actor(who);
        let inner = &self.inner;
        Box::pin(async move { inner.accounts(&who, query).await })
    }

    fn prepare<'a>(
        &'a self,
        who: &'a WorkerStartupActor,
        body: &'a Value,
        key: &'a str,
    ) -> WorkerStartupFuture<'a, Value> {
        let who = actor(who);
        let inner = &self.inner;
        Box::pin(async move { inner.prepare(&who, body, key).await })
    }

    fn preview<'a>(
        &'a self,
        who: &'a WorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
    ) -> WorkerStartupFuture<'a, Value> {
        let who = actor(who);
        let inner = &self.inner;
        Box::pin(async move { inner.preview(&who, person_id, body).await })
    }

    fn submit<'a>(
        &'a self,
        who: &'a WorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> WorkerStartupFuture<'a, Value> {
        let who = actor(who);
        let inner = &self.inner;
        Box::pin(async move { inner.submit(&who, person_id, body, key).await })
    }

    fn cancel<'a>(
        &'a self,
        who: &'a WorkerStartupActor,
        person_id: &'a str,
        case_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> WorkerStartupFuture<'a, Value> {
        let who = actor(who);
        let inner = &self.inner;
        Box::pin(async move { inner.cancel(&who, person_id, case_id, body, key).await })
    }
}

#[cfg(test)]
mod tests {
    use super::super::postgres::SQL_WORKER_STARTER_INSERT;
    use super::*;
    use crate::adapters::native_r3_learning_worker_startup::{
        WsAccess, WsAccount, WsConsumer, WsDirectoryRequest, WsPurpose, WsState,
    };
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    struct Fake {
        states: Mutex<VecDeque<WsState>>,
        calls: Arc<Mutex<Vec<String>>>,
        receipt: Option<Value>,
        replay: Option<Value>,
    }

    fn blank_state() -> WsState {
        WsState {
            retained_selection: false,
            account: Some(WsAccount {
                id: "acct-1".into(),
                name: "Ada".into(),
                email: "ada@example.com".into(),
                active: true,
                image: "acct-img".into(),
                person_ids: vec![],
            }),
            person: None,
            people: vec![],
            engagement: None,
            engagements: vec![],
            org_image: "org-img".into(),
            nodes: vec![],
            levels: vec![],
            positions: vec![],
            managers: vec![],
            source: None,
            starter_count: 0,
            placements: vec![],
            marked: false,
        }
    }

    impl WsBackend for Fake {
        fn access<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            consumer: WsConsumer,
            _: WsPurpose,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            WsAccess,
        > {
            assert_eq!(consumer, WsConsumer::Projects);
            Box::pin(async move {
                Ok(WsAccess {
                    schema_available: true,
                    active: true,
                    settle: true,
                })
            })
        }

        fn state<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            consumer: WsConsumer,
            _: &'a LearningWorkerStartupSelection,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            WsState,
        > {
            assert_eq!(consumer, WsConsumer::Projects);
            Box::pin(async move {
                Ok(self
                    .states
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("fake state queue"))
            })
        }

        fn active_staff<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Option<String>,
        > {
            Box::pin(async move { Ok(None) })
        }

        fn accounts<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Vec<Value>,
        > {
            Box::pin(async move { Ok(vec![]) })
        }

        fn receipt<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Option<Value>,
        > {
            Box::pin(async move { Ok(self.receipt.clone()) })
        }

        fn source_witness<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            consumer: WsConsumer,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<'a, bool>
        {
            assert_eq!(consumer, WsConsumer::Projects);
            Box::pin(async move { Ok(true) })
        }

        fn placement_witness<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: WsConsumer,
            _: &'a str,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<'a, bool>
        {
            Box::pin(async move { Ok(true) })
        }

        fn replay<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a Value,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Option<Value>,
        > {
            Box::pin(async move { Ok(self.replay.clone()) })
        }

        fn directory<'a>(
            &'a self,
            _: &'a WsDirectoryRequest<'a>,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Value,
        > {
            self.calls.lock().unwrap().push("directory".into());
            Box::pin(async move { Ok(json!({"id": "person-key-1", "version": 1})) })
        }

        fn directory_person<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Value,
        > {
            Box::pin(async move { Ok(json!({})) })
        }

        fn preview<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a Value,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Value,
        > {
            Box::pin(async move { Ok(json!({"token": "t", "ready": true, "blockers": []})) })
        }

        fn submit<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: WsConsumer,
            _: &'a str,
            _: &'a Value,
            _: &'a Value,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Value,
        > {
            Box::pin(async move { Ok(json!({})) })
        }

        fn cancel<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: i64,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            Value,
        > {
            Box::pin(async move { Ok(json!({})) })
        }

        fn person_image<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            String,
        > {
            Box::pin(async move { Ok("person-img".into()) })
        }

        fn evidence<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
        ) -> crate::adapters::native_r3_learning_worker_startup::LearningWorkerStartupFuture<
            'a,
            String,
        > {
            Box::pin(async move { Ok("evidence-img".into()) })
        }
    }

    struct FakeWrites {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl WorkerStartupStorePort for FakeWrites {
        fn execute<'a>(
            &'a self,
            statement: &'a str,
            _: &'a [Value],
        ) -> WorkerStartupFuture<'a, u64> {
            self.calls.lock().unwrap().push(statement.to_owned());
            Box::pin(async move { Ok(1) })
        }
    }

    fn who() -> WorkerStartupActor {
        WorkerStartupActor {
            company_id: "co-1".into(),
            user_id: "user-1".into(),
            assignment_id: "asg-1".into(),
            permissions: vec!["people.manage".into(), "organization.manage".into()],
            role: "hr_admin".into(),
            branch_id: None,
            department_id: None,
            authority: Some(crate::adapters::native_r3_learning_worker_startup::SealedWorkAuthority {
                session_id: "session-1".into(),
                revision: 1,
                assignment_version: 1,
            }),
            iam: json!({"permissions": ["people.manage", "organization.manage"], "personId": null}),
            assignment_scope_kind: "holding".into(),
            assignment_scope_node_id: None,
        }
    }

    #[tokio::test]
    async fn project_twin_uses_projects_consumer_and_errors() {
        let backend = Arc::new(Fake {
            states: Mutex::new([blank_state()].into()),
            calls: Arc::new(Mutex::new(Vec::new())),
            receipt: None,
            replay: None,
        });
        let writes = Arc::new(Mutex::new(Vec::new()));
        let engine = ProjectWorkerStartupEngine::new(
            backend,
            Arc::new(FakeWrites {
                calls: writes.clone(),
            }),
        );
        let body = json!({
            "mode": "create", "accountId": "acct-1", "expectedVersion": 0,
            "contextKey": "0".repeat(64),
            "input": {
                "legalName": "Ada Lovelace", "preferredName": "", "email": "ada@example.com",
                "phone": "", "countryCode": "TH", "branchId": "br-1", "departmentId": null,
                "jobTitle": "Engineer", "workerType": "employee", "employmentType": "salaried",
                "startDate": "2026-01-05", "currency": "THB", "managerPersonId": null,
                "levelId": null, "positionId": null, "acceptRecommendedPay": false,
                "acceptRecommendedLeave": false
            }
        });
        let error = engine.prepare(&who(), &body, "key-1").await.unwrap_err();
        assert_eq!(error.code, "PROJECT_WORKER_CONTEXT_CHANGED");
        assert!(writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn project_twin_replay_after_restart_skips_writers() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let backend = Arc::new(Fake {
            states: Mutex::new([blank_state(), blank_state()].into()),
            calls: calls.clone(),
            receipt: Some(json!({"recordId": "person-key-1"})),
            replay: Some(json!({"id": "person-key-1", "version": 1})),
        });
        let writes = Arc::new(Mutex::new(Vec::new()));
        let first = ProjectWorkerStartupEngine::new(
            backend.clone(),
            Arc::new(FakeWrites {
                calls: writes.clone(),
            }),
        );
        drop(first);
        let engine = ProjectWorkerStartupEngine::new(
            backend,
            Arc::new(FakeWrites {
                calls: writes.clone(),
            }),
        );
        let body = json!({
            "mode": "create", "accountId": "acct-1", "expectedVersion": 0,
            "contextKey": "0".repeat(64),
            "input": {
                "legalName": "Ada Lovelace", "preferredName": "", "email": "ada@example.com",
                "phone": "", "countryCode": "TH", "branchId": "br-1", "departmentId": null,
                "jobTitle": "Engineer", "workerType": "employee", "employmentType": "salaried",
                "startDate": "2026-01-05", "currency": "THB", "managerPersonId": null,
                "levelId": null, "positionId": null, "acceptRecommendedPay": false,
                "acceptRecommendedLeave": false
            }
        });
        let result = engine.prepare(&who(), &body, "key-1").await.unwrap();
        assert_eq!(result, json!({"id": "person-key-1", "version": 1}));
        assert!(!calls.lock().unwrap().contains(&"directory".to_owned()));
        assert!(writes.lock().unwrap().is_empty());
    }

    #[test]
    fn project_store_adapter_keeps_project_statement() {
        assert!(SQL_WORKER_STARTER_INSERT.contains("people_project_worker_starters"));
    }
}
