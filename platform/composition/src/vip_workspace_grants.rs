use crate::agent_supplementary_menu::{
    ApprovedByScope, MENU_MONEY_WRITE_PERMISSION, MENU_VISIBLE_PREFIX, approved_for, sanitize,
};
use crate::vip_reward::{VipActor, VipWorkspaceFuture, VipWorkspaceGrantPort, VipWorkspaceGrants};
use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, MenuFieldKind, PgSupplementaryMenu,
    SupplementaryMenuPorts,
};
use erpx_agent_server::public::workspace_revision::{
    DocumentNode, NodePropValue, PgWorkspaceRevision, WorkspaceDocument,
};
use erpx_crm_server::public::vip_reward::{RewardError, RewardGrant};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const REWARD_ACTION_FIELD: &str = "vip.reward_action";
const REWARD_NOTE_FIELD: &str = "vip.reward_note";
const REWARD_FIELDS: [&str; 2] = [REWARD_ACTION_FIELD, REWARD_NOTE_FIELD];

fn bounded(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

fn denied<T>() -> Result<T, RewardError> {
    Err(RewardError::Denied)
}

fn denied_tx<T>() -> Result<T, PgTransactionError<RewardError>> {
    Err(PgTransactionError::Business(RewardError::Denied))
}

fn unavailable_tx<T>() -> Result<T, PgTransactionError<RewardError>> {
    Err(PgTransactionError::Business(RewardError::Unavailable))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Facts {
    user_id: String,
    company_id: String,
    branch_id: Option<String>,
    org_wide: bool,
    revoked: bool,
    expires_at: i64,
    holding_slug: String,
    menu_id: String,
    workspace_id: String,
    assignment_id: String,
    assignment_version: i64,
    assignment_role: String,
    scope_kind: String,
    scope_node_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LiveAssignment {
    role: String,
    version: i64,
    scope_kind: String,
    scope_node_id: Option<String>,
}

pub struct PgVipWorkspaceGrants {
    facts: Facts,
    pool: DatabasePool,
    approved: ApprovedByScope,
}

impl PgVipWorkspaceGrants {
    pub fn new(
        current: &AuthorizedWorkContext,
        pool: DatabasePool,
        holding_slug: String,
        menu_id: String,
        workspace_id: String,
        approved: ApprovedByScope,
    ) -> Self {
        let selection = current.selection();
        let workspace = selection.workspace();
        let assignment = selection.assignment();
        Self {
            facts: Facts {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned()),
                org_wide: assignment.scope_kind == WorkScopeKind::Holding,
                revoked: assignment.revoked,
                expires_at: current.expires_at(),
                holding_slug,
                menu_id,
                workspace_id,
                assignment_id: assignment.id.as_str().to_owned(),
                assignment_version: assignment.version,
                assignment_role: assignment.role.clone(),
                scope_kind: assignment.scope_kind.as_str().to_owned(),
                scope_node_id: assignment
                    .scope_node_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned()),
            },
            pool,
            approved: sanitize(approved),
        }
    }

    pub async fn current_grants(
        &self,
        connection: &mut PgConnection,
        actor: &VipActor,
        reward: &RewardGrant,
    ) -> Result<VipWorkspaceGrants, PgTransactionError<RewardError>> {
        reward.validate().map_err(PgTransactionError::Business)?;
        let approved =
            approved_for(&self.approved, &self.facts.holding_slug, &self.facts.company_id);
        current_grants_on(connection, &self.facts, actor, reward, &approved).await
    }
}

fn effective_field(node: &DocumentNode) -> Option<String> {
    node.field
        .clone()
        .or_else(|| match node.props.get("field") {
            Some(NodePropValue::Text(text)) => Some(text.clone()),
            _ => None,
        })
}

fn collect_bound(nodes: &[DocumentNode], bound: &mut BTreeSet<String>) {
    for node in nodes {
        if node.component == "menu_field_value" {
            if let Some(field) = effective_field(node) {
                bound.insert(field);
            }
        }
        collect_bound(&node.children, bound);
    }
}

fn bound_fields(document: &WorkspaceDocument) -> BTreeSet<String> {
    let mut bound = BTreeSet::new();
    for page in &document.pages {
        collect_bound(&page.children, &mut bound);
    }
    bound
}

fn reward_fields_permitted(
    menu: &MenuDefinition,
    document: &WorkspaceDocument,
    roles: &BTreeSet<String>,
    money_write: bool,
) -> bool {
    let bound = bound_fields(document);
    REWARD_FIELDS.iter().all(|extension| {
        menu.fields.iter().any(|field| {
            field.extension_field == *extension
                && bound.contains(&field.name)
                && field.write_permitted(roles)
                && (field.kind != MenuFieldKind::Money || money_write)
        })
    })
}

fn resolve_grants(
    facts: &Facts,
    actor: &VipActor,
    reward: &RewardGrant,
    now: i64,
    menu: Option<&MenuDefinition>,
    document: Option<&WorkspaceDocument>,
    approved: &BTreeSet<String>,
    roles: &BTreeSet<String>,
    visible: bool,
    money_write: bool,
    live: Option<&LiveAssignment>,
) -> Result<VipWorkspaceGrants, RewardError> {
    if facts.revoked
        || now >= facts.expires_at
        || !bounded(&facts.user_id)
        || !bounded(&facts.company_id)
        || !bounded(&facts.holding_slug)
        || !bounded(&facts.menu_id)
        || !bounded(&facts.workspace_id)
        || !bounded(&facts.assignment_id)
        || !bounded(&facts.assignment_role)
        || !bounded(&facts.scope_kind)
        || !(1..=MAX_SAFE).contains(&facts.assignment_version)
        || actor.user_id != facts.user_id
        || actor.company_id != facts.company_id
        || actor.branch_id != facts.branch_id
        || actor.org_wide != facts.org_wide
        || reward.company_id != facts.company_id
        || reward.manager_id != actor.user_id
        || roles.is_empty()
        || roles.len() > 64
    {
        return denied();
    }
    let Some(live) = live else {
        return denied();
    };
    if live.role != facts.assignment_role
        || live.version != facts.assignment_version
        || live.scope_kind != facts.scope_kind
        || live.scope_node_id != facts.scope_node_id
        || !bounded(&live.role)
        || !bounded(&live.scope_kind)
    {
        return denied();
    }
    let none = VipWorkspaceGrants {
        menu_granted: false,
        record_granted: false,
        field_granted: false,
    };
    let (Some(menu), Some(document)) = (menu, document) else {
        return Ok(none);
    };
    let approved_fields = ApprovedFields::new(approved.iter().cloned());
    if approved_fields.len() != approved.len()
        || menu.id != facts.menu_id
        || menu.company_id != facts.company_id
        || menu.state != MenuDefinitionState::Published
        || !(1..=MAX_SAFE).contains(&menu.version)
        || document.id != facts.workspace_id
        || document.company_id != facts.company_id
        || document.menu_id != facts.menu_id
        || document.state != MenuDefinitionState::Published
        || !(1..=MAX_SAFE).contains(&document.version)
        || reward.rule_revision != document.version
        || document
            .validate_for_version(menu, &approved_fields, document.version)
            .is_err()
    {
        return Ok(none);
    }
    let menu_granted = visible;
    let branch_covered = live.scope_kind == "holding"
        || (live.scope_kind == "branch"
            && live.scope_node_id.as_deref() == Some(reward.branch_id.as_str()))
        || (live.scope_kind == "department"
            && facts.branch_id.as_deref() == Some(reward.branch_id.as_str()));
    let record_granted =
        menu_granted && branch_covered && bounded(&reward.party_id) && bounded(&reward.sale_id);
    let field_granted =
        record_granted && reward_fields_permitted(menu, document, roles, money_write);
    Ok(VipWorkspaceGrants {
        menu_granted,
        record_granted,
        field_granted,
    })
}

fn owner_error(
    error: PgTransactionError<erpx_platform_shared_server::public::BusinessError>,
) -> PgTransactionError<RewardError> {
    match error {
        PgTransactionError::Business(_) => PgTransactionError::Business(RewardError::Denied),
        PgTransactionError::Persistence(error) => PgTransactionError::Persistence(error),
    }
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, PgTransactionError<RewardError>> {
    let now: i64 =
        sqlx::query_scalar("SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint")
            .fetch_one(&mut *connection)
            .await?;
    if !(1..=MAX_SAFE).contains(&now) {
        return unavailable_tx();
    }
    Ok(now)
}

async fn actor_has_permission(
    connection: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    now: i64,
    permission: &str,
) -> Result<bool, PgTransactionError<RewardError>> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
         AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3) \
         AND public.iam_role_allows(a.role,$1,$4))",
    )
    .bind(company_id)
    .bind(actor_id)
    .bind(now)
    .bind(permission)
    .fetch_one(&mut *connection)
    .await?;
    Ok(found)
}

