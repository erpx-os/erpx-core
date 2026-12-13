//! Ports for the native R3 expenses ingress. No SQL and no HTTP here: the
//! Postgres adapter owns the People registry statements; Workflow approval
//! and flow views, Operations staff facts, Records named routes, IAM
//! eligibility, provider configuration, Runtime heartbeat and commercial
//! purchase access stay behind ports supplied by composition.

use super::domain::{
    EmploymentFacts, ExpenseActor, ExpensePath, ai_documents, claimant_immutable,
    current_ai_proposal, expense_locked, is_incomplete_document, may_edit_value, person_not_found,
    unavailable, validate_preview_input, vstr,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin, sync::Arc};

pub type OwnerFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// People-owned decorated expense reads. Rows are the exact registry shapes;
/// visibility, current-reader filtering, approval decoration and purchase
/// presentation mirror the retired `expense-read` adapter.
pub trait ExpenseOwnerRead: Send + Sync {
    fn list<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        cross: &'a ExpenseCrossPorts,
    ) -> OwnerFuture<'a, Vec<Value>>;
    /// One decorated visible row (retired `getExpense` semantics), for the
    /// preview lock check.
    fn detail<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        cross: &'a ExpenseCrossPorts,
    ) -> OwnerFuture<'a, Value>;
    /// The full retired `expenseDetail` bundle with its wrapper decoration.
    fn detail_bundle<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        cross: &'a ExpenseCrossPorts,
    ) -> OwnerFuture<'a, Value>;
}

/// Claimant people options (People-owned statement, Operations-free).
pub trait ExpensePeoplePort: Send + Sync {
    fn people<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, Vec<Value>>;
}

/// Root GET also serves the options tree: people, Finance accounts, open
/// periods and payees, plus the actor ids. Implemented over People-owned
/// registry statements in the Postgres adapter.
pub trait ExpenseOptionsPort: Send + Sync {
    fn options<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, Value>;
}

/// Operations staff facts for one claimant.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StaffFacts {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub level_active: bool,
}

pub trait ExpenseStaffPort: Send + Sync {
    fn facts<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        claimant: &'a str,
    ) -> OwnerFuture<'a, StaffFacts>;
}

/// Records named-route projection over the People route steps.
pub trait ExpensePreviewRoutePort: Send + Sync {
    fn route<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        claimant: &'a str,
        preparers: &'a [String],
        request_kind: &'a str,
    ) -> OwnerFuture<'a, Value>;
}

/// Preview calculation (claimant selection, staff scope, named approval
/// route). [`NativeExpensePreview`] owns the retired pure flow.
pub trait ExpensePreviewPort: Send + Sync {
    fn preview<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        body: &'a Value,
        current_id: Option<&'a str>,
    ) -> OwnerFuture<'a, Value>;
}

/// Workflow approval view and flow view for one expense claim.
pub trait ExpenseApprovalPort: Send + Sync {
    fn view<'a>(&'a self, actor: &'a ExpenseActor, id: &'a str) -> OwnerFuture<'a, Value>;
    fn flow<'a>(&'a self, actor: &'a ExpenseActor, id: &'a str) -> OwnerFuture<'a, Value>;
}

/// Independent Treasury operators for a claim row.
pub trait ExpensePayersPort: Send + Sync {
    fn payers<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        row: &'a Value,
    ) -> OwnerFuture<'a, Vec<String>>;
}

/// Commercial purchase access: `(new_work, settle_existing)`. `None` is the
/// disabled enforcement mode, which retired reads treated as unrestricted.
pub trait ExpensePurchasePort: Send + Sync {
    fn access<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, Option<(bool, bool)>>;
}

/// Legacy department-route blocker for draft/rejected decoration.
pub trait ExpenseDepartmentPort: Send + Sync {
    fn blocked_reason<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        row: &'a Value,
    ) -> OwnerFuture<'a, Option<String>>;
}

