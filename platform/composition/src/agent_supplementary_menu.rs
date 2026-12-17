use erpx_agent_server::public::supplementary_menu::{
    MENU_PUBLISHED_MAX_BATCHES, MENU_PUBLISHED_PAGE_SIZE, MENU_PUBLISHED_RAW_BATCH, MenuPublishGate,
    MenuPublishedSummary, PgSupplementaryMenu, SupplementaryMenuError, SupplementaryMenuPorts,
    ValidatedMenuSubmission, encode_menu_cursor,
};
use erpx_agent_server::public::supplementary_menu_http::{
    MenuPublishContext, MenuPublishedListPage, MenuSubmissionContext, SupplementaryMenuHttpBackend,
    SupplementaryMenuHttpFuture, SupplementaryMenuHttpTarget,
    SupplementaryMenuPendingReviewHttpRequest, SupplementaryMenuPublishHttpRequest,
    SupplementaryMenuPublishedHttpRequest, SupplementaryMenuPublishedListHttpRequest,
    SupplementaryMenuReviewDecisionHttpRequest, SupplementaryMenuSubmissionHttpRequest,
    list_published_http, pending_review_http, publish_http, publish_initial_http, published_http,
    review_decision_http, submit_menu_http, supplementary_menu_http_router,
};
use erpx_agent_server::public::supplementary_menu::{
    MenuDefinition, validate_menu_definition,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Error = SupplementaryMenuError;

pub(crate) const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
pub(crate) const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
pub(crate) const CONTEXT_PERMISSIONS: HeaderName =
    HeaderName::from_static("x-erpx-context-permissions");
pub(crate) const CONTEXT_ROLES: HeaderName =
    HeaderName::from_static("x-erpx-context-roles");
pub(crate) const MENU_PUBLISH_PERMISSION: &str = "agent.menu.publish";

fn unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "SUPPLEMENTARY_MENU_UNAVAILABLE",
        "The native supplementary menu service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPLEMENTARY_MENU_REQUEST_INVALID",
        "Use one bounded supplementary menu request.",
    )
}

pub(crate) fn single_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    match first {
        Some(value) => Ok(Some(
            value.to_str().map_err(|_| invalid())?.to_owned(),
        )),
        None => Ok(None),
    }
}

fn bounded_role(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

pub(crate) const MAX_APPROVED_FIELDS: usize = 100;

pub(crate) type ApprovedByScope = BTreeMap<(String, String), BTreeSet<String>>;

pub(crate) fn valid_extension_field(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && !matches!(value.chars().next_back(), Some('.' | '_' | '-'))
        && !value.contains("..")
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'.'
                || byte == b'-'
        })
        && value.split(['.', '_', '-']).next() != Some("core")
}

pub(crate) fn sanitize(scoped: ApprovedByScope) -> ApprovedByScope {
    scoped
        .into_iter()
        .filter_map(|((slug, company), fields)| {
            if slug.is_empty() || company.is_empty() {
                return None;
            }
            let fields: BTreeSet<String> = fields
                .into_iter()
                .filter(|field| valid_extension_field(field))
                .collect();
            (fields.len() <= MAX_APPROVED_FIELDS && !fields.is_empty())
                .then_some(((slug, company), fields))
        })
        .collect()
}

pub(crate) fn approved_for(
    scoped: &ApprovedByScope,
    slug: &str,
    company: &str,
) -> BTreeSet<String> {
    scoped
        .get(&(slug.to_owned(), company.to_owned()))
        .cloned()
        .unwrap_or_default()
}

fn parse_roles(value: Option<String>) -> Result<BTreeSet<String>, BusinessError> {
    let mut roles = BTreeSet::new();
    if let Some(value) = value {
        for role in value.split(',') {
            let role = role.trim();
            if !bounded_role(role) || !roles.insert(role.to_owned()) || roles.len() > 64 {
                return Err(invalid());
            }
        }
    }
    Ok(roles)
}

