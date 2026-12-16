//! Composition assembly for the ONE whole-command Finance attachment binding.
//!
//! One serializable unit per request owns guard -> Files set/link bind ->
//! version step. The Finance port borrows that unit's connection; it opens no
//! pool, commits nothing, mints no second idempotency identity and returns no
//! SQL. The Finance step writes the single receipt/audit/outbox under the
//! caller's command key inside the same unit.
use erpx_files_server::public::finance_attachment_binding_http::{
    FinanceAttachmentBindingBackend, FinanceAttachmentBindingFuture,
    FinanceAttachmentBindingRequest, FinanceAttachmentBindingTarget,
    finance_attachment_binding_router,
};
use erpx_files_server::public::finance_attachment_command::{
    BumpVersion, FinanceAttachmentActor, FinanceAttachmentCommand, FinanceAttachmentResult,
    FinanceAttachmentVersionPort, FinanceVersionStep, execute_on_unit,
};
use erpx_finance_server::public::attachment_version::{
    AttachmentVersionActor, AttachmentVersionStep, assert_attachment_version,
    bump_attachment_version,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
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

/// Map the Files-owned actor into the Finance owner actor without widening it.
fn finance_actor(actor: &FinanceAttachmentActor) -> AttachmentVersionActor {
    AttachmentVersionActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        company_id: actor.company_id.clone(),
        role: actor.role.clone(),
        scope_kind: actor.scope_kind.clone(),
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
    now: i64,
    key: CommandKey,
}

impl BindingData {
    fn from_request(request: &FinanceAttachmentBindingRequest<'_>) -> Result<Self, BusinessError> {
        let body = request.body;
        if body.link_ids.is_empty() || body.link_ids.len() > 100 {
            return Err(invalid());
        }
        Ok(Self {
            company: request.company_id.to_owned(),
            target_type: body.target_type.clone(),
            target_id: body.target_id.clone(),
            expected_version: body.expected_version,
            link_ids: body.link_ids.clone(),
            user_id: body.user_id.clone(),
            assignment_id: body.assignment_id.clone(),
            role: body.role.clone(),
            scope_kind: body.scope_kind.clone(),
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
                            execute_on_unit(connection, &port, &command)
                                .await
                                .map_err(PgTransactionError::Business)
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
        };
        let mapped = finance_actor(&actor);
        assert_eq!(mapped.user_id, actor.user_id);
        assert_eq!(mapped.assignment_id, actor.assignment_id);
        assert_eq!(mapped.company_id, actor.company_id);
        assert_eq!(mapped.role, actor.role);
        assert_eq!(mapped.scope_kind, actor.scope_kind);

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
            now: 100,
            key: CommandKey::new("binding-key-0001").unwrap(),
        };
        let actor = data.actor();
        let command = data.command(&actor);
        assert_eq!(command.command.as_str(), "binding-key-0001");
        assert_eq!(command.actor.company_id, "company");
        assert_eq!(command.link_ids, ["link-1"]);
        assert_eq!(command.expected_version, 1);
    }
}
