//! Cookie recovery uses independently proven native parents, never a stored
//! digest as a bearer or a union of unrelated browser memberships.
use crate::{
    adapters::{
        account_postgres::TxResult,
        account_sessions::{LiveAccount, proven_accounts},
    },
    application::account_ports::DeviceProof,
    domain::account_auth::{
        DeviceAccount, DeviceAccounts, MAXIMUM_SAVED_ACCOUNTS, SecretDigest, SessionRenewalMode,
        stale_device,
    },
};

const BROWSER_KEY_SQL: &str = "SELECT browser_id FROM native_account_device_group_keys WHERE cookie_digest=$1 AND revoked_at IS NULL";
const CREATE_KEY_SQL: &str = "INSERT INTO native_account_device_group_keys(cookie_digest,browser_id,created_at) VALUES($1,$2,$3)";
const ROTATE_KEY_SQL: &str = "UPDATE native_account_device_group_keys SET revoked_at=$2 WHERE browser_id=$1 AND revoked_at IS NULL";
const CURRENT_REVISION_SQL: &str = "SELECT revision FROM account_device_browsers WHERE id=$1";
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;

pub(crate) async fn browser_key(
    connection: &mut PgConnection,
    digest: Option<&SecretDigest>,
) -> Result<Option<SecretDigest>, sqlx::Error> {
    let Some(digest) = digest else {
        return Ok(None);
    };
    let id: Option<String> = sqlx::query_scalar(BROWSER_KEY_SQL)
        .bind(digest.as_str())
        .fetch_optional(connection)
        .await?;
    id.map(|id| {
        SecretDigest::new(id)
            .map_err(|_| sqlx::Error::Protocol("Invalid native browser key binding".into()))
    })
    .transpose()
}

pub(crate) struct RecoverableBrowser {
    pub id: SecretDigest,
    /// The actual proof that selected this group must still be live at ACK.
    pub proof_expires_at: i64,
}

pub(crate) enum BrowserDiscovery {
    None,
    Recoverable(RecoverableBrowser),
    Ambiguous,
}

struct ProvenSummary<'a> {
    browser_id: &'a str,
    selected_active: bool,
    expires_at: i64,
}

