//! Composition assembly for the ONE whole-command Finance attachment binding.
//!
//! One serializable unit per request owns guard -> Files set/link bind ->
//! version step. The Finance port borrows that unit's connection; it opens no
//! pool, commits nothing, mints no second idempotency identity and returns no
//! SQL. The Finance step writes the single receipt/audit/outbox under the
//! caller's command key inside the same unit.
use erpx_files_server::public::finance_attachment_binding_http::{
    FinanceAttachmentBindingBackend, FinanceAttachmentBindingBody, FinanceAttachmentBindingFuture,
    FinanceAttachmentBindingRequest, FinanceAttachmentBindingTarget,
    finance_attachment_binding_router,
};
use erpx_files_server::public::finance_attachment_command::{
    BumpVersion, FinanceAttachmentActor, FinanceAttachmentCommand, FinanceAttachmentResult,
    FinanceAttachmentVersionPort, FinanceVersionStep, bind_finance_attachment,
};
use erpx_finance_server::public::attachment_version::{
    AttachmentVersionActor, AttachmentVersionStep, assert_attachment_version,
    attachment_version_target, bump_attachment_version, unsupported_target,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ATTACHMENT_BINDING_UNAVAILABLE",
        "The native Finance attachment binding unit is unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_ATTACHMENT_BINDING_INVALID",
        "Review the selected files and current Finance record version.",
    )
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "FINANCE_ACTOR_SESSION_REQUIRED",
        "Use a current Finance work session.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_ACTOR_SCOPE_MISMATCH",
        "The Finance session does not match this request context.",
    )
}

fn require_target_authority(
    actor: &FinanceAttachmentActor,
    target_type: &str,
) -> Result<(), BusinessError> {
    match attachment_version_target(target_type) {
        None => Err(unsupported_target()),
        Some(target) if actor.permissions.iter().any(|p| p == target.capability) => Ok(()),
        Some(_) => Err(permission_required()),
    }
}

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_SCOPE_KIND: HeaderName = HeaderName::from_static("x-erpx-context-scope-kind");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");

fn stamp(headers: &HeaderMap, name: HeaderName, max: usize) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    first
        .and_then(|value| value.to_str().ok())
        .filter(|value| {
            !value.is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        })
        .map(str::to_owned)
        .ok_or_else(unauthenticated)
}

fn valid_permission(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn verified_actor(
    request: &FinanceAttachmentBindingRequest<'_>,
) -> Result<FinanceAttachmentActor, BusinessError> {
    let headers = request.headers;
    let user_id = stamp(headers, CONTEXT_USER, 200)?;
    let company_id = stamp(headers, CONTEXT_COMPANY, 200)?;
    let assignment_id = stamp(headers, CONTEXT_ASSIGNMENT, 200)?;
    let raw = stamp(headers, CONTEXT_PERMISSIONS, 8192)?;
    let stamped: Vec<String> = raw
        .split(',')
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();
    if stamped.len() > 512 {
        return Err(unauthenticated());
    }
    let permissions: Vec<String> = stamped
        .into_iter()
        .filter(|value| valid_permission(value))
        .collect();
    let role = stamp(headers, CONTEXT_ROLE, 128)?;
    let scope_kind = stamp(headers, CONTEXT_SCOPE_KIND, 128)?;
    let body = request.body;
    if company_id != request.company_id
        || user_id != body.user_id
        || assignment_id != body.assignment_id
        || role != body.role
        || scope_kind != body.scope_kind
    {
        return Err(scope_mismatch());
    }
    Ok(FinanceAttachmentActor {
        user_id,
        assignment_id,
        company_id,
        role,
        scope_kind,
        permissions,
    })
}

/// Map the Files-owned actor into the Finance owner actor without widening it.
fn finance_actor(actor: &FinanceAttachmentActor) -> AttachmentVersionActor {
    AttachmentVersionActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        company_id: actor.company_id.clone(),
        role: actor.role.clone(),
        scope_kind: actor.scope_kind.clone(),
        permissions: actor.permissions.clone(),
    }
}

