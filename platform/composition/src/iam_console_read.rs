use crate::http_scope::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    iam_console_http::IamConsoleHttpRequest,
    iam_my_access_backend::{MyAccessActor, MyAccessFuture, MyAccessSession},
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use std::sync::Arc;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Choose an authorized company scope for this operation.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IAM_CONSOLE_PERSISTENCE_UNAVAILABLE",
        "Identity storage is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn company_hint(value: Option<&str>, pinned: &CompanyId) -> Result<CompanyId, BusinessError> {
    match value {
        Some(value) if !value.is_empty() => {
            let company = CompanyId::new(value)?;
            if company != *pinned {
                return Err(scope());
            }
            Ok(company)
        }
        _ => Ok(pinned.clone()),
    }
}

fn resolve_actor(
    user_id: &str,
    verified_holding: &HoldingId,
    selected_company: &CompanyId,
    holding: &HoldingId,
    company: &CompanyId,
    expires_at: i64,
    now: i64,
) -> Result<MyAccessActor, BusinessError> {
    if verified_holding != holding || selected_company != company {
        return Err(scope());
    }
    if now >= expires_at {
        return Err(changed());
    }
    Ok(MyAccessActor {
        user_id: user_id.to_owned(),
        holding_id: Some(holding.as_str().to_owned()),
    })
}

pub struct IamConsoleReadSession {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    inspector: Arc<HoldingWorkContextInspector>,
    holding: HoldingId,
    company: CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl IamConsoleReadSession {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        inspector: Arc<HoldingWorkContextInspector>,
        holding: HoldingId,
        company: CompanyId,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            policy,
            scopes,
            inspector,
            holding,
            company,
            clock,
        }
    }
}

impl MyAccessSession for IamConsoleReadSession {
    fn resolve<'a>(
        &'a self,
        request: IamConsoleHttpRequest<'a>,
    ) -> MyAccessFuture<'a, MyAccessActor> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch_slug, department_slug) = self.scopes.slugs(request.headers)?;
            let company = company_hint(
                unique_request_header(request.headers, "x-erpx-context-company")?,
                &self.company,
            )?;
            let workspace = HoldingWorkspaceRequest {
                company_id: company,
                branch_slug,
                department_slug,
                expected: None,
                mutation: false,
            };
            let current = self
                .inspector
                .inspect(request.host, inbound.into_proof(), workspace)
                .await
                .map_err(business)?;
            resolve_actor(
                current.assignment().user_id.as_str(),
                &self.holding,
                &current.workspace().company_id,
                &self.holding,
                &self.company,
                current.expires_at(),
                self.clock.now().get(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding() -> HoldingId {
        HoldingId::new("h001").unwrap()
    }

    fn company() -> CompanyId {
        CompanyId::new("acme-co").unwrap()
    }

    #[test]
    fn entitled_resolver_passes_without_iam_read() {
        let actor = resolve_actor(
            "u1",
            &holding(),
            &company(),
            &holding(),
            &company(),
            2_000,
            1_000,
        )
        .unwrap();
        assert_eq!(actor.user_id, "u1");
        assert_eq!(actor.holding_id.as_deref(), Some("h001"));
    }

    #[test]
    fn expired_context_fails_work_context_changed() {
        let error = resolve_actor(
            "u1",
            &holding(),
            &company(),
            &holding(),
            &company(),
            1_000,
            1_000,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn wrong_holding_denied() {
        let error = resolve_actor(
            "u1",
            &HoldingId::new("h002").unwrap(),
            &company(),
            &holding(),
            &company(),
            2_000,
            1_000,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
    }

    #[test]
    fn wrong_company_denied() {
        let error = resolve_actor(
            "u1",
            &holding(),
            &CompanyId::new("other-co").unwrap(),
            &holding(),
            &company(),
            2_000,
            1_000,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
    }

    #[test]
    fn absent_or_empty_company_hint_uses_pinned_company() {
        assert_eq!(company_hint(None, &company()).unwrap(), company());
        assert_eq!(company_hint(Some(""), &company()).unwrap(), company());
    }

    #[test]
    fn matching_company_hint_passes_and_mismatch_is_scope_denied() {
        assert_eq!(
            company_hint(Some("acme-co"), &company()).unwrap(),
            company()
        );
        let error = company_hint(Some("other-co"), &company()).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
    }

    #[test]
    fn oversized_company_hint_fails_typed_validation_not_pinned_default() {
        let oversized = "a".repeat(201);
        let error = company_hint(Some(&oversized), &company()).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_IDENTIFIER");
        let error = company_hint(Some("bad\u{1}co"), &company()).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_IDENTIFIER");
    }

    #[test]
    fn native_pins_cover_five_iam_console_gets() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/local/native-api-paths.json");
        let raw = std::fs::read_to_string(&path).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let paths = doc["holdingPaths"].as_array().unwrap();
        for expected in [
            "iam/overview",
            "iam/my-access",
            "iam/audit",
            "iam/inspector",
            "iam/matrix/export",
        ] {
            assert!(
                paths.iter().any(|entry| {
                    entry["method"] == "GET" && entry["path"] == expected
                }),
                "missing GET {expected}"
            );
        }
    }
}