fn discover(accounts: &[ProvenSummary<'_>]) -> TxResult<BrowserDiscovery> {
    if let Some(active) = accounts.iter().find(|account| account.selected_active) {
        return Ok(BrowserDiscovery::Recoverable(RecoverableBrowser {
            id: SecretDigest::new(active.browser_id.to_owned())?,
            proof_expires_at: active.expires_at,
        }));
    }
    let groups = accounts
        .iter()
        .map(|account| account.browser_id)
        .collect::<BTreeSet<_>>();
    if groups.len() > 1 {
        return Ok(BrowserDiscovery::Ambiguous);
    }
    let Some(id) = groups.first() else {
        return Ok(BrowserDiscovery::None);
    };
    // Any independently proven live member can recover its one existing group.
    let expiry = accounts
        .iter()
        .map(|account| account.expires_at)
        .max()
        .ok_or_else(stale_device)?;
    Ok(BrowserDiscovery::Recoverable(RecoverableBrowser {
        id: SecretDigest::new((*id).to_owned())?,
        proof_expires_at: expiry,
    }))
}

fn recoverable_or_stale(discovery: BrowserDiscovery) -> TxResult<Option<RecoverableBrowser>> {
    match discovery {
        BrowserDiscovery::None => Ok(None),
        BrowserDiscovery::Recoverable(group) => Ok(Some(group)),
        BrowserDiscovery::Ambiguous => Err(stale_device().into()),
    }
}

fn require_single_revoked(rows: u64) -> TxResult<()> {
    if rows != 1 {
        return Err(stale_device().into());
    }
    Ok(())
}

fn snapshot_accounts(accounts: Vec<LiveAccount>, group: &SecretDigest) -> Vec<DeviceAccount> {
    accounts
        .into_iter()
        .filter(|account| account.browser_id == group.as_str())
        .map(|account| DeviceAccount {
            handle: account.handle,
            name: account.session.user.name,
            email: account.session.user.email,
            image: account.session.user.image,
            current: account.selected,
        })
        .collect()
}

pub(crate) async fn browser_discovery(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
) -> TxResult<BrowserDiscovery> {
    let accounts = proven_accounts(
        connection,
        proof,
        environment,
        now,
        SessionRenewalMode::Renew,
        None,
    )
    .await?;
    let summaries = accounts
        .iter()
        .map(|account| ProvenSummary {
            browser_id: account.browser_id.as_str(),
            selected_active: account.selected
                && proof
                    .active
                    .as_ref()
                    .is_some_and(|digest| digest.as_str() == account.digest),
            expires_at: account.session.expires_at,
        })
        .collect::<Vec<_>>();
    discover(&summaries)
}

pub(crate) async fn recoverable_browser(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
) -> TxResult<Option<RecoverableBrowser>> {
    recoverable_or_stale(browser_discovery(connection, proof, environment, now).await?)
}

pub(crate) async fn create_key(
    connection: &mut PgConnection,
    browser: &SecretDigest,
    cookie: &SecretDigest,
    now: i64,
) -> TxResult<()> {
    sqlx::query(CREATE_KEY_SQL)
        .bind(cookie.as_str())
        .bind(browser.as_str())
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

/// Caller retains the session-first Control writer and must fence every actual
/// old child across Holdings before ACK/commit. Pending key writes are invisible
/// to other readers and roll back on failure; this helper has no independent commit.
pub(crate) async fn rotate_key(
    connection: &mut PgConnection,
    browser: &SecretDigest,
    cookie: &SecretDigest,
    now: i64,
) -> TxResult<()> {
    let previous = sqlx::query(ROTATE_KEY_SQL)
        .bind(browser.as_str())
        .bind(now)
        .execute(&mut *connection)
        .await?
        .rows_affected();
    require_single_revoked(previous)?;
    create_key(connection, browser, cookie, now).await
}

pub(crate) async fn current_revision(
    connection: &mut PgConnection,
    browser: &SecretDigest,
) -> TxResult<i64> {
    let row = sqlx::query(CURRENT_REVISION_SQL)
        .bind(browser.as_str())
        .fetch_optional(connection)
        .await?
        .ok_or_else(stale_device)?;
    Ok(row.try_get("revision")?)
}

/// Discovery can reveal only presented live proofs and their CAS revision. It
/// does not rotate a key, select an account, issue a session or acknowledge work.
pub(crate) async fn recovery_snapshot(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
) -> TxResult<DeviceAccounts> {
    if browser_key(connection, proof.browser.as_ref())
        .await?
        .is_some()
    {
        return Ok(super::account_sessions::device_snapshot(
            connection,
            proof,
            environment,
            now,
            SessionRenewalMode::Renew,
        )
        .await?);
    }
    let Some(group) = recoverable_browser(connection, proof, environment, now).await? else {
        return Ok(DeviceAccounts::empty());
    };
    let revision = current_revision(connection, &group.id).await?;
    let proven = proven_accounts(
        connection,
        proof,
        environment,
        now,
        SessionRenewalMode::Renew,
        None,
    )
    .await?;
    let accounts = snapshot_accounts(proven, &group.id);
    Ok(DeviceAccounts {
        initialized: false,
        revision,
        maximum: MAXIMUM_SAVED_ACCOUNTS,
        accounts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account_auth::{AccountSession, AccountUser};
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_shared_server::public::FailureKind;

    fn group_a() -> String {
        "a".repeat(64)
    }
    fn group_b() -> String {
        "b".repeat(64)
    }
    fn summary<'a>(
        browser_id: &'a str,
        selected_active: bool,
        expires_at: i64,
    ) -> ProvenSummary<'a> {
        ProvenSummary {
            browser_id,
            selected_active,
            expires_at,
        }
    }
    fn assert_stale<T>(result: TxResult<T>) {
        match result {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "DEVICE_ACCOUNTS_CHANGED");
                assert_eq!(
                    error.message,
                    "Your saved accounts changed. Review the current accounts and try again."
                );
            }
            other => panic!(
                "expected DEVICE_ACCOUNTS_CHANGED, got {:?}",
                other.map(|_| "ok")
            ),
        }
    }
    fn recoverable(discovery: BrowserDiscovery) -> RecoverableBrowser {
        match discovery {
            BrowserDiscovery::Recoverable(group) => group,
            _ => panic!("expected Recoverable"),
        }
    }
    fn live(handle: &str, browser_id: String, selected: bool, name: &str) -> LiveAccount {
        LiveAccount {
            session: AccountSession {
                id: format!("session-{handle}"),
                user: AccountUser {
                    id: format!("user-{handle}"),
                    name: name.to_owned(),
                    email: format!("{handle}@example.test"),
                    email_verified: true,
                    image: None,
                },
                authenticated_at: 100,
                expires_at: 200,
            },
            digest: format!("digest-{handle}"),
            handle: handle.to_owned(),
            browser_id,
            selected,
        }
    }

    #[test]
    fn account_group_recovery_key_sql_resolves_only_live_cookie_digest() {
        assert_eq!(
            BROWSER_KEY_SQL,
            "SELECT browser_id FROM native_account_device_group_keys WHERE cookie_digest=$1 AND revoked_at IS NULL"
        );
        assert!(!BROWSER_KEY_SQL.contains("browser_id=$1"));
        assert_eq!(
            CREATE_KEY_SQL,
            "INSERT INTO native_account_device_group_keys(cookie_digest,browser_id,created_at) VALUES($1,$2,$3)"
        );
        assert_eq!(
            ROTATE_KEY_SQL,
            "UPDATE native_account_device_group_keys SET revoked_at=$2 WHERE browser_id=$1 AND revoked_at IS NULL"
        );
        assert_eq!(
            CURRENT_REVISION_SQL,
            "SELECT revision FROM account_device_browsers WHERE id=$1"
        );
    }

    #[test]
    fn account_group_recovery_selected_active_proof_wins_over_other_groups() {
        let a = group_a();
        let b = group_b();
        let found = recoverable(
            discover(&[
                summary(&b, false, 9_999),
                summary(&a, true, 111),
                summary(&b, false, 8_888),
            ])
            .unwrap(),
        );
        assert_eq!(found.id.as_str(), a.as_str());
        assert_eq!(found.proof_expires_at, 111);
    }

    #[test]
    fn account_group_recovery_unselected_proofs_across_groups_are_ambiguous() {
        let a = group_a();
        let b = group_b();
        assert!(matches!(
            discover(&[summary(&a, false, 100), summary(&b, false, 200)]).unwrap(),
            BrowserDiscovery::Ambiguous
        ));
    }

    #[test]
    fn account_group_recovery_single_group_uses_latest_proven_expiry_and_empty_is_none() {
        let a = group_a();
        let found = recoverable(
            discover(&[
                summary(&a, false, 100),
                summary(&a, false, 300),
                summary(&a, false, 200),
            ])
            .unwrap(),
        );
        assert_eq!(found.id.as_str(), a.as_str());
        assert_eq!(found.proof_expires_at, 300);
        assert!(matches!(discover(&[]).unwrap(), BrowserDiscovery::None));
    }

    #[test]
    fn account_group_recovery_ambiguous_maps_to_stale_device_conflict() {
        assert_stale(recoverable_or_stale(BrowserDiscovery::Ambiguous));
        assert!(
            recoverable_or_stale(BrowserDiscovery::None)
                .unwrap()
                .is_none()
        );
        let a = group_a();
        let group = recoverable_or_stale(BrowserDiscovery::Recoverable(RecoverableBrowser {
            id: SecretDigest::new(a.clone()).unwrap(),
            proof_expires_at: 42,
        }))
        .unwrap()
        .unwrap();
        assert_eq!(group.id.as_str(), a.as_str());
        assert_eq!(group.proof_expires_at, 42);
    }

    #[test]
    fn account_group_recovery_rotation_requires_exactly_one_revoked_key() {
        assert!(require_single_revoked(1).is_ok());
        assert_stale(require_single_revoked(0));
        assert_stale(require_single_revoked(2));
    }

    #[test]
    fn account_group_recovery_snapshot_keeps_only_the_recovered_group() {
        let a = SecretDigest::new(group_a()).unwrap();
        let kept = snapshot_accounts(
            vec![
                live("one", group_a(), true, "One"),
                live("two", group_b(), true, "Two"),
                live("three", group_a(), false, "Three"),
            ],
            &a,
        );
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].handle, "one");
        assert_eq!(kept[0].name, "One");
        assert_eq!(kept[0].email, "one@example.test");
        assert!(kept[0].image.is_none());
        assert!(kept[0].current);
        assert_eq!(kept[1].handle, "three");
        assert!(!kept[1].current);
        assert!(snapshot_accounts(Vec::new(), &a).is_empty());
    }
}
