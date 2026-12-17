use erpx_agent_server::public::supplementary_menu::{
    MenuPublishGate, PgSupplementaryMenu, SupplementaryMenuError,
};
use erpx_agent_server::public::supplementary_menu_http::{
    MenuPublishContext, SupplementaryMenuHttpBackend, SupplementaryMenuHttpFuture,
    SupplementaryMenuHttpTarget, SupplementaryMenuPendingReviewHttpRequest,
    SupplementaryMenuPublishHttpRequest, pending_review_http, publish_http, publish_initial_http,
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
