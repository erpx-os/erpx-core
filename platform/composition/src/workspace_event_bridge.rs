use crate::agent_supplementary_menu::ApprovedByScope;
use crate::graph_event::{Delivery, EventSubscription, EventSubscriptions, OwnerEvent, plan};
use crate::workspace_revision_lookup::PgPublishedRevisionLookup;
use crate::workspace_trigger::{
    Planned, PlannedEvent, TriggerContext, TriggerInput, WorkspaceTriggers,
};
use erpx_agent_server::public::supplementary_menu::MenuDefinition;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_run::{GraphRun, GraphRunScope, PgGraphRunStore};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_EVENT_BRIDGE_INVALID",
        "An approved workspace trigger with a valid revision and replay key is required.",
    )
}

fn revision_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH",
        "The record revision does not match the approved workspace trigger revision.",
    )
}

fn replay_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH",
        "The planned delivery does not match the approved workspace trigger replay key.",
    )
}

fn unapproved() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_EVENT_BRIDGE_UNAPPROVED",
        "The workspace trigger record has no trusted published revision.",
    )
}

fn not_event() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_EVENT_BRIDGE_NOT_EVENT",
        "Only an event-bound workspace trigger may enter the graph event flow.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn binding_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH",
        "The planned graph event does not match the approved workspace binding.",
    )
}

fn same(
    run: &GraphRun,
    scope: &GraphRunScope,
    start_node: &str,
    tenant: &CompanyId,
    product: &str,
) -> bool {
    run.company == scope.company
        && run.company == *tenant
        && run.product == scope.product
        && run.product == product
        && run.workflow == scope.workflow
        && run.run_key == scope.run_key
        && run.start_node == start_node
}

fn check_binding(
    approved: &ApprovedTrigger,
    planned: &PlannedEvent,
    sub: &EventSubscription,
) -> Result<(), BusinessError> {
    let scope = plan(sub, &planned.event)?;
    let bound = scope == planned.scope
        && sub.company == approved.tenant
        && sub.product == approved.product
        && planned.event.company == approved.tenant
        && planned.event.product == approved.product
        && sub.id == approved.action_id
        && sub.event_type == approved.event_type
        && sub.workflow == approved.workflow
        && sub.start_node == approved.start_node;
    if bound {
        Ok(())
    } else {
        Err(binding_mismatch())
    }
}

fn require_probe(planned: &PlannedEvent, probe: &PlannedEvent) -> Result<(), BusinessError> {
    if planned != probe {
        return Err(replay_mismatch());
    }
    Ok(())
}

fn candidate(approved: &ApprovedTrigger) -> EventSubscription {
    EventSubscription {
        id: approved.action_id.clone(),
        event_type: approved.event_type.clone(),
        company: approved.tenant.clone(),
        product: approved.product.clone(),
        workflow: approved.workflow.clone(),
        start_node: approved.start_node.clone(),
    }
}

fn replay_probe(approved: &ApprovedTrigger) -> Result<(OwnerEvent, PlannedEvent), BusinessError> {
    approved.validate()?;
    let candidate = candidate(approved);
    let event = OwnerEvent {
        id: approved.replay_key.clone(),
        event_type: approved.event_type.clone(),
        company: approved.tenant.clone(),
        product: approved.product.clone(),
    };
    let scope = plan(&candidate, &event)?;
    Ok((
        event.clone(),
        PlannedEvent {
            delivery_id: approved.replay_key.clone(),
            event,
            scope,
        },
    ))
}

pub trait PublishedRevisionLookup: Send + Sync {
    fn published_revision<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        company: &'c CompanyId,
        menu_id: &'c str,
        record_id: &'c str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<i64>, BusinessError>> + Send + 'c>>;
}

fn require_revision(
    approved: &ApprovedTrigger,
    input: &TriggerInput,
    published: Option<i64>,
) -> Result<(), BusinessError> {
    match published {
        None => Err(unapproved()),
        Some(published) if published != approved.revision || published != input.record.version => {
            Err(revision_mismatch())
        }
        Some(_) => Ok(()),
    }
}