/// Map the Finance owner step into the Files-owned typed step.
fn finance_step(step: AttachmentVersionStep) -> FinanceVersionStep {
    FinanceVersionStep {
        target_type: step.target_type,
        target_id: step.target_id,
        changed: step.changed,
        version: step.version,
    }
}

/// The composition-owned Finance port. Both methods borrow the connection the
/// whole-command unit already holds, so guard and step share the Files bind.
#[derive(Clone, Copy, Default)]
pub struct FinanceVersionPort;

impl FinanceAttachmentVersionPort for FinanceVersionPort {
    fn assert_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FinanceAttachmentActor,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            require_target_authority(actor, target_type).map_err(PgTransactionError::Business)?;
            assert_attachment_version(
                c,
                &finance_actor(actor),
                target_type,
                target_id,
                expected_version,
            )
            .await
        })
    }

    fn bump_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FinanceAttachmentActor,
        command: &'a CommandKey,
        call: BumpVersion<'a>,
    ) -> PgWorkFuture<'a, FinanceVersionStep, BusinessError> {
        let BumpVersion {
            target_type,
            target_id,
            expected_version,
            now,
        } = call;
        Box::pin(async move {
            require_target_authority(actor, target_type).map_err(PgTransactionError::Business)?;
            let step = bump_attachment_version(
                c,
                &finance_actor(actor),
                command,
                target_type,
                target_id,
                expected_version,
                now,
            )
            .await?;
            Ok(finance_step(step))
        })
    }
}

/// Owned command facts, assembled before the unit is opened so the retrying
/// callback always sees the exact same command image.
#[derive(Clone)]
struct BindingData {
    company: String,
    target_type: String,
    target_id: String,
    expected_version: i64,
    link_ids: Vec<String>,
    user_id: String,
    assignment_id: String,
    role: String,
    scope_kind: String,
    permissions: Vec<String>,
    now: i64,
    key: CommandKey,
}

impl BindingData {
    fn from_request(request: &FinanceAttachmentBindingRequest<'_>) -> Result<Self, BusinessError> {
        let body = request.body;
        if body.link_ids.is_empty() || body.link_ids.len() > 100 {
            return Err(invalid());
        }
        let actor = verified_actor(request)?;
        Ok(Self {
            company: request.company_id.to_owned(),
            target_type: body.target_type.clone(),
            target_id: body.target_id.clone(),
            expected_version: body.expected_version,
            link_ids: body.link_ids.clone(),
            user_id: actor.user_id,
            assignment_id: actor.assignment_id,
            role: actor.role,
            scope_kind: actor.scope_kind,
            permissions: actor.permissions,
            now: body.now,
            key: request.key.clone(),
        })
    }

    fn actor(&self) -> FinanceAttachmentActor {
        FinanceAttachmentActor {
            user_id: self.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            company_id: self.company.clone(),
            role: self.role.clone(),
            scope_kind: self.scope_kind.clone(),
            permissions: self.permissions.clone(),
        }
    }

    fn command<'a>(&'a self, actor: &'a FinanceAttachmentActor) -> FinanceAttachmentCommand<'a> {
        FinanceAttachmentCommand {
            actor,
            command: &self.key,
            company_id: &self.company,
            target_type: &self.target_type,
            target_id: &self.target_id,
            expected_version: self.expected_version,
            link_ids: &self.link_ids,
            now: self.now,
        }
    }
}

/// Company-keyed pool backend. The pool only supplies the one serializable
/// connection; all writes are owned by the Files command and the Finance port.
pub struct FinanceAttachmentBindingBackendImpl {
    pools: BTreeMap<String, DatabasePool>,
    default: Option<DatabasePool>,
}

impl FinanceAttachmentBindingBackendImpl {
    pub fn new(pools: BTreeMap<String, DatabasePool>, default: Option<DatabasePool>) -> Self {
        Self { pools, default }
    }

