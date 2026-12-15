//! Native Legal release-acceptance writes: submit, independent review and
//! revoke for the Legal scope only.
//!
//! The retained catch-all forced `scopeVersion` to the Legal scope and, for
//! review/revoke, first resolved the target through the Legal release read
//! (route.ts:430-441). That pre-check stays here and runs before any write
//! port. Strict input parsing, reviewer authority, replay, current-input
//! comparison, superseded/independent/version checks and every
//! `company_release_*` write stay with the platform-administration owner
//! behind [`LegalReleasePorts`]; composition forwards each call to that
//! owner's ports on the same Holding transaction. No SQL lives here.
use crate::domain::auxiliary::{
    LEGAL_RELEASE_SCOPE_VERSION, LegalAuxiliaryActor, parse_identifier,
    release_acceptance_authority,
};
use crate::domain::release_acceptance::{
    legal_release_not_found, release_not_found, with_legal_scope,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey};
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type LegalReleaseError = PgTransactionError<BusinessError>;
pub type LegalReleaseFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, LegalReleaseError>> + Send + 'a>>;

/// One serializable Holding unit over the platform release owner. `submit`
/// receives the already scope-forced raw object; `scoped_release` is the
/// read-only by-id scope witness for the retained pre-check.
pub trait LegalReleasePorts {
    fn scoped_release<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        release_id: &'a str,
    ) -> LegalReleaseFuture<'a, Option<String>>;
    fn submit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        raw: &'a Value,
        key: &'a str,
        new_release_id: &'a str,
        now: i64,
    ) -> LegalReleaseFuture<'a, Value>;
    fn review<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        release_id: &'a str,
        raw: &'a Value,
        key: &'a str,
        now: i64,
    ) -> LegalReleaseFuture<'a, Value>;
    fn revoke<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        release_id: &'a str,
        raw: &'a Value,
        key: &'a str,
        now: i64,
    ) -> LegalReleaseFuture<'a, Value>;
}

/// Retained submit: reviewer authority and strict parsing stay with the
/// platform owner use case; only the Legal scope forcing happens here.
pub async fn submit_legal_release<P: LegalReleasePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    raw: &Value,
    key: &CommandKey,
    new_release_id: &str,
    clock: &impl Clock,
) -> Result<Value, LegalReleaseError> {
    let raw = with_legal_scope(raw);
    ports
        .submit(actor, &raw, key.as_str(), new_release_id, clock.now().get())
        .await
}

/// The retained review/revoke pre-check (route.ts:431-435): Company scope
/// plus any release-criterion permission, then the by-id row must exist and
/// carry the Legal scope version. Zero mutations on refusal; the platform
/// review/revoke use case re-checks authority, replay and versions inside
/// the same unit before writing.
async fn require_legal_release<P: LegalReleasePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    release_id: &str,
) -> Result<(), LegalReleaseError> {
    release_acceptance_authority(actor)?;
    let release_id = parse_identifier(release_id)?;
    match ports.scoped_release(actor, &release_id).await? {
        None => Err(release_not_found().into()),
        Some(scope) if scope != LEGAL_RELEASE_SCOPE_VERSION => {
            Err(legal_release_not_found().into())
        }
        Some(_) => Ok(()),
    }
}

/// Retained review. Returns `{id, version, criterionId, state}`.
pub async fn review_legal_release<P: LegalReleasePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    release_id: &str,
    raw: &Value,
    key: &CommandKey,
    clock: &impl Clock,
) -> Result<Value, LegalReleaseError> {
    require_legal_release(ports, actor, release_id).await?;
    ports
        .review(actor, release_id, raw, key.as_str(), clock.now().get())
        .await
}

/// Retained revoke. Returns `{id, version, state}`.
pub async fn revoke_legal_release<P: LegalReleasePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    release_id: &str,
    raw: &Value,
    key: &CommandKey,
    clock: &impl Clock,
) -> Result<Value, LegalReleaseError> {
    require_legal_release(ports, actor, release_id).await?;
    ports
        .revoke(actor, release_id, raw, key.as_str(), clock.now().get())
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::auxiliary::LegalAuxiliaryActor;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, TimestampMillis, UserId,
    };
    use serde_json::json;

    struct Fake {
        scope: Option<String>,
        calls: Vec<&'static str>,
    }

    impl LegalReleasePorts for Fake {
        fn scoped_release<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
        ) -> LegalReleaseFuture<'a, Option<String>> {
            self.calls.push("scoped_release");
            Box::pin(async move { Ok(self.scope.clone()) })
        }
        fn submit<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            raw: &'a Value,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> LegalReleaseFuture<'a, Value> {
            self.calls.push("submit");
            let raw = raw.clone();
            Box::pin(async move { Ok(json!({"scopeVersion": raw["scopeVersion"]})) })
        }
        fn review<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: &'a str,
            _: &'a Value,
            _: &'a str,
            _: i64,
        ) -> LegalReleaseFuture<'a, Value> {
            self.calls.push("review");
            Box::pin(async move { Ok(json!({"id": id})) })
        }
        fn revoke<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: &'a str,
            _: &'a Value,
            _: &'a str,
            _: i64,
        ) -> LegalReleaseFuture<'a, Value> {
            self.calls.push("revoke");
            Box::pin(async move { Ok(json!({"id": id})) })
        }
    }

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(7)
        }
    }

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".to_owned(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    #[tokio::test]
    async fn review_precheck_refuses_foreign_and_missing_scope_without_writing() {
        let key = CommandKey::new("release-review-1").unwrap();
        let mut foreign = Fake {
            scope: Some("thai-hotel-v1-crm-analytics".to_owned()),
            calls: Vec::new(),
        };
        let denied = review_legal_release(
            &mut foreign,
            &actor(&["legal.manage"]),
            "release-1",
            &json!({}),
            &key,
            &FixedClock,
        )
        .await
        .unwrap_err();
        assert_eq!(foreign.calls, ["scoped_release"]);
        let LegalReleaseError::Business(error) = denied else {
            panic!("business error expected");
        };
        assert_eq!(error.code, "RELEASE_NOT_FOUND");
        assert_eq!(error.message, "Legal release not found.");

        let mut missing = Fake {
            scope: None,
            calls: Vec::new(),
        };
        let denied = revoke_legal_release(
            &mut missing,
            &actor(&["organization.manage"]),
            "release-1",
            &json!({}),
            &key,
            &FixedClock,
        )
        .await
        .unwrap_err();
        assert_eq!(missing.calls, ["scoped_release"]);
        let LegalReleaseError::Business(error) = denied else {
            panic!("business error expected");
        };
        assert_eq!(error.message, "Release not found.");
    }

    #[tokio::test]
    async fn submit_forces_the_legal_scope() {
        let key = CommandKey::new("release-submit-1").unwrap();
        let mut fake = Fake {
            scope: None,
            calls: Vec::new(),
        };
        let result = submit_legal_release(
            &mut fake,
            &actor(&["organization.manage"]),
            &json!({"scopeVersion": "thai-hotel-v1-crm-analytics"}),
            &key,
            "release-1",
            &FixedClock,
        )
        .await
        .unwrap();
        assert_eq!(result["scopeVersion"], "legal-th-operations-v1");
        assert_eq!(fake.calls, ["submit"]);
    }
}
