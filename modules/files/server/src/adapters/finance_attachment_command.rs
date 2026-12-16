//! Files-owned binding half of the atomic Finance attachment command.
//!
//! Everything here runs on the caller's SERIALIZABLE unit: there is no pool,
//! no commit and no second idempotency key. The Finance version guard is taken
//! before the set/link bind and the version step after it, through the injected
//! caller-connection port. A replayed command reuses the one bound set image.
use crate::application::finance_attachment_command::{
    FINANCE_BINDING_TYPE, FinanceAttachmentCommand,
    BumpVersion, FinanceAttachmentResult, FinanceAttachmentVersionPort, FinanceVersionStep,
    accept_step,
    validate,
};
use crate::domain::files_wave1b::sql;
use crate::domain::finance_attachment_lock;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const MAX_FILE_BYTES: i64 = 10 * 1024 * 1024;

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_BINDING_CHANGED",
        "The Finance attachment set changed. Reload the files and try again.",
    )
    .into()
}

fn missing() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "File set not found.",
    )
    .into()
}

fn scan_pending() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_SCAN_PENDING",
        "Every active file must pass malware scanning before this action.",
    )
    .into()
}

/// Resolve an owner-owned bind statement from the Files allow-list. An unknown
/// kind fails closed instead of preparing a string assembled by the caller.
fn owner_sql(kind: &'static str) -> Result<&'static str, Error> {
    sql(kind).ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "FILES_BINDING_SQL_UNAVAILABLE",
            "The Files binding statement is unavailable.",
        )
        .into()
    })
}

