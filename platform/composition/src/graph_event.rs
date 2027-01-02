use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_revision::{GraphActivePointer, PgGraphRevisionStore};
use erpx_workflow_server::public::graph_run::{
    GraphRun, GraphRunScope, GraphRunStart, PgGraphRunStore,
};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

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

fn event_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_EVENT_CONFLICT",
        "The owner event id was already delivered in this company with different content.",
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

type Key = (String, String, String, String);

type Content = Key;

fn key(event: &OwnerEvent) -> Key {
    (
        event.event_type.clone(),
        event.company.as_str().to_owned(),
        event.product.clone(),
        event.id.clone(),
    )
}

#[derive(Debug)]
struct SeenEntry {
    content: Content,
    scope: (String, String, String),
    generation: u64,
    committed: bool,
}

#[derive(Debug, Default)]
struct Seen {
    entries: HashMap<Key, SeenEntry>,
    next: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Claim {
    generation: u64,
    owner: bool,
}

fn event_content(event: &OwnerEvent, _subscription: &EventSubscription) -> Content {
    (
        event.event_type.clone(),
        event.company.as_str().to_owned(),
        event.product.clone(),
        event.id.clone(),
    )
}

const MAX_COMMITTED: usize = 4096;

const RUN_WORKFLOWS: &str = "SELECT workflow FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND run_key=$3";

const LOCK_DELIVERY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";

fn delivery_lock_key(scope: &GraphRunScope) -> String {
    format!(
        "graph-event:{}:{}:{}",
        scope.company.as_str(),
        scope.product,
        scope.run_key
    )
}

async fn prior_run(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    subscription: &EventSubscription,
    event: &OwnerEvent,
) -> Result<Option<GraphRun>, Error> {
    let current = plan(subscription, event)?;
    sqlx::query(LOCK_DELIVERY)
        .bind(delivery_lock_key(&current))
        .execute(&mut *connection)
        .await?;
    let mut workflows: Vec<String> = sqlx::query_scalar(RUN_WORKFLOWS)
        .bind(current.company.as_str())
        .bind(&current.product)
        .bind(&current.run_key)
        .fetch_all(&mut *connection)
        .await?;
    workflows.sort();
    workflows.dedup();
    if workflows.len() > 1 {
        return Err(source_invalid().into());
    }
    let Some(workflow) = workflows.first() else {
        return Ok(None);
    };
    if *workflow == current.workflow {
        return Ok(None);
    }
    let stored = GraphRunScope {
        company: current.company.clone(),
        product: current.product.clone(),
        workflow: workflow.clone(),
        run_key: current.run_key.clone(),
    };
    let Some(run) = store.load(connection, &stored).await? else {
        return Ok(None);
    };
    prior_checked(&run, &stored)?;
    Ok(Some(run))
}

#[derive(Clone)]
pub struct EventSubscriptions {
    subscriptions: Vec<EventSubscription>,
    seen: Arc<Mutex<Seen>>,
}

impl std::fmt::Debug for EventSubscriptions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EventSubscriptions")
            .field("subscriptions", &self.subscriptions)
            .finish()
    }
}

impl PartialEq for EventSubscriptions {
    fn eq(&self, other: &Self) -> bool {
        self.subscriptions == other.subscriptions
    }
}

