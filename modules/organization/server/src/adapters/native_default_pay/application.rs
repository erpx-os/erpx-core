//! Owner application handler for the native position pay-default save.

use crate::adapters::native_default_pay::domain::{
    DefaultPayEnvelope, DefaultPayInput, DefaultPayQuery, DefaultPayResult, invalid,
    permission_required, valid_id,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Facts gathered and effects applied by the owner store in one unit.
/// `replay` carries the stored result when the idempotency key already
/// committed this exact request.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveOutcome {
    pub authority: bool,
    pub facts_ok: bool,
    pub guard_ok: bool,
    pub replay: Option<(String, i64)>,
}

pub trait DefaultPayStore: Send + Sync {
    fn save<'a>(
        &'a self,
        query: &'a DefaultPayQuery,
        position_id: &'a str,
        input: &'a DefaultPayInput,
        record_id: &'a str,
        key: &'a str,
    ) -> StoreFuture<'a, SaveOutcome>;
}

fn pay_invalid() -> BusinessError {
    BusinessError::invalid(
        "DEFAULT_PAY_INVALID",
        "Choose an active position and matching monthly pay group.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DEFAULT_CHANGED",
        "Refresh the position default and try again.",
    )
}

/// Validate, run the owner save, then map facts to the retained errors in the
/// retained order: authority, compensation access (in the query), active
/// position plus matching monthly pay group, then the expected-version guard.
/// Parity with `savePay` in the retained application and its
/// `assertDefaultVersion(.., 'position')` message. As there, an exact
/// idempotent replay returns the stored result before the facts and guard
/// are consulted; a different fingerprint under the same key surfaces from
/// the store as `IDEMPOTENCY_CONFLICT`.
pub async fn handle<S: DefaultPayStore + ?Sized>(
    store: &S,
    query: &DefaultPayQuery,
    position_id: &str,
    input: &DefaultPayInput,
    key: &str,
) -> Result<DefaultPayEnvelope, BusinessError> {
    if key.chars().count() < 8
        || key.chars().count() > 180
        || !key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
    {
        return Err(invalid());
    }
    if !valid_id(position_id) {
        return Err(invalid());
    }
    query.validate()?;
    input.validate()?;
    let record_id = format!("position-pay-{key}");
    let outcome = store.save(query, position_id, input, &record_id, key).await?;
    if !outcome.authority {
        return Err(permission_required());
    }
    if let Some((id, version)) = outcome.replay {
        return Ok(DefaultPayEnvelope {
            data: DefaultPayResult { id, version },
        });
    }
    if !outcome.facts_ok {
        return Err(pay_invalid());
    }
    if !outcome.guard_ok {
        return Err(changed());
    }
    Ok(DefaultPayEnvelope {
        data: DefaultPayResult {
            id: record_id,
            version: input.expected_version + 1,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_default_pay::domain::{invalid, pay_access_required};

    struct Stub {
        outcome: Result<SaveOutcome, BusinessError>,
    }

    impl DefaultPayStore for Stub {
        fn save<'a>(
            &'a self,
            _: &'a DefaultPayQuery,
            _: &'a str,
            _: &'a DefaultPayInput,
            _: &'a str,
            _: &'a str,
        ) -> StoreFuture<'a, SaveOutcome> {
            let outcome = self.outcome.clone();
            Box::pin(async move { outcome })
        }
    }

    fn query() -> DefaultPayQuery {
        DefaultPayQuery {
            company: "acme-co".into(),
            user: "user-1".into(),
            assignment: "assignment-1".into(),
            permissions: vec![
                "people.manage".into(),
                "people.compensation.read".into(),
            ],
            scope: "holding".into(),
            branch: None,
            department: None,
        }
    }

    fn input() -> DefaultPayInput {
        DefaultPayInput {
            pay_group_id: "group-1".into(),
            currency: "THB".into(),
            monthly_amount: 5_000_000,
            expected_version: 2,
        }
    }

    fn ok() -> SaveOutcome {
        SaveOutcome {
            authority: true,
            facts_ok: true,
            guard_ok: true,
            replay: None,
        }
    }

    #[tokio::test]
    async fn handler_returns_the_next_version_record() {
        let envelope = handle(&Stub { outcome: Ok(ok()) }, &query(), "pos-1", &input(), "command-key-1")
            .await
            .unwrap();
        assert_eq!(envelope.data.id, "position-pay-command-key-1");
        assert_eq!(envelope.data.version, 3);
    }

    #[tokio::test]
    async fn bad_facts_are_invalid_stale_version_conflicts_and_no_authority_is_forbidden() {
        let bad_facts = SaveOutcome {
            facts_ok: false,
            ..ok()
        };
        assert_eq!(
            handle(&Stub { outcome: Ok(bad_facts) }, &query(), "pos-1", &input(), "command-key-1")
                .await
                .unwrap_err()
                .code,
            "DEFAULT_PAY_INVALID"
        );
        let stale = SaveOutcome {
            guard_ok: false,
            ..ok()
        };
        let error = handle(&Stub { outcome: Ok(stale) }, &query(), "pos-1", &input(), "command-key-1")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "DEFAULT_CHANGED");
        let no_auth = SaveOutcome {
            authority: false,
            ..ok()
        };
        assert_eq!(
            handle(&Stub { outcome: Ok(no_auth) }, &query(), "pos-1", &input(), "command-key-1")
                .await,
            Err(permission_required())
        );
    }

    #[tokio::test]
    async fn malformed_key_position_and_missing_pay_access_fail_before_store() {
        assert_eq!(
            handle(&Stub { outcome: Ok(ok()) }, &query(), "pos-1", &input(), "short").await,
            Err(invalid())
        );
        assert_eq!(
            handle(&Stub { outcome: Ok(ok()) }, &query(), "../bad", &input(), "command-key-1").await,
            Err(invalid())
        );
        let mut no_pay = query();
        no_pay.permissions = vec!["people.manage".into()];
        assert_eq!(
            handle(&Stub { outcome: Ok(ok()) }, &no_pay, "pos-1", &input(), "command-key-1").await,
            Err(pay_access_required())
        );
    }

    #[tokio::test]
    async fn exact_replay_returns_the_stored_result_before_facts_and_guard() {
        let replayed = SaveOutcome {
            facts_ok: false,
            guard_ok: false,
            replay: Some(("position-pay-command-key-1".into(), 5)),
            ..ok()
        };
        let envelope = handle(&Stub { outcome: Ok(replayed) }, &query(), "pos-1", &input(), "command-key-1")
            .await
            .unwrap();
        assert_eq!(envelope.data.id, "position-pay-command-key-1");
        assert_eq!(envelope.data.version, 5);
        let conflict = BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        );
        assert_eq!(
            handle(&Stub { outcome: Err(conflict.clone()) }, &query(), "pos-1", &input(), "command-key-1").await,
            Err(conflict)
        );
    }

    #[tokio::test]
    async fn store_failure_propagates() {
        let error = BusinessError::new(
            FailureKind::Unavailable,
            "DEFAULT_PAY_DOWN",
            "The native default-pay save is unavailable.",
        );
        assert_eq!(
            handle(&Stub { outcome: Err(error.clone()) }, &query(), "pos-1", &input(), "command-key-1").await,
            Err(error)
        );
    }
}
