use crate::adapters::request_page_http::{
    RequestPageHttpBackend, RequestPageHttpFuture, RequestPageHttpRequest,
};
use crate::domain::request_page::{RequestPageActor, RequestPageFacts};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type RequestPageFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait ActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> RequestPageFuture<'a, RequestPageActor>;
}

pub trait StaffScopePort: Send + Sync {
    fn service_scope<'a>(
        &'a self,
        actor: &'a RequestPageActor,
    ) -> RequestPageFuture<'a, Option<(Option<String>, Option<String>)>>;
}

pub trait RequestPageRepository: Send + Sync {
    fn nodes<'a>(
        &'a self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> RequestPageFuture<'a, Vec<Value>>;

    fn currency<'a>(
        &'a self,
        company_id: &'a str,
    ) -> RequestPageFuture<'a, Option<String>>;
}

pub struct RequestPageApplication {
    pub actor: Arc<dyn ActorPort>,
    pub staff: Arc<dyn StaffScopePort>,
    pub repository: Arc<dyn RequestPageRepository>,
}

impl RequestPageApplication {
    pub fn new(
        actor: Arc<dyn ActorPort>,
        staff: Arc<dyn StaffScopePort>,
        repository: Arc<dyn RequestPageRepository>,
    ) -> Self {
        Self {
            actor,
            staff,
            repository,
        }
    }

    pub async fn facts_for(
        &self,
        actor: RequestPageActor,
    ) -> Result<RequestPageFacts, BusinessError> {
        actor.validate()?;
        let nodes = self
            .repository
            .nodes(
                &actor.company_id,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
            )
            .await?;
        let currency = self.repository.currency(&actor.company_id).await?;
        let service_scope = match self.staff.service_scope(&actor).await {
            Ok(scope) => scope,
            Err(error) if error.code == "STAFF_LINK_REQUIRED" => None,
            Err(error) => return Err(error),
        };
        Ok(RequestPageFacts {
            actor,
            nodes,
            currency,
            service_scope,
        })
    }
}

