//! Native Ecommerce checkout-detail backend: the router-facing trait and
//! its owner-local composition.
//!
//! [`LocalCheckoutDetailBackend`] binds the composition-owned session port
//! to the existing owner reader ([`PgCheckoutDetailRead`] in production).
//! The session port resolves the authorized Company/branch/department
//! scope; its default implementation fails closed with the named
//! unavailable error, so an unbound backend can never mint a scope or emit
//! a checkout. Composition mounts only [`super::router_for_backends`] with
//! one [`super::CheckoutDetailBackendTarget`] per registered Holding.

use crate::checkout::adapters::native_checkout_detail::application::{
    CheckoutDetailFuture, CheckoutDetailRead, read_checkout_detail,
};
use crate::checkout::adapters::native_checkout_detail::domain::{
    CheckoutDetailScope, CheckoutRow, unavailable, valid_id,
};
use crate::checkout::adapters::native_checkout_detail::http::invalid;
use crate::checkout::adapters::native_checkout_detail::postgres::PgCheckoutDetailRead;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// Composition-owned session port: resolve the authorized checkout scope
/// from the transport headers plus the path checkout identity. The
/// default fails closed; the router never mints a Company scope itself.
pub trait CheckoutDetailSessionPort: Send + Sync {
    fn scope<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _checkout_id: &'a str,
    ) -> CheckoutDetailFuture<'a, CheckoutDetailScope> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Session port backed by the exact context/workspace scope headers the
/// bridge sends. Duplicate or malformed selectors fail closed inline.
pub struct HeaderCheckoutDetailSession;

impl CheckoutDetailSessionPort for HeaderCheckoutDetailSession {
    fn scope<'a>(
        &'a self,
        headers: &'a HeaderMap,
        checkout_id: &'a str,
    ) -> CheckoutDetailFuture<'a, CheckoutDetailScope> {
        Box::pin(async move {
            scope_from_headers(headers, checkout_id)?;
            Err(unavailable())
        })
    }
}

/// Fail-closed session port: every resolution is the named owner
/// unavailable error, before any reader runs.
pub struct FailClosedCheckoutDetailSession;

impl CheckoutDetailSessionPort for FailClosedCheckoutDetailSession {}

/// Fail-closed owner reader paired with [`FailClosedCheckoutDetailSession`].
pub struct UnavailableCheckoutDetailRead;

impl CheckoutDetailRead for UnavailableCheckoutDetailRead {
    fn checkout<'a>(
        &'a self,
        _scope: &'a CheckoutDetailScope,
    ) -> CheckoutDetailFuture<'a, Option<CheckoutRow>> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Router-facing backend port: resolve the session scope, then read and
/// render the one checkout row.
pub trait CheckoutDetailBackend: Send + Sync {
    fn checkout_detail<'a>(
        &'a self,
        headers: &'a HeaderMap,
        checkout_id: &'a str,
    ) -> CheckoutDetailFuture<'a, Value>;
}

/// Owner-local composition of the session port and the owner reader.
pub struct LocalCheckoutDetailBackend {
    pub session: Arc<dyn CheckoutDetailSessionPort>,
    pub reader: Arc<dyn CheckoutDetailRead>,
}

impl LocalCheckoutDetailBackend {
    pub fn new(
        session: Arc<dyn CheckoutDetailSessionPort>,
        reader: Arc<dyn CheckoutDetailRead>,
    ) -> Self {
        Self { session, reader }
    }

    /// Production binding: the existing Postgres detail read behind the
    /// given session port.
    pub fn pg(pool: DatabasePool, session: Arc<dyn CheckoutDetailSessionPort>) -> Self {
        Self::new(session, Arc::new(PgCheckoutDetailRead::new(pool)))
    }

    /// Fail-closed binding until composition binds a session port: every
    /// call fails with the named unavailable error and no checkout is
    /// ever emitted.
    pub fn fail_closed() -> Self {
        Self::new(
            Arc::new(FailClosedCheckoutDetailSession),
            Arc::new(UnavailableCheckoutDetailRead),
        )
    }
}