async fn reload_roles(
    connection: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    now: i64,
) -> Result<BTreeSet<String>, PgTransactionError<RewardError>> {
    let member: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.iam_members m WHERE m.company_id=$1 AND m.user_id=$2 AND m.status='active')",
    )
    .bind(company_id)
    .bind(actor_id)
    .fetch_one(&mut *connection)
    .await?;
    if !member {
        return denied_tx();
    }
    let rows = sqlx::query(
        "SELECT DISTINCT a.role FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
         AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3)",
    )
    .bind(company_id)
    .bind(actor_id)
    .bind(now)
    .fetch_all(&mut *connection)
    .await?;
    let mut roles = BTreeSet::new();
    for row in rows {
        let role: String = row.try_get(0)?;
        if !bounded(&role) {
            return unavailable_tx();
        }
        roles.insert(role);
    }
    Ok(roles)
}

async fn reload_selected(
    connection: &mut PgConnection,
    facts: &Facts,
    now: i64,
) -> Result<Option<LiveAssignment>, PgTransactionError<RewardError>> {
    let row = sqlx::query(
        "SELECT a.role,a.scope_kind,a.scope_node_id,a.version::bigint FROM public.assignments a \
         WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 \
         AND public.iam_assignment_active(a.id,$4) AND public.iam_principal_active($3,$2,$4)",
    )
    .bind(&facts.assignment_id)
    .bind(&facts.company_id)
    .bind(&facts.user_id)
    .bind(now)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let role: String = row.try_get(0)?;
    let scope_kind: String = row.try_get(1)?;
    if !bounded(&role) || !bounded(&scope_kind) {
        return unavailable_tx();
    }
    Ok(Some(LiveAssignment {
        role,
        version: row.try_get(3)?,
        scope_kind,
        scope_node_id: row.try_get(2)?,
    }))
}