fn require_approved(
    definition: &MenuDefinition,
    approved: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    validate_menu_definition(definition, approved)
}

fn pending_hidden(context: &MenuPublishContext) -> bool {
    !context.has_publish_permission
        && context
            .actor_id
            .as_deref()
            .is_some_and(|actor| !actor.trim().is_empty())
        && !context.company_id.trim().is_empty()
}

fn permitted_fields(definition: &MenuDefinition, roles: &BTreeSet<String>) -> BTreeSet<String> {
    definition
        .fields
        .iter()
        .filter(|field| {
            field.audience.is_empty() || field.audience.iter().any(|tag| roles.contains(tag))
        })
        .map(|field| field.name.clone())
        .collect()
}

fn redact_published(
    definition: MenuDefinition,
    menu_id: &str,
    company_id: &str,
    roles: &BTreeSet<String>,
) -> Option<MenuDefinition> {
    if definition.id != menu_id || definition.company_id != company_id {
        return None;
    }
    let permitted = permitted_fields(&definition, roles);
    if permitted.is_empty() {
        return None;
    }
    let mut definition = definition;
    definition
        .fields
        .retain(|field| permitted.contains(&field.name));
    Some(definition)
}

async fn collect_published_page<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    roles: &BTreeSet<String>,
    after_id: Option<String>,
) -> Result<MenuPublishedListPage, P::Error> {
    let mut items: Vec<MenuPublishedSummary> = Vec::new();
    let mut internal_after = after_id;
    let mut exhausted = false;
    let mut batches = 0usize;
    while items.len() < MENU_PUBLISHED_PAGE_SIZE {
        if batches >= MENU_PUBLISHED_MAX_BATCHES {
            break;
        }
        batches += 1;
        let batch = list_published_http(
            ports,
            context,
            internal_after.as_deref(),
            MENU_PUBLISHED_RAW_BATCH,
        )
        .await?;
        if batch.is_empty() {
            exhausted = true;
            break;
        }
        let fetched = batch.len();
        let last_raw = batch.last().map(|definition| definition.id.clone()).unwrap_or_default();
        for definition in batch {
            let id = definition.id.clone();
            if let Some(redacted) = redact_published(definition, &id, &context.company_id, roles) {
                items.push(MenuPublishedSummary {
                    id: redacted.id,
                    title: redacted.title,
                    version: redacted.version,
                });
                if items.len() >= MENU_PUBLISHED_PAGE_SIZE {
                    break;
                }
            }
        }
        internal_after = Some(last_raw);
        if items.len() >= MENU_PUBLISHED_PAGE_SIZE {
            break;
        }
        if fetched < MENU_PUBLISHED_RAW_BATCH {
            exhausted = true;
            break;
        }
    }
    if !exhausted && items.is_empty() {
        return Err(unavailable().into());
    }
    let next_cursor = if exhausted {
        None
    } else {
        items.last().map(|item| encode_menu_cursor(&item.id))
    };
    Ok(MenuPublishedListPage { items, next_cursor })
}

fn submission_field_not_permitted() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Forbidden,
        "MENU_SUBMISSION_FIELD_NOT_PERMITTED",
        "The submission includes a field that the actor may not set.",
    )
}

fn authorized_fields(
    definition: &MenuDefinition,
    roles: &BTreeSet<String>,
) -> Result<BTreeSet<String>, BusinessError> {
    let permitted = permitted_fields(definition, roles);
    if permitted.is_empty() {
        return Err(submission_field_not_permitted());
    }
    Ok(permitted)
}

pub struct SupplementaryMenuBackend {
    holdings: BTreeMap<String, DatabasePool>,
    approved_extension_fields: ApprovedByScope,
}