fn require_current(
    approved: &ApprovedTrigger,
    input: &TriggerInput,
    published: Option<i64>,
) -> Result<(), BusinessError> {
    match published {
        None => Err(unapproved()),
        Some(published)
            if published < approved.revision
                || published < input.record.version
                || input.record.version < approved.revision =>
        {
            Err(revision_mismatch())
        }
        Some(_) => Ok(()),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApprovedTrigger {
    revision: i64,
    replay_key: String,
    action_id: String,
    event_type: String,
    workflow: String,
    start_node: String,
    principal: String,
    tenant: CompanyId,
    product: String,
}

impl ApprovedTrigger {
    pub fn new(
        revision: i64,
        replay_key: String,
        action_id: String,
        event_type: String,
        workflow: String,
        start_node: String,
        principal: String,
        tenant: CompanyId,
        product: String,
    ) -> Result<Self, BusinessError> {
        let approved = Self {
            revision,
            replay_key,
            action_id,
            event_type,
            workflow,
            start_node,
            principal,
            tenant,
            product,
        };
        approved.validate()?;
        Ok(approved)
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    pub fn replay_key(&self) -> &str {
        &self.replay_key
    }

    pub fn action_id(&self) -> &str {
        &self.action_id
    }

    pub fn event_type(&self) -> &str {
        &self.event_type
    }

    pub fn workflow(&self) -> &str {
        &self.workflow
    }

    pub fn start_node(&self) -> &str {
        &self.start_node
    }

    pub fn principal(&self) -> &str {
        &self.principal
    }

    pub fn tenant(&self) -> &CompanyId {
        &self.tenant
    }

    pub fn product(&self) -> &str {
        &self.product
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let key = self.replay_key.as_str();
        let ok = self.revision >= 0
            && key.len() == 68
            && key.starts_with("wst:")
            && key[4..].bytes().all(|byte| byte.is_ascii_hexdigit())
            && ok_id(&self.action_id)
            && ok_id(&self.event_type)
            && ok_id(&self.workflow)
            && ok_id(&self.start_node)
            && ok_id(&self.principal)
            && ok_id(self.tenant.as_str())
            && ok_id(&self.product);
        if ok {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

pub struct WorkspaceEventBridge {
    triggers: WorkspaceTriggers,
    revisions: Arc<dyn PublishedRevisionLookup>,
}

impl WorkspaceEventBridge {
    pub fn new(
        triggers: WorkspaceTriggers,
        revisions: Arc<dyn PublishedRevisionLookup>,
    ) -> Self {
        Self {
            triggers,
            revisions,
        }
    }

    pub fn production(
        triggers: WorkspaceTriggers,
        holding_slug: String,
        approved: ApprovedByScope,
    ) -> Self {
        Self::new(
            triggers,
            PgPublishedRevisionLookup::production(holding_slug, approved),
        )
    }

    fn authorize(
        &self,
        approved: &ApprovedTrigger,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<PlannedEvent, BusinessError> {
        approved.validate()?;
        match self.triggers.plan(definition, context, input, now)? {
            Planned::Event(planned)
                if planned.delivery_id == approved.replay_key
                    && planned.event.id == planned.delivery_id =>
            {
                let live = self.triggers.live_subscription(definition, context, input)?;
                let candidate = candidate(approved);
                let expected = plan(&candidate, &planned.event);
                let bound = context.user == approved.principal
                    && context.company == approved.tenant
                    && context.product == approved.product
                    && input.record.company == approved.tenant
                    && definition.company_id == approved.tenant.as_str()
                    && planned.event.company == context.company
                    && planned.event.company == input.record.company
                    && planned.event.product == context.product
                    && planned.event.event_type == approved.event_type
                    && planned.scope.company == planned.event.company
                    && planned.scope.product == planned.event.product
                    && planned.scope.company == context.company
                    && planned.scope.product == context.product
                    && planned.scope.workflow == approved.workflow
                    && definition.company_id == context.company.as_str()
                    && definition.id == input.record.menu_id
                    && live == &candidate
                    && matches!(&expected, Ok(scope) if scope == &planned.scope);
                if bound {
                    Ok(planned)
                } else {
                    Err(binding_mismatch())
                }
            }
            Planned::Event(_) => Err(replay_mismatch()),
            Planned::Action(_) => Err(not_event()),
        }
    }

    fn recover(
        &self,
        approved: &ApprovedTrigger,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<PlannedEvent, BusinessError> {
        let (_, probe) = replay_probe(approved)?;
        let fresh = match self.triggers.plan(definition, context, input, now)? {
            Planned::Event(fresh) => fresh,
            Planned::Action(_) => return Err(not_event()),
        };
        let live = self.triggers.live_subscription(definition, context, input)?;
        let candidate = candidate(approved);
        let expected = plan(&candidate, &fresh.event);
        let bound = context.user == approved.principal
            && context.company == approved.tenant
            && context.product == approved.product
            && input.record.company == approved.tenant
            && definition.company_id == approved.tenant.as_str()
            && definition.id == input.record.menu_id
            && fresh.delivery_id == fresh.event.id
            && fresh.event.company == approved.tenant
            && fresh.event.product == approved.product
            && fresh.event.event_type == approved.event_type
            && fresh.scope.company == approved.tenant
            && fresh.scope.product == approved.product
            && fresh.scope.workflow == approved.workflow
            && matches!(&expected, Ok(scope) if scope == &fresh.scope);
        if !bound {
            return Err(binding_mismatch());
        }
        let mut original = input.clone();
        original.record.version = approved.revision;
        match self.triggers.plan(definition, context, &original, now)? {
            Planned::Event(planned)
                if planned.delivery_id == approved.replay_key
                    && planned.event.id == planned.delivery_id =>
            {
                if live != &candidate {
                    return Err(binding_mismatch());
                }
                require_probe(&planned, &probe)?;
                Ok(probe)
            }
            Planned::Event(_) => Err(replay_mismatch()),
            Planned::Action(_) => Err(not_event()),
        }
    }

    async fn plan(
        &self,
        connection: &mut PgConnection,
        approved: &ApprovedTrigger,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<PlannedEvent, BusinessError> {
        let planned = self.authorize(approved, definition, context, input, now)?;
        let published = self
            .revisions
            .published_revision(
                connection,
                &input.record.company,
                &input.record.menu_id,
                &input.record.record_id,
            )
            .await?;
        require_revision(approved, input, published)?;
        Ok(planned)
    }

    pub async fn deliver(
        &self,
        subscriptions: &EventSubscriptions,
        store: &PgGraphRunStore,
        connection: &mut PgConnection,
        approved: &ApprovedTrigger,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<Delivery, Error> {
        let planned = match self
            .plan(connection, approved, definition, context, input, now)
            .await
        {
            Ok(planned) => planned,
            Err(error) => {
                let probe = match self.recover(approved, definition, context, input, now) {
                    Ok(probe) => probe,
                    Err(_) => return Err(error.into()),
                };
                let sub = match subscriptions.resolve(&probe.event) {
                    Ok(sub) => sub,
                    Err(_) => return Err(error.into()),
                };
                if check_binding(approved, &probe, sub).is_err() {
                    return Err(error.into());
                }
                let published = match self
                    .revisions
                    .published_revision(
                        connection,
                        &approved.tenant,
                        &input.record.menu_id,
                        &input.record.record_id,
                    )
                    .await
                {
                    Ok(published) => published,
                    Err(_) => return Err(error.into()),
                };
                if require_current(approved, input, published).is_err() {
                    return Err(error.into());
                }
                return match subscriptions.load(store, connection, &probe.event).await? {
                    Some(run)
                        if same(
                            &run,
                            &probe.scope,
                            &approved.start_node,
                            &approved.tenant,
                            &approved.product,
                        ) =>
                    {
                        Ok(Delivery::Replayed(run))
                    }
                    _ => Err(error.into()),
                };
            }
        };
        let (_, probe_planned) = replay_probe(approved)?;
        if probe_planned != planned {
            return Err(replay_mismatch().into());
        }
        let sub = subscriptions.resolve(&planned.event)?;
        check_binding(approved, &planned, sub)?;
        if let Some(run) = subscriptions.load(store, connection, &planned.event).await? {
            if !same(
                &run,
                &planned.scope,
                &approved.start_node,
                &approved.tenant,
                &approved.product,
            ) {
                return Err(binding_mismatch().into());
            }
            return Ok(Delivery::Replayed(run));
        }
        let delivery = subscriptions
            .deliver(store, connection, &planned.event, now)
            .await?;
        let run = match &delivery {
            Delivery::Started(run) | Delivery::Replayed(run) => run,
        };
        if !same(
            run,
            &planned.scope,
            &approved.start_node,
            &approved.tenant,
            &approved.product,
        ) {
            return Err(binding_mismatch().into());
        }
        Ok(delivery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_event::{EventSubscription, OwnerEvent};
    use crate::workspace_trigger::{
        TriggerTarget, TriggerValue, TrustedRecord, WorkspaceButton,
    };
    use erpx_agent_server::public::supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use erpx_platform_shared_server::public::CompanyId;
    use sqlx::PgConnection;
    use std::collections::BTreeMap;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;

    const NOW: i64 = 1000;

    struct Revisions(BTreeMap<(String, String, String), i64>);

    impl PublishedRevisionLookup for Revisions {
        fn published_revision<'c>(
            &'c self,
            _connection: &'c mut PgConnection,
            company: &'c CompanyId,
            menu_id: &'c str,
            record_id: &'c str,
        ) -> Pin<Box<dyn Future<Output = Result<Option<i64>, BusinessError>> + Send + 'c>> {
            Box::pin(async move {
                Ok(self
                    .0
                    .get(&(
                        company.as_str().to_owned(),
                        menu_id.to_owned(),
                        record_id.to_owned(),
                    ))
                    .copied())
            })
        }
    }

    fn revisions(entries: Vec<((&str, &str, &str), i64)>) -> Arc<dyn PublishedRevisionLookup> {
        Arc::new(Revisions(
            entries
                .into_iter()
                .map(|((c, m, r), v)| ((c.to_owned(), m.to_owned(), r.to_owned()), v))
                .collect(),
        ))
    }

    fn published() -> Arc<dyn PublishedRevisionLookup> {
        revisions(vec![(("company-1", "menu-1", "record-1"), 2)])
    }

    fn company(id: &str) -> CompanyId {
        CompanyId::new(id).unwrap()
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn field(name: &str) -> MenuField {
        MenuField {
            name: name.into(),
            label: name.into(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: format!("ext_{name}"),
        }
    }

    fn definition() -> MenuDefinition {
        MenuDefinition {
            id: "menu-1".into(),
            company_id: "company-1".into(),
            title: "Shift".into(),
            version: 3,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift".into(),
            },
            fields: vec![field("status")],
        }
    }

    fn context() -> TriggerContext {
        TriggerContext {
            user: "user-1".into(),
            company: company("company-1"),
            product: "finance".into(),
            permissions: vec!["workspace.trigger".into()],
            roles: vec!["staff".into()],
            visible_menus: vec!["menu-1".into()],
            expires_at: 2000,
        }
    }

    fn subscription() -> EventSubscription {
        EventSubscription {
            id: "shift-started".into(),
            event_type: "workspace.shift.started".into(),
            company: company("company-1"),
            product: "finance".into(),
            workflow: "shift".into(),
            start_node: "s".into(),
        }
    }

    fn triggers_with(sub: EventSubscription) -> WorkspaceTriggers {
        WorkspaceTriggers::new(vec![WorkspaceButton {
            id: "bind-1".into(),
            company: company("company-1"),
            product: "finance".into(),
            menu_id: "menu-1".into(),
            button_id: "start-shift".into(),
            label: "Start shift".into(),
            fields: vec!["status".into()],
            permission: "workspace.trigger".into(),
            target: TriggerTarget::Event { subscription: sub },
        }])
        .unwrap()
    }

    fn triggers() -> WorkspaceTriggers {
        triggers_with(subscription())
    }

    fn input() -> TriggerInput {
        TriggerInput {
            button_id: "start-shift".into(),
            record: TrustedRecord {
                company: company("company-1"),
                menu_id: "menu-1".into(),
                record_id: "record-1".into(),
                version: 2,
            },
            idempotency_key: "click-1".into(),
            fields: vec![("status".into(), TriggerValue::Text("open".into()))],
            requester_id: None,
        }
    }

    fn approved() -> ApprovedTrigger {
        let Planned::Event(planned) = triggers()
            .plan(&definition(), &context(), &input(), NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        ApprovedTrigger::new(
            2,
            planned.delivery_id,
            subscription().id,
            subscription().event_type,
            subscription().workflow,
            subscription().start_node,
            context().user,
            company("company-1"),
            "finance".into(),
        )
        .unwrap()
    }

    fn approved_for(
        triggers: &WorkspaceTriggers,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
    ) -> ApprovedTrigger {
        let Planned::Event(planned) = triggers.plan(definition, context, input, NOW).unwrap()
        else {
            panic!("expected event plan");
        };
        let live = triggers
            .live_subscription(definition, context, input)
            .unwrap()
            .clone();
        ApprovedTrigger::new(
            input.record.version,
            planned.delivery_id,
            live.id,
            live.event_type,
            live.workflow,
            live.start_node,
            context.user.clone(),
            context.company.clone(),
            context.product.clone(),
        )
        .unwrap()
    }

    fn bridge() -> WorkspaceEventBridge {
        WorkspaceEventBridge::new(triggers(), published())
    }

    #[test]
    fn approved_event_plans_to_graph_event_scope() {
        let planned = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        assert_eq!(planned.event.id, approved().replay_key());
        assert_eq!(approved().revision(), 2);
        assert_eq!(planned.event.event_type, "workspace.shift.started");
        assert_eq!(planned.scope.workflow, "shift");
        assert_eq!(planned.scope.company, company("company-1"));
        assert_eq!(planned.scope.product, "finance");
    }

    #[test]
    fn duplicate_plan_reuses_event_and_run_key() {
        let first = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let second = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW + 1)
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(second.delivery_id, approved().replay_key());
        assert_eq!(second.event.id, second.delivery_id);
        assert_eq!(second.scope.run_key.len(), 68);
        assert!(second.scope.run_key.starts_with("evt:"));
    }

    #[test]
    fn distinct_events_are_not_suppressed_by_same_delivery() {
        let base = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let mut other_record = input();
        other_record.record.record_id = "record-2".into();
        let other = bridge()
            .authorize(
                &approved_for(&triggers(), &definition(), &context(), &other_record),
                &definition(),
                &context(),
                &other_record,
                NOW,
            )
            .unwrap();
        assert_ne!(other.delivery_id, base.delivery_id);
        assert_ne!(other.event.id, base.event.id);
        assert_ne!(other.scope.run_key, base.scope.run_key);
        let mut other_click = input();
        other_click.idempotency_key = "click-2".into();
        let other = bridge()
            .authorize(
                &approved_for(&triggers(), &definition(), &context(), &other_click),
                &definition(),
                &context(),
                &other_click,
                NOW,
            )
            .unwrap();
        assert_ne!(other.delivery_id, base.delivery_id);
        assert_ne!(other.scope.run_key, base.scope.run_key);
        let mut other_fields = input();
        other_fields.fields = vec![("status".into(), TriggerValue::Text("closed".into()))];
        let other = bridge()
            .authorize(
                &approved_for(&triggers(), &definition(), &context(), &other_fields),
                &definition(),
                &context(),
                &other_fields,
                NOW,
            )
            .unwrap();
        assert_ne!(other.delivery_id, base.delivery_id);
        assert_ne!(other.scope.run_key, base.scope.run_key);
        let menu_two = MenuDefinition {
            id: "menu-2".into(),
            storage: MenuStorageBinding {
                collection: "ext_shift_2".into(),
            },
            ..definition()
        };
        let menu_two_triggers = WorkspaceTriggers::new(vec![WorkspaceButton {
            id: "bind-2".into(),
            company: company("company-1"),
            product: "finance".into(),
            menu_id: "menu-2".into(),
            button_id: "start-shift".into(),
            label: "Start shift".into(),
            fields: vec!["status".into()],
            permission: "workspace.trigger".into(),
            target: TriggerTarget::Event {
                subscription: subscription(),
            },
        }])
        .unwrap();
        let mut menu_two_context = context();
        menu_two_context.visible_menus = vec!["menu-1".into(), "menu-2".into()];
        let mut menu_two_input = input();
        menu_two_input.record.menu_id = "menu-2".into();
        let menu_two_bridge = WorkspaceEventBridge::new(menu_two_triggers.clone(), published());
        let other_menu = menu_two_bridge
            .authorize(
                &approved_for(
                    &menu_two_triggers,
                    &menu_two,
                    &menu_two_context,
                    &menu_two_input,
                ),
                &menu_two,
                &menu_two_context,
                &menu_two_input,
                NOW,
            )
            .unwrap();
        assert_ne!(other_menu.delivery_id, base.delivery_id);
        assert_ne!(other_menu.event.id, base.event.id);
        assert_ne!(other_menu.scope.run_key, base.scope.run_key);
        assert_eq!(other_menu.scope.workflow, base.scope.workflow);
    }

    #[test]
    fn mismatched_revision_fails_closed() {
        let mut moved = input();
        moved.record.version = 3;
        let error = require_revision(&approved(), &moved, Some(2)).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            code(bridge().authorize(&approved(), &definition(), &context(), &moved, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut stale = approved();
        stale.revision = 1;
        assert_eq!(
            code(require_revision(&stale, &input(), Some(2))),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
        assert!(require_revision(&approved(), &input(), Some(2)).is_ok());
    }

    #[test]
    fn mismatched_replay_key_fails_closed() {
        let mut other_click = input();
        other_click.idempotency_key = "click-2".into();
        let error = bridge()
            .authorize(&approved(), &definition(), &context(), &other_click, NOW)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut forged = approved();
        forged.replay_key = format!("wst:{}", "0".repeat(64));
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
    }

    #[test]
    fn invalid_approved_trigger_and_expired_context_fail_closed() {
        for key in ["", "evt-1", "wst:xyz", &format!("wst:{}", "g".repeat(64))] {
            let bad = ApprovedTrigger {
                revision: 2,
                replay_key: key.into(),
                action_id: subscription().id,
                event_type: subscription().event_type,
                workflow: subscription().workflow,
                start_node: subscription().start_node,
                principal: "user-1".into(),
                tenant: company("company-1"),
                product: "finance".into(),
            };
            assert_eq!(
                code(bridge().authorize(&bad, &definition(), &context(), &input(), NOW)),
                "WORKSPACE_EVENT_BRIDGE_INVALID",
                "{key}"
            );
        }
        let mut bad = approved();
        bad.action_id = String::new();
        assert_eq!(
            code(bridge().authorize(&bad, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
        let mut bad = approved();
        bad.workflow = String::new();
        assert_eq!(
            code(bridge().authorize(&bad, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
        let mut bad = approved();
        bad.principal = String::new();
        assert_eq!(
            code(bridge().authorize(&bad, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
        let mut bad = approved();
        bad.product = String::new();
        assert_eq!(
            code(bridge().authorize(&bad, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
        let mut stale = context();
        stale.expires_at = NOW;
        assert_eq!(
            code(bridge().authorize(&approved(), &definition(), &stale, &input(), NOW)),
            "WORKSPACE_TRIGGER_CONTEXT_EXPIRED"
        );
    }

    #[test]
    fn unapproved_event_is_rejected() {
        let error = require_revision(&approved(), &input(), None).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_EVENT_BRIDGE_UNAPPROVED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            code(require_revision(&approved(), &input(), Some(9))),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
    }

    #[test]
    fn authorization_precedes_revision_state() {
        let unpublished = WorkspaceEventBridge::new(triggers(), revisions(Vec::new()));
        let mut stale = context();
        stale.expires_at = NOW;
        assert_eq!(
            code(unpublished.authorize(&approved(), &definition(), &stale, &input(), NOW)),
            "WORKSPACE_TRIGGER_CONTEXT_EXPIRED"
        );
        let mut denied = context();
        denied.permissions = Vec::new();
        assert_eq!(
            code(unpublished.authorize(&approved(), &definition(), &denied, &input(), NOW)),
            "WORKSPACE_TRIGGER_PERMISSION_REQUIRED"
        );
        let mut foreign = context();
        foreign.company = company("company-2");
        assert_eq!(
            code(unpublished.authorize(&approved(), &definition(), &foreign, &input(), NOW)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn changed_workspace_binding_fails_closed() {
        let mut forged = approved();
        forged.workflow = "shift-v2".into();
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.event_type = "workspace.shift.stopped".into();
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut moved = subscription();
        moved.workflow = "shift-v2".into();
        let moved_bridge = WorkspaceEventBridge::new(triggers_with(moved), published());
        assert_eq!(
            code(moved_bridge.authorize(&approved(), &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut moved = subscription();
        moved.start_node = "t".into();
        let moved_bridge = WorkspaceEventBridge::new(triggers_with(moved), published());
        assert_eq!(
            code(moved_bridge.authorize(&approved(), &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut moved = subscription();
        moved.id = "shift-stopped".into();
        let moved_bridge = WorkspaceEventBridge::new(triggers_with(moved), published());
        assert_eq!(
            code(moved_bridge.authorize(&approved(), &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut foreign = context();
        foreign.company = company("company-2");
        assert_eq!(
            code(bridge().authorize(&approved(), &definition(), &foreign, &input(), NOW)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn registry_binding_change_fails_closed() {
        let planned = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        assert!(check_binding(&approved(), &planned, &subscription()).is_ok());
        let mut moved = subscription();
        moved.workflow = "shift-v2".into();
        assert_eq!(
            code(check_binding(&approved(), &planned, &moved)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut moved = subscription();
        moved.id = "shift-stopped".into();
        assert_eq!(
            code(check_binding(&approved(), &planned, &moved)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut moved = subscription();
        moved.start_node = "t".into();
        assert_eq!(
            code(check_binding(&approved(), &planned, &moved)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut moved = subscription();
        moved.event_type = "workspace.shift.stopped".into();
        assert_eq!(
            code(check_binding(&approved(), &planned, &moved)),
            "GRAPH_EVENT_TYPE_MISMATCH"
        );
    }

    #[test]
    fn forged_action_id_fails_plan_binding() {
        let mut forged = approved();
        forged.action_id = "shift-stopped".into();
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
    }

    #[test]
    fn forged_start_node_fails_plan_binding() {
        let mut forged = approved();
        forged.start_node = "t".into();
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
    }

    #[test]
    fn forged_action_and_start_node_fail_recovery() {
        let mut forged = approved();
        forged.action_id = "shift-stopped".into();
        assert_eq!(
            code(bridge().recover(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.start_node = "t".into();
        assert_eq!(
            code(bridge().recover(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
    }

    #[test]
    fn production_bridge_binds_pg_lookup() {
        let bridge =
            WorkspaceEventBridge::production(triggers(), "acme".into(), ApprovedByScope::new());
        assert!(
            bridge
                .authorize(&approved(), &definition(), &context(), &input(), NOW)
                .is_ok()
        );
    }

    #[test]
    fn cross_organization_subscription_fails_closed() {
        let planned = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let mut moved = subscription();
        moved.company = company("company-2");
        assert_eq!(
            code(check_binding(&approved(), &planned, &moved)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        let mut moved = subscription();
        moved.product = "crm".into();
        assert_eq!(
            code(check_binding(&approved(), &planned, &moved)),
            "GRAPH_EVENT_SCOPE_MISMATCH"
        );
        let foreign_event = OwnerEvent {
            company: company("company-2"),
            product: "crm".into(),
            ..planned.event.clone()
        };
        let mut foreign_sub = subscription();
        foreign_sub.company = company("company-2");
        foreign_sub.product = "crm".into();
        let foreign_planned = PlannedEvent {
            scope: plan(&foreign_sub, &foreign_event).unwrap(),
            delivery_id: planned.delivery_id.clone(),
            event: foreign_event,
        };
        assert_eq!(
            code(check_binding(&approved(), &foreign_planned, &foreign_sub)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.start_node = "t".into();
        assert_eq!(
            code(check_binding(&forged, &planned, &subscription())),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
    }

    #[test]
    fn mismatched_principal_tenant_or_product_fails_closed() {
        assert_eq!(approved().principal(), "user-1");
        assert_eq!(approved().tenant(), &company("company-1"));
        assert_eq!(approved().product(), "finance");
        let mut forged = approved();
        forged.principal = "user-2".into();
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.tenant = company("company-2");
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.product = "crm".into();
        assert_eq!(
            code(bridge().authorize(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut other_principal = context();
        other_principal.user = "user-2".into();
        assert_eq!(
            code(bridge().authorize(
                &approved(),
                &definition(),
                &other_principal,
                &input(),
                NOW
            )),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
    }

    #[test]
    fn replay_probe_matches_authorized_plan() {
        let planned = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let (event, probe) = replay_probe(&approved()).unwrap();
        assert_eq!(event, planned.event);
        assert_eq!(probe.event, planned.event);
        assert_eq!(probe.delivery_id, planned.delivery_id);
        assert_eq!(probe.scope, planned.scope);
        assert_eq!(probe.scope.run_key, planned.scope.run_key);
        assert_eq!(event.id, approved().replay_key());
        assert!(check_binding(&approved(), &probe, &subscription()).is_ok());
    }

    #[test]
    fn replay_probe_rejects_invalid_approved_trigger() {
        let mut bad = approved();
        bad.workflow = String::new();
        assert_eq!(
            code(replay_probe(&bad)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
        let mut bad = approved();
        bad.replay_key = format!("evt:{}", "0".repeat(64));
        assert_eq!(
            code(replay_probe(&bad)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
    }

    #[test]
    fn redelivery_probe_identifies_prior_run_after_revision_change() {
        let authorized = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let mut moved = input();
        moved.record.version = 3;
        assert_eq!(
            code(require_revision(&approved(), &moved, Some(3))),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
        assert_eq!(
            code(bridge().authorize(&approved(), &definition(), &context(), &moved, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let (event, probe) = replay_probe(&approved()).unwrap();
        assert_eq!(event, authorized.event);
        assert_eq!(probe, authorized);
        assert_eq!(probe.scope.run_key, authorized.scope.run_key);
        assert!(check_binding(&approved(), &probe, &subscription()).is_ok());
    }

    #[test]
    fn probe_suppression_requires_same_actor_revision_and_grants() {
        let authorized = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let (_, probe) = replay_probe(&approved()).unwrap();
        assert_eq!(probe, authorized);
        let mut other_actor = context();
        other_actor.user = "user-2".into();
        assert_eq!(
            code(bridge().authorize(
                &approved(),
                &definition(),
                &other_actor,
                &input(),
                NOW
            )),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut moved = input();
        moved.record.version = 3;
        assert_eq!(
            code(bridge().authorize(&approved(), &definition(), &context(), &moved, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        assert_eq!(
            code(require_revision(&approved(), &moved, Some(3))),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
        let mut denied = context();
        denied.permissions = Vec::new();
        assert_eq!(
            code(bridge().authorize(&approved(), &definition(), &denied, &input(), NOW)),
            "WORKSPACE_TRIGGER_PERMISSION_REQUIRED"
        );
        let mut extra_field = input();
        extra_field.fields = vec![("secret".into(), TriggerValue::Text("x".into()))];
        assert_eq!(
            code(bridge().authorize(
                &approved(),
                &definition(),
                &context(),
                &extra_field,
                NOW
            )),
            "WORKSPACE_TRIGGER_FIELD_NOT_PERMITTED"
        );
    }

    #[test]
    fn lost_response_after_revision_move_recovers_prior_probe() {
        let authorized = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let mut moved = input();
        moved.record.version = 3;
        assert_eq!(
            code(bridge().authorize(&approved(), &definition(), &context(), &moved, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let probe = bridge()
            .recover(&approved(), &definition(), &context(), &moved, NOW)
            .unwrap();
        assert_eq!(probe, authorized);
        assert_eq!(probe.event, authorized.event);
        assert_eq!(probe.scope, authorized.scope);
        assert_eq!(probe.scope.run_key, authorized.scope.run_key);
        assert_eq!(probe.event.id, approved().replay_key());
        assert_eq!(probe.delivery_id, approved().replay_key());
        let Planned::Event(fresh) = triggers()
            .plan(&definition(), &context(), &moved, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_ne!(fresh.delivery_id, probe.delivery_id);
        assert_ne!(fresh.scope.run_key, probe.scope.run_key);
        assert!(check_binding(&approved(), &probe, &subscription()).is_ok());
    }

    #[test]
    fn probe_recovery_fails_closed_for_actor_grant_and_scope_drift() {
        let mut other_actor = context();
        other_actor.user = "user-2".into();
        assert_eq!(
            code(bridge().recover(
                &approved(),
                &definition(),
                &other_actor,
                &input(),
                NOW
            )),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.principal = "user-2".into();
        assert_eq!(
            code(bridge().recover(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.tenant = company("company-2");
        assert_eq!(
            code(bridge().recover(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut denied = context();
        denied.permissions = Vec::new();
        assert_eq!(
            code(bridge().recover(
                &approved(),
                &definition(),
                &denied,
                &input(),
                NOW
            )),
            "WORKSPACE_TRIGGER_PERMISSION_REQUIRED"
        );
        let mut stale = context();
        stale.expires_at = NOW;
        assert_eq!(
            code(bridge().recover(&approved(), &definition(), &stale, &input(), NOW)),
            "WORKSPACE_TRIGGER_CONTEXT_EXPIRED"
        );
        let mut extra_field = input();
        extra_field.fields = vec![("secret".into(), TriggerValue::Text("x".into()))];
        assert_eq!(
            code(bridge().recover(
                &approved(),
                &definition(),
                &context(),
                &extra_field,
                NOW
            )),
            "WORKSPACE_TRIGGER_FIELD_NOT_PERMITTED"
        );
        let mut foreign = context();
        foreign.company = company("company-2");
        assert!(
            bridge()
                .recover(&approved(), &definition(), &foreign, &input(), NOW)
                .is_err()
        );
        let mut forged = approved();
        forged.product = "crm".into();
        assert_eq!(
            code(bridge().recover(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut foreign_record = input();
        foreign_record.record.company = company("company-2");
        assert_eq!(
            code(bridge().recover(
                &approved(),
                &definition(),
                &context(),
                &foreign_record,
                NOW
            )),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn contradictory_replay_fails_closed() {
        let mut drifted = input();
        drifted.record.version = 3;
        drifted.fields = vec![("status".into(), TriggerValue::Text("closed".into()))];
        assert_eq!(
            code(bridge().recover(&approved(), &definition(), &context(), &drifted, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut drifted = input();
        drifted.record.version = 3;
        drifted.record.record_id = "record-2".into();
        assert_eq!(
            code(bridge().recover(&approved(), &definition(), &context(), &drifted, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut drifted = input();
        drifted.record.version = 3;
        drifted.idempotency_key = "click-2".into();
        assert_eq!(
            code(bridge().recover(&approved(), &definition(), &context(), &drifted, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut drifted = input();
        drifted.record.version = 3;
        let mut moved_definition = definition();
        moved_definition.version = 4;
        assert_eq!(
            code(bridge().recover(
                &approved(),
                &moved_definition,
                &context(),
                &drifted,
                NOW
            )),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut moved = subscription();
        moved.start_node = "t".into();
        let rebound = WorkspaceEventBridge::new(triggers_with(moved), published());
        assert_eq!(
            code(rebound.recover(&approved(), &definition(), &context(), &drifted, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut moved = input();
        moved.record.version = 3;
        assert!(require_current(&approved(), &moved, Some(3)).is_ok());
        assert!(require_current(&approved(), &moved, Some(4)).is_ok());
        assert_eq!(
            code(require_current(&approved(), &moved, Some(2))),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
        assert_eq!(
            code(require_current(&approved(), &moved, None)),
            "WORKSPACE_EVENT_BRIDGE_UNAPPROVED"
        );
        let mut stale = input();
        stale.record.version = 1;
        assert_eq!(
            code(require_current(&approved(), &stale, Some(3))),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
    }

    #[test]
    fn repeated_conflicting_payload_at_same_revision_fails_closed() {
        let authorized = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let mut conflict = input();
        conflict.fields = vec![("status".into(), TriggerValue::Text("closed".into()))];
        assert_eq!(
            code(bridge().authorize(
                &approved(),
                &definition(),
                &context(),
                &conflict,
                NOW
            )),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        assert_eq!(
            code(bridge().recover(&approved(), &definition(), &context(), &conflict, NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let repeat = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW + 1)
            .unwrap();
        assert_eq!(repeat, authorized);
        assert_eq!(repeat.scope.run_key, authorized.scope.run_key);
        assert_eq!(repeat.event.company, authorized.event.company);
    }

    fn run_at(scope: &GraphRunScope, start_node: &str) -> GraphRun {
        let state = format!(
            "{{\"version\":1,\"scope\":{{\"tenantId\":\"{}\",\"runId\":\"{}\"}},\"pin\":{{\"graphId\":\"{}\",\"graphRevision\":7,\"graphSchemaVersion\":1}},\"status\":\"waiting\",\"revision\":0,\"leaseGeneration\":0,\"currentNode\":\"{}\",\"steps\":[],\"loops\":[],\"finishKey\":null}}",
            scope.company.as_str(),
            scope.run_key,
            scope.workflow,
            start_node
        );
        GraphRun {
            company: scope.company.clone(),
            product: scope.product.clone(),
            workflow: scope.workflow.clone(),
            run_key: scope.run_key.clone(),
            start_node: start_node.into(),
            version: 7,
            status: "pending".into(),
            cursor_node: None,
            cursor_seq: 0,
            lease_token: None,
            lease_fence: 0,
            lease_until: None,
            created_at: 1,
            updated_at: 1,
            checkpoint: erpx_workflow_server::public::graph_run::CheckpointState::parse(&state)
                .unwrap(),
        }
    }

    #[test]
    fn replay_identity_retains_organization_context() {
        let authorized = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let run = run_at(&authorized.scope, "s");
        assert!(same(
            &run,
            &authorized.scope,
            "s",
            &company("company-1"),
            "finance"
        ));
        let mut foreign = run.clone();
        foreign.company = company("company-2");
        assert!(!same(
            &foreign,
            &authorized.scope,
            "s",
            &company("company-1"),
            "finance"
        ));
        assert!(!same(
            &run,
            &authorized.scope,
            "s",
            &company("company-2"),
            "finance"
        ));
        let mut other_product = run;
        other_product.product = "crm".into();
        assert!(!same(
            &other_product,
            &authorized.scope,
            "s",
            &company("company-1"),
            "finance"
        ));
    }

    #[test]
    fn recover_probe_mismatch_fails_closed() {
        let planned = bridge()
            .authorize(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let (_, probe) = replay_probe(&approved()).unwrap();
        assert!(require_probe(&planned, &probe).is_ok());
        let mut drifted = planned.clone();
        drifted.scope.run_key = format!("evt:{}", "0".repeat(64));
        assert_eq!(
            code(require_probe(&drifted, &probe)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut drifted = planned.clone();
        drifted.event.product = "crm".into();
        assert_eq!(
            code(require_probe(&drifted, &probe)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut drifted = planned;
        drifted.event.id = format!("wst:{}", "0".repeat(64));
        assert_eq!(
            code(require_probe(&drifted, &probe)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
    }
}