async fn current_grants_on(
    connection: &mut PgConnection,
    facts: &Facts,
    actor: &VipActor,
    reward: &RewardGrant,
    approved: &BTreeSet<String>,
) -> Result<VipWorkspaceGrants, PgTransactionError<RewardError>> {
    let now = db_now(&mut *connection).await?;
    let live = reload_selected(&mut *connection, facts, now).await?;
    let roles = reload_roles(&mut *connection, &facts.company_id, &facts.user_id, now).await?;
    if roles.is_empty() {
        return denied_tx();
    }
    let visible_permission = format!("{MENU_VISIBLE_PREFIX}{}", facts.menu_id);
    let visible = actor_has_permission(
        &mut *connection,
        &facts.company_id,
        &facts.user_id,
        now,
        &visible_permission,
    )
    .await?;
    let money_write = actor_has_permission(
        &mut *connection,
        &facts.company_id,
        &facts.user_id,
        now,
        MENU_MONEY_WRITE_PERMISSION,
    )
    .await?;
    let document = {
        let mut revisions = PgWorkspaceRevision::new(&mut *connection);
        revisions
            .revision(
                &facts.company_id,
                &facts.workspace_id,
                reward.rule_revision,
            )
            .await
            .map_err(owner_error)?
            .map(|record| record.document)
    };
    let menu = {
        let mut menus = PgSupplementaryMenu::new(&mut *connection);
        menus
            .published(&facts.menu_id, &facts.company_id)
            .await
            .map_err(owner_error)?
    };
    resolve_grants(
        facts,
        actor,
        reward,
        now,
        menu.as_ref(),
        document.as_ref(),
        approved,
        &roles,
        visible,
        money_write,
        live.as_ref(),
    )
    .map_err(PgTransactionError::Business)
}

