use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport};
use serde_json::Value;

use crate::plans::revise::revise_body;

use super::model::{CatalogError, CatalogWorkspace, ReviseInput};
use super::traits::{CatalogCommand, CatalogQuery, Fut};
use super::wire::{malformed, parse_workspace};

fn map_status(status: u16, body: &str) -> CatalogError {
    let message = error_message(body)
        .filter(|value| !value.is_empty() && value.chars().count() <= 500)
        .unwrap_or_else(|| "The billing workspace request failed. Try again.".to_owned());
    match status {
        403 => CatalogError::Forbidden,
        404 => CatalogError::NotFound,
        409 => CatalogError::Conflict(message),
        400 | 422 => CatalogError::Invalid(message),
        _ if error_code(body).as_deref() == Some("PLAN_VERSION_CONFLICT")
            || error_code(body).as_deref() == Some("VERSION_CONFLICT") =>
        {
            CatalogError::Conflict(message)
        }
        _ => CatalogError::Unavailable(message),
    }
}

pub struct HttpCatalogPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
}

impl<T: Transport> HttpCatalogPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            context_user: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        self.context_user = (!user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch)))
        .then_some(user_id);
        self
    }

    fn request_headers(&self) -> Result<Vec<(String, String)>, CatalogError> {
        if self.context.is_none() {
            return Err(CatalogError::Invalid(
                "Refresh the billing workspace, then try again.".to_owned(),
            ));
        }
        let mut out = scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("idempotency-key")
                && !name.eq_ignore_ascii_case("content-type")
        });
        Ok(out)
    }

    fn billing_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/billing{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn check_ready(&self) -> Result<(), CatalogError> {
        if self.base.is_empty() || self.slug.is_empty() {
            return Err(CatalogError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn fetch_workspace(&self) -> Result<CatalogWorkspace, CatalogError> {
        self.check_ready()?;
        let headers = self.request_headers()?;
        let reply = self
            .transport
            .get(&self.billing_url(""), &headers)
            .map_err(CatalogError::Unavailable)?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        parse_workspace(&reply.body)
    }

    fn post_revise(&self, input: &ReviseInput, key: &str) -> Result<(), CatalogError> {
        self.check_ready()?;
        if !valid_command_key(key) {
            return Err(CatalogError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let body = revise_body(input)?;
        let mut headers = self.request_headers()?;
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.billing_url("/plans/revise"), &headers, &body)
            .map_err(CatalogError::Unavailable)?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        let root: Value = serde_json::from_str(&reply.body).map_err(|_| malformed())?;
        if root.pointer("/data/ok").and_then(Value::as_bool) != Some(true) {
            return Err(malformed());
        }
        Ok(())
    }
}

impl<T: Transport + Send + Sync> CatalogQuery for HttpCatalogPort<T> {
    fn catalog_workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace> {
        Box::pin(async move { self.fetch_workspace() })
    }
}

impl<T: Transport + Send + Sync> CatalogCommand for HttpCatalogPort<T> {
    fn catalog_revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()> {
        Box::pin(async move { self.post_revise(input, key) })
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::retryable;
    use super::*;
    use crate::plans::revise::revise_key;
    use erpx_client::TransportResponse;
    use std::sync::Mutex;

    fn input() -> ReviseInput {
        ReviseInput {
            expected_version: 3,
            reason: "Independent reviewed plan revision".to_owned(),
            plan_id: "priority".to_owned(),
            support_satang: 180_000,
            plan_revision: 1,
        }
    }

    struct Stub {
        calls: Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
        get_body: String,
        post_status: u16,
        post_body: String,
    }

    impl Stub {
        fn workspace_body() -> String {
            serde_json::json!({
                "data": {
                    "sandbox": true,
                    "account": {"version": 3},
                    "plans": [
                        {"id": "priority", "revision": 1, "name": "Priority", "support_satang": 150000, "effective_month": "2026-01"},
                        {"id": "priority", "revision": 2, "name": "Priority", "support_satang": 180000, "effective_month": "2026-02"},
                        {"id": "infrastructure", "revision": 1, "name": "Infrastructure Only", "support_satang": 0, "effective_month": "2026-01"}
                    ]
                },
                "context": {"platform": true, "role": "platform_admin", "holdingId": "h1"}
            })
            .to_string()
        }
    }

    impl Transport for Stub {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                "GET".into(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: self.get_body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                "POST".into(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: self.post_status,
                body: self.post_body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".into())
        }
    }

    fn stub() -> Stub {
        Stub {
            calls: Mutex::new(Vec::new()),
            get_body: Stub::workspace_body(),
            post_status: 200,
            post_body: "{\"data\":{\"ok\":true},\"context\":{}}".to_owned(),
        }
    }

    fn context(company: &str) -> Context {
        Context::new(company, "assignment-1", 1, 1, None, None).unwrap()
    }

    fn header(
        call: &(String, String, Vec<(String, String)>, String),
        name: &str,
    ) -> Option<String> {
        call.2
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    fn count(call: &(String, String, Vec<(String, String)>, String), name: &str) -> usize {
        call.2
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .count()
    }

    fn stale_headers() -> Vec<(String, String)> {
        vec![
            ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
            ("X-ERPX-CONTEXT-COMPANY".to_owned(), "stale-co-2".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            (
                "x-erpx-context-record".to_owned(),
                "stale-record".to_owned(),
            ),
            ("origin".to_owned(), "https://acme.example.test".to_owned()),
        ]
    }

    #[test]
    fn map_status_classifies_validation_conflict_and_unavailable() {
        let body = "{\"error\":{\"code\":\"REQUEST_INVALID\",\"message\":\"bad input\"}}";
        assert!(matches!(
            map_status(422, body),
            CatalogError::Invalid(ref message) if message.as_str() == "bad input"
        ));
        assert!(matches!(map_status(400, body), CatalogError::Invalid(_)));
        assert!(matches!(map_status(409, body), CatalogError::Conflict(_)));
        assert!(matches!(map_status(403, body), CatalogError::Forbidden));
        assert!(matches!(map_status(404, body), CatalogError::NotFound));
        assert!(matches!(
            map_status(503, body),
            CatalogError::Unavailable(_)
        ));
        assert!(!retryable(&map_status(422, body)));
        assert!(retryable(&map_status(503, body)));
    }

    #[test]
    fn http_port_posts_revise_to_native_route_with_key() {
        let port = HttpCatalogPort::new(
            "https://acme.example.test/",
            "acme",
            vec![("origin".into(), "https://acme.example.test".into())],
            stub(),
        )
        .with_context(context("co-acme"));
        let key = revise_key(&input());
        port.post_revise(&input(), &key).unwrap();
        let calls = port.transport.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/billing/plans/revise"
        );
        assert!(calls[0].2.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("idempotency-key") && value == &key
        }));
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "content-type" && value == "application/json")
        );
        let body: Value = serde_json::from_str(&calls[0].3).unwrap();
        assert_eq!(body["supportSatang"], 180_000);
        assert_eq!(
            header(&calls[0], "x-erpx-context-company").as_deref(),
            Some("co-acme")
        );
    }

    #[test]
    fn http_port_stamps_held_company_on_get_and_replaces_stale_scope() {
        let port = HttpCatalogPort::new(
            "https://acme.example.test/",
            "acme",
            stale_headers(),
            stub(),
        )
        .with_context(context("co-acme"))
        .with_context_user("user-1");
        port.fetch_workspace().unwrap();
        let key = revise_key(&input());
        port.post_revise(&input(), &key).unwrap();
        let calls = port.transport.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        for call in calls.iter() {
            assert_eq!(count(call, "x-erpx-context-company"), 1);
            assert_eq!(
                header(call, "x-erpx-context-company").as_deref(),
                Some("co-acme")
            );
            assert_eq!(
                header(call, "x-erpx-context-assignment").as_deref(),
                Some("assignment-1")
            );
            assert_eq!(
                header(call, "x-erpx-context-user").as_deref(),
                Some("user-1")
            );
            assert_eq!(count(call, "x-erpx-context-record"), 0);
            assert_eq!(
                header(call, "origin").as_deref(),
                Some("https://acme.example.test")
            );
        }
        assert_eq!(count(&calls[0], "idempotency-key"), 0);
        assert_eq!(count(&calls[1], "idempotency-key"), 1);
    }

    #[test]
    fn http_port_without_context_fails_closed_without_http() {
        let port = HttpCatalogPort::new(
            "https://acme.example.test/",
            "acme",
            stale_headers(),
            stub(),
        );
        let key = revise_key(&input());
        assert!(matches!(
            port.fetch_workspace(),
            Err(CatalogError::Invalid(_))
        ));
        assert!(matches!(
            port.post_revise(&input(), &key),
            Err(CatalogError::Invalid(_))
        ));
        assert!(port.transport.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn http_port_scope_switch_stamps_only_the_new_company() {
        for (held, other) in [("co-a", "co-b"), ("co-b", "co-a")] {
            let port = HttpCatalogPort::new(
                "https://acme.example.test/",
                "acme",
                stale_headers(),
                stub(),
            )
            .with_context(context(held));
            port.fetch_workspace().unwrap();
            let calls = port.transport.calls.lock().unwrap();
            assert_eq!(count(&calls[0], "x-erpx-context-company"), 1);
            assert_eq!(
                header(&calls[0], "x-erpx-context-company").as_deref(),
                Some(held)
            );
            assert_ne!(
                header(&calls[0], "x-erpx-context-company").as_deref(),
                Some(other)
            );
        }
    }

    #[test]
    fn http_port_drops_invalid_context_user_and_keeps_company() {
        for rejected in ["", "user\u{1}", "user\n1"] {
            let port = HttpCatalogPort::new(
                "https://acme.example.test/",
                "acme",
                stale_headers(),
                stub(),
            )
            .with_context(context("co-acme"))
            .with_context_user(rejected);
            port.fetch_workspace().unwrap();
            let calls = port.transport.calls.lock().unwrap();
            assert_eq!(count(&calls[0], "x-erpx-context-user"), 0);
            assert_eq!(
                header(&calls[0], "x-erpx-context-company").as_deref(),
                Some("co-acme")
            );
        }
    }
}