impl CheckoutDetailBackend for LocalCheckoutDetailBackend {
    fn checkout_detail<'a>(
        &'a self,
        headers: &'a HeaderMap,
        checkout_id: &'a str,
    ) -> CheckoutDetailFuture<'a, Value> {
        Box::pin(async move {
            let scope = self.session.scope(headers, checkout_id).await?;
            read_checkout_detail(self.reader.as_ref(), &scope).await
        })
    }
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

/// The authorized scope from headers plus the path checkout identity.
pub(crate) fn scope_from_headers(
    headers: &HeaderMap,
    checkout_id: &str,
) -> Result<CheckoutDetailScope, BusinessError> {
    if !valid_id(checkout_id) {
        return Err(invalid());
    }
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?
        .to_owned();
    let branch = unique_header(headers, WORKSPACE_BRANCH)?
        .filter(|value| valid_id(value))
        .map(str::to_owned);
    if unique_header(headers, WORKSPACE_BRANCH)?.is_some() && branch.is_none() {
        return Err(invalid());
    }
    let department = unique_header(headers, WORKSPACE_DEPARTMENT)?
        .filter(|value| valid_id(value))
        .map(str::to_owned);
    if unique_header(headers, WORKSPACE_DEPARTMENT)?.is_some() && department.is_none() {
        return Err(invalid());
    }
    Ok(CheckoutDetailScope {
        checkout_id: checkout_id.to_owned(),
        company_id: company,
        branch_id: branch,
        department_id: department,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::Mutex;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                erpx_platform_runtime_server::public::http_support::HeaderValue::from_str(value)
                    .unwrap(),
            );
        }
        map
    }

    fn good_headers() -> HeaderMap {
        headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-workspace-branch", "branch-1"),
        ])
    }

    fn session_scope() -> CheckoutDetailScope {
        CheckoutDetailScope {
            checkout_id: "checkout-1".to_owned(),
            company_id: "company-9".to_owned(),
            branch_id: Some("branch-9".to_owned()),
            department_id: None,
        }
    }

    fn row() -> CheckoutRow {
        CheckoutRow(json!({
            "id": "checkout-1",
            "cart_id": "cart-1",
            "sales_order_id": "order-1",
            "status": "submitted",
            "version": 1,
            "number": "SO-1",
            "order_state": "submitted",
        }))
    }

    struct FakeSession {
        scope: CheckoutDetailScope,
        seen_headers: Arc<Mutex<Option<HeaderMap>>>,
    }

    impl CheckoutDetailSessionPort for FakeSession {
        fn scope<'a>(
            &'a self,
            headers: &'a HeaderMap,
            _checkout_id: &'a str,
        ) -> CheckoutDetailFuture<'a, CheckoutDetailScope> {
            *self.seen_headers.lock().unwrap() = Some(headers.clone());
            let scope = self.scope.clone();
            Box::pin(async move { Ok(scope) })
        }
    }

    struct FakeReader {
        seen: Arc<Mutex<Vec<CheckoutDetailScope>>>,
        result: Result<Option<CheckoutRow>, BusinessError>,
    }

    impl CheckoutDetailRead for FakeReader {
        fn checkout<'a>(
            &'a self,
            scope: &'a CheckoutDetailScope,
        ) -> CheckoutDetailFuture<'a, Option<CheckoutRow>> {
            self.seen.lock().unwrap().push(scope.clone());
            match &self.result {
                Ok(row) => {
                    let row = row.clone();
                    Box::pin(async move { Ok(row) })
                }
                Err(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    fn fake_reader(
        result: Result<Option<CheckoutRow>, BusinessError>,
    ) -> (FakeReader, Arc<Mutex<Vec<CheckoutDetailScope>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            FakeReader {
                seen: seen.clone(),
                result,
            },
            seen,
        )
    }

    #[test]
    fn header_session_resolves_the_exact_scope() {
        let scope = scope_from_headers(&good_headers(), "checkout-1").unwrap();
        assert_eq!(scope.checkout_id, "checkout-1");
        assert_eq!(scope.company_id, "company-1");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.department_id, None);
    }

    #[tokio::test]
    async fn valid_selectors_alone_do_not_authorize_a_checkout() {
        let error = HeaderCheckoutDetailSession
            .scope(&good_headers(), "checkout-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, unavailable().code);
    }

    #[tokio::test]
    async fn header_session_rejects_bad_scope_and_duplicate_headers() {
        let session = HeaderCheckoutDetailSession;
        for (map, id) in [
            (headers(&[]), "checkout-1"),
            (
                headers(&[("x-erpx-context-company", "bad id")]),
                "checkout-1",
            ),
            (
                headers(&[
                    ("x-erpx-context-company", "company-1"),
                    ("x-erpx-workspace-branch", "bad id"),
                ]),
                "checkout-1",
            ),
            (
                headers(&[
                    ("x-erpx-context-company", "company-1"),
                    ("x-erpx-workspace-department", ""),
                ]),
                "checkout-1",
            ),
            (good_headers(), "bad id"),
        ] {
            let error = session.scope(&map, id).await.unwrap_err();
            assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID");
        }

        let mut dup = good_headers();
        dup.append(
            HeaderName::from_static("x-erpx-context-company"),
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "company-2",
            ),
        );
        assert_eq!(
            session.scope(&dup, "checkout-1").await.unwrap_err().code,
            "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn session_port_default_and_fail_closed_backend_fail_closed() {
        struct DefaultOnly;
        impl CheckoutDetailSessionPort for DefaultOnly {}

        let error = DefaultOnly
            .scope(&good_headers(), "checkout-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let backend = LocalCheckoutDetailBackend::fail_closed();
        let error = backend
            .checkout_detail(&good_headers(), "checkout-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let error = UnavailableCheckoutDetailRead
            .checkout(&session_scope())
            .await
            .unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE");
    }

    #[tokio::test]
    async fn local_backend_binds_session_scope_and_renders_checkout() {
        let seen_headers = Arc::new(Mutex::new(None));
        let (reader, seen) = fake_reader(Ok(Some(row())));
        let backend = LocalCheckoutDetailBackend::new(
            Arc::new(FakeSession {
                scope: session_scope(),
                seen_headers: seen_headers.clone(),
            }),
            Arc::new(reader),
        );
        let value = backend
            .checkout_detail(&good_headers(), "checkout-ignored-by-session")
            .await
            .unwrap();
        assert!(seen_headers.lock().unwrap().is_some());
        assert_eq!(*seen.lock().unwrap(), vec![session_scope()]);
        assert_eq!(value["checkout"]["id"], json!("checkout-1"));
        assert_eq!(value["checkout"]["order_state"], json!("submitted"));
        assert_eq!(value.as_object().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn local_backend_error_paths_never_emit_a_checkout() {
        // Absent row keeps the retired not-found.
        let (reader, _) = fake_reader(Ok(None));
        let backend = LocalCheckoutDetailBackend::new(
            Arc::new(FakeSession {
                scope: session_scope(),
                seen_headers: Arc::new(Mutex::new(None)),
            }),
            Arc::new(reader),
        );
        let error = backend
            .checkout_detail(&good_headers(), "checkout-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "CHECKOUT_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);

        // A downstream failure behind the reader maps to unavailable.
        let (reader, _) = fake_reader(Err(BusinessError::new(
            FailureKind::Conflict,
            "DOWNSTREAM_PAYMENT_FAILED",
            "The downstream payment read failed.",
        )));
        let backend = LocalCheckoutDetailBackend::new(
            Arc::new(FakeSession {
                scope: session_scope(),
                seen_headers: Arc::new(Mutex::new(None)),
            }),
            Arc::new(reader),
        );
        let error = backend
            .checkout_detail(&good_headers(), "checkout-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE");

        // A session rejection propagates and the reader never runs.
        struct RejectingSession;
        impl CheckoutDetailSessionPort for RejectingSession {
            fn scope<'a>(
                &'a self,
                _: &'a HeaderMap,
                _: &'a str,
            ) -> CheckoutDetailFuture<'a, CheckoutDetailScope> {
                Box::pin(async move { Err(invalid()) })
            }
        }
        let (reader, seen) = fake_reader(Ok(Some(row())));
        let backend = LocalCheckoutDetailBackend::new(Arc::new(RejectingSession), Arc::new(reader));
        let error = backend
            .checkout_detail(&good_headers(), "checkout-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID");
        assert!(seen.lock().unwrap().is_empty());
    }
}
