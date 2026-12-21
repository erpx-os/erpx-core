use crate::graph_event::{Delivery, EventSubscription, EventSubscriptions, plan};
use crate::workspace_trigger::{
    Planned, PlannedEvent, TriggerContext, TriggerInput, WorkspaceTriggers,
};
use erpx_agent_server::public::supplementary_menu::MenuDefinition;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_run::{GraphRun, GraphRunScope, PgGraphRunStore};
use sqlx::PgConnection;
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

fn same(run: &GraphRun, scope: &GraphRunScope, start_node: &str) -> bool {
    run.company == scope.company
        && run.product == scope.product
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

pub trait PublishedRevisionLookup: Send + Sync {
    fn published_revision(
        &self,
        company: &CompanyId,
        menu_id: &str,
        record_id: &str,
    ) -> Result<Option<i64>, BusinessError>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApprovedTrigger {
    revision: i64,
    replay_key: String,
    action_id: String,
    event_type: String,
    workflow: String,
    start_node: String,
}

impl ApprovedTrigger {
    pub fn new(
        revision: i64,
        replay_key: String,
        action_id: String,
        event_type: String,
        workflow: String,
        start_node: String,
    ) -> Result<Self, BusinessError> {
        let approved = Self {
            revision,
            replay_key,
            action_id,
            event_type,
            workflow,
            start_node,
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

    pub fn validate(&self) -> Result<(), BusinessError> {
        let key = self.replay_key.as_str();
        let ok = self.revision >= 0
            && key.len() == 68
            && key.starts_with("wst:")
            && key[4..].bytes().all(|byte| byte.is_ascii_hexdigit())
            && ok_id(&self.action_id)
            && ok_id(&self.event_type)
            && ok_id(&self.workflow)
            && ok_id(&self.start_node);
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

    pub fn plan(
        &self,
        approved: &ApprovedTrigger,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<PlannedEvent, BusinessError> {
        approved.validate()?;
        match self.revisions.published_revision(
            &input.record.company,
            &input.record.menu_id,
            &input.record.record_id,
        )? {
            None => return Err(unapproved()),
            Some(published)
                if published != approved.revision || published != input.record.version =>
            {
                return Err(revision_mismatch());
            }
            Some(_) => {}
        }
        match self.triggers.plan(definition, context, input, now)? {
            Planned::Event(planned)
                if planned.delivery_id == approved.replay_key
                    && planned.event.id == planned.delivery_id =>
            {
                let candidate = EventSubscription {
                    id: approved.action_id.clone(),
                    event_type: approved.event_type.clone(),
                    company: planned.event.company.clone(),
                    product: planned.event.product.clone(),
                    workflow: approved.workflow.clone(),
                    start_node: approved.start_node.clone(),
                };
                let expected = plan(&candidate, &planned.event);
                let bound = planned.event.company == context.company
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
        let planned = self.plan(approved, definition, context, input, now)?;
        let sub = subscriptions.resolve(&planned.event)?;
        check_binding(approved, &planned, sub)?;
        if let Some(run) = subscriptions.load(store, connection, &planned.event).await? {
            if !same(&run, &planned.scope, &approved.start_node) {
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
        if !same(run, &planned.scope, &approved.start_node) {
            return Err(binding_mismatch().into());
        }
        Ok(delivery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_event::EventSubscription;
    use crate::workspace_trigger::{
        TriggerTarget, TriggerValue, TrustedRecord, WorkspaceButton,
    };
    use erpx_agent_server::public::supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use erpx_platform_shared_server::public::CompanyId;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    const NOW: i64 = 1000;

    struct Revisions(BTreeMap<(String, String, String), i64>);

    impl PublishedRevisionLookup for Revisions {
        fn published_revision(
            &self,
            company: &CompanyId,
            menu_id: &str,
            record_id: &str,
        ) -> Result<Option<i64>, BusinessError> {
            Ok(self.0.get(&(
                company.as_str().to_owned(),
                menu_id.to_owned(),
                record_id.to_owned(),
            )).copied())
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
        )
        .unwrap()
    }

    fn bridge() -> WorkspaceEventBridge {
        WorkspaceEventBridge::new(triggers(), published())
    }

    #[test]
    fn approved_event_plans_to_graph_event_scope() {
        let planned = bridge()
            .plan(&approved(), &definition(), &context(), &input(), NOW)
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
            .plan(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap();
        let second = bridge()
            .plan(&approved(), &definition(), &context(), &input(), NOW + 1)
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(second.delivery_id, approved().replay_key());
        assert_eq!(second.event.id, second.delivery_id);
        assert_eq!(second.scope.run_key.len(), 68);
        assert!(second.scope.run_key.starts_with("evt:"));
    }

    #[test]
    fn mismatched_revision_fails_closed() {
        let mut moved = input();
        moved.record.version = 3;
        let error = bridge()
            .plan(&approved(), &definition(), &context(), &moved, NOW)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut stale = approved();
        stale.revision = 1;
        assert_eq!(
            code(bridge().plan(&stale, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
    }

    #[test]
    fn mismatched_replay_key_fails_closed() {
        let mut other_click = input();
        other_click.idempotency_key = "click-2".into();
        let error = bridge()
            .plan(&approved(), &definition(), &context(), &other_click, NOW)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut forged = approved();
        forged.replay_key = format!("wst:{}", "0".repeat(64));
        assert_eq!(
            code(bridge().plan(&forged, &definition(), &context(), &input(), NOW)),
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
            };
            assert_eq!(
                code(bridge().plan(&bad, &definition(), &context(), &input(), NOW)),
                "WORKSPACE_EVENT_BRIDGE_INVALID",
                "{key}"
            );
        }
        let mut bad = approved();
        bad.action_id = String::new();
        assert_eq!(
            code(bridge().plan(&bad, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
        let mut bad = approved();
        bad.workflow = String::new();
        assert_eq!(
            code(bridge().plan(&bad, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_INVALID"
        );
        let mut stale = context();
        stale.expires_at = NOW;
        assert_eq!(
            code(bridge().plan(&approved(), &definition(), &stale, &input(), NOW)),
            "WORKSPACE_TRIGGER_CONTEXT_EXPIRED"
        );
    }

    #[test]
    fn unapproved_event_is_rejected() {
        let unapproved_bridge =
            WorkspaceEventBridge::new(triggers(), revisions(Vec::new()));
        let error = unapproved_bridge
            .plan(&approved(), &definition(), &context(), &input(), NOW)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_EVENT_BRIDGE_UNAPPROVED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let diverged = WorkspaceEventBridge::new(
            triggers(),
            revisions(vec![(("company-1", "menu-1", "record-1"), 9)]),
        );
        assert_eq!(
            code(diverged.plan(&approved(), &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REVISION_MISMATCH"
        );
    }

    #[test]
    fn changed_workspace_binding_fails_closed() {
        let mut forged = approved();
        forged.workflow = "shift-v2".into();
        assert_eq!(
            code(bridge().plan(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut forged = approved();
        forged.event_type = "workspace.shift.stopped".into();
        assert_eq!(
            code(bridge().plan(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
        let mut moved = subscription();
        moved.workflow = "shift-v2".into();
        let moved_bridge = WorkspaceEventBridge::new(triggers_with(moved), published());
        assert_eq!(
            code(moved_bridge.plan(&approved(), &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut moved = subscription();
        moved.start_node = "t".into();
        let moved_bridge = WorkspaceEventBridge::new(triggers_with(moved), published());
        assert_eq!(
            code(moved_bridge.plan(&approved(), &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut moved = subscription();
        moved.id = "shift-stopped".into();
        let moved_bridge = WorkspaceEventBridge::new(triggers_with(moved), published());
        assert_eq!(
            code(moved_bridge.plan(&approved(), &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_REPLAY_MISMATCH"
        );
        let mut foreign = context();
        foreign.company = company("company-2");
        assert_eq!(
            code(bridge().plan(&approved(), &definition(), &foreign, &input(), NOW)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn registry_binding_change_fails_closed() {
        let planned = bridge()
            .plan(&approved(), &definition(), &context(), &input(), NOW)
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
            code(bridge().plan(&forged, &definition(), &context(), &input(), NOW)),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
    }

    #[test]
    fn cross_organization_subscription_fails_closed() {
        let planned = bridge()
            .plan(&approved(), &definition(), &context(), &input(), NOW)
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
        let mut forged = approved();
        forged.start_node = "t".into();
        assert_eq!(
            code(check_binding(&forged, &planned, &subscription())),
            "WORKSPACE_EVENT_BRIDGE_BINDING_MISMATCH"
        );
    }
}

