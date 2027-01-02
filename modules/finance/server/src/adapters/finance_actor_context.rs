use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
pub const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");

pub type FinanceActorContextFuture<'a> =
    Pin<Box<dyn Future<Output = Result<FinanceActorContext, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceActorContext {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl FinanceActorContext {
    pub fn new(
        user_id: &str,
        assignment_id: &str,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        permissions: Vec<String>,
    ) -> Self {
        Self {
            user_id: user_id.to_owned(),
            assignment_id: assignment_id.to_owned(),
            company_id: company_id.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            permissions,
        }
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn require_permission(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has_permission(permission) {
            Ok(())
        } else {
            Err(permission_required())
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let scoped = self
            .branch_id
            .as_deref()
            .map(valid_id)
            .unwrap_or(true)
            && self
                .department_id
                .as_deref()
                .map(valid_id)
                .unwrap_or(true);
        if !valid_id(&self.user_id)
            || !valid_id(&self.assignment_id)
            || !valid_id(&self.company_id)
            || !scoped
            || self.permissions.len() > 512
            || self
                .permissions
                .iter()
                .any(|value| !valid_permission(value))
        {
            return Err(session_required());
        }
        Ok(())
    }
}

pub trait FinanceActorContextPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceActorContextFuture<'a>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyFinanceActorContext;

impl FinanceActorContextPort for DenyFinanceActorContext {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> FinanceActorContextFuture<'a> {
        Box::pin(async move { Err(session_required()) })
    }
}

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "FINANCE_ACTOR_SESSION_REQUIRED",
        "Use a current Finance work session.",
    )
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_ACTOR_SCOPE_MISMATCH",
        "The Finance session does not match this request context.",
    )
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':'))
}

fn valid_permission(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

pub async fn resolve_actor(
    port: &dyn FinanceActorContextPort,
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
    permission: &str,
) -> Result<FinanceActorContext, BusinessError> {
    let actor = port.resolve(host, holding_slug, headers).await?;
    actor.validate()?;
    actor.require_permission(permission)?;
    Ok(actor)
}

pub fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(scope_mismatch());
    }
    first
        .map(|value| {
            value
                .to_str()
                .map(str::to_owned)
                .map_err(|_| scope_mismatch())
        })
        .transpose()
}

pub fn require_company_header(
    actor: &FinanceActorContext,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    match unique_header(headers, CONTEXT_COMPANY)? {
        None => Ok(()),
        Some(company) if company == actor.company_id => Ok(()),
        Some(_) => Err(scope_mismatch()),
    }
}

pub fn require_branch_header(
    actor: &FinanceActorContext,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    match unique_header(headers, CONTEXT_BRANCH)? {
        None => Ok(()),
        Some(branch) if actor.branch_id.as_deref() == Some(branch.as_str()) => Ok(()),
        Some(_) => Err(scope_mismatch()),
    }
}

pub fn deny_actor() -> Arc<dyn FinanceActorContextPort> {
    Arc::new(DenyFinanceActorContext)
}

#[cfg(test)]
pub fn static_actor(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    permissions: &[&str],
) -> Arc<dyn FinanceActorContextPort> {
    struct Static(FinanceActorContext);
    impl FinanceActorContextPort for Static {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> FinanceActorContextFuture<'a> {
            let actor = self.0.clone();
            Box::pin(async move { Ok(actor) })
        }
    }
    Arc::new(Static(FinanceActorContext::new(
        "user-1",
        "assignment-1",
        company_id,
        branch_id,
        department_id,
        permissions.iter().map(|value| value.to_string()).collect(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    #[test]
    fn validate_rejects_unscoped_or_unbounded_actors() {
        let good = FinanceActorContext::new(
            "user-1",
            "assignment-1",
            "company-1",
            None,
            None,
            vec!["finance.read".to_owned()],
        );
        assert!(good.validate().is_ok());
        assert!(good.has_permission("finance.read"));
        assert!(good.require_permission("finance.write").is_err());
        let mut bad = good.clone();
        bad.company_id = "bad/company".to_owned();
        assert!(bad.validate().is_err());
        let mut bad = good;
        bad.branch_id = Some("bad branch".to_owned());
        assert!(bad.validate().is_err());
    }

    #[test]
    fn header_company_must_match_actor_when_present() {
        let actor = FinanceActorContext::new(
            "user-1",
            "assignment-1",
            "company-1",
            Some("branch-1"),
            None,
            vec!["finance.read".to_owned()],
        );
        let mut headers = HeaderMap::new();
        assert!(require_company_header(&actor, &headers).is_ok());
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
        assert!(require_company_header(&actor, &headers).is_ok());
        headers.insert(
            CONTEXT_BRANCH,
            HeaderValue::from_static("branch-1"),
        );
        assert!(require_branch_header(&actor, &headers).is_ok());
        let mut wrong = HeaderMap::new();
        wrong.insert(CONTEXT_COMPANY, HeaderValue::from_static("company-2"));
        assert_eq!(require_company_header(&actor, &wrong).unwrap_err().code, "FINANCE_ACTOR_SCOPE_MISMATCH");
        let mut wrong_branch = HeaderMap::new();
        wrong_branch.insert(CONTEXT_BRANCH, HeaderValue::from_static("branch-2"));
        assert!(require_branch_header(&actor, &wrong_branch).is_err());
    }

    #[tokio::test]
    async fn deny_port_fails_closed_and_static_port_resolves() {
        let headers = HeaderMap::new();
        let denied = resolve_actor(
            &DenyFinanceActorContext,
            "acme.example.test",
            "acme",
            &headers,
            "finance.read",
        )
        .await;
        assert_eq!(denied.unwrap_err().code, "FINANCE_ACTOR_SESSION_REQUIRED");
        let port = static_actor("company-1", None, None, &["finance.read"]);
        let actor = resolve_actor(port.as_ref(), "acme.example.test", "acme", &headers, "finance.read")
            .await
            .unwrap();
        assert_eq!(actor.company_id, "company-1");
        assert!(
            resolve_actor(port.as_ref(), "acme.example.test", "acme", &headers, "finance.write")
                .await
                .is_err()
        );
    }
}
