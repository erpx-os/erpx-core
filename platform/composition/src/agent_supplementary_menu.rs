use erpx_agent_server::public::supplementary_menu::{
    MenuPublishGate, PgSupplementaryMenu, SupplementaryMenuError, SupplementaryMenuPorts,
    ValidatedMenuSubmission,
};
use erpx_agent_server::public::supplementary_menu_http::{
    MenuPublishContext, MenuSubmissionContext, SupplementaryMenuHttpBackend,
    SupplementaryMenuHttpFuture, SupplementaryMenuHttpTarget,
    SupplementaryMenuPendingReviewHttpRequest, SupplementaryMenuPublishHttpRequest,
    SupplementaryMenuPublishedHttpRequest, SupplementaryMenuReviewDecisionHttpRequest,
    SupplementaryMenuSubmissionHttpRequest, pending_review_http, publish_http,
    publish_initial_http, published_http, review_decision_http, submit_menu_http,
    supplementary_menu_http_router,
};
use erpx_agent_server::public::supplementary_menu::MenuDefinition;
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

pub struct SupplementaryMenuBackend {
    holdings: BTreeMap<String, DatabasePool>,
    approved_extension_fields: BTreeSet<String>,
}

impl SupplementaryMenuBackend {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        approved_extension_fields: BTreeSet<String>,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            approved_extension_fields,
        }
    }

    fn context(&self, headers: &HeaderMap) -> Result<MenuPublishContext, BusinessError> {
        Ok(MenuPublishContext {
            actor_id: single_header(headers, CONTEXT_USER)?,
            company_id: single_header(headers, CONTEXT_COMPANY)?.unwrap_or_default(),
            has_publish_permission: single_header(headers, CONTEXT_PERMISSIONS)?
                .map(|value| {
                    value
                        .split(',')
                        .any(|permission| permission == MENU_PUBLISH_PERMISSION)
                })
                .unwrap_or(false),
            approved_extension_fields: self.approved_extension_fields.clone(),
        })
    }

    fn submission_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<MenuSubmissionContext, BusinessError> {
        Ok(MenuSubmissionContext {
            actor_id: single_header(headers, CONTEXT_USER)?,
            company_id: single_header(headers, CONTEXT_COMPANY)?.unwrap_or_default(),
            approved_extension_fields: self.approved_extension_fields.clone(),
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
            let context = self.context(request.headers)?;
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
            let context = self.context(request.headers)?;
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
            let context = self.context(request.headers)?;
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        pending_review_http(&mut ports, &context, &menu_id)
                            .await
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
            let context = self.context(request.headers)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let roles = roles.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        let mut definition =
                            published_http(&mut ports, &context, &menu_id).await?;
                        if let Some(definition) = &mut definition {
                            let permitted = permitted_fields(definition, &roles);
                            definition
                                .fields
                                .retain(|field| permitted.contains(&field.name));
                        }
                        Ok(definition)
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
            let context = self.context(request.headers)?;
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
            let context = self.submission_context(request.headers)?;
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
                            context.authorized_fields =
                                permitted_fields(&definition, &context.actor_roles);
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
    use super::{SupplementaryMenuBackend, parse_roles, permitted_fields};
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
    use erpx_agent_server::public::supplementary_menu::{
        MenuDefinition, MenuDefinitionState, MenuField, MenuFieldKind, MenuStorageBinding,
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
        let backend = SupplementaryMenuBackend::new([], BTreeSet::new());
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
        let context = backend.submission_context(&headers).unwrap();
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
}