impl EventSubscriptions {
    pub fn new(subscriptions: Vec<EventSubscription>) -> Result<Self, BusinessError> {
        let mut keys: HashSet<(String, String, String)> = HashSet::new();
        for subscription in &subscriptions {
            subscription.validate()?;
            if !keys.insert((
                subscription.event_type.clone(),
                subscription.company.as_str().to_owned(),
                subscription.product.clone(),
            )) {
                return Err(subscription_conflict());
            }
        }
        Ok(Self {
            subscriptions,
            seen: Arc::new(Mutex::new(Seen::default())),
        })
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

    fn claim(
        &self,
        event: &OwnerEvent,
        subscription: &EventSubscription,
    ) -> Result<Claim, BusinessError> {
        let key = key(event);
        let content = event_content(event, subscription);
        let scope = (
            subscription.event_type.clone(),
            subscription.company.as_str().to_owned(),
            subscription.product.clone(),
        );
        let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
        let consistent = event.event_type == subscription.event_type
            && event.company == subscription.company
            && event.product == subscription.product;
        let contradicted = seen.entries.values().any(|entry| {
            entry.content.3 == content.3
                && (!consistent
                    || (entry.content.1 == content.1
                        && entry.content.2 == content.2
                        && entry.content.0 != content.0))
        });
        if contradicted {
            return Err(event_conflict());
        }
        if let Some(entry) = seen.entries.get(&key) {
            return Ok(Claim {
                generation: entry.generation,
                owner: false,
            });
        }
        seen.next = seen.next.wrapping_add(1);
        if seen.next == 0 {
            seen.next = 1;
        }
        let generation = seen.next;
        seen.entries.insert(
            key,
            SeenEntry {
                content,
                scope,
                generation,
                committed: false,
            },
        );
        Ok(Claim {
            generation,
            owner: true,
        })
    }

    fn commit(&self, event: &OwnerEvent, subscription: &EventSubscription, claim: Claim) {
        let key = key(event);
        let content = event_content(event, subscription);
        let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(entry) = seen.entries.get_mut(&key) {
            if entry.generation == claim.generation && entry.content == content && !entry.committed
            {
                entry.committed = true;
            }
        }
        let over = seen
            .entries
            .values()
            .filter(|entry| entry.committed)
            .count()
            .saturating_sub(MAX_COMMITTED);
        if over > 0 {
            let mut committed: Vec<(u64, Key)> = seen
                .entries
                .iter()
                .filter(|(_, entry)| entry.committed)
                .map(|(key, entry)| (entry.generation, key.clone()))
                .collect();
            committed.sort();
            for (_, id) in committed.into_iter().take(over) {
                seen.entries.remove(&id);
            }
        }
    }

    fn forget(&self, event: &OwnerEvent, subscription: &EventSubscription, claim: Claim) {
        if !claim.owner {
            return;
        }
        let key = key(event);
        let content = event_content(event, subscription);
        let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
        if matches!(
            seen.entries.get(&key),
            Some(entry)
                if entry.generation == claim.generation
                    && entry.content == content
                    && !entry.committed
        ) {
            seen.entries.remove(&key);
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
        let claim = self.claim(event, subscription)?;
        match prior_run(store, connection, subscription, event).await {
            Ok(Some(run)) => {
                self.commit(event, subscription, claim);
                return Ok(Delivery::Replayed(run));
            }
            Ok(None) => {}
            Err(error) => {
                self.forget(event, subscription, claim);
                return Err(error);
            }
        }
        match deliver(store, connection, subscription, event, now).await {
            Ok(delivery) => {
                self.commit(event, subscription, claim);
                Ok(delivery)
            }
            Err(error) => {
                self.forget(event, subscription, claim);
                Err(error)
            }
        }
    }

    pub async fn load(
        &self,
        store: &PgGraphRunStore,
        connection: &mut PgConnection,
        event: &OwnerEvent,
    ) -> Result<Option<GraphRun>, Error> {
        let subscription = self.resolve(event)?;
        if let Some(run) = load(store, connection, subscription, event).await? {
            return Ok(Some(run));
        }
        prior_run(store, connection, subscription, event).await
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
    let mut stored = run.clone();
    if stored.lease_token.is_none() {
        if stored.lease_until.is_some_and(|until| until <= 0) {
            return Err(source_invalid());
        }
        stored.lease_until = None;
    }
    stored.validate().map_err(|_| source_invalid())?;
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

fn prior_checked(run: &GraphRun, stored: &GraphRunScope) -> Result<(), BusinessError> {
    checked(run, stored, &run.start_node)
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

fn active_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_RUN_ACTIVE_NOT_FOUND",
        "No active graph revision exists in this scope.",
    )
}

fn replay_if_active(
    existing: Option<GraphRun>,
    scope: &GraphRunScope,
    start_node: &str,
    active: Option<&GraphActivePointer>,
) -> Result<Option<Delivery>, BusinessError> {
    match existing_delivery(existing, scope, start_node)? {
        Some(delivery) => {
            if active.is_some() {
                Ok(Some(delivery))
            } else {
                Err(active_not_found())
            }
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
    if existing.is_some() {
        let active = PgGraphRevisionStore::new()
            .active(connection, &scope.company, &scope.product, &scope.workflow)
            .await?;
        if let Some(delivery) =
            replay_if_active(existing, &scope, &subscription.start_node, active.as_ref())?
        {
            return Ok(delivery);
        }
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
        let mut moved = subscription();
        moved.id = "invoice-paid-v2".into();
        moved.workflow = "ship".into();
        moved.start_node = "t".into();
        assert_eq!(planned.run_key, plan(&moved, &event()).unwrap().run_key);
        assert_eq!(planned.workflow, "approve");
        let after = EventSubscriptions::new(vec![moved]).unwrap();
        let before = EventSubscriptions::new(vec![subscription()]).unwrap();
        assert_eq!(before.resolve(&event()).unwrap().id, "invoice-paid");
        assert_eq!(after.resolve(&event()).unwrap().id, "invoice-paid-v2");
        assert_eq!(
            plan(before.resolve(&event()).unwrap(), &event())
                .unwrap()
                .run_key,
            plan(after.resolve(&event()).unwrap(), &event()).unwrap().run_key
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
        let mut same_id_other_company = subscription();
        same_id_other_company.company = company("company-2");
        assert!(EventSubscriptions::new(vec![subscription(), same_id_other_company]).is_ok());
        let mut same_id_other_product = subscription();
        same_id_other_product.product = "crm".into();
        assert!(EventSubscriptions::new(vec![subscription(), same_id_other_product]).is_ok());
        let mut same_id_other_type = subscription();
        same_id_other_type.event_type = "finance.invoice.issued".into();
        assert!(EventSubscriptions::new(vec![subscription(), same_id_other_type]).is_ok());
        assert!(EventSubscriptions::new(vec![]).is_ok());
    }

    #[test]
    fn duplicate_event_id_after_version_change_replays_without_conflict() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        assert!(first.owner);
        registry.commit(&event(), &subscription(), first);
        let replay = registry.claim(&event(), &subscription()).unwrap();
        assert!(!replay.owner);
        let mut other_start = subscription();
        other_start.start_node = "t".into();
        assert!(!registry.claim(&event(), &other_start).unwrap().owner);
        let mut other_workflow = subscription();
        other_workflow.workflow = "ship".into();
        assert!(!registry.claim(&event(), &other_workflow).unwrap().owner);
        let mut other_id = subscription();
        other_id.id = "invoice-issued".into();
        assert!(!registry.claim(&event(), &other_id).unwrap().owner);
        let mut other_product = event();
        other_product.product = "crm".into();
        assert_eq!(
            code(registry.claim(&other_product, &subscription())),
            "GRAPH_EVENT_CONFLICT"
        );
        let mut other_type = event();
        other_type.event_type = "finance.invoice.issued".into();
        assert_eq!(
            code(registry.claim(&other_type, &subscription())),
            "GRAPH_EVENT_CONFLICT"
        );
    }

    #[test]
    fn same_id_conflicting_tenant_same_scope_conflicts_without_second_start() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        assert!(first.owner);
        registry.commit(&event(), &subscription(), first);
        let mut other_tenant = event();
        other_tenant.company = company("company-2");
        let conflict = registry.claim(&other_tenant, &subscription()).unwrap_err();
        assert_eq!(conflict.code, "GRAPH_EVENT_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
        let mut other_tenant_and_origin = other_tenant.clone();
        other_tenant_and_origin.product = "crm".into();
        assert_eq!(
            code(registry.claim(&other_tenant_and_origin, &subscription())),
            "GRAPH_EVENT_CONFLICT"
        );
        assert!(!registry.claim(&event(), &subscription()).unwrap().owner);
    }

    #[test]
    fn independent_scopes_same_id_coexist_same_scope_mismatch_rejected() {
        let pos_subscription = EventSubscription {
            id: "pos-sale-vip".into(),
            event_type: "pos.sale.completed".into(),
            company: company("company-1"),
            product: "pos".into(),
            workflow: "vip-rewards".into(),
            start_node: "s".into(),
        };
        let crm_subscription = EventSubscription {
            id: "crm-vip-points".into(),
            event_type: "pos.sale.completed".into(),
            company: company("company-1"),
            product: "crm".into(),
            workflow: "vip-points".into(),
            start_node: "s".into(),
        };
        let foreign_subscription = EventSubscription {
            id: "pos-sale-vip-company-2".into(),
            event_type: "pos.sale.completed".into(),
            company: company("company-2"),
            product: "pos".into(),
            workflow: "vip-rewards".into(),
            start_node: "s".into(),
        };
        let registry = EventSubscriptions::new(vec![
            pos_subscription.clone(),
            crm_subscription.clone(),
            foreign_subscription.clone(),
        ])
        .unwrap();
        let sale = OwnerEvent {
            id: "sale-1".into(),
            event_type: "pos.sale.completed".into(),
            company: company("company-1"),
            product: "pos".into(),
        };
        let first = registry.claim(&sale, &pos_subscription).unwrap();
        assert!(first.owner);
        registry.commit(&sale, &pos_subscription, first);
        assert!(!registry.claim(&sale, &pos_subscription).unwrap().owner);
        let mut altered_product = sale.clone();
        altered_product.product = "crm".into();
        let independent = registry
            .claim(&altered_product, &crm_subscription)
            .unwrap();
        assert!(independent.owner);
        registry.commit(&altered_product, &crm_subscription, independent);
        assert!(!registry
            .claim(&altered_product, &crm_subscription)
            .unwrap()
            .owner);
        let conflict = registry
            .claim(&altered_product, &pos_subscription)
            .unwrap_err();
        assert_eq!(conflict.code, "GRAPH_EVENT_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
        let mut altered_type = sale.clone();
        altered_type.event_type = "pos.sale.refunded".into();
        assert_eq!(
            code(registry.claim(&altered_type, &pos_subscription)),
            "GRAPH_EVENT_CONFLICT"
        );
        assert!(!registry.claim(&sale, &pos_subscription).unwrap().owner);
        assert_eq!(registry.resolve(&sale).unwrap(), &pos_subscription);
        assert_eq!(
            registry.resolve(&altered_product).unwrap(),
            &crm_subscription
        );
        let mut foreign_sale = sale.clone();
        foreign_sale.company = company("company-2");
        assert!(registry
            .claim(&foreign_sale, &foreign_subscription)
            .unwrap()
            .owner);
        let mut other_sale = sale.clone();
        other_sale.id = "sale-2".into();
        assert!(registry.claim(&other_sale, &pos_subscription).unwrap().owner);
    }

    #[test]
    fn same_id_distinct_tenant_event_is_not_dropped() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        registry.commit(&event(), &subscription(), first);
        let mut foreign_subscription = subscription();
        foreign_subscription.id = "invoice-paid-company-2".into();
        foreign_subscription.company = company("company-2");
        let mut foreign = event();
        foreign.company = company("company-2");
        assert!(registry.claim(&foreign, &foreign_subscription).unwrap().owner);
        assert!(!registry.claim(&event(), &subscription()).unwrap().owner);
        let retry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let claimed = retry.claim(&event(), &subscription()).unwrap();
        retry.forget(&event(), &subscription(), claimed);
        let mut other_product = event();
        other_product.product = "crm".into();
        assert!(retry.claim(&other_product, &subscription()).is_ok());
    }

    #[test]
    fn same_id_altered_type_same_source_conflicts_distinct_tenant_allowed() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        assert!(first.owner);
        registry.commit(&event(), &subscription(), first);
        let mut issued_subscription = subscription();
        issued_subscription.id = "invoice-issued".into();
        issued_subscription.event_type = "finance.invoice.issued".into();
        let mut altered = event();
        altered.event_type = "finance.invoice.issued".into();
        let conflict = registry.claim(&altered, &issued_subscription).unwrap_err();
        assert_eq!(conflict.code, "GRAPH_EVENT_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
        assert!(!registry.claim(&event(), &subscription()).unwrap().owner);
        let mut foreign_subscription = subscription();
        foreign_subscription.id = "invoice-paid-company-2".into();
        foreign_subscription.company = company("company-2");
        let mut foreign_issued_subscription = issued_subscription.clone();
        foreign_issued_subscription.id = "invoice-issued-company-2".into();
        foreign_issued_subscription.company = company("company-2");
        let mut foreign = event();
        foreign.company = company("company-2");
        assert!(registry.claim(&foreign, &foreign_subscription).unwrap().owner);
        let mut foreign_altered = foreign.clone();
        foreign_altered.event_type = "finance.invoice.issued".into();
        assert_eq!(
            code(registry.claim(&foreign_altered, &foreign_issued_subscription)),
            "GRAPH_EVENT_CONFLICT"
        );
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
    fn checked_pins_prior_run_to_stored_workflow_and_start() {
        let mut prior_subscription = subscription();
        prior_subscription.id = "invoice-paid-v1".into();
        prior_subscription.workflow = "ship".into();
        let prior_scope = plan(&prior_subscription, &event()).unwrap();
        let current = plan(&subscription(), &event()).unwrap();
        assert_eq!(prior_scope.run_key, current.run_key);
        assert_ne!(prior_scope.workflow, current.workflow);
        let prior_run = run_with_checkpoint(&prior_scope, "company-1", &prior_scope.run_key, "ship");
        assert!(checked(&prior_run, &prior_scope, "s").is_ok());
        assert!(checked(&prior_run, &prior_scope, &prior_run.start_node).is_ok());
        assert_eq!(
            code(checked(&prior_run, &current, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut tampered_start = prior_run.clone();
        tampered_start.start_node = "other".into();
        assert_eq!(
            code(checked(&tampered_start, &prior_scope, "other")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let foreign = run_with_checkpoint(&prior_scope, "company-2", &prior_scope.run_key, "ship");
        assert_eq!(
            code(checked(&foreign, &prior_scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    #[test]
    fn prior_replay_survives_current_start_change_but_rejects_tampered_run() {
        let prior_scope = plan(&subscription(), &event()).unwrap();
        let mut moved = subscription();
        moved.id = "invoice-paid-v2".into();
        moved.workflow = "ship".into();
        moved.start_node = "t".into();
        let current_scope = plan(&moved, &event()).unwrap();
        assert_eq!(prior_scope.run_key, current_scope.run_key);
        assert_ne!(prior_scope.workflow, current_scope.workflow);
        let prior = run_at(&prior_scope);
        assert!(prior_checked(&prior, &prior_scope).is_ok());
        assert_eq!(
            code(checked(&prior, &prior_scope, &moved.start_node)),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut tampered_start = prior.clone();
        tampered_start.start_node = "other".into();
        assert_eq!(
            code(prior_checked(&tampered_start, &prior_scope)),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut tampered_workflow = prior.clone();
        tampered_workflow.workflow = "ship".into();
        assert_eq!(
            code(prior_checked(&tampered_workflow, &prior_scope)),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let foreign = run_with_checkpoint(&prior_scope, "company-2", &prior_scope.run_key, "approve");
        assert_eq!(
            code(prior_checked(&foreign, &prior_scope)),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    #[test]
    fn same_workflow_different_start_cannot_replay_each_others_run() {
        let mut other = subscription();
        other.id = "invoice-paid-alt".into();
        other.start_node = "t".into();
        let scope = plan(&subscription(), &event()).unwrap();
        assert_eq!(scope, plan(&other, &event()).unwrap());
        let run_s = run_at(&scope);
        assert!(checked(&run_s, &scope, "s").is_ok());
        assert_eq!(
            code(checked(&run_s, &scope, &other.start_node)),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(existing_delivery(Some(run_s.clone()), &scope, &other.start_node)),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(replay_pinned(Some(run_s), &scope, &other.start_node)),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut run_t = run_with_payload(&scope, "waiting", 0, 0, Some("t"), "[]", None, 7);
        run_t.start_node = "t".into();
        assert!(checked(&run_t, &scope, "t").is_ok());
        assert_eq!(
            code(existing_delivery(Some(run_t), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let mut prior = subscription();
        prior.workflow = "ship".into();
        let prior_scope = plan(&prior, &event()).unwrap();
        let prior_run = run_with_checkpoint(&prior_scope, "company-1", &prior_scope.run_key, "ship");
        assert!(checked(&prior_run, &prior_scope, "s").is_ok());
        assert_eq!(
            code(checked(&prior_run, &prior_scope, &other.start_node)),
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

    fn active_pointer(version: i64) -> GraphActivePointer {
        GraphActivePointer {
            product: "finance".into(),
            workflow: "approve".into(),
            version,
            pointer_version: 1,
            created_at: 100,
            updated_at: 100,
        }
    }

    #[test]
    fn duplicate_replay_requires_active_registration() {
        let scope = plan(&subscription(), &event()).unwrap();
        let run = run_at(&scope);
        let error = replay_if_active(Some(run.clone()), &scope, "s", None).unwrap_err();
        assert_eq!(error.code, "GRAPH_RUN_ACTIVE_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(
            replay_if_active(Some(run.clone()), &scope, "s", Some(&active_pointer(7))).unwrap(),
            Some(Delivery::Replayed(run.clone()))
        );
        assert_eq!(
            replay_if_active(Some(run.clone()), &scope, "s", Some(&active_pointer(8))).unwrap(),
            Some(Delivery::Replayed(run))
        );
        assert_eq!(replay_if_active(None, &scope, "s", None).unwrap(), None);
        let mut conflict = run_at(&scope);
        conflict.start_node = "other".into();
        assert_eq!(
            code(replay_if_active(Some(conflict), &scope, "s", None)),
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
        let substituted_lease = run_with_payload(&scope, "waiting", 0, 2, Some("s"), "[]", None, 7);
        assert_eq!(
            code(checked(&substituted_lease, &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        let substituted_finish =
            run_with_payload(&scope, "finished", 1, 1, None, "[]", Some("finish-key"), 7);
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
    fn delivery_lock_key_preserves_identity_across_subscription_versions() {
        let scope = plan(&subscription(), &event()).unwrap();
        let key = delivery_lock_key(&scope);
        assert!(key.starts_with("graph-event:company-1:finance:evt:"));
        let mut moved = subscription();
        moved.id = "invoice-paid-v2".into();
        moved.workflow = "ship".into();
        moved.start_node = "t".into();
        assert_eq!(
            delivery_lock_key(&plan(&moved, &event()).unwrap()),
            key
        );
        let mut foreign_subscription = subscription();
        foreign_subscription.company = company("company-2");
        let mut foreign = event();
        foreign.company = company("company-2");
        assert_ne!(
            delivery_lock_key(&plan(&foreign_subscription, &foreign).unwrap()),
            key
        );
        let mut other_product_subscription = subscription();
        other_product_subscription.product = "crm".into();
        let mut other_product = event();
        other_product.product = "crm".into();
        assert_ne!(
            delivery_lock_key(&plan(&other_product_subscription, &other_product).unwrap()),
            key
        );
        let mut other = event();
        other.id = "evt-2".into();
        assert_ne!(
            delivery_lock_key(&plan(&subscription(), &other).unwrap()),
            key
        );
        let mut other_type_subscription = subscription();
        other_type_subscription.event_type = "finance.invoice.issued".into();
        let mut other_type = event();
        other_type.event_type = "finance.invoice.issued".into();
        assert_ne!(
            delivery_lock_key(&plan(&other_type_subscription, &other_type).unwrap()),
            key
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
            code(existing_delivery(Some(foreign_run.clone()), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(replay_pinned(Some(foreign_run), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    #[test]
    fn identical_event_id_is_scoped_per_organization() {
        let mut other_subscription = subscription();
        other_subscription.id = "invoice-paid-company-2".into();
        other_subscription.company = company("company-2");
        let registry =
            EventSubscriptions::new(vec![subscription(), other_subscription.clone()]).unwrap();
        let mut other_event = event();
        other_event.company = company("company-2");
        assert_eq!(registry.resolve(&event()).unwrap(), &subscription());
        assert_eq!(registry.resolve(&other_event).unwrap(), &other_subscription);
        let scope = plan(&subscription(), &event()).unwrap();
        let other_scope = plan(&other_subscription, &other_event).unwrap();
        assert_ne!(scope.run_key, other_scope.run_key);
        let run = run_at(&scope);
        let other_run = run_at(&other_scope);
        assert_eq!(
            existing_delivery(Some(run.clone()), &scope, "s").unwrap(),
            Some(Delivery::Replayed(run.clone()))
        );
        assert_eq!(
            existing_delivery(Some(other_run.clone()), &other_scope, "s").unwrap(),
            Some(Delivery::Replayed(other_run.clone()))
        );
        assert_eq!(
            code(existing_delivery(Some(run), &other_scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
        assert_eq!(
            code(replay_pinned(Some(other_run), &scope, "s")),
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

    #[test]
    fn leased_replay_is_returned_without_restart() {
        let scope = plan(&subscription(), &event()).unwrap();
        let mut leased = run_with_payload(&scope, "running", 1, 1, Some("s"), "[]", None, 7);
        leased.status = "running".into();
        leased.cursor_node = Some("s".into());
        leased.cursor_seq = 1;
        leased.lease_fence = 1;
        leased.lease_until = Some(9999);
        assert!(checked(&leased, &scope, "s").is_ok());
        assert_eq!(
            existing_delivery(Some(leased.clone()), &scope, "s").unwrap(),
            Some(Delivery::Replayed(leased.clone()))
        );
        assert_eq!(
            replay_pinned(Some(leased.clone()), &scope, "s").unwrap(),
            Delivery::Replayed(leased)
        );
        let mut wrong_cursor = run_with_payload(&scope, "running", 1, 1, Some("s"), "[]", None, 7);
        wrong_cursor.status = "running".into();
        wrong_cursor.cursor_node = Some("other".into());
        wrong_cursor.cursor_seq = 1;
        wrong_cursor.lease_fence = 1;
        wrong_cursor.lease_until = Some(9999);
        assert_eq!(
            code(existing_delivery(Some(wrong_cursor), &scope, "s")),
            "GRAPH_EVENT_SOURCE_INVALID"
        );
    }

    #[test]
    fn malformed_lease_expiry_without_token_is_denied() {
        let scope = plan(&subscription(), &event()).unwrap();
        let mut base = run_with_payload(&scope, "running", 1, 1, Some("s"), "[]", None, 7);
        base.status = "running".into();
        base.cursor_node = Some("s".into());
        base.cursor_seq = 1;
        base.lease_fence = 1;
        base.lease_token = None;
        base.lease_until = None;
        assert!(checked(&base, &scope, "s").is_ok());
        let mut valid_leased = base.clone();
        valid_leased.lease_until = Some(9999);
        assert!(checked(&valid_leased, &scope, "s").is_ok());
        assert_eq!(
            existing_delivery(Some(valid_leased.clone()), &scope, "s").unwrap(),
            Some(Delivery::Replayed(valid_leased))
        );
        for until in [0, -1] {
            let mut malformed = base.clone();
            malformed.lease_until = Some(until);
            assert_eq!(
                code(checked(&malformed, &scope, "s")),
                "GRAPH_EVENT_SOURCE_INVALID"
            );
            assert_eq!(
                code(existing_delivery(Some(malformed), &scope, "s")),
                "GRAPH_EVENT_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn committed_duplicate_survives_subscription_version_change() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        assert!(first.owner);
        registry.commit(&event(), &subscription(), first);
        assert!(!registry.claim(&event(), &subscription()).unwrap().owner);
        let mut moved = subscription();
        moved.id = "invoice-paid-v2".into();
        moved.workflow = "ship".into();
        moved.start_node = "t".into();
        assert!(!registry.claim(&event(), &moved).unwrap().owner);
    }

    #[test]
    fn committed_entries_are_bounded_oldest_first() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let mut first_event = event();
        for index in 0..=MAX_COMMITTED {
            let mut next = event();
            next.id = format!("evt-{index}");
            if index == 0 {
                first_event = next.clone();
            }
            let claim = registry.claim(&next, &subscription()).unwrap();
            registry.commit(&next, &subscription(), claim);
        }
        assert!(registry.claim(&first_event, &subscription()).unwrap().owner);
        let mut last = event();
        last.id = format!("evt-{MAX_COMMITTED}");
        assert!(!registry.claim(&last, &subscription()).unwrap().owner);
    }

    #[test]
    fn owner_claim_forgotten_on_error_so_retry_reclaims() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        assert!(first.owner);
        registry.forget(&event(), &subscription(), first);
        let retry = registry.claim(&event(), &subscription()).unwrap();
        assert!(retry.owner);
        registry.commit(&event(), &subscription(), retry);
        let duplicate = registry.claim(&event(), &subscription()).unwrap();
        assert!(!duplicate.owner);
        registry.forget(&event(), &subscription(), duplicate);
        assert!(!registry.claim(&event(), &subscription()).unwrap().owner);
    }

    #[test]
    fn duplicate_on_version_change_keeps_cross_tenant_distinct() {
        let mut foreign_subscription = subscription();
        foreign_subscription.id = "invoice-paid-company-2".into();
        foreign_subscription.company = company("company-2");
        let registry =
            EventSubscriptions::new(vec![subscription(), foreign_subscription.clone()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        registry.commit(&event(), &subscription(), first);
        let mut foreign = event();
        foreign.company = company("company-2");
        assert!(registry.claim(&foreign, &foreign_subscription).unwrap().owner);
        assert!(!registry.claim(&event(), &subscription()).unwrap().owner);
        let mut moved = subscription();
        moved.workflow = "ship".into();
        moved.start_node = "t".into();
        assert!(!registry.claim(&event(), &moved).unwrap().owner);
        assert_ne!(key(&foreign), key(&event()));
    }

    #[test]
    fn repeated_id_with_changed_subscription_scope_conflicts_across_tenants() {
        let registry = EventSubscriptions::new(vec![subscription()]).unwrap();
        let first = registry.claim(&event(), &subscription()).unwrap();
        assert!(first.owner);
        registry.commit(&event(), &subscription(), first);
        let mut foreign_subscription = subscription();
        foreign_subscription.id = "invoice-paid-company-2".into();
        foreign_subscription.company = company("company-2");
        let conflict = registry.claim(&event(), &foreign_subscription).unwrap_err();
        assert_eq!(conflict.code, "GRAPH_EVENT_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
        let mut other_product_subscription = subscription();
        other_product_subscription.id = "invoice-paid-crm".into();
        other_product_subscription.product = "crm".into();
        assert_eq!(
            code(registry.claim(&event(), &other_product_subscription)),
            "GRAPH_EVENT_CONFLICT"
        );
        let mut other_type_subscription = subscription();
        other_type_subscription.id = "invoice-issued".into();
        other_type_subscription.event_type = "finance.invoice.issued".into();
        assert_eq!(
            code(registry.claim(&event(), &other_type_subscription)),
            "GRAPH_EVENT_CONFLICT"
        );
        assert!(!registry.claim(&event(), &subscription()).unwrap().owner);
        let mut foreign = event();
        foreign.company = company("company-2");
        assert!(registry.claim(&foreign, &foreign_subscription).unwrap().owner);
    }
}