/// AI provider configuration: `(snapshot_json, unavailable_message)`.
pub trait ExpenseProviderPort: Send + Sync {
    fn configuration<'a>(
        &'a self,
        actor: &'a ExpenseActor,
    ) -> OwnerFuture<'a, (Option<String>, Option<String>)>;
}

/// Runtime worker heartbeat freshness for the AI enqueue worker.
pub trait ExpenseHeartbeatPort: Send + Sync {
    fn ready<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, bool>;
}

/// Retired IAM eligibility for the AI status read.
pub trait ExpenseAiAllowedPort: Send + Sync {
    fn allowed<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        claim: &'a Value,
        payment_id: Option<&'a str>,
    ) -> OwnerFuture<'a, bool>;
}

/// Files attachments-v2 feature resolution: `(readable, read_only)`.
pub trait ExpenseAttachmentsPort: Send + Sync {
    fn flags<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, (bool, bool)>;
}

/// Every cross-owner fact the decorated reads, AI status and preview need.
pub struct ExpenseCrossPorts {
    pub approval: Arc<dyn ExpenseApprovalPort>,
    pub payers: Arc<dyn ExpensePayersPort>,
    pub purchase: Arc<dyn ExpensePurchasePort>,
    pub department: Arc<dyn ExpenseDepartmentPort>,
    pub staff: Arc<dyn ExpenseStaffPort>,
    pub route: Arc<dyn ExpensePreviewRoutePort>,
    pub provider: Arc<dyn ExpenseProviderPort>,
    pub heartbeat: Arc<dyn ExpenseHeartbeatPort>,
    pub ai_allowed: Arc<dyn ExpenseAiAllowedPort>,
    pub attachments: Arc<dyn ExpenseAttachmentsPort>,
}

/// All POST command branches of the catch-all route. Writes stay with the
/// retired TypeScript handlers; composition backs this port with them. The
/// key is the validated Idempotency-Key. `host`/`headers` travel with the
/// call (the leave backend trait shape) so composition can resolve sealed
/// Account authority over the authorizer connection; the pool-owning
/// `PgExpenseCommandPort` ignores them and uses its resolver instead.
pub trait ExpenseCommandPort: Send + Sync {
    fn execute<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a ExpenseActor,
        path: &'a ExpensePath,
        body: &'a Value,
        key: &'a str,
    ) -> OwnerFuture<'a, Value>;
}

/// AI status read is implemented natively; AI enqueue is a write and stays
/// with the retired TypeScript handler behind this port.
pub trait ExpenseAiPort: Send + Sync {
    fn status<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        payment: Option<&'a str>,
    ) -> OwnerFuture<'a, Value>;
    fn request<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> OwnerFuture<'a, Value>;
}

/// Native preview flow: exact retired `createExpensePreview` claimant,
/// scope and blocker semantics over owner reads plus staff/route ports.
pub struct NativeExpensePreview {
    pub owner: Arc<dyn ExpenseOwnerRead>,
    pub people: Arc<dyn ExpensePeoplePort>,
    pub staff: Arc<dyn ExpenseStaffPort>,
    pub route: Arc<dyn ExpensePreviewRoutePort>,
    pub cross: Arc<ExpenseCrossPorts>,
}