impl VipWorkspaceGrantPort for PgVipWorkspaceGrants {
    fn grants<'a>(
        &'a mut self,
        actor: &'a VipActor,
        reward: &'a RewardGrant,
    ) -> VipWorkspaceFuture<'a> {
        Box::pin(async move {
            reward.validate()?;
            let facts = self.facts.clone();
            let actor = actor.clone();
            let reward = reward.clone();
            let approved = approved_for(&self.approved, &facts.holding_slug, &facts.company_id);
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, RewardError, _>(TransactionOptions::default(), move |connection| {
                    let facts = facts.clone();
                    let actor = actor.clone();
                    let reward = reward.clone();
                    let approved = approved.clone();
                    Box::pin(async move {
                        current_grants_on(&mut *connection, &facts, &actor, &reward, &approved)
                            .await
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => RewardError::Unavailable,
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_agent_server::public::supplementary_menu::{MenuField, MenuStorageBinding};
    use erpx_agent_server::public::workspace_revision::PageDocument;
    use std::collections::BTreeMap;

    const NOW: i64 = 1_700_000_000_000;
    const NONE: VipWorkspaceGrants = VipWorkspaceGrants {
        menu_granted: false,
        record_granted: false,
        field_granted: false,
    };
    const ALL: VipWorkspaceGrants = VipWorkspaceGrants {
        menu_granted: true,
        record_granted: true,
        field_granted: true,
    };

    fn facts() -> Facts {
        Facts {
            user_id: "manager-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            org_wide: false,
            revoked: false,
            expires_at: NOW + 60_000,
            holding_slug: "acme".to_owned(),
            menu_id: "menu-vip-reward".to_owned(),
            workspace_id: "workspace-vip-rewards".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            assignment_version: 1,
            assignment_role: "managers".to_owned(),
            scope_kind: "branch".to_owned(),
            scope_node_id: Some("branch-1".to_owned()),
        }
    }

    fn live_for(facts: &Facts) -> LiveAssignment {
        LiveAssignment {
            role: facts.assignment_role.clone(),
            version: facts.assignment_version,
            scope_kind: facts.scope_kind.clone(),
            scope_node_id: facts.scope_node_id.clone(),
        }
    }

    fn actor() -> VipActor {
        VipActor {
            user_id: "manager-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            org_wide: false,
        }
    }

    fn reward() -> RewardGrant {
        RewardGrant {
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            sale_id: "sale-1".to_owned(),
            party_id: "party-1".to_owned(),
            rule_id: "rule-1".to_owned(),
            graph_run_id: "graph-run-1".to_owned(),
            approval_id: "approval-1".to_owned(),
            manager_id: "manager-1".to_owned(),
            currency: "THB".to_owned(),
            sale_version: 1,
            rule_revision: 1,
            total_minor: 12_500,
        }
    }

    fn field(name: &str, extension: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn menu() -> MenuDefinition {
        MenuDefinition {
            id: "menu-vip-reward".to_owned(),
            company_id: "company-1".to_owned(),
            title: "VIP rewards".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_vip_rewards".to_owned(),
            },
            fields: vec![
                field("reward_action", REWARD_ACTION_FIELD),
                field("reward_note", REWARD_NOTE_FIELD),
            ],
        }
    }

    fn bound_node(id: &str, name: &str) -> DocumentNode {
        let mut node = DocumentNode {
            id: id.to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some(name.to_owned()),
            label: Some(name.to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        node.props
            .insert("field".to_owned(), NodePropValue::Text(name.to_owned()));
        node.props
            .insert("label".to_owned(), NodePropValue::Text(name.to_owned()));
        node.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        node
    }

    fn document() -> WorkspaceDocument {
        let section = DocumentNode {
            id: "node-main".to_owned(),
            component: "section".to_owned(),
            field: None,
            label: Some("Main".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: vec![
                bound_node("node-action", "reward_action"),
                bound_node("node-note", "reward_note"),
            ],
        };
        WorkspaceDocument {
            id: "workspace-vip-rewards".to_owned(),
            company_id: "company-1".to_owned(),
            title: "VIP rewards".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            menu_id: "menu-vip-reward".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Rewards".to_owned(),
                route: "ext/vip-rewards".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn approved() -> BTreeSet<String> {
        [REWARD_ACTION_FIELD.to_owned(), REWARD_NOTE_FIELD.to_owned()]
            .into_iter()
            .collect()
    }

    fn roles() -> BTreeSet<String> {
        ["managers".to_owned()].into_iter().collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_live(
        facts: &Facts,
        actor: &VipActor,
        reward: &RewardGrant,
        now: i64,
        menu: Option<&MenuDefinition>,
        document: Option<&WorkspaceDocument>,
        approved: &BTreeSet<String>,
        roles: &BTreeSet<String>,
        visible: bool,
        money_write: bool,
        live: Option<&LiveAssignment>,
    ) -> Result<VipWorkspaceGrants, RewardError> {
        resolve_grants(
            facts,
            actor,
            reward,
            now,
            menu,
            document,
            approved,
            roles,
            visible,
            money_write,
            live,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve(
        facts: &Facts,
        actor: &VipActor,
        reward: &RewardGrant,
        now: i64,
        menu: Option<&MenuDefinition>,
        document: Option<&WorkspaceDocument>,
        approved: &BTreeSet<String>,
        roles: &BTreeSet<String>,
        visible: bool,
        money_write: bool,
    ) -> Result<VipWorkspaceGrants, RewardError> {
        let live = live_for(facts);
        resolve_live(
            facts,
            actor,
            reward,
            now,
            menu,
            document,
            approved,
            roles,
            visible,
            money_write,
            Some(&live),
        )
    }

    fn granted() -> Result<VipWorkspaceGrants, RewardError> {
        resolve(
            &facts(),
            &actor(),
            &reward(),
            NOW,
            Some(&menu()),
            Some(&document()),
            &approved(),
            &roles(),
            true,
            false,
        )
    }

    #[test]
    fn complete_grants_resolve_for_current_branch_manager() {
        assert_eq!(granted(), Ok(ALL));
    }

    #[test]
    fn org_wide_manager_resolves_record_in_another_branch() {
        let mut facts = facts();
        facts.org_wide = true;
        facts.branch_id = None;
        let mut actor = actor();
        actor.org_wide = true;
        actor.branch_id = None;
        assert_eq!(
            resolve(
                &facts,
                &actor,
                &reward(),
                NOW,
                Some(&menu()),
                Some(&document()),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(ALL)
        );
    }

    #[test]
    fn missing_unpublished_or_zero_revision_fails_closed() {
        let document = document();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                None,
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let menu = menu();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                None,
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let mut draft_menu = self::menu();
        draft_menu.state = MenuDefinitionState::Draft;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&draft_menu),
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let mut draft_document = self::document();
        draft_document.state = MenuDefinitionState::Draft;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&draft_document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let mut zero_menu = self::menu();
        zero_menu.version = 0;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&zero_menu),
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
    }

    #[test]
    fn foreign_menu_document_and_unapproved_fields_fail_closed() {
        let document = document();
        let mut foreign_menu = menu();
        foreign_menu.company_id = "company-2".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&foreign_menu),
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let menu = menu();
        let mut foreign_document = self::document();
        foreign_document.company_id = "company-2".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&foreign_document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let mut other_menu_document = self::document();
        other_menu_document.menu_id = "menu-other".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&other_menu_document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        for approved in [
            BTreeSet::new(),
            [REWARD_ACTION_FIELD.to_owned()].into_iter().collect(),
            ["core.reward_note".to_owned()].into_iter().collect(),
        ] {
            assert_eq!(
                resolve(
                    &facts(),
                    &actor(),
                    &reward(),
                    NOW,
                    Some(&menu),
                    Some(&document),
                    &approved,
                    &roles(),
                    true,
                    false,
                ),
                Ok(NONE)
            );
        }
    }

    #[test]
    fn invisible_menu_and_foreign_branch_deny_record_and_field() {
        let menu = menu();
        let document = document();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved(),
                &roles(),
                false,
                false,
            ),
            Ok(NONE)
        );
        let mut foreign_branch = actor();
        foreign_branch.branch_id = Some("branch-2".to_owned());
        let mut foreign_facts = facts();
        foreign_facts.branch_id = Some("branch-2".to_owned());
        foreign_facts.scope_node_id = Some("branch-2".to_owned());
        assert_eq!(
            resolve(
                &foreign_facts,
                &foreign_branch,
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(VipWorkspaceGrants {
                menu_granted: true,
                record_granted: false,
                field_granted: false,
            })
        );
        let mut blank_party = reward();
        blank_party.party_id = "   ".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &blank_party,
                NOW,
                Some(&menu),
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(VipWorkspaceGrants {
                menu_granted: true,
                record_granted: false,
                field_granted: false,
            })
        );
    }

    #[test]
    fn unpermitted_unbound_missing_and_money_fields_deny_field_only() {
        let document = document();
        let mut gated = menu();
        gated.fields[1].audience = vec!["managers".to_owned()];
        let cashiers: BTreeSet<String> = ["cashiers".to_owned()].into_iter().collect();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&gated),
                Some(&document),
                &approved(),
                &cashiers,
                true,
                false,
            ),
            Ok(VipWorkspaceGrants {
                menu_granted: true,
                record_granted: true,
                field_granted: false,
            })
        );
        let mut unbound = self::document();
        unbound.pages[0].children[0].children.pop();
        let menu = menu();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&unbound),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(VipWorkspaceGrants {
                menu_granted: true,
                record_granted: true,
                field_granted: false,
            })
        );
        let mut partial = self::menu();
        partial.fields.pop();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&partial),
                Some(&unbound),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(VipWorkspaceGrants {
                menu_granted: true,
                record_granted: true,
                field_granted: false,
            })
        );
        let mut money = self::menu();
        money.fields[0].kind = MenuFieldKind::Money;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&money),
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(VipWorkspaceGrants {
                menu_granted: true,
                record_granted: true,
                field_granted: false,
            })
        );
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&money),
                Some(&document),
                &approved(),
                &roles(),
                true,
                true,
            ),
            Ok(ALL)
        );
    }

    #[test]
    fn missing_or_mismatched_authority_is_denied() {
        let menu = menu();
        let document = document();
        let approved = approved();
        let roles = roles();
        let mut revoked = facts();
        revoked.revoked = true;
        assert_eq!(
            resolve(
                &revoked,
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW + 60_000,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW + 59_999,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Ok(ALL)
        );
        let mut other_actor = actor();
        other_actor.user_id = "cashier-1".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &other_actor,
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
        let mut foreign_actor = actor();
        foreign_actor.company_id = "company-2".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &foreign_actor,
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
        let mut foreign_reward = reward();
        foreign_reward.company_id = "company-2".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &foreign_reward,
                NOW,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
        let mut other_manager = reward();
        other_manager.manager_id = "manager-2".to_owned();
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &other_manager,
                NOW,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved,
                &BTreeSet::new(),
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
        let mut blank_menu = facts();
        blank_menu.menu_id = String::new();
        assert_eq!(
            resolve(
                &blank_menu,
                &actor(),
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved,
                &roles,
                true,
                false,
            ),
            Err(RewardError::Denied)
        );
    }

    #[test]
    fn stale_selected_assignment_denied_after_revocation_role_change_and_branch_transfer() {
        let menu = menu();
        let document = document();
        let approved = approved();
        let roles = roles();
        let base = facts();
        let mut variants: Vec<Option<LiveAssignment>> = vec![None];
        let mut revoked_role = live_for(&base);
        revoked_role.role = "cashiers".to_owned();
        variants.push(Some(revoked_role));
        let mut bumped = live_for(&base);
        bumped.version = base.assignment_version + 1;
        variants.push(Some(bumped));
        let mut transferred = live_for(&base);
        transferred.scope_node_id = Some("branch-2".to_owned());
        variants.push(Some(transferred));
        let mut widened = live_for(&base);
        widened.scope_kind = "holding".to_owned();
        widened.scope_node_id = None;
        variants.push(Some(widened));
        for live in &variants {
            assert_eq!(
                resolve_live(
                    &base,
                    &actor(),
                    &reward(),
                    NOW,
                    Some(&menu),
                    Some(&document),
                    &approved,
                    &roles,
                    true,
                    false,
                    live.as_ref(),
                ),
                Err(RewardError::Denied)
            );
        }
        assert_eq!(granted(), Ok(ALL));
    }

    #[test]
    fn live_branch_scope_mismatch_denies_record_and_field_only() {
        let menu = menu();
        let document = document();
        let mut foreign = facts();
        foreign.branch_id = Some("branch-2".to_owned());
        foreign.scope_node_id = Some("branch-2".to_owned());
        let mut foreign_actor = actor();
        foreign_actor.branch_id = Some("branch-2".to_owned());
        assert_eq!(
            resolve(
                &foreign,
                &foreign_actor,
                &reward(),
                NOW,
                Some(&menu),
                Some(&document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(VipWorkspaceGrants {
                menu_granted: true,
                record_granted: false,
                field_granted: false,
            })
        );
    }

    #[test]
    fn rolled_back_menu_and_stale_workspace_revision_fail_closed() {
        let mut disabled_menu = menu();
        disabled_menu.state = MenuDefinitionState::Disabled;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&disabled_menu),
                Some(&document()),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let mut disabled_document = document();
        disabled_document.state = MenuDefinitionState::Disabled;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu()),
                Some(&disabled_document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let mut stale_reward = reward();
        stale_reward.rule_revision = document().version + 1;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &stale_reward,
                NOW,
                Some(&menu()),
                Some(&document()),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        let mut advanced_document = document();
        advanced_document.version = document().version + 1;
        assert_eq!(
            resolve(
                &facts(),
                &actor(),
                &reward(),
                NOW,
                Some(&menu()),
                Some(&advanced_document),
                &approved(),
                &roles(),
                true,
                false,
            ),
            Ok(NONE)
        );
        assert_eq!(granted(), Ok(ALL));
    }

    #[test]
    fn replay_after_revocation_expiry_and_permission_loss_is_denied() {
        let mut revoked = facts();
        revoked.revoked = true;
        assert_eq!(
            resolve_live(
                &revoked,
                &actor(),
                &reward(),
                NOW + 60_000,
                Some(&menu()),
                Some(&document()),
                &approved(),
                &roles(),
                false,
                false,
                None,
            ),
            Err(RewardError::Denied)
        );
        assert_eq!(granted(), Ok(ALL));
    }
}
