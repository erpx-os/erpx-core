use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_run::{
    GraphRun, GraphRunScope, GraphRunStart, PgGraphRunStore,
};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::HashSet;

type Error = PgTransactionError<BusinessError>;

fn event_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_EVENT_INVALID",
        "A typed owner event with a valid id, type, company, and product is required.",
    )
}

fn subscription_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_EVENT_SUBSCRIPTION_INVALID",
        "A trusted event subscription with a valid id, type, company, product, workflow, and start node is required.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_EVENT_SCOPE_MISMATCH",
        "The owner event scope does not match the trusted subscription scope.",
    )
}

fn type_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_EVENT_TYPE_MISMATCH",
        "The owner event type does not match the trusted subscription type.",
    )
}

fn subscription_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_EVENT_SUBSCRIPTION_NOT_FOUND",
        "No trusted event subscription exists for this owner event.",
    )
}

fn subscription_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_EVENT_SUBSCRIPTION_CONFLICT",
        "A different trusted event subscription already exists for this id or scope.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_EVENT_SOURCE_INVALID",
        "The stored graph run does not match the trusted subscription scope.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn ok_node(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 128 && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventSubscription {
    pub id: String,
    pub event_type: String,
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub start_node: String,
}

impl EventSubscription {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.id)
            && ok_id(&self.event_type)
            && ok_id(self.company.as_str())
            && ok_id(&self.product)
            && ok_id(&self.workflow)
            && ok_node(&self.start_node)
        {
            Ok(())
        } else {
            Err(subscription_invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OwnerEvent {
    pub id: String,
    pub event_type: String,
    pub company: CompanyId,
    pub product: String,
}

impl OwnerEvent {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.id)
            && ok_id(&self.event_type)
            && ok_id(self.company.as_str())
            && ok_id(&self.product)
        {
            Ok(())
        } else {
            Err(event_invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventSubscriptions {
    subscriptions: Vec<EventSubscription>,
}

impl EventSubscriptions {
    pub fn new(subscriptions: Vec<EventSubscription>) -> Result<Self, BusinessError> {
        let mut ids: HashSet<String> = HashSet::new();
        let mut keys: HashSet<(String, String, String)> = HashSet::new();
        for subscription in &subscriptions {
            subscription.validate()?;
            if !ids.insert(subscription.id.clone())
                || !keys.insert((
                    subscription.event_type.clone(),
                    subscription.company.as_str().to_owned(),
                    subscription.product.clone(),
                ))
            {
                return Err(subscription_conflict());
            }
        }
        Ok(Self { subscriptions })
    }

    pub fn resolve(&self, event: &OwnerEvent) -> Result<&EventSubscription, BusinessError> {
        event.validate()?;
        let mut type_seen = false;
        for subscription in &self.subscriptions {
            if subscription.event_type != event.event_type {
                continue;
            }
            type_seen = true;
            if subscription.company == event.company && subscription.product == event.product {
                return Ok(subscription);
            }
        }
        if type_seen {
            Err(scope_mismatch())
        } else {
            Err(subscription_not_found())
        }
    }

    pub async fn deliver(
        &self,
        store: &PgGraphRunStore,
        connection: &mut PgConnection,
        event: &OwnerEvent,
        now: i64,
    ) -> Result<Delivery, Error> {
        let subscription = self.resolve(event)?;
        deliver(store, connection, subscription, event, now).await
    }

    pub async fn load(
        &self,
        store: &PgGraphRunStore,
        connection: &mut PgConnection,
        event: &OwnerEvent,
    ) -> Result<Option<GraphRun>, Error> {
        let subscription = self.resolve(event)?;
        load(store, connection, subscription, event).await
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Delivery {
    Started(GraphRun),
    Replayed(GraphRun),
}

fn run_key(subscription: &EventSubscription, event: &OwnerEvent) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    for part in [
        subscription.company.as_str(),
        subscription.product.as_str(),
        subscription.workflow.as_str(),
        subscription.id.as_str(),
        event.event_type.as_str(),
        event.id.as_str(),
    ] {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    let digest = Sha256::digest(&bytes);
    let mut key = String::with_capacity(68);
    key.push_str("evt:");
    for byte in digest.iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

pub fn plan(
    subscription: &EventSubscription,
    event: &OwnerEvent,
) -> Result<GraphRunScope, BusinessError> {
    subscription.validate()?;
    event.validate()?;
    if event.company != subscription.company || event.product != subscription.product {
        return Err(scope_mismatch());
    }
    if event.event_type != subscription.event_type {
        return Err(type_mismatch());
    }
    Ok(GraphRunScope {
        company: subscription.company.clone(),
        product: subscription.product.clone(),
        workflow: subscription.workflow.clone(),
        run_key: run_key(subscription, event),
    })
}

fn same_scope(run: &GraphRun, scope: &GraphRunScope) -> bool {
    run.company == scope.company
        && run.product == scope.product
        && run.workflow == scope.workflow
        && run.run_key == scope.run_key
}

fn checked(run: &GraphRun, scope: &GraphRunScope, start_node: &str) -> Result<(), BusinessError> {
    run.validate().map_err(|_| source_invalid())?;
    let checkpoint = &run.checkpoint;
    let bound = checkpoint.scope().tenant_id() == scope.company.as_str()
        && checkpoint.scope().run_id() == scope.run_key
        && checkpoint.pin().graph_id() == scope.workflow
        && u64::try_from(run.version).ok() == Some(checkpoint.pin().graph_revision());
    let coherent = u64::try_from(run.cursor_seq).ok() == Some(checkpoint.revision())
        && u64::try_from(run.lease_fence).ok() == Some(checkpoint.lease_generation())
        && checkpoint.is_finished() == (run.status == "completed")
        && checkpoint.encode().is_ok();
    let cursor_ok = if checkpoint.revision() == 0 {
        run.cursor_node.is_none()
    } else {
        checkpoint.current_node() == run.cursor_node.as_deref()
    };
    let start_ok = if checkpoint.steps().is_empty() {
        if checkpoint.is_finished() {
            ok_node(&run.start_node)
        } else {
            checkpoint.current_node() == Some(run.start_node.as_str())
        }
    } else {
        checkpoint.is_completed(run.start_node.as_str())
    };
    let accepted = bound
        && coherent
        && cursor_ok
        && start_ok
        && same_scope(run, scope)
        && run.start_node == start_node;
    if accepted {
        Ok(())
    } else {
        Err(source_invalid())
    }
}

fn existing_delivery(
    run: Option<GraphRun>,
    scope: &GraphRunScope,
    start_node: &str,
) -> Result<Option<Delivery>, BusinessError> {
    match run {
        Some(run) => {
            checked(&run, scope, start_node)?;
            Ok(Some(Delivery::Replayed(run)))
        }
        None => Ok(None),
    }
}

fn start_conflict(error: &Error) -> bool {
    matches!(error, Error::Business(e) if e.code == "GRAPH_RUN_START_CONFLICT")
}

fn replay_pinned(
    existing: Option<GraphRun>,
    scope: &GraphRunScope,
    start_node: &str,
) -> Result<Delivery, BusinessError> {
    match existing_delivery(existing, scope, start_node)? {
        Some(delivery) => Ok(delivery),
        None => Err(source_invalid()),
    }
}

async fn deliver(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    subscription: &EventSubscription,
    event: &OwnerEvent,
    now: i64,
) -> Result<Delivery, Error> {
    if now <= 0 {
        return Err(event_invalid().into());
    }
    let scope = plan(subscription, event)?;
    let existing = store.load(connection, &scope).await?;
    if let Some(delivery) = existing_delivery(existing, &scope, &subscription.start_node)? {
        return Ok(delivery);
    }
    let (run, start) = match store
        .start(connection, &scope, &subscription.start_node, now)
        .await
    {
        Ok(pair) => pair,
        Err(error) if start_conflict(&error) => {
            let existing = store.load(connection, &scope).await?;
            let delivery = replay_pinned(existing, &scope, &subscription.start_node)?;
            return Ok(delivery);
        }
        Err(error) => return Err(error),
    };
    checked(&run, &scope, &subscription.start_node)?;
    Ok(match start {
        GraphRunStart::Started => Delivery::Started(run),
        GraphRunStart::Replayed => Delivery::Replayed(run),
    })
}

async fn load(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    subscription: &EventSubscription,
    event: &OwnerEvent,
) -> Result<Option<GraphRun>, Error> {
    let scope = plan(subscription, event)?;
    let run = store.load(connection, &scope).await?;
    match run {
        Some(run) => {
            checked(&run, &scope, &subscription.start_node)?;
            Ok(Some(run))
        }
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_workflow_server::public::graph_run::CheckpointState;

    fn company(id: &str) -> CompanyId {
        CompanyId::new(id).unwrap()
    }

    fn subscription() -> EventSubscription {
        EventSubscription {
            id: "invoice-paid".into(),
            event_type: "finance.invoice.paid".into(),
            company: company("company-1"),
            product: "finance".into(),
            workflow: "approve".into(),
            start_node: "s".into(),
        }
    }

    fn event() -> OwnerEvent {
        OwnerEvent {
            id: "evt-1".into(),
            event_type: "finance.invoice.paid".into(),
            company: company("company-1"),
            product: "finance".into(),
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[test]
    fn plan_binds_event_to_deterministic_scoped_run_key() {
        let planned = plan(&subscription(), &event()).unwrap();
        assert_eq!(planned.company, company("company-1"));
        assert_eq!(planned.product, "finance");
        assert_eq!(planned.workflow, "approve");
        assert_eq!(planned.run_key.len(), 68);
        assert!(planned.run_key.starts_with("evt:"));
        assert_eq!(planned, plan(&subscription(), &event()).unwrap());
        let mut other = event();
        other.id = "evt-2".into();
        assert_ne!(
            planned.run_key,
            plan(&subscription(), &other).unwrap().run_key
        );
        let mut other_subscription = subscription();
        other_subscription.id = "invoice-approved".into();
        assert_ne!(
            planned.run_key,
            plan(&other_subscription, &event()).unwrap().run_key
        );
    }

    #[test]
    fn plan_rejects_cross_company_and_cross_product_events() {
        let mut foreign = event();
        foreign.company = company("company-2");
        assert_eq!(
            code(plan(&subscription(), &foreign)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        let mut foreign = event();
        foreign.product = "crm".into();
        assert_eq!(
            code(plan(&subscription(), &foreign)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        assert_eq!(
            plan(&subscription(), &foreign).unwrap_err().kind,
            FailureKind::Forbidden
        );
    }

    #[test]
    fn plan_rejects_type_mismatch_and_invalid_inputs() {
        let mut other = event();
        other.event_type = "finance.invoice.issued".into();
        assert_eq!(
            code(plan(&subscription(), &other)),
            "GRAPH_EVENT_TYPE_MISMATCH"
        );
        let mut bad = event();
        bad.id = String::new();
        assert_eq!(code(plan(&subscription(), &bad)), "GRAPH_EVENT_INVALID");
        let mut bad_subscription = subscription();
        bad_subscription.start_node = "x".repeat(129);
        assert_eq!(
            code(plan(&bad_subscription, &event())),
            "GRAPH_EVENT_SUBSCRIPTION_INVALID"
        );
        let mut bad_subscription = subscription();
        bad_subscription.workflow = "bad\tworkflow".into();
        assert_eq!(
            code(plan(&bad_subscription, &event())),
            "GRAPH_EVENT_SUBSCRIPTION_INVALID"
        );
    }

    #[test]
    fn registry_resolves_only_exact_trusted_scope() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        assert_eq!(registry.resolve(&event()).unwrap(), &subscription());
        let mut foreign = event();
        foreign.company = company("company-2");
        assert_eq!(
            code(registry.resolve(&foreign)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        let mut unknown = event();
        unknown.event_type = "finance.invoice.issued".into();
        assert_eq!(
            code(registry.resolve(&unknown)),
            "GRAPH_EVENT_SUBSCRIPTION_NOT_FOUND"
        );
    }

    #[test]
    fn registry_rejects_unknown_owner_and_wrong_tenant_before_run_creation() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let mut unknown_owner = event();
        unknown_owner.product = "unknown-owner".into();
        let error = registry.resolve(&unknown_owner).unwrap_err();
        assert_eq!(error.code, "GRAPH_EVENT_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let mut wrong_tenant = event();
        wrong_tenant.company = company("company-2");
        assert_eq!(
            code(registry.resolve(&wrong_tenant)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        let mut unknown_type = event();
        unknown_type.event_type = "unknown.owner.event".into();
        unknown_type.product = "unknown-owner".into();
        assert_eq!(
            code(registry.resolve(&unknown_type)),
            "GRAPH_EVENT_SUBSCRIPTION_NOT_FOUND"
        );
        assert_eq!(registry.resolve(&event()).unwrap(), &subscription());
    }

    #[test]
    fn registry_rejects_duplicate_ids_and_scopes() {
        assert_eq!(
            code(EventSubscriptions::new(vec![
                subscription(),
                subscription()
            ])),
            "GRAPH_EVENT_SUBSCRIPTION_CONFLICT"
        );
        let mut same_scope = subscription();
        same_scope.id = "invoice-paid-copy".into();
        assert_eq!(
            code(EventSubscriptions::new(vec![subscription(), same_scope])),
            "GRAPH_EVENT_SUBSCRIPTION_CONFLICT"
        );
        let mut other_company = subscription();
        other_company.id = "invoice-paid-company-2".into();
        other_company.company = company("company-2");
        assert!(EventSubscriptions::new(vec![subscription(), other_company]).is_ok());
        assert!(EventSubscriptions::new(vec![]).is_ok());
    }

    fn run_at(scope: &GraphRunScope) -> GraphRun {
        let state = format!(
            "{{\"version\":1,\"scope\":{{\"tenantId\":\"{}\",\"runId\":\"{}\"}},\"pin\":{{\"graphId\":\"approve\",\"graphRevision\":7,\"graphSchemaVersion\":1}},\"status\":\"waiting\",\"revision\":0,\"leaseGeneration\":0,\"currentNode\":\"s\",\"steps\":[],\"loops\":[],\"finishKey\":null}}",
            scope.company.as_str(),
            scope.run_key
        );
        GraphRun {
            company: scope.company.clone(),
            product: scope.product.clone(),
            workflow: scope.workflow.clone(),
            run_key: scope.run_key.clone(),
            start_node: "s".into(),
            version: 7,
            status: "pending".into(),
            cursor_node: None,
            cursor_seq: 0,
            lease_token: None,
            lease_fence: 0,
            lease_until: None,
            created_at: 1,
            updated_at: 1,
            checkpoint: CheckpointState::parse(&state).unwrap(),
        }
    }

    #[test]
    fn checked_rejects_conflicting_replay_and_foreign_tenant() {
        let scope = plan(&subscription(), &event()).unwrap();
        let run = run_at(&scope);
        assert!(checked(&run, &scope, "s").is_ok());
        let mut foreign = run.clone();
        foreign.company = company("company-2");
        assert_eq!(
            code(checked(&foreign, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut conflict = run.clone();
        conflict.start_node = "other".into();
        assert_eq!(
            code(checked(&conflict, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut other_event = event();
        other_event.id = "evt-2".into();
        let mut other_run = run;
        other_run.run_key = plan(&subscription(), &other_event).unwrap().run_key;
        assert_eq!(
            code(checked(&other_run, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    #[test]
    fn existing_delivery_replays_pinned_run_without_restart() {
        let scope = plan(&subscription(), &event()).unwrap();
        let run = run_at(&scope);
        assert_eq!(
            existing_delivery(Some(run.clone()), &scope, "s").unwrap(),
            Some(Delivery::Replayed(run.clone()))
        );
        assert_eq!(existing_delivery(None, &scope, "s").unwrap(), None);
        let mut conflict = run;
        conflict.start_node = "other".into();
        assert_eq!(
            code(existing_delivery(Some(conflict), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    fn run_with_checkpoint(
        scope: &GraphRunScope,
        tenant: &str,
        run_id: &str,
        graph: &str,
    ) -> GraphRun {
        let state = format!(
            "{{\"version\":1,\"scope\":{{\"tenantId\":\"{}\",\"runId\":\"{}\"}},\"pin\":{{\"graphId\":\"{}\",\"graphRevision\":7,\"graphSchemaVersion\":1}},\"status\":\"waiting\",\"revision\":0,\"leaseGeneration\":0,\"currentNode\":\"s\",\"steps\":[],\"loops\":[],\"finishKey\":null}}",
            tenant, run_id, graph
        );
        let mut run = run_at(scope);
        run.checkpoint = CheckpointState::parse(&state).unwrap();
        run
    }

    #[allow(clippy::too_many_arguments)]
    fn run_with_payload(
        scope: &GraphRunScope,
        status: &str,
        revision: u64,
        lease_generation: u64,
        current_node: Option<&str>,
        steps: &str,
        finish_key: Option<&str>,
        pin_revision: u64,
    ) -> GraphRun {
        let current = current_node.map_or("null".to_owned(), |node| format!("\"{node}\""));
        let finish = finish_key.map_or("null".to_owned(), |key| format!("\"{key}\""));
        let state = format!(
            "{{\"version\":1,\"scope\":{{\"tenantId\":\"{}\",\"runId\":\"{}\"}},\"pin\":{{\"graphId\":\"approve\",\"graphRevision\":{},\"graphSchemaVersion\":1}},\"status\":\"{}\",\"revision\":{},\"leaseGeneration\":{},\"currentNode\":{},\"steps\":{},\"loops\":[],\"finishKey\":{}}}",
            scope.company.as_str(),
            scope.run_key,
            pin_revision,
            status,
            revision,
            lease_generation,
            current,
            steps,
            finish
        );
        let mut run = run_at(scope);
        run.checkpoint = CheckpointState::parse(&state).unwrap();
        run.version = i64::try_from(pin_revision).unwrap();
        run
    }

    #[test]
    fn replay_with_altered_payload_is_denied_without_false_success() {
        let scope = plan(&subscription(), &event()).unwrap();
        let run = run_at(&scope);
        assert_eq!(
            existing_delivery(Some(run.clone()), &scope, "s").unwrap(),
            Some(Delivery::Replayed(run.clone()))
        );
        for foreign in [
            run_with_checkpoint(&scope, "company-2", &scope.run_key, "approve"),
            run_with_checkpoint(&scope, "company-1", "evt:foreign", "approve"),
            run_with_checkpoint(&scope, "company-1", &scope.run_key, "other-workflow"),
        ] {
            assert_eq!(
                code(checked(&foreign, &scope, "s")),
                "GRAPH_EVENT_SOURCE_INVALID"
            );
            assert_eq!(
                code(existing_delivery(Some(foreign), &scope, "s")),
                "GRAPH_EVENT_SOURCE_INVALID"
            );
        }
        let mut altered_workflow = run.clone();
        altered_workflow.workflow = "other-workflow".into();
        assert_eq!(
            code(existing_delivery(Some(altered_workflow), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut altered_product = run;
        altered_product.product = "crm".into();
        assert_eq!(
            code(existing_delivery(Some(altered_product), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    #[test]
    fn replay_with_altered_pin_revision_and_version_is_denied() {
        let scope = plan(&subscription(), &event()).unwrap();
        let run = run_at(&scope);
        assert!(checked(&run, &scope, "s").is_ok());
        let state = format!(
            "{{\"version\":1,\"scope\":{{\"tenantId\":\"{}\",\"runId\":\"{}\"}},\"pin\":{{\"graphId\":\"approve\",\"graphRevision\":8,\"graphSchemaVersion\":1}},\"status\":\"waiting\",\"revision\":0,\"leaseGeneration\":0,\"currentNode\":\"s\",\"steps\":[],\"loops\":[],\"finishKey\":null}}",
            scope.company.as_str(),
            scope.run_key
        );
        let mut altered_pin = run.clone();
        altered_pin.checkpoint = CheckpointState::parse(&state).unwrap();
        assert_eq!(
            code(checked(&altered_pin, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(existing_delivery(Some(altered_pin), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        for version in [6, 8] {
            let mut altered_version = run.clone();
            altered_version.version = version;
            assert_eq!(
                code(existing_delivery(Some(altered_version), &scope, "s")),
                "GRAPH_EVENT_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn replay_with_substituted_checkpoint_payload_is_denied() {
        let scope = plan(&subscription(), &event()).unwrap();
        let substituted_current =
            run_with_payload(&scope, "waiting", 0, 0, Some("other"), "[]", None, 7);
        assert_eq!(
            code(checked(&substituted_current, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(existing_delivery(Some(substituted_current), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let substituted_steps = run_with_payload(
            &scope,
            "waiting",
            1,
            0,
            Some("t"),
            "[{\"nodeId\":\"s\",\"key\":\"step-key\",\"output\":\"attacker\"}]",
            None,
            7,
        );
        assert_eq!(
            code(checked(&substituted_steps, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let substituted_lease =
            run_with_payload(&scope, "waiting", 0, 2, Some("s"), "[]", None, 7);
        assert_eq!(
            code(checked(&substituted_lease, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let substituted_finish = run_with_payload(
            &scope,
            "finished",
            1,
            1,
            None,
            "[]",
            Some("finish-key"),
            7,
        );
        assert_eq!(
            code(existing_delivery(Some(substituted_finish), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut substituted_status = run_at(&scope);
        substituted_status.status = "completed".into();
        assert_eq!(
            code(checked(&substituted_status, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut progressed = run_with_payload(
            &scope,
            "waiting",
            1,
            0,
            Some("t"),
            "[{\"nodeId\":\"s\",\"key\":\"step-key\",\"output\":\"ok\"}]",
            None,
            7,
        );
        progressed.cursor_seq = 1;
        progressed.cursor_node = Some("t".into());
        assert!(checked(&progressed, &scope, "s").is_ok());
        assert_eq!(
            existing_delivery(Some(progressed.clone()), &scope, "s").unwrap(),
            Some(Delivery::Replayed(progressed))
        );
    }

    #[test]
    fn replay_with_wrong_version_is_denied() {
        let scope = plan(&subscription(), &event()).unwrap();
        for version in [6, 8] {
            let mut wrong = run_with_payload(&scope, "waiting", 0, 0, Some("s"), "[]", None, 7);
            wrong.version = version;
            assert_eq!(
                code(checked(&wrong, &scope, "s")),
                "GRAPH_EVENT_SOURCE_INVALID"
            );
            assert_eq!(
                code(existing_delivery(Some(wrong), &scope, "s")),
                "GRAPH_EVENT_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn run_key_is_bound_to_tenant_for_same_event_id() {
        let mut other_subscription = subscription();
        other_subscription.company = company("company-2");
        let mut other_event = event();
        other_event.company = company("company-2");
        let planned = plan(&subscription(), &event()).unwrap();
        let foreign = plan(&other_subscription, &other_event).unwrap();
        assert_eq!(foreign.company, company("company-2"));
        assert_ne!(planned.run_key, foreign.run_key);
        assert_eq!(
            code(plan(&other_subscription, &event())),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(plan(&subscription(), &other_event)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn foreign_tenant_replay_is_denied_before_dispatch() {
        let scope = plan(&subscription(), &event()).unwrap();
        let mut foreign_subscription = subscription();
        foreign_subscription.id = "invoice-paid-company-2".into();
        foreign_subscription.company = company("company-2");
        let mut foreign_event = event();
        foreign_event.company = company("company-2");
        assert_eq!(
            code(plan(&subscription(), &foreign_event)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        let foreign_scope = plan(&foreign_subscription, &foreign_event).unwrap();
        assert_ne!(foreign_scope.run_key, scope.run_key);
        let foreign_run = run_at(&foreign_scope);
        assert_eq!(
            code(existing_delivery(
                Some(foreign_run.clone()),
                &scope,
                "s"
            )),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(replay_pinned(Some(foreign_run), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    #[test]
    fn duplicate_after_new_revision_replays_pinned_run() {
        let scope = plan(&subscription(), &event()).unwrap();
        let run = run_at(&scope);
        assert_eq!(run.checkpoint.pin().graph_revision(), 7);
        assert_eq!(run.version, 7);
        assert_eq!(
            replay_pinned(Some(run.clone()), &scope, "s").unwrap(),
            Delivery::Replayed(run)
        );
        let newer = run_with_payload(&scope, "waiting", 0, 0, Some("s"), "[]", None, 8);
        assert_eq!(newer.version, 8);
        assert_eq!(newer.checkpoint.pin().graph_revision(), 8);
        assert_eq!(
            replay_pinned(Some(newer.clone()), &scope, "s").unwrap(),
            Delivery::Replayed(newer)
        );
        let conflict = Error::Business(BusinessError::new(
            FailureKind::Conflict,
            "GRAPH_RUN_START_CONFLICT",
            "The graph run is already pinned to a different revision.",
        ));
        assert!(start_conflict(&conflict));
        let invalid = Error::Business(BusinessError::invalid(
            "GRAPH_RUN_INVALID",
            "A scoped graph run is required.",
        ));
        assert!(!start_conflict(&invalid));
    }

    #[test]
    fn duplicate_recovery_rejects_mismatched_payload() {
        let scope = plan(&subscription(), &event()).unwrap();
        assert_eq!(
            code(replay_pinned(None, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let run = run_at(&scope);
        let mut wrong_start = run.clone();
        wrong_start.start_node = "other".into();
        assert_eq!(
            code(replay_pinned(Some(wrong_start), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut wrong_pin = run_with_payload(&scope, "waiting", 0, 0, Some("s"), "[]", None, 8);
        wrong_pin.version = 7;
        assert_eq!(
            code(replay_pinned(Some(wrong_pin), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(replay_pinned(
                Some(run_with_checkpoint(
                    &scope,
                    "company-2",
                    &scope.run_key,
                    "approve"
                )),
                &scope,
                "s"
            )),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut wrong_product = run;
        wrong_product.product = "crm".into();
        assert_eq!(
            code(replay_pinned(Some(wrong_product), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }
}