impl ExpensePreviewPort for NativeExpensePreview {
    fn preview<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        body: &'a Value,
        current_id: Option<&'a str>,
    ) -> OwnerFuture<'a, Value> {
        Box::pin(async move {
            let input = validate_preview_input(body)?;
            let people = self.people.people(actor).await?;
            let current = match current_id {
                Some(id) => Some(self.owner.detail(actor, id, &self.cross).await?),
                None => None,
            };
            if let Some(row) = &current {
                if !may_edit_value(&actor.user_id, row) {
                    return Err(expense_locked());
                }
            }
            let person = match &input.person_id {
                Some(person_id) => people
                    .iter()
                    .find(|candidate| vstr(candidate, "id") == Some(person_id.as_str()))
                    .cloned(),
                None => None,
            };
            if input.person_id.is_some() && person.is_none() {
                return Err(person_not_found());
            }
            let claimant = current
                .as_ref()
                .and_then(|row| vstr(row, "claimant_user_id"))
                .or_else(|| person.as_ref().and_then(|row| vstr(row, "user_id")))
                .unwrap_or(actor.user_id.as_str())
                .to_owned();
            if current.is_some()
                && person.is_some()
                && person.as_ref().and_then(|row| vstr(row, "user_id")) != Some(claimant.as_str())
            {
                return Err(claimant_immutable());
            }
            let preparer = current
                .as_ref()
                .and_then(|row| vstr(row, "prepared_by").or_else(|| vstr(row, "created_by")))
                .unwrap_or(actor.user_id.as_str())
                .to_owned();
            let staff = match self.staff.facts(actor, &claimant).await {
                Ok(staff) => staff,
                Err(error)
                    if matches!(
                        error.kind,
                        FailureKind::Conflict | FailureKind::InvalidInput
                    ) =>
                {
                    return Ok(json!({"steps": [], "blockers": [error.message]}));
                }
                Err(error) => return Err(error),
            };
            if (actor.branch_id.is_some() && staff.branch_id != actor.branch_id)
                || (actor.department_id.is_some() && staff.department_id != actor.department_id)
            {
                return Err(person_not_found());
            }
            match self
                .route
                .route(actor, &claimant, &[preparer], &input.request_kind)
                .await
            {
                Ok(route) => Ok(route),
                Err(error)
                    if matches!(
                        error.kind,
                        FailureKind::Conflict | FailureKind::InvalidInput
                    ) =>
                {
                    Ok(json!({"steps": [], "blockers": [error.message]}))
                }
                Err(error) => Err(error),
            }
        })
    }
}

/// Employment projection for the setup decoration, from the staff port.
pub fn employment_facts(staff: Result<&StaffFacts, &BusinessError>) -> EmploymentFacts {
    match staff {
        Ok(facts) => EmploymentFacts::Available {
            start_date: facts.start_date.clone(),
            end_date: facts.end_date.clone(),
            active_level: facts.level_active,
        },
        Err(error) => EmploymentFacts::Unavailable(error.message.to_owned()),
    }
}

/// Facts assembled by the Postgres AI source reads.
pub struct AiStatusFacts {
    pub claim: Value,
    pub evidence: Vec<Value>,
    pub source_version: i64,
    pub digest: String,
    pub proposals: Vec<Value>,
    pub finance_policy_version: Option<i64>,
}