impl RequestPageHttpBackend for RequestPageApplication {
    fn facts<'a>(
        &'a self,
        request: RequestPageHttpRequest<'a>,
    ) -> RequestPageHttpFuture<'a, RequestPageFacts> {
        Box::pin(async move {
            let actor = self
                .actor
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            self.facts_for(actor).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::request_page::options_wire;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::Mutex;

    type Calls = Arc<Mutex<Vec<String>>>;

    struct ActorFake(Result<RequestPageActor, BusinessError>);

    impl ActorPort for ActorFake {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> RequestPageFuture<'a, RequestPageActor> {
            match &self.0 {
                Ok(actor) => Box::pin(async move { Ok(actor.clone()) }),
                Err(error) => Box::pin(async move { Err(error.clone()) }),
            }
        }
    }

    struct StaffFake(Result<Option<(Option<String>, Option<String>)>, BusinessError>);

    impl StaffScopePort for StaffFake {
        fn service_scope<'a>(
            &'a self,
            _actor: &'a RequestPageActor,
        ) -> RequestPageFuture<'a, Option<(Option<String>, Option<String>)>> {
            match &self.0 {
                Ok(scope) => Box::pin(async move { Ok(scope.clone()) }),
                Err(error) => Box::pin(async move { Err(error.clone()) }),
            }
        }
    }

    struct RepoFake {
        calls: Calls,
        nodes: Result<Vec<Value>, BusinessError>,
        currency: Result<Option<String>, BusinessError>,
    }

    impl RequestPageRepository for RepoFake {
        fn nodes<'a>(
            &'a self,
            company_id: &'a str,
            branch_id: Option<&'a str>,
            department_id: Option<&'a str>,
        ) -> RequestPageFuture<'a, Vec<Value>> {
            self.calls.lock().unwrap().push(format!(
                "nodes:{company_id}:{:?}:{:?}",
                branch_id, department_id
            ));
            match &self.nodes {
                Ok(rows) => Box::pin(async move { Ok(rows.clone()) }),
                Err(error) => Box::pin(async move { Err(error.clone()) }),
            }
        }

        fn currency<'a>(&'a self, company_id: &'a str) -> RequestPageFuture<'a, Option<String>> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("currency:{company_id}"));
            match &self.currency {
                Ok(value) => Box::pin(async move { Ok(value.clone()) }),
                Err(error) => Box::pin(async move { Err(error.clone()) }),
            }
        }
    }

    fn actor() -> RequestPageActor {
        RequestPageActor {
            company_id: "c1".to_owned(),
            user_id: "u1".to_owned(),
            assignment_id: "a1".to_owned(),
            branch_id: Some("b-selected".to_owned()),
            department_id: Some("d-selected".to_owned()),
        }
    }

    fn node_rows() -> Vec<Value> {
        vec![json!({"id": "n1", "kind": "branch", "display_name": "HQ", "branch_id": null})]
    }

    fn app(
        actor: ActorFake,
        staff: StaffFake,
        repository: RepoFake,
    ) -> RequestPageApplication {
        RequestPageApplication::new(
            Arc::new(actor),
            Arc::new(staff),
            Arc::new(repository),
        )
    }

    fn ready_repo(calls: Calls) -> RepoFake {
        RepoFake {
            calls,
            nodes: Ok(node_rows()),
            currency: Ok(None),
        }
    }

    fn staff_link() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            "STAFF_LINK_REQUIRED",
            "Link one active staff profile.",
        )
    }

    #[tokio::test]
    async fn selected_scope_is_kept_and_reads_bind_the_actor_tenant() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let application = app(
            ActorFake(Ok(actor())),
            StaffFake(Ok(None)),
            ready_repo(calls.clone()),
        );
        let facts = application.facts_for(actor()).await.unwrap();
        let wire = options_wire("purchase_request", &facts).unwrap();
        assert_eq!(wire["options"]["branchId"], "b-selected");
        assert_eq!(wire["options"]["departmentId"], "d-selected");
        assert_eq!(wire["options"]["currency"], "");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            [
                "nodes:c1:Some(\"b-selected\"):Some(\"d-selected\")",
                "currency:c1"
            ]
        );
    }

    #[tokio::test]
    async fn staff_scope_replaces_the_selected_scope() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let mut repository = ready_repo(calls);
        repository.currency = Ok(Some("THB".to_owned()));
        let application = app(
            ActorFake(Ok(actor())),
            StaffFake(Ok(Some((Some("b-staff".to_owned()), None)))),
            repository,
        );
        let facts = application.facts_for(actor()).await.unwrap();
        let wire = options_wire("service_request", &facts).unwrap();
        assert_eq!(wire["options"]["branchId"], "b-staff");
        assert_eq!(wire["options"]["departmentId"], Value::Null);
        assert_eq!(wire["options"]["currency"], "THB");
    }

    #[tokio::test]
    async fn staff_link_failure_keeps_the_selected_scope() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let application = app(
            ActorFake(Ok(actor())),
            StaffFake(Err(staff_link())),
            ready_repo(calls),
        );
        let facts = application.facts_for(actor()).await.unwrap();
        assert_eq!(facts.service_scope, None);
    }

    #[tokio::test]
    async fn other_staff_failures_propagate() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let failure = BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_RECORDS_REQUEST_PAGE_UNAVAILABLE",
            "The native Records request-page options read is unavailable.",
        );
        let application = app(
            ActorFake(Ok(actor())),
            StaffFake(Err(failure)),
            ready_repo(calls),
        );
        let error = application.facts_for(actor()).await.unwrap_err();
        assert_eq!(error.code, "NATIVE_RECORDS_REQUEST_PAGE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn actor_failure_propagates_without_reads() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let failure = BusinessError::new(
            FailureKind::Unauthenticated,
            "RECORDS_REQUEST_PAGE_REQUEST_INVALID",
            "Choose a valid request scope.",
        );
        let application = app(
            ActorFake(Err(failure)),
            StaffFake(Ok(None)),
            ready_repo(calls.clone()),
        );
        let headers = HeaderMap::new();
        let error = application
            .facts(RequestPageHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: "purchase_request",
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "RECORDS_REQUEST_PAGE_REQUEST_INVALID");
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn invalid_actor_is_rejected_before_reads() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let application = app(
            ActorFake(Ok(actor())),
            StaffFake(Ok(None)),
            ready_repo(calls.clone()),
        );
        let mut invalid = actor();
        invalid.company_id = String::new();
        let error = application.facts_for(invalid).await.unwrap_err();
        assert_eq!(error.code, "RECORDS_REQUEST_PAGE_REQUEST_INVALID");
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn nodes_failure_propagates_before_the_currency_read() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let mut repository = ready_repo(calls.clone());
        repository.nodes = Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_RECORDS_REQUEST_PAGE_UNAVAILABLE",
            "The native Records request-page options read is unavailable.",
        ));
        let application = app(ActorFake(Ok(actor())), StaffFake(Ok(None)), repository);
        let error = application.facts_for(actor()).await.unwrap_err();
        assert_eq!(error.code, "NATIVE_RECORDS_REQUEST_PAGE_UNAVAILABLE");
        assert_eq!(calls.lock().unwrap().len(), 1);
    }
}