async fn require_serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Map a lock-acquisition failure: SQLSTATE 55P03 (expired `lock_timeout`
/// or a `NOWAIT` refusal) becomes the retryable
/// `PRE_SNAPSHOT_LOCK_CONTENDED` persistence error, so a retrying caller
/// replays the whole unit under a fresh snapshot instead of treating the
/// aborted unit as a permanent failure. Other errors keep their ordinary
/// classification.
fn lock_error(error: sqlx::Error) -> Error {
    if finance_attachment_lock::contended(
        error
            .as_database_error()
            .and_then(|database| database.code())
            .as_deref(),
    ) {
        PersistenceError::pre_snapshot_lock_conflict(error).into()
    } else {
        error.into()
    }
}

/// Guarantee the locking reads below cannot wait indefinitely. The TS bind
/// relies on the session `lock_timeout` (10s); when the caller's session
/// leaves it unbounded, impose the same 10s bound for this transaction
/// only. An already-bounded session (pool default, or a caller-shortened
/// bound) is respected unchanged.
async fn bound_lock_wait(c: &mut PgConnection) -> Result<(), Error> {
    let setting: String = sqlx::query_scalar("SELECT current_setting('lock_timeout')")
        .fetch_one(&mut *c)
        .await?;
    if finance_attachment_lock::unbounded(&setting) {
        sqlx::query("SELECT set_config('lock_timeout',$1,true)")
            .bind(finance_attachment_lock::TIMEOUT)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct PreparedSet {
    set_id: String,
    link_ids: Vec<String>,
    manifest: Vec<Value>,
}

/// Locate the one set addressed by the selected links. A set already bound by
/// another command, or a partially bound selection, is a conflict. A set bound
/// by this exact key is the replay image and skips guard/bind writes.
async fn existing_set(
    c: &mut PgConnection,
    command: &FinanceAttachmentCommand<'_>,
) -> Result<Option<String>, Error> {
    let rows = sqlx::query(
        "SELECT s.id set_id,s.state set_state,s.bound_command_id \
         FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
         WHERE l.id=ANY($1) AND s.company_id=$2",
    )
    .bind(command.link_ids)
    .bind(command.company_id)
    .fetch_all(&mut *c)
    .await?;
    if rows.is_empty() {
        return Ok(None);
    }
    let set_id: String = rows[0].try_get("set_id")?;
    let state: String = rows[0].try_get("set_state")?;
    let bound: Option<String> = rows[0].try_get("bound_command_id")?;
    if rows.iter().any(|row| {
        row.try_get::<String, _>("set_id")
            .map(|id| id != set_id)
            .unwrap_or(true)
    }) {
        return Err(changed());
    }
    if state == "draft" {
        Ok(None)
    } else if state == "bound" && bound.as_deref() == Some(command.command.as_str()) {
        Ok(Some(set_id))
    } else {
        Err(changed())
    }
}

/// Verify the replay image is exactly the set/link bind this key wrote before.
async fn verify_bound(
    c: &mut PgConnection,
    command: &FinanceAttachmentCommand<'_>,
    set_id: &str,
) -> Result<(), Error> {
    let rows = sqlx::query(
        "SELECT l.state,l.binding_type,l.binding_id FROM attachment_links l \
         WHERE l.set_id=$1 AND l.id=ANY($2)",
    )
    .bind(set_id)
    .bind(command.link_ids)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() != command.link_ids.len()
        || rows.iter().any(|row| {
            row.try_get::<String, _>("state")
                .map(|state| state != "bound")
                .unwrap_or(true)
                || row
                    .try_get::<Option<String>, _>("binding_type")
                    .map(|binding| binding.as_deref() != Some(FINANCE_BINDING_TYPE))
                    .unwrap_or(true)
                || row
                    .try_get::<Option<String>, _>("binding_id")
                    .map(|binding| binding.as_deref() != Some(command.target_id))
                    .unwrap_or(true)
        })
    {
        return Err(changed());
    }
    Ok(())
}

/// Lock the Files bundle and read the exact draft set/link image. Any foreign,
/// stale, unscanned or missing row aborts the whole command.
///
/// Locking mirrors the retained TS bind: there is no blanket
/// `LOCK TABLE` (the former `SHARE ROW EXCLUSIVE` table lock blocked on
/// any writer to these tables, e.g. a seeding transaction, until the
/// client aborted). The set/link rows are locked by the `FOR UPDATE OF
/// l,s` read below, and the per-set legacy-writer guard runs once the
/// set identity is known — exactly the TS `legacyWriterGuard("set", id)`
/// row lock + native-target assertion, scoped to this one set. Like TS,
/// the row lock is a plain `FOR UPDATE` (no `NOWAIT`): the wait is
/// bounded by `bound_lock_wait` (the caller's session bound, or the
/// owner's 10s when the session is unbounded), and an expired wait
/// surfaces through `lock_error` as a retryable typed error.
async fn prepare(
    c: &mut PgConnection,
    command: &FinanceAttachmentCommand<'_>,
) -> Result<PreparedSet, Error> {
    bound_lock_wait(c).await?;
    let rows = sqlx::query(
        "SELECT l.id link_id,s.id set_id,s.state set_state,s.target_type,s.target_id,\
         s.expected_target_version,s.component_kind,s.purpose_key,s.max_files,s.required_count \
         FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
         WHERE l.id=ANY($1) AND s.company_id=$2 FOR UPDATE OF l,s",
    )
    .bind(command.link_ids)
    .bind(command.company_id)
    .fetch_all(&mut *c)
    .await
    .map_err(lock_error)?;
    if rows.len() != command.link_ids.len() {
        return Err(missing());
    }
    let set_id: String = rows[0].try_get("set_id")?;
    // Retained per-set legacy writer guard (TS
    // `erpx_files_assert_legacy_writer('set', id)`): re-locks the
    // one set row and fails closed for native-owned targets. Its
    // persistence errors surface through `unit_error` like every
    // other unit failure on this path.
    sqlx::query_scalar::<_, bool>("SELECT erpx_files_assert_legacy_writer('set',$1)")
        .bind(&set_id)
        .fetch_one(&mut *c)
        .await
        .map_err(lock_error)?;
    let mut selected = Vec::with_capacity(rows.len());
    for row in &rows {
        let link_id: String = row.try_get("link_id")?;
        if !command.link_ids.iter().any(|id| id == &link_id)
            || row.try_get::<String, _>("set_id")?.as_str() != set_id
            || row.try_get::<String, _>("set_state")? != "draft"
            || row.try_get::<String, _>("target_type")? != command.target_type
            || row.try_get::<String, _>("target_id")? != command.target_id
            || row.try_get::<i64, _>("expected_target_version")? != command.expected_version
            || row.try_get::<String, _>("component_kind")? != "record"
            || row.try_get::<String, _>("purpose_key")?.is_empty()
            || (rows.len() as i64) > row.try_get::<i64, _>("max_files")?
            || (rows.len() as i64) < row.try_get::<i64, _>("required_count")?
        {
            return Err(changed());
        }
        selected.push(link_id);
    }
    if selected
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != selected.len()
    {
        return Err(changed());
    }

    let links = sqlx::query(
        "SELECT l.id link_id,l.state link_state,l.attachment_id,a.company_id,\
         a.checksum_sha256,a.media_type,a.bytes,a.source_state,a.scanned_at,\
         a.revoked_at,a.destroyed_at \
         FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
         LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id \
         WHERE l.id=ANY($1) AND s.company_id=$2",
    )
    .bind(command.link_ids)
    .bind(command.company_id)
    .fetch_all(&mut *c)
    .await?;
    if links.len() != command.link_ids.len() {
        return Err(missing());
    }
    let mut manifest = Vec::with_capacity(links.len());
    for row in &links {
        let link_id: String = row.try_get("link_id")?;
        let attachment_id: Option<String> = row.try_get("attachment_id")?;
        let source_id = attachment_id.ok_or_else(scan_pending)?;
        let source_state: Option<String> = row.try_get("source_state")?;
        let scanned_at: Option<i64> = row.try_get("scanned_at")?;
        let revoked_at: Option<i64> = row.try_get("revoked_at")?;
        let destroyed_at: Option<i64> = row.try_get("destroyed_at")?;
        let company: Option<String> = row.try_get("company_id")?;
        let checksum: Option<String> = row.try_get("checksum_sha256")?;
        let media_type: Option<String> = row.try_get("media_type")?;
        let bytes: Option<i64> = row.try_get("bytes")?;
        if row.try_get::<String, _>("link_state")? != "draft"
            || source_state.as_deref() != Some("available")
            || scanned_at.is_none()
            || revoked_at.is_some()
            || destroyed_at.is_some()
            || company.as_deref() != Some(command.company_id)
            || checksum
                .as_deref()
                .map(|value| {
                    value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
                .unwrap_or(true)
            || media_type.as_deref().map(str::is_empty).unwrap_or(true)
            || bytes
                .map(|value| !(1..=MAX_FILE_BYTES).contains(&value))
                .unwrap_or(true)
        {
            return Err(scan_pending());
        }
        manifest.push(json!({
            "linkId": link_id,
            "sourceId": source_id,
            "checksumSha256": checksum,
            "mediaType": media_type,
            "bytes": bytes,
        }));
    }
    Ok(PreparedSet {
        set_id,
        link_ids: selected,
        manifest,
    })
}

/// Bind the exact draft links and set, write one `set.bound` event under the
/// single command key, then read the bound image back before the version bump.
async fn bind(
    c: &mut PgConnection,
    command: &FinanceAttachmentCommand<'_>,
    prepared: &PreparedSet,
) -> Result<(), Error> {
    for link in &prepared.link_ids {
        let updated = sqlx::query(AssertSqlSafe(owner_sql("SR_058")?))
            .bind(command.now)
            .bind(FINANCE_BINDING_TYPE)
            .bind(command.target_id)
            .bind(link)
            .bind(command.company_id)
            .execute(&mut *c)
            .await?
            .rows_affected();
        if updated != 1 {
            return Err(changed());
        }
    }
    let updated = sqlx::query(AssertSqlSafe(owner_sql("SR_020")?))
        .bind(command.now)
        .bind(command.command.as_str())
        .bind(command.now)
        .bind(&prepared.set_id)
        .bind(command.company_id)
        .execute(&mut *c)
        .await?
        .rows_affected();
    if updated != 1 {
        return Err(changed());
    }
    let details = json!({
        "bindingType": FINANCE_BINDING_TYPE,
        "bindingId": command.target_id,
        "targetType": command.target_type,
        "expectedTargetVersion": command.expected_version,
        "manifest": prepared.manifest,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) \
         VALUES($1,$2,$3,$4,'set.bound',$5,$6) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!(
        "finance-attachment-bind-{}-{}",
        command.command.as_str(),
        prepared.set_id
    ))
    .bind(command.company_id)
    .bind(&prepared.set_id)
    .bind(&command.actor.user_id)
    .bind(details)
    .bind(command.now)
    .execute(&mut *c)
    .await?;
    let bound: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attachment_sets WHERE id=$1 AND company_id=$2 \
         AND state='bound' AND bound_command_id=$3 AND bound_at=$4",
    )
    .bind(&prepared.set_id)
    .bind(command.company_id)
    .bind(command.command.as_str())
    .bind(command.now)
    .fetch_one(&mut *c)
    .await?;
    if bound != 1 {
        return Err(changed());
    }
    verify_bound(c, command, &prepared.set_id).await
}

fn result(
    command: &FinanceAttachmentCommand<'_>,
    set_id: String,
    step: &FinanceVersionStep,
    replay: bool,
) -> FinanceAttachmentResult {
    FinanceAttachmentResult {
        set_id,
        link_ids: command.link_ids.to_vec(),
        target_type: step.target_type.clone(),
        target_id: step.target_id.clone(),
        version: step.version,
        changed: step.changed,
        replay,
        command_id: command.command.as_str().to_owned(),
    }
}

/// Execute one whole-command Finance attachment binding on the caller unit.
/// The mutating order is Finance guard -> Files set/link bind -> Finance step;
/// an exact replay of an already-bound key skips guard and bind writes and only
/// re-reads the saved step through the same port call.
pub async fn bind_finance_attachment<P: FinanceAttachmentVersionPort>(
    c: &mut PgConnection,
    finance: &P,
    command: &FinanceAttachmentCommand<'_>,
) -> Result<FinanceAttachmentResult, Error> {
    validate(command)?;
    require_serializable(c).await?;
    if let Some(set_id) = existing_set(c, command).await? {
        verify_bound(c, command, &set_id).await?;
        let step = finance
            .bump_version(
                &mut *c,
                command.actor,
                command.command,
                BumpVersion {
                    target_type: command.target_type,
                    target_id: command.target_id,
                    expected_version: command.expected_version,
                    now: command.now,
                },
            )
            .await?;
        accept_step(&step, command)?;
        return Ok(result(command, set_id, &step, true));
    }

    let prepared = prepare(c, command).await?;
    finance
        .assert_version(
            &mut *c,
            command.actor,
            command.target_type,
            command.target_id,
            command.expected_version,
        )
        .await?;
    bind(c, command, &prepared).await?;
    let step = finance
        .bump_version(
            &mut *c,
            command.actor,
            command.command,
            BumpVersion {
                target_type: command.target_type,
                target_id: command.target_id,
                expected_version: command.expected_version,
                now: command.now,
            },
        )
        .await?;
    accept_step(&step, command)?;
    Ok(result(command, prepared.set_id, &step, false))
}

/// Execute one whole-command Finance attachment binding on the caller's unit.
/// This is the exact entrypoint the mounted composition route invokes: the
/// serializable unit is opened once by the caller and the guard/bind/step all
/// run through the injected Finance port on that connection. No receipt is
/// written here; the Finance version step writes the one receipt under the
/// caller's command key inside this same unit.
pub async fn execute_on_unit<P: FinanceAttachmentVersionPort>(
    c: &mut PgConnection,
    finance: &P,
    command: &FinanceAttachmentCommand<'_>,
) -> Result<FinanceAttachmentResult, BusinessError> {
    bind_finance_attachment(c, finance, command)
        .await
        .map_err(unit_error)
}

/// Map a unit error at the composition boundary without exposing SQL.
pub fn unit_error(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error) => {
            eprintln!("FINANCE_ATTACHMENT_BINDING_UNIT_ERROR {error:?}");
            BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_ATTACHMENT_BINDING_UNAVAILABLE",
                "The native Finance attachment binding unit is unavailable.",
            )
        }
    }
}