/// Exact retired `createExpenseAiStatus` assembly plus the route-level
/// `workerReady` and purchase wraps.
pub fn assemble_ai_status(
    facts: &AiStatusFacts,
    allowed: bool,
    provider_snapshot: Option<&str>,
    provider_unavailable: Option<String>,
    purchase: Option<(bool, bool)>,
    payment_id: Option<&str>,
    worker_ready: bool,
) -> Result<Value, BusinessError> {
    let stage = vstr(&facts.claim, "workflow_stage").unwrap_or_default();
    let candidate = current_ai_proposal(
        &facts.proposals,
        stage,
        facts.source_version,
        &facts.digest,
        provider_snapshot,
        facts.finance_policy_version,
    );
    let documents = ai_documents(&facts.evidence, payment_id);
    let proposal = match candidate {
        Some(row) => {
            let result = match row.get("result_json") {
                Some(Value::String(text)) if !text.is_empty() => {
                    serde_json::from_str::<Value>(text).map_err(|_| unavailable())?
                }
                _ => Value::Null,
            };
            json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "state": row.get("state").cloned().unwrap_or(Value::Null),
                "result": result,
                "error": row.get("error").cloned().unwrap_or(Value::Null),
            })
        }
        None => Value::Null,
    };
    let incomplete: Vec<Value> = documents
        .iter()
        .filter(|document| is_incomplete_document(document))
        .map(|document| {
            json!({
                "id": document.get("id").cloned().unwrap_or(Value::Null),
                "name": document.get("name").cloned().unwrap_or(Value::Null),
                "type": document.get("type").cloned().unwrap_or(Value::Null),
                "checksum": document.get("checksum").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let allowed = match purchase {
        Some((new_work, _)) => allowed && new_work,
        None => allowed,
    };
    Ok(json!({
        "allowed": allowed,
        "unavailable": provider_unavailable,
        "hasEvidence": !documents.is_empty(),
        "incomplete": incomplete,
        "proposal": proposal,
        "stale": candidate.is_none() && !facts.proposals.is_empty(),
        "sourceVersion": facts.source_version,
        "evidenceDigest": facts.digest,
        "workerReady": worker_ready,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    struct FakeOwner;
    impl ExpenseOwnerRead for FakeOwner {
        fn list<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a ExpenseCrossPorts,
        ) -> OwnerFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn detail<'a>(
            &'a self,
            _: &'a ExpenseActor,
            id: &'a str,
            _: &'a ExpenseCrossPorts,
        ) -> OwnerFuture<'a, Value> {
            Box::pin(async move {
                Ok(
                    json!({"id": id, "status": "in_review", "claimant_user_id": "u-9", "created_by": "u-9", "prepared_by": "u-8"}),
                )
            })
        }
        fn detail_bundle<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a str,
            _: &'a ExpenseCrossPorts,
        ) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({})) })
        }
    }

    struct FakeApproval;
    impl ExpenseApprovalPort for FakeApproval {
        fn view<'a>(&'a self, _: &'a ExpenseActor, _: &'a str) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({"canDecide": false})) })
        }
        fn flow<'a>(&'a self, _: &'a ExpenseActor, _: &'a str) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({"canAct": false})) })
        }
    }
    struct FakePayers;
    impl ExpensePayersPort for FakePayers {
        fn payers<'a>(&'a self, _: &'a ExpenseActor, _: &'a Value) -> OwnerFuture<'a, Vec<String>> {
            Box::pin(async { Ok(vec![]) })
        }
    }
    struct FakePurchase;
    impl ExpensePurchasePort for FakePurchase {
        fn access<'a>(&'a self, _: &'a ExpenseActor) -> OwnerFuture<'a, Option<(bool, bool)>> {
            Box::pin(async { Ok(None) })
        }
    }
    struct FakeDepartment;
    impl ExpenseDepartmentPort for FakeDepartment {
        fn blocked_reason<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a Value,
        ) -> OwnerFuture<'a, Option<String>> {
            Box::pin(async { Ok(None) })
        }
    }
    struct FakeProvider;
    impl ExpenseProviderPort for FakeProvider {
        fn configuration<'a>(
            &'a self,
            _: &'a ExpenseActor,
        ) -> OwnerFuture<'a, (Option<String>, Option<String>)> {
            Box::pin(async { Ok((None, Some("AI is unavailable. Continue manually.".into()))) })
        }
    }
    struct FakeHeartbeat;
    impl ExpenseHeartbeatPort for FakeHeartbeat {
        fn ready<'a>(&'a self, _: &'a ExpenseActor) -> OwnerFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
    }
    struct FakeAiAllowed;
    impl ExpenseAiAllowedPort for FakeAiAllowed {
        fn allowed<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a Value,
            _: Option<&'a str>,
        ) -> OwnerFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
    }
    struct FakeAttachments;
    impl ExpenseAttachmentsPort for FakeAttachments {
        fn flags<'a>(&'a self, _: &'a ExpenseActor) -> OwnerFuture<'a, (bool, bool)> {
            Box::pin(async { Ok((false, false)) })
        }
    }

    fn cross_ports(
        staff: Arc<dyn ExpenseStaffPort>,
        route: Arc<dyn ExpensePreviewRoutePort>,
    ) -> Arc<ExpenseCrossPorts> {
        Arc::new(ExpenseCrossPorts {
            approval: Arc::new(FakeApproval),
            payers: Arc::new(FakePayers),
            purchase: Arc::new(FakePurchase),
            department: Arc::new(FakeDepartment),
            staff,
            route,
            provider: Arc::new(FakeProvider),
            heartbeat: Arc::new(FakeHeartbeat),
            ai_allowed: Arc::new(FakeAiAllowed),
            attachments: Arc::new(FakeAttachments),
        })
    }

    struct FakePeople;
    impl ExpensePeoplePort for FakePeople {
        fn people<'a>(&'a self, _: &'a ExpenseActor) -> OwnerFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![json!({"id": "p-1", "user_id": "u-9"})]) })
        }
    }

    struct FakeStaff {
        branch: Option<String>,
        fail: Option<FailureKind>,
    }
    impl ExpenseStaffPort for FakeStaff {
        fn facts<'a>(&'a self, _: &'a ExpenseActor, _: &'a str) -> OwnerFuture<'a, StaffFacts> {
            let branch = self.branch.clone();
            let fail = self.fail;
            Box::pin(async move {
                match fail {
                    Some(kind) => Err(BusinessError::new(kind, "STAFF", "Route blocked.")),
                    None => Ok(StaffFacts {
                        branch_id: branch,
                        ..StaffFacts::default()
                    }),
                }
            })
        }
    }

    struct FakeRoute {
        fail: Option<FailureKind>,
    }
    impl ExpensePreviewRoutePort for FakeRoute {
        fn route<'a>(
            &'a self,
            _: &'a ExpenseActor,
            claimant: &'a str,
            preparers: &'a [String],
            kind: &'a str,
        ) -> OwnerFuture<'a, Value> {
            let fail = self.fail;
            let claimant = claimant.to_owned();
            let preparers = preparers.to_vec();
            let kind = kind.to_owned();
            Box::pin(async move {
                match fail {
                    Some(failure) => Err(BusinessError::new(failure, "ROUTE", "No route.")),
                    None => Ok(json!({"claimant": claimant, "preparers": preparers, "kind": kind})),
                }
            })
        }
    }

    fn actor() -> ExpenseActor {
        ExpenseActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            branch_id: Some("b-1".into()),
            department_id: None,
            reviewer_read: false,
            account_read: false,
            can_manage_people: false,
            can_pay: false,
        }
    }

    fn preview(staff: FakeStaff, route: FakeRoute) -> NativeExpensePreview {
        let staff_port: Arc<dyn ExpenseStaffPort> = Arc::new(staff);
        let route_port: Arc<dyn ExpensePreviewRoutePort> = Arc::new(route);
        NativeExpensePreview {
            owner: Arc::new(FakeOwner),
            people: Arc::new(FakePeople),
            cross: cross_ports(staff_port.clone(), route_port.clone()),
            staff: staff_port,
            route: route_port,
        }
    }

    #[tokio::test]
    async fn preview_mirrors_retired_flow() {
        let who = actor();
        let ok = preview(
            FakeStaff {
                branch: Some("b-1".into()),
                fail: None,
            },
            FakeRoute { fail: None },
        );
        // Locked current claim (not editable by u-1) fails before scope checks.
        let locked = ok
            .preview(&who, &json!({"personId": "p-1"}), Some("e-1"))
            .await
            .unwrap_err();
        assert_eq!(locked.code, "EXPENSE_LOCKED");
        assert_eq!(locked.kind, FailureKind::Forbidden);
        // Unknown person is a 404.
        let missing = ok
            .preview(&who, &json!({"personId": "p-x"}), None)
            .await
            .unwrap_err();
        assert_eq!(missing.code, "PERSON_NOT_FOUND");
        // Staff branch outside the actor scope is also a 404.
        let scoped = preview(
            FakeStaff {
                branch: Some("b-2".into()),
                fail: None,
            },
            FakeRoute { fail: None },
        );
        let scoped_err = scoped
            .preview(&who, &json!({"personId": "p-1"}), None)
            .await
            .unwrap_err();
        assert_eq!(scoped_err.code, "PERSON_NOT_FOUND");
        // Route conflicts collapse to the blockers shape.
        let blocked = preview(
            FakeStaff {
                branch: Some("b-1".into()),
                fail: None,
            },
            FakeRoute {
                fail: Some(FailureKind::Conflict),
            },
        );
        let shape = blocked
            .preview(&who, &json!({"personId": "p-1"}), None)
            .await
            .unwrap();
        assert_eq!(shape, json!({"steps": [], "blockers": ["No route."]}));
        // Happy path forwards claimant, preparer fallback and kind.
        let route = ok
            .preview(
                &who,
                &json!({"personId": "p-1", "requestKind": "payment"}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(route["claimant"], json!("u-9"));
        assert_eq!(route["preparers"], json!(["u-1"]));
        assert_eq!(route["kind"], json!("payment"));
        // Invalid draft input is rejected before any port call.
        let invalid = ok
            .preview(&who, &json!({"currency": "usd"}), None)
            .await
            .unwrap_err();
        assert_eq!(invalid.kind, FailureKind::InvalidInput);
        // Staff failures propagate (only route failures become blockers) —
        // except the retired catch also mapped staff 409/422; native keeps
        // the same catch for both stages below.
        let staff_fail = preview(
            FakeStaff {
                branch: None,
                fail: Some(FailureKind::Unavailable),
            },
            FakeRoute { fail: None },
        );
        let staff_err = staff_fail
            .preview(&who, &json!({"personId": "p-1"}), None)
            .await
            .unwrap_err();
        assert_eq!(staff_err.kind, FailureKind::Unavailable);
    }

    #[test]
    fn ai_status_assembly_mirrors_ts() {
        let facts = AiStatusFacts {
            claim: json!({"workflow_stage": "draft"}),
            evidence: vec![
                json!({"id": "d1", "name": "r.pdf", "type": "application/pdf", "purpose": "expense_claim", "checksum": "c1", "pageCount": 1, "pages": [1]}),
            ],
            source_version: 2,
            digest: "dg".into(),
            proposals: vec![
                json!({"id": "a1", "state": "succeeded", "stage": "draft", "source_version": 2, "evidence_digest": "dg", "provider_json": "snap", "finance_policy_version": null, "result_json": "{\"total\": 5}", "error": null}),
            ],
            finance_policy_version: None,
        };
        let ready = assemble_ai_status(
            &facts,
            true,
            Some("snap"),
            None,
            Some((true, true)),
            None,
            true,
        )
        .unwrap();
        assert_eq!(ready["allowed"], json!(true));
        assert_eq!(ready["workerReady"], json!(true));
        assert_eq!(ready["proposal"]["result"], json!({"total": 5}));
        assert_eq!(ready["stale"], json!(false));
        assert_eq!(ready["hasEvidence"], json!(true));
        let denied = assemble_ai_status(
            &facts,
            true,
            Some("snap"),
            None,
            Some((false, true)),
            None,
            false,
        )
        .unwrap();
        assert_eq!(denied["allowed"], json!(false));
        let stale = assemble_ai_status(
            &facts,
            false,
            Some("other"),
            Some("AI is unavailable. Continue manually.".into()),
            None,
            None,
            false,
        )
        .unwrap();
        assert_eq!(stale["proposal"], Value::Null);
        assert_eq!(stale["stale"], json!(true));
        assert_eq!(
            stale["unavailable"],
            json!("AI is unavailable. Continue manually.")
        );
    }
}