    pub fn target(
        self: Arc<Self>,
        host: String,
        holding_slug: String,
        origin: String,
    ) -> FinanceAttachmentBindingTarget {
        FinanceAttachmentBindingTarget {
            host,
            holding_slug,
            origin,
            backend: self,
        }
    }
}

impl FinanceAttachmentBindingBackend for FinanceAttachmentBindingBackendImpl {
    fn bind<'a>(
        &'a self,
        request: FinanceAttachmentBindingRequest<'a>,
    ) -> FinanceAttachmentBindingFuture<'a> {
        let data = match BindingData::from_request(&request) {
            Ok(data) => data,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let pool = self
            .pools
            .get(&data.company)
            .cloned()
            .or_else(|| self.default.clone());
        Box::pin(async move {
            let pool = pool.ok_or_else(unavailable)?;
            PgUnitOfWork::new(pool)
                .run::<FinanceAttachmentResult, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let data = data.clone();
                        let port = FinanceVersionPort;
                        Box::pin(async move {
                            let actor = data.actor();
                            let command = data.command(&actor);
                            bind_finance_attachment(connection, &port, &command).await
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(error) => {
                        eprintln!("FINANCE_ATTACHMENT_BINDING_UNIT_ERROR {error:?}");
                        unavailable()
                    }
                })
        })
    }
}

/// Build the exact registered-Holding router (lead supplies the targets).
pub fn mounted_router(
    targets: Vec<FinanceAttachmentBindingTarget>,
) -> Result<Router, BusinessError> {
    finance_attachment_binding_router(targets)
}