impl SupplementaryMenuBackend {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        approved_extension_fields: ApprovedByScope,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            approved_extension_fields: sanitize(approved_extension_fields),
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
    ) -> Result<MenuPublishContext, BusinessError> {
        let company_id = single_header(headers, CONTEXT_COMPANY)?.unwrap_or_default();
        Ok(MenuPublishContext {
            actor_id: single_header(headers, CONTEXT_USER)?,
            approved_extension_fields: approved_for(
                &self.approved_extension_fields,
                holding_slug,
                &company_id,
            ),
            company_id,
            has_publish_permission: single_header(headers, CONTEXT_PERMISSIONS)?
                .map(|value| {
                    value
                        .split(',')
                        .any(|permission| permission == MENU_PUBLISH_PERMISSION)
                })
                .unwrap_or(false),
        })
    }

    fn submission_context(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
    ) -> Result<MenuSubmissionContext, BusinessError> {
        let company_id = single_header(headers, CONTEXT_COMPANY)?.unwrap_or_default();
        Ok(MenuSubmissionContext {
            actor_id: single_header(headers, CONTEXT_USER)?,
            approved_extension_fields: approved_for(
                &self.approved_extension_fields,
                holding_slug,
                &company_id,
            ),
            company_id,
            actor_roles: parse_roles(single_header(headers, CONTEXT_ROLES)?)?,
            authorized_fields: BTreeSet::new(),
        })
    }
}

impl SupplementaryMenuHttpBackend for SupplementaryMenuBackend {
    fn publish_initial<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        publish_initial_http(&mut ports, &context, &input)
                            .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn publish<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        publish_http(&mut ports, &context, &input)
                            .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn pending_review<'a>(
        &'a self,
        request: SupplementaryMenuPendingReviewHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<(MenuDefinition, MenuPublishGate)>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            if pending_hidden(&context) {
                return Ok(None);
            }
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        match pending_review_http(&mut ports, &context, &menu_id).await? {
                            Some((definition, gate)) => {
                                if definition.id != menu_id
                                    || definition.company_id != context.company_id
                                {
                                    Ok(None)
                                } else {
                                    require_approved(
                                        &definition,
                                        &context.approved_extension_fields,
                                    )?;
                                    Ok(Some((definition, gate)))
                                }
                            }
                            None => Ok(None),
                        }
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn published<'a>(
        &'a self,
        request: SupplementaryMenuPublishedHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<MenuDefinition>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let roles = roles.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        let definition = published_http(&mut ports, &context, &menu_id).await?;
                        Ok(definition.and_then(|definition| {
                            redact_published(definition, &menu_id, &context.company_id, &roles)
                        }))
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn list_published<'a>(
        &'a self,
        request: SupplementaryMenuPublishedListHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishedListPage> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let after_id = request.after_id.map(str::to_owned);
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let roles = roles.clone();
                    let after_id = after_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        collect_published_page(&mut ports, &context, &roles, after_id).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn review_decision<'a>(
        &'a self,
        request: SupplementaryMenuReviewDecisionHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        review_decision_http(&mut ports, &context, &menu_id, &input).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn submit<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, ValidatedMenuSubmission> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.submission_context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            let input = request.input;
            let key = request.key.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    let input = input.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        let mut context = context;
                        if let Some(definition) =
                            ports.published(&menu_id, &context.company_id).await?
                        {
                            if definition.id == menu_id
                                && definition.company_id == context.company_id
                                && context
                                    .actor_id
                                    .as_deref()
                                    .is_some_and(|actor| !actor.trim().is_empty())
                                && !context.company_id.trim().is_empty()
                            {
                                require_approved(
                                    &definition,
                                    &context.approved_extension_fields,
                                )?;
                                context.authorized_fields =
                                    authorized_fields(&definition, &context.actor_roles)?;
                            }
                        }
                        submit_menu_http(&mut ports, &context, &menu_id, &input, &key).await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub fn supplementary_menu_router(
    backend: Arc<dyn SupplementaryMenuHttpBackend>,
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    supplementary_menu_http_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| SupplementaryMenuHttpTarget {
                host,
                holding_slug,
                origin,
                backend: backend.clone(),
            })
            .collect(),
    )
}


