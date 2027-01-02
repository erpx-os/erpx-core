use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin, sync::Arc};

pub const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
pub const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");

pub type PosActorContextFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PosActorContext, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosActorContext {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub person_user_ids: Vec<String>,
    pub package_enforced: bool,
    pub package_history: bool,
    pub package_settle_existing: bool,
}

impl PosActorContext {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        user_id: &str,
        assignment_id: &str,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        permissions: Vec<String>,
        person_user_ids: Vec<String>,
        package_enforced: bool,
        package_history: bool,
        package_settle_existing: bool,
    ) -> Self {
        Self {
            user_id: user_id.to_owned(),
            assignment_id: assignment_id.to_owned(),
            company_id: company_id.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            permissions,
            person_user_ids,
            package_enforced,
            package_history,
            package_settle_existing,
        }
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn department(&self) -> bool {
        self.department_id.is_some()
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
            || self.person_user_ids.len() > 64
            || self
                .permissions
                .iter()
                .any(|value| !valid_permission(value))
            || self.person_user_ids.iter().any(|value| !valid_id(value))
        {
            return Err(session_required());
        }
        Ok(())
    }
}

pub trait PosActorContextPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> PosActorContextFuture<'a>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyPosActorContext;

impl PosActorContextPort for DenyPosActorContext {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> PosActorContextFuture<'a> {
        Box::pin(async move { Err(session_required()) })
    }
}

#[cfg(test)]
pub struct StaticPosActorContext(pub PosActorContext);

#[cfg(test)]
impl PosActorContextPort for StaticPosActorContext {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> PosActorContextFuture<'a> {
        let actor = self.0.clone();
        Box::pin(async move { Ok(actor) })
    }
}

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "POS_ACTOR_SESSION_REQUIRED",
        "Use a current POS work session.",
    )
}

pub fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_ACTOR_SCOPE_MISMATCH",
        "The POS session does not match this request context.",
    )
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn valid_permission(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

pub async fn resolve_actor(
    port: &dyn PosActorContextPort,
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
) -> Result<PosActorContext, BusinessError> {
    let actor = port.resolve(host, holding_slug, headers).await?;
    actor.validate()?;
    Ok(actor)
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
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
    actor: &PosActorContext,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    match unique_header(headers, CONTEXT_COMPANY)? {
        None => Ok(()),
        Some(company) if company == actor.company_id => Ok(()),
        Some(_) => Err(scope_mismatch()),
    }
}

pub fn require_branch_header(
    actor: &PosActorContext,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    match unique_header(headers, WORKSPACE_BRANCH)? {
        None => Ok(()),
        Some(branch) if actor.branch_id.as_deref() == Some(branch.as_str()) => Ok(()),
        Some(_) => Err(scope_mismatch()),
    }
}

pub fn deny_actor() -> Arc<dyn PosActorContextPort> {
    Arc::new(DenyPosActorContext)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn actor() -> PosActorContext {
        PosActorContext::new(
            "user-1",
            "assignment-1",
            "company-1",
            Some("branch-1"),
            None,
            vec!["pos.read".to_owned()],
            vec!["person-1".to_owned()],
            true,
            true,
            false,
        )
    }

    #[test]
    fn validate_rejects_unscoped_or_unbounded_actors() {
        let good = actor();
        assert!(good.validate().is_ok());
        assert!(good.has_permission("pos.read"));
        assert!(!good.department());
        let mut bad = good.clone();
        bad.company_id = "bad/company".to_owned();
        assert_eq!(bad.validate().unwrap_err().code, "POS_ACTOR_SESSION_REQUIRED");
        let mut bad = good.clone();
        bad.branch_id = Some("bad branch".to_owned());
        assert!(bad.validate().is_err());
        let mut bad = good.clone();
        bad.permissions = vec!["bad permission".to_owned()];
        assert!(bad.validate().is_err());
        let mut bad = good;
        bad.department_id = Some("dept-1".to_owned());
        assert!(bad.department());
        assert!(bad.validate().is_ok());
    }

    #[test]
    fn header_scopes_must_match_actor_when_present() {
        let actor = actor();
        let mut headers = HeaderMap::new();
        assert!(require_company_header(&actor, &headers).is_ok());
        assert!(require_branch_header(&actor, &headers).is_ok());
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
        headers.insert(WORKSPACE_BRANCH, HeaderValue::from_static("branch-1"));
        assert!(require_company_header(&actor, &headers).is_ok());
        assert!(require_branch_header(&actor, &headers).is_ok());
        let mut wrong = HeaderMap::new();
        wrong.insert(CONTEXT_COMPANY, HeaderValue::from_static("company-2"));
        assert_eq!(
            require_company_header(&actor, &wrong).unwrap_err().code,
            "POS_ACTOR_SCOPE_MISMATCH"
        );
        let mut wrong_branch = HeaderMap::new();
        wrong_branch.insert(WORKSPACE_BRANCH, HeaderValue::from_static("branch-2"));
        assert!(require_branch_header(&actor, &wrong_branch).is_err());
        let mut duplicate = HeaderMap::new();
        duplicate.insert(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
        duplicate.append(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
        assert!(require_company_header(&actor, &duplicate).is_err());
    }

    #[tokio::test]
    async fn deny_port_fails_closed_and_static_port_resolves() {
        let headers = HeaderMap::new();
        let denied = resolve_actor(&DenyPosActorContext, "acme.example.test", "acme", &headers).await;
        assert_eq!(denied.unwrap_err().code, "POS_ACTOR_SESSION_REQUIRED");
        let port = StaticPosActorContext(actor());
        let resolved = resolve_actor(&port, "acme.example.test", "acme", &headers)
            .await
            .unwrap();
        assert_eq!(resolved.company_id, "company-1");
        assert_eq!(resolved.person_user_ids, ["person-1"]);
    }
}
