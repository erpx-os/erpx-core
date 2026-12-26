use crate::agent_supplementary_menu::{ApprovedByScope, approved_for, sanitize};
use crate::workspace_event_bridge::PublishedRevisionLookup;
use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, PgSupplementaryMenu,
    SupplementaryMenuPorts,
};
use erpx_agent_server::public::workspace_revision::{PgWorkspaceRevision, WorkspaceDocument};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::PgConnection;
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_REVISION_LOOKUP_INPUT_INVALID",
        "Provide a bounded published workspace revision lookup.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_REVISION_LOOKUP_UNAVAILABLE",
        "The published workspace revision lookup is unavailable.",
    )
}

fn tx_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn bounded(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

fn menu_fields(
    company_id: &str,
    menu_id: &str,
    menu: &MenuDefinition,
    approved: &BTreeSet<String>,
) -> Option<ApprovedFields> {
    if menu.company_id != company_id
        || menu.id != menu_id
        || menu.state != MenuDefinitionState::Published
        || !(1..=MAX_SAFE).contains(&menu.version)
    {
        return None;
    }
    let fields = ApprovedFields::new(approved.iter().cloned());
    if fields.len() != approved.len() || menu.validate_approved(&fields).is_err() {
        return None;
    }
    Some(fields)
}

fn candidate_version(
    company_id: &str,
    menu_id: &str,
    menu: &MenuDefinition,
    fields: &ApprovedFields,
    document: &WorkspaceDocument,
) -> Option<i64> {
    if document.company_id != company_id
        || document.menu_id != menu_id
        || document.state != MenuDefinitionState::Published
        || !(1..=MAX_SAFE).contains(&document.version)
        || document
            .validate_for_version(menu, fields, document.version)
            .is_err()
    {
        return None;
    }
    Some(document.version)
}

fn resolve(
    company_id: &str,
    menu_id: &str,
    record_id: &str,
    menu: Option<&MenuDefinition>,
    candidates: &[WorkspaceDocument],
    approved: &BTreeSet<String>,
    record_exists: bool,
) -> Result<Option<i64>, BusinessError> {
    if !bounded(company_id) || !bounded(menu_id) || !bounded(record_id) {
        return Err(invalid());
    }
    if !record_exists {
        return Ok(None);
    }
    let Some(menu) = menu else {
        return Ok(None);
    };
    let Some(fields) = menu_fields(company_id, menu_id, menu, approved) else {
        return Ok(None);
    };
    Ok(candidates
        .iter()
        .find_map(|document| candidate_version(company_id, menu_id, menu, &fields, document)))
}

pub struct PgPublishedRevisionLookup {
    holding_slug: String,
    approved: ApprovedByScope,
}

impl PgPublishedRevisionLookup {
    pub fn new(holding_slug: String, approved: ApprovedByScope) -> Self {
        Self {
            holding_slug,
            approved: sanitize(approved),
        }
    }

    pub fn production(
        holding_slug: String,
        approved: ApprovedByScope,
    ) -> Arc<dyn PublishedRevisionLookup> {
        Arc::new(Self::new(holding_slug, approved))
    }
}

impl PublishedRevisionLookup for PgPublishedRevisionLookup {
    fn published_revision<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        company: &'c CompanyId,
        menu_id: &'c str,
        record_id: &'c str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<i64>, BusinessError>> + Send + 'c>> {
        Box::pin(async move {
            if !bounded(company.as_str()) || !bounded(menu_id) || !bounded(record_id) {
                return Err(invalid());
            }
            let company_id = company.as_str();
            let approved = approved_for(&self.approved, &self.holding_slug, company_id);
            let menu = {
                let mut menus = PgSupplementaryMenu::new(&mut *connection);
                menus
                    .published(menu_id, company_id)
                    .await
                    .map_err(tx_business)?
            };
            let mut candidates: Vec<WorkspaceDocument> = {
                let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                revisions
                    .active_by_menu(company_id, menu_id)
                    .await
                    .map_err(tx_business)?
                    .map(|record| vec![record.document])
                    .unwrap_or_default()
            };
            let record_exists = match (menu.as_ref(), record_id.parse::<i64>()) {
                (Some(menu), Ok(id))
                    if id >= 1
                        && menu.company_id == company_id
                        && menu.id == menu_id
                        && menu.state == MenuDefinitionState::Published
                        && bounded(&menu.storage.collection) =>
                {
                    sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS(SELECT 1 FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND collection=$3 AND id=$4)",
                    )
                    .bind(company_id)
                    .bind(menu_id)
                    .bind(&menu.storage.collection)
                    .bind(id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?
                }
                _ => false,
            };
            if let Some(version) = resolve(
                company_id,
                menu_id,
                record_id,
                menu.as_ref(),
                &candidates,
                &approved,
                record_exists,
            )? {
                return Ok(Some(version));
            }
            if record_exists
                && menu
                    .as_ref()
                    .is_some_and(|menu| menu_fields(company_id, menu_id, menu, &approved).is_some())
            {
                let versions: Vec<i64> = sqlx::query_scalar(
                    "SELECT version FROM public.workspace_document_revisions WHERE company_id=$1 AND menu_id=$2 AND state='published' ORDER BY version DESC",
                )
                .bind(company_id)
                .bind(menu_id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                for version in versions {
                    if candidates.iter().any(|document| document.version == version) {
                        continue;
                    }
                    let record = {
                        let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                        revisions
                            .revision_by_menu_version(company_id, menu_id, version)
                            .await
                            .map_err(tx_business)?
                    };
                    let Some(record) = record else {
                        continue;
                    };
                    candidates.push(record.document);
                    if let Some(version) = resolve(
                        company_id,
                        menu_id,
                        record_id,
                        menu.as_ref(),
                        &candidates,
                        &approved,
                        record_exists,
                    )? {
                        return Ok(Some(version));
                    }
                }
            }
            resolve(
                company_id,
                menu_id,
                record_id,
                menu.as_ref(),
                &candidates,
                &approved,
                record_exists,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_agent_server::public::supplementary_menu::{
        MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use erpx_agent_server::public::workspace_revision::{
        DocumentNode, NodePropValue, PageDocument,
    };
    use std::collections::BTreeMap;

    fn approved() -> BTreeSet<String> {
        ["shift.note".to_owned()].into_iter().collect()
    }

    fn menu(state: MenuDefinitionState) -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![MenuField {
                name: "note".to_owned(),
                label: "Note".to_owned(),
                kind: MenuFieldKind::Text,
                required: false,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: "shift.note".to_owned(),
            }],
        }
    }

    fn document(state: MenuDefinitionState, version: i64) -> WorkspaceDocument {
        let mut leaf = DocumentNode {
            id: "node-note".to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some("note".to_owned()),
            label: Some("Note".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        leaf.props
            .insert("field".to_owned(), NodePropValue::Text("note".to_owned()));
        leaf.props
            .insert("label".to_owned(), NodePropValue::Text("Note".to_owned()));
        leaf.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        let section = DocumentNode {
            id: "node-main".to_owned(),
            component: "section".to_owned(),
            field: None,
            label: Some("Main".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: vec![leaf],
        };
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version,
            state,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn lookup(
        menu: Option<&MenuDefinition>,
        active: Option<&WorkspaceDocument>,
        approved: &BTreeSet<String>,
    ) -> Result<Option<i64>, BusinessError> {
        let candidates: Vec<WorkspaceDocument> =
            active.map(|document| vec![document.clone()]).unwrap_or_default();
        resolve(
            "company",
            "menu-shift-record",
            "record-1",
            menu,
            &candidates,
            approved,
            true,
        )
    }

    fn resolve_many(
        menu: Option<&MenuDefinition>,
        candidates: &[WorkspaceDocument],
        approved: &BTreeSet<String>,
    ) -> Result<Option<i64>, BusinessError> {
        resolve(
            "company",
            "menu-shift-record",
            "record-1",
            menu,
            candidates,
            approved,
            true,
        )
    }

    #[test]
    fn published_current_revision_resolves() {
        let menu = menu(MenuDefinitionState::Published);
        let active = document(MenuDefinitionState::Published, 2);
        assert_eq!(lookup(Some(&menu), Some(&active), &approved()), Ok(Some(2)));
    }

    #[test]
    fn disabled_menu_fails_closed() {
        let active = document(MenuDefinitionState::Published, 2);
        for state in [MenuDefinitionState::Disabled, MenuDefinitionState::Draft] {
            let disabled = menu(state);
            assert_eq!(
                lookup(Some(&disabled), Some(&active), &approved()),
                Ok(None)
            );
        }
        assert_eq!(lookup(None, Some(&active), &approved()), Ok(None));
        let mut unpublished = menu(MenuDefinitionState::Published);
        unpublished.version = 0;
        assert_eq!(
            lookup(Some(&unpublished), Some(&active), &approved()),
            Ok(None)
        );
    }

    #[test]
    fn stale_revision_fails_closed() {
        let menu = menu(MenuDefinitionState::Published);
        assert_eq!(lookup(Some(&menu), None, &approved()), Ok(None));
        let draft = document(MenuDefinitionState::Draft, 2);
        assert_eq!(lookup(Some(&menu), Some(&draft), &approved()), Ok(None));
        let disabled = document(MenuDefinitionState::Disabled, 2);
        assert_eq!(lookup(Some(&menu), Some(&disabled), &approved()), Ok(None));
        let zero = document(MenuDefinitionState::Published, 0);
        assert_eq!(lookup(Some(&menu), Some(&zero), &approved()), Ok(None));
    }

    #[test]
    fn rollback_reports_current_pointer_not_stale_revision() {
        let menu = menu(MenuDefinitionState::Published);
        let rolled_back = document(MenuDefinitionState::Published, 1);
        assert_eq!(
            lookup(Some(&menu), Some(&rolled_back), &approved()),
            Ok(Some(1))
        );
        let forward = document(MenuDefinitionState::Published, 3);
        assert_eq!(
            lookup(Some(&menu), Some(&forward), &approved()),
            Ok(Some(3))
        );
        let mut renamed = self::menu(MenuDefinitionState::Published);
        renamed.fields[0].name = "memo".to_owned();
        renamed.fields[0].label = "Memo".to_owned();
        renamed.fields[0].extension_field = "shift.memo".to_owned();
        let memo_approved: BTreeSet<String> = ["shift.memo".to_owned()].into_iter().collect();
        assert_eq!(
            lookup(Some(&renamed), Some(&rolled_back), &memo_approved),
            Ok(None)
        );
        let mut expanded = self::menu(MenuDefinitionState::Published);
        expanded.fields.push(MenuField {
            name: "hours".to_owned(),
            label: "Hours".to_owned(),
            kind: MenuFieldKind::Number,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.hours".to_owned(),
        });
        assert_eq!(
            lookup(Some(&expanded), Some(&rolled_back), &approved()),
            Ok(None)
        );
    }

    #[test]
    fn foreign_revision_fails_closed() {
        let active = document(MenuDefinitionState::Published, 2);
        let mut foreign_menu = menu(MenuDefinitionState::Published);
        foreign_menu.company_id = "other-company".to_owned();
        assert_eq!(
            lookup(Some(&foreign_menu), Some(&active), &approved()),
            Ok(None)
        );
        let mut foreign_id = menu(MenuDefinitionState::Published);
        foreign_id.id = "menu-other".to_owned();
        assert_eq!(
            lookup(Some(&foreign_id), Some(&active), &approved()),
            Ok(None)
        );
        let published = menu(MenuDefinitionState::Published);
        let mut foreign_doc = document(MenuDefinitionState::Published, 2);
        foreign_doc.company_id = "other-company".to_owned();
        assert_eq!(
            lookup(Some(&published), Some(&foreign_doc), &approved()),
            Ok(None)
        );
        let mut other_menu_doc = document(MenuDefinitionState::Published, 2);
        other_menu_doc.menu_id = "menu-other".to_owned();
        assert_eq!(
            lookup(Some(&published), Some(&other_menu_doc), &approved()),
            Ok(None)
        );
    }

    #[test]
    fn unapproved_grants_fail_closed() {
        let menu = menu(MenuDefinitionState::Published);
        let active = document(MenuDefinitionState::Published, 2);
        assert_eq!(
            lookup(Some(&menu), Some(&active), &BTreeSet::new()),
            Ok(None)
        );
        let wrong: BTreeSet<String> = ["shift.other".to_owned()].into_iter().collect();
        assert_eq!(lookup(Some(&menu), Some(&active), &wrong), Ok(None));
        let malformed: BTreeSet<String> = ["core.note".to_owned()].into_iter().collect();
        assert_eq!(lookup(Some(&menu), Some(&active), &malformed), Ok(None));
    }

    #[test]
    fn invalid_input_fails_closed() {
        let menu = menu(MenuDefinitionState::Published);
        let active = document(MenuDefinitionState::Published, 2);
        for (company, menu_id, record_id) in [
            ("", "menu-shift-record", "record-1"),
            ("company", "", "record-1"),
            ("company", "menu-shift-record", ""),
            ("comp\u{1}any", "menu-shift-record", "record-1"),
        ] {
            assert_eq!(
                resolve(
                    company,
                    menu_id,
                    record_id,
                    Some(&menu),
                    std::slice::from_ref(&active),
                    &approved(),
                    true
                )
                .unwrap_err()
                .code,
                "WORKSPACE_REVISION_LOOKUP_INPUT_INVALID"
            );
        }
    }

    #[test]
    fn fabricated_record_fails_closed() {
        let menu = menu(MenuDefinitionState::Published);
        let active = document(MenuDefinitionState::Published, 2);
        assert_eq!(
            resolve(
                "company",
                "menu-shift-record",
                "record-1",
                Some(&menu),
                std::slice::from_ref(&active),
                &approved(),
                false
            ),
            Ok(None)
        );
    }

    #[test]
    fn durable_revision_resolves_after_later_publication_invalidates_pointer() {
        let menu = menu(MenuDefinitionState::Published);
        let mut pointer = document(MenuDefinitionState::Published, 3);
        let leaf = &mut pointer.pages[0].children[0].children[0];
        leaf.field = Some("ghost".to_owned());
        leaf.props
            .insert("field".to_owned(), NodePropValue::Text("ghost".to_owned()));
        let durable = document(MenuDefinitionState::Published, 2);
        assert_eq!(lookup(Some(&menu), Some(&pointer), &approved()), Ok(None));
        assert_eq!(
            resolve_many(Some(&menu), &[pointer, durable], &approved()),
            Ok(Some(2))
        );
    }

    #[test]
    fn revoked_binding_denies_durable_revision() {
        let menu = menu(MenuDefinitionState::Published);
        let durable = document(MenuDefinitionState::Published, 2);
        assert_eq!(
            resolve_many(Some(&menu), &[durable.clone()], &BTreeSet::new()),
            Ok(None)
        );
        let mut disabled = self::menu(MenuDefinitionState::Published);
        disabled.state = MenuDefinitionState::Disabled;
        assert_eq!(
            resolve_many(Some(&disabled), &[durable.clone()], &approved()),
            Ok(None)
        );
        let mut disabled_doc = durable;
        disabled_doc.state = MenuDefinitionState::Disabled;
        let published = self::menu(MenuDefinitionState::Published);
        assert_eq!(
            resolve_many(Some(&published), &[disabled_doc], &approved()),
            Ok(None)
        );
    }

    #[test]
    fn foreign_durable_revision_denied() {
        let menu = menu(MenuDefinitionState::Published);
        let mut foreign = document(MenuDefinitionState::Published, 9);
        foreign.company_id = "other-company".to_owned();
        assert_eq!(
            resolve_many(Some(&menu), std::slice::from_ref(&foreign), &approved()),
            Ok(None)
        );
        let valid = document(MenuDefinitionState::Published, 2);
        assert_eq!(
            resolve_many(Some(&menu), &[foreign, valid], &approved()),
            Ok(Some(2))
        );
    }

    #[test]
    fn unsafe_versions_fail_closed() {
        let mut menu = menu(MenuDefinitionState::Published);
        menu.version = MAX_SAFE + 1;
        let active = document(MenuDefinitionState::Published, 2);
        assert_eq!(lookup(Some(&menu), Some(&active), &approved()), Ok(None));
        let published = self::menu(MenuDefinitionState::Published);
        let oversized = document(MenuDefinitionState::Published, MAX_SAFE + 1);
        assert_eq!(
            lookup(Some(&published), Some(&oversized), &approved()),
            Ok(None)
        );
    }

    #[test]
    fn production_constructor_keeps_only_granted_scope() {
        let mut scoped = ApprovedByScope::new();
        scoped.insert(("acme".to_owned(), "company".to_owned()), approved());
        scoped.insert(("acme".to_owned(), "other".to_owned()), BTreeSet::new());
        let lookup = PgPublishedRevisionLookup::new("acme".to_owned(), scoped);
        assert_eq!(
            approved_for(&lookup.approved, "acme", "company"),
            approved()
        );
        assert_eq!(
            approved_for(&lookup.approved, "acme", "other"),
            BTreeSet::new()
        );
        let _bridge_lookup: Arc<dyn PublishedRevisionLookup> =
            PgPublishedRevisionLookup::production("acme".to_owned(), ApprovedByScope::new());
    }
}