#[cfg(test)]
mod submission_context_tests {
    use super::{
        MenuPublishContext, SupplementaryMenuBackend, authorized_fields, collect_published_page,
        parse_roles, pending_hidden, permitted_fields, redact_published, require_approved,
    };
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
    use erpx_agent_server::public::supplementary_menu::{
        MenuDefinition, MenuDefinitionState, MenuDraftRecord, MenuField, MenuFieldKind,
        MenuPublishGate, MenuStorageBinding, SupplementaryMenuPorts, decode_menu_cursor,
    };
    use std::collections::BTreeSet;

    fn field(name: &str, audience: &[&str]) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: audience.iter().map(|tag| (*tag).to_owned()).collect(),
            extension_field: format!("menu.{name}"),
        }
    }

    fn definition() -> MenuDefinition {
        MenuDefinition {
            id: "menu-1".to_owned(),
            company_id: "co-1".to_owned(),
            title: "Menu".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "menu_items".to_owned(),
            },
            fields: vec![
                field("note", &[]),
                field("hours", &["managers"]),
                field("audit", &["auditors"]),
            ],
        }
    }

    fn set(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn roles_default_to_empty_and_parse_bounded_set() {
        assert_eq!(parse_roles(None).unwrap(), BTreeSet::new());
        assert_eq!(
            parse_roles(Some("managers, auditors".to_owned())).unwrap(),
            set(&["auditors", "managers"])
        );
    }

    #[test]
    fn roles_reject_duplicates_blanks_and_oversize() {
        assert!(parse_roles(Some("managers,managers".to_owned())).is_err());
        assert!(parse_roles(Some(String::new())).is_err());
        assert!(parse_roles(Some("a b".to_owned())).is_err());
        let oversize = (0..65)
            .map(|index| format!("r{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_roles(Some(oversize)).is_err());
    }

    #[test]
    fn submission_context_ignores_client_authorized_fields() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("u-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("managers"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-authorized-fields"),
            HeaderValue::from_static("audit,hours"),
        );
        let context = backend.submission_context(&headers, "acme").unwrap();
        assert_eq!(context.actor_id.as_deref(), Some("u-1"));
        assert_eq!(context.company_id, "co-1");
        assert_eq!(context.actor_roles, set(&["managers"]));
        assert_eq!(context.authorized_fields, BTreeSet::new());
    }

    #[test]
    fn permitted_fields_follow_audience_against_roles() {
        let definition = definition();
        assert_eq!(permitted_fields(&definition, &BTreeSet::new()), set(&["note"]));
        assert_eq!(
            permitted_fields(&definition, &set(&["managers"])),
            set(&["hours", "note"])
        );
        assert_eq!(
            permitted_fields(&definition, &set(&["auditors", "managers"])),
            set(&["audit", "hours", "note"])
        );
    }

    #[test]
    fn approved_fields_are_scoped_to_exact_holding_and_company() {
        use super::approved_for;
        use std::collections::BTreeMap;
        let scoped =
            BTreeMap::from([(("acme".to_owned(), "co-1".to_owned()), set(&["shift.note"]))]);
        assert_eq!(approved_for(&scoped, "acme", "co-1"), set(&["shift.note"]));
        assert_eq!(approved_for(&scoped, "acme", "co-2"), BTreeSet::new());
        assert_eq!(approved_for(&scoped, "northstar", "co-1"), BTreeSet::new());
        assert_eq!(approved_for(&scoped, "acme", ""), BTreeSet::new());
    }

    #[test]
    fn constructor_drops_core_and_malformed_approved_fields() {
        use std::collections::BTreeMap;
        let backend = SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(
                ("acme".to_owned(), "co-1".to_owned()),
                set(&[
                    "core.shift.note",
                    "Shift.Note",
                    "shift..note",
                    "shift.note-",
                    "",
                    "shift.note",
                ]),
            )]),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approved_extension_fields, set(&["shift.note"]));
        let other = backend.context(&headers, "northstar").unwrap();
        assert_eq!(other.approved_extension_fields, BTreeSet::new());
        let unknown_company = backend.context(&headers, "acme").unwrap();
        assert_eq!(unknown_company.company_id, "co-1");
    }

    #[test]
    fn oversize_approved_scope_is_dropped_entirely() {
        use std::collections::BTreeMap;
        let fields: BTreeSet<String> = (0..101)
            .map(|index| format!("shift.f{index:03}"))
            .collect();
        let backend = SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(("acme".to_owned(), "co-1".to_owned()), fields)]),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approved_extension_fields, BTreeSet::new());
        let submission = backend.submission_context(&headers, "acme").unwrap();
        assert_eq!(submission.approved_extension_fields, BTreeSet::new());
    }

    #[test]
    fn approved_scope_at_limit_is_retained() {
        use std::collections::BTreeMap;
        let fields: BTreeSet<String> = (0..100)
            .map(|index| format!("shift.f{index:03}"))
            .collect();
        let backend = SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(("acme".to_owned(), "co-1".to_owned()), fields)]),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approved_extension_fields.len(), 100);
    }

    #[test]
    fn require_approved_rejects_unapproved_and_core_fields() {
        let base = definition();
        assert!(
            require_approved(&base, &set(&["menu.note", "menu.hours", "menu.audit"])).is_ok()
        );
        let error = require_approved(&base, &set(&["menu.note", "menu.hours"])).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        let empty = require_approved(&base, &BTreeSet::new()).unwrap_err();
        assert_eq!(empty.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        let mut core = definition();
        core.fields[0].extension_field = "core.note".to_owned();
        let error =
            require_approved(&core, &set(&["core.note", "menu.hours", "menu.audit"])).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
    }

    #[test]
    fn pending_hidden_only_for_authenticated_without_permission() {
        use erpx_agent_server::public::supplementary_menu_http::MenuPublishContext;
        fn context(
            actor_id: Option<&str>,
            company_id: &str,
            has_publish_permission: bool,
        ) -> MenuPublishContext {
            MenuPublishContext {
                actor_id: actor_id.map(str::to_owned),
                company_id: company_id.to_owned(),
                has_publish_permission,
                approved_extension_fields: BTreeSet::new(),
            }
        }
        assert!(!pending_hidden(&context(Some("u-1"), "co-1", true)));
        assert!(pending_hidden(&context(Some("u-1"), "co-1", false)));
        assert!(!pending_hidden(&context(None, "co-1", false)));
        assert!(!pending_hidden(&context(Some(""), "co-1", false)));
        assert!(!pending_hidden(&context(Some("u-1"), "", false)));
    }

    #[test]
    fn redact_published_hides_definition_without_permitted_fields() {
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.audience = vec!["managers".to_owned()];
        }
        assert!(
            redact_published(restricted.clone(), "menu-1", "co-1", &set(&["auditors"])).is_none()
        );
        assert!(redact_published(restricted, "menu-1", "co-1", &set(&["managers"])).is_some());
    }

    #[test]
    fn redact_published_filters_fields_and_requires_identity() {
        let redacted =
            redact_published(definition(), "menu-1", "co-1", &set(&["managers"])).unwrap();
        let names: Vec<&str> = redacted
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, vec!["note", "hours"]);
        assert!(redact_published(definition(), "menu-2", "co-1", &set(&["managers"])).is_none());
        assert!(redact_published(definition(), "menu-1", "co-2", &set(&["managers"])).is_none());
    }

    #[test]
    fn authorized_fields_denies_actor_without_any_permitted_field() {
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.audience = vec!["managers".to_owned()];
        }
        let error = authorized_fields(&restricted, &set(&["auditors"])).unwrap_err();
        assert_eq!(error.code, "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::Forbidden
        );
        assert_eq!(
            authorized_fields(&restricted, &set(&["managers"])).unwrap(),
            set(&["audit", "hours", "note"])
        );
        assert_eq!(
            authorized_fields(&definition(), &BTreeSet::new()).unwrap(),
            set(&["note"])
        );
    }

    struct ListFake {
        published: Vec<MenuDefinition>,
    }

    impl SupplementaryMenuPorts for ListFake {
        type Error = erpx_platform_shared_server::public::BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, Self::Error> {
            Ok(self
                .published
                .iter()
                .find(|value| value.id == menu_id && value.company_id == company_id)
                .cloned())
        }

        async fn list_published(
            &mut self,
            company_id: &str,
            after_id: Option<&str>,
            limit: usize,
        ) -> Result<Vec<MenuDefinition>, Self::Error> {
            let mut values: Vec<MenuDefinition> = self
                .published
                .iter()
                .filter(|value| {
                    value.company_id == company_id
                        && value.state == MenuDefinitionState::Published
                        && after_id.is_none_or(|after| value.id.as_str() > after)
                })
                .cloned()
                .collect();
            values.sort_by(|left, right| left.id.cmp(&right.id));
            values.truncate(limit);
            Ok(values)
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, Self::Error> {
            Ok(None)
        }
    }

    fn list_context() -> MenuPublishContext {
        MenuPublishContext {
            actor_id: Some("u-1".to_owned()),
            company_id: "co-1".to_owned(),
            has_publish_permission: false,
            approved_extension_fields: set(&["menu.note", "menu.hours", "menu.audit"]),
        }
    }

    fn named_definition(id: &str, title: &str, restricted: bool) -> MenuDefinition {
        let mut value = definition();
        value.id = id.to_owned();
        value.title = title.to_owned();
        if restricted {
            for field in &mut value.fields {
                field.audience = vec!["managers".to_owned()];
            }
        }
        value
    }

    #[tokio::test]
    async fn collect_published_page_filters_denied_and_cursor_encodes_only_visible() {
        let mut menus = vec![named_definition("menu-00-denied", "Denied", true)];
        for index in 1..=25 {
            menus.push(named_definition(
                &format!("menu-{index:02}"),
                &format!("Menu {index}"),
                false,
            ));
            if index == 10 {
                menus.push(named_definition("menu-10x-denied", "Denied mid", true));
            }
        }
        let mut fake = ListFake { published: menus };
        let context = list_context();
        let page = collect_published_page(&mut fake, &context, &BTreeSet::new(), None)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 20);
        assert!(page.items.iter().all(|item| !item.id.contains("denied")));
        assert_eq!(page.items.first().unwrap().id, "menu-01");
        let cursor = page.next_cursor.clone().unwrap();
        assert_eq!(
            decode_menu_cursor(&cursor).unwrap(),
            page.items.last().unwrap().id
        );
        assert!(!cursor.contains("denied"));

        let after = decode_menu_cursor(&cursor).unwrap();
        let page2 = collect_published_page(&mut fake, &context, &BTreeSet::new(), Some(after))
            .await
            .unwrap();
        assert_eq!(page2.items.len(), 5);
        assert_eq!(page2.items.last().unwrap().id, "menu-25");
        assert!(page2.next_cursor.is_none());
    }

    #[tokio::test]
    async fn collect_published_page_admits_restricted_for_role_and_requires_actor() {
        let mut fake = ListFake {
            published: vec![named_definition("menu-1", "One", true)],
        };
        let context = list_context();
        let denied = collect_published_page(&mut fake, &context, &BTreeSet::new(), None)
            .await
            .unwrap();
        assert!(denied.items.is_empty());
        assert!(denied.next_cursor.is_none());
        let allowed = collect_published_page(&mut fake, &context, &set(&["managers"]), None)
            .await
            .unwrap();
        assert_eq!(allowed.items.len(), 1);
        let mut anonymous = list_context();
        anonymous.actor_id = None;
        let error =
            collect_published_page(&mut fake, &anonymous, &BTreeSet::new(), None)
                .await
                .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
    }
}