/// Re-read the caller's Company from a validated native context header. The
/// router already pins this value; this helper is used by direct mounts that
/// do not go through the HTTP ingress.
pub fn company_from_headers(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers
        .get_all(
            erpx_platform_runtime_server::public::http_support::HeaderName::from_static(
                "x-erpx-context-company",
            ),
        )
        .iter();
    let first = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or_else(invalid)?;
    if values.next().is_some() || first.is_empty() || first.len() > 200 {
        return Err(invalid());
    }
    Ok(first.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_and_step_mapping_preserves_every_owner_fact() {
        let actor = FinanceAttachmentActor {
            user_id: "user-1".into(),
            assignment_id: "grant-1".into(),
            company_id: "company".into(),
            role: "finance_writer".into(),
            scope_kind: "holding".into(),
            permissions: vec!["finance.write".into(), "finance.pay".into()],
        };
        let mapped = finance_actor(&actor);
        assert_eq!(mapped.user_id, actor.user_id);
        assert_eq!(mapped.assignment_id, actor.assignment_id);
        assert_eq!(mapped.company_id, actor.company_id);
        assert_eq!(mapped.role, actor.role);
        assert_eq!(mapped.scope_kind, actor.scope_kind);
        assert_eq!(mapped.permissions, actor.permissions);

        let step = finance_step(AttachmentVersionStep {
            target_type: "finance_journal".into(),
            target_id: "journal-1".into(),
            changed: true,
            version: 4,
        });
        assert_eq!(step.target_type, "finance_journal");
        assert_eq!(step.target_id, "journal-1");
        assert!(step.changed);
        assert_eq!(step.version, 4);
    }

    #[test]
    fn command_view_uses_one_key_for_actor_and_links() {
        let data = BindingData {
            company: "company".into(),
            target_type: "finance_journal".into(),
            target_id: "journal-1".into(),
            expected_version: 1,
            link_ids: vec!["link-1".into()],
            user_id: "user-1".into(),
            assignment_id: "grant-1".into(),
            role: "finance_writer".into(),
            scope_kind: "company".into(),
            permissions: vec!["finance.write".into()],
            now: 100,
            key: CommandKey::new("binding-key-0001").unwrap(),
        };
        let actor = data.actor();
        assert_eq!(actor.permissions, vec!["finance.write".to_owned()]);
        let command = data.command(&actor);
        assert_eq!(command.command.as_str(), "binding-key-0001");
        assert_eq!(command.actor.company_id, "company");
        assert_eq!(command.link_ids, ["link-1"]);
        assert_eq!(command.expected_version, 1);
    }

    fn actor_with(permissions: &[&str]) -> FinanceAttachmentActor {
        FinanceAttachmentActor {
            user_id: "user-1".into(),
            assignment_id: "grant-1".into(),
            company_id: "company".into(),
            role: "finance_writer".into(),
            scope_kind: "company".into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[test]
    fn target_authority_rejects_unknown_targets() {
        let actor = actor_with(&["finance.write", "finance.pay"]);
        for target_type in [
            "finance_unknown",
            "",
            "finance_journal; DROP TABLE finance_journals",
            "FINANCE_JOURNAL",
        ] {
            assert_eq!(
                require_target_authority(&actor, target_type)
                    .unwrap_err()
                    .code,
                "ATTACHMENT_TARGET_UNSUPPORTED",
                "{target_type} must fail closed"
            );
        }
    }

    #[test]
    fn target_authority_fails_closed_without_explicit_grant() {
        for target_type in ["finance_journal", "finance_payment", "finance_period"] {
            assert_eq!(
                require_target_authority(&actor_with(&[]), target_type)
                    .unwrap_err()
                    .code,
                "PERMISSION_REQUIRED",
                "{target_type} must not pass without an explicit grant"
            );
        }
    }

    #[test]
    fn target_authority_requires_exact_capability() {
        assert!(require_target_authority(
            &actor_with(&["finance.write"]),
            "finance_journal"
        )
        .is_ok());
        assert!(require_target_authority(
            &actor_with(&["finance.write"]),
            "finance_period"
        )
        .is_ok());
        assert!(require_target_authority(
            &actor_with(&["finance.pay"]),
            "finance_payment"
        )
        .is_ok());
        for (permissions, target_type) in [
            (&["finance.pay"][..], "finance_journal"),
            (&["finance.write"][..], "finance_payment"),
            (&["*"][..], "finance_journal"),
            (&["finance.*"][..], "finance_journal"),
            (&["finance.read"][..], "finance_journal"),
        ] {
            assert_eq!(
                require_target_authority(&actor_with(permissions), target_type)
                    .unwrap_err()
                    .code,
                "PERMISSION_REQUIRED",
                "{permissions:?} must not grant {target_type}"
            );
        }
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for &(name, value) in pairs {
            headers.insert(
                HeaderName::from_static(name),
                erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                    value,
                ),
            );
        }
        headers
    }

    fn bind_body(user_id: &str, assignment_id: &str) -> FinanceAttachmentBindingBody {
        FinanceAttachmentBindingBody {
            target_type: "finance_journal".into(),
            target_id: "journal-1".into(),
            expected_version: 1,
            link_ids: vec!["link-1".into()],
            user_id: user_id.into(),
            assignment_id: assignment_id.into(),
            role: "claimed_role".into(),
            scope_kind: "company".into(),
            now: 100,
        }
    }

    fn bind_request<'a>(
        headers: &'a HeaderMap,
        company_id: &'a str,
        body: &'a FinanceAttachmentBindingBody,
        key: &'a CommandKey,
    ) -> FinanceAttachmentBindingRequest<'a> {
        FinanceAttachmentBindingRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            company_id,
            key,
            body,
        }
    }

    #[test]
    fn verified_actor_uses_stamps_and_rejects_mismatch() {
        let headers = headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-role", "verified_role"),
            ("x-erpx-context-scope-kind", "company"),
            ("x-erpx-context-permissions", "finance.write,finance.pay"),
        ]);
        let mut body = bind_body("user-1", "grant-1");
        body.role = "verified_role".into();
        let key = CommandKey::new("binding-key-0001").unwrap();
        let actor = verified_actor(&bind_request(&headers, "company", &body, &key)).unwrap();
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.assignment_id, "grant-1");
        assert_eq!(actor.company_id, "company");
        assert_eq!(actor.role, "verified_role");
        assert_eq!(
            actor.permissions,
            vec!["finance.write".to_owned(), "finance.pay".to_owned()]
        );

        let forged = bind_body("user-2", "grant-1");
        assert_eq!(
            verified_actor(&bind_request(&headers, "company", &forged, &key))
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );
        assert_eq!(
            verified_actor(&bind_request(&headers, "other-company", &body, &key))
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );

        let mut forged_role = bind_body("user-1", "grant-1");
        forged_role.role = "claimed_role".into();
        assert_eq!(
            verified_actor(&bind_request(&headers, "company", &forged_role, &key))
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );

        let mut forged_scope = bind_body("user-1", "grant-1");
        forged_scope.role = "verified_role".into();
        forged_scope.scope_kind = "holding".into();
        assert_eq!(
            verified_actor(&bind_request(&headers, "company", &forged_scope, &key))
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn verified_actor_filters_nonconforming_permissions() {
        let key = CommandKey::new("binding-key-0001").unwrap();
        let mut body = bind_body("user-1", "grant-1");
        body.role = "verified_role".into();
        let headers = headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-role", "verified_role"),
            ("x-erpx-context-scope-kind", "company"),
            (
                "x-erpx-context-permissions",
                "agent.menu.visible:*,finance.write",
            ),
        ]);
        let actor = verified_actor(&bind_request(&headers, "company", &body, &key)).unwrap();
        assert_eq!(actor.permissions, vec!["finance.write".to_owned()]);

        let headers = self::headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-role", "verified_role"),
            ("x-erpx-context-scope-kind", "company"),
            ("x-erpx-context-permissions", "finance write"),
        ]);
        let actor = verified_actor(&bind_request(&headers, "company", &body, &key)).unwrap();
        assert!(actor.permissions.is_empty());
        assert_eq!(
            require_target_authority(&actor, "finance_journal")
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn verified_actor_rejects_unverified_callers() {
        let key = CommandKey::new("binding-key-0001").unwrap();
        let body = bind_body("user-1", "grant-1");
        for headers in [
            headers(&[
                ("x-erpx-context-user", "user-1"),
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-assignment", "grant-1"),
            ]),
            headers(&[
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-assignment", "grant-1"),
                ("x-erpx-context-permissions", "finance.write"),
            ]),
            headers(&[
                ("x-erpx-context-user", "user-1"),
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-assignment", "grant-1"),
                ("x-erpx-context-scope-kind", "company"),
                ("x-erpx-context-permissions", "finance.write"),
            ]),
            headers(&[
                ("x-erpx-context-user", "user-1"),
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-assignment", "grant-1"),
                ("x-erpx-context-role", "claimed_role"),
                ("x-erpx-context-permissions", "finance.write"),
            ]),
        ] {
            let request = FinanceAttachmentBindingRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                company_id: "company",
                key: &key,
                body: &body,
            };
            assert_eq!(
                verified_actor(&request).unwrap_err().code,
                "FINANCE_ACTOR_SESSION_REQUIRED"
            );
        }
        let mut duplicate = headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-permissions", "finance.write"),
        ]);
        duplicate.append(
            HeaderName::from_static("x-erpx-context-user"),
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static("user-2"),
        );
        let request = FinanceAttachmentBindingRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &duplicate,
            company_id: "company",
            key: &key,
            body: &body,
        };
        assert_eq!(
            verified_actor(&request).unwrap_err().code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
    }

    #[test]
    fn binding_closure_preserves_persistence_errors_for_unit_retry() {
        let source = include_str!("finance_attachment_binding.rs");
        assert!(
            source.contains("bind_finance_attachment(connection, &port, &command).await"),
            "real transaction closure must call the PgTransactionError entrypoint directly"
        );
        let flattened = ["execute", "_on", "_unit"].concat();
        assert!(
            !source.contains(&flattened),
            "the flattening wrapper turns Persistence into Business and defeats unit retry"
        );
    }
}
