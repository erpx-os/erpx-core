//! Native Directory operation drain worker.
//!
//! One bounded cycle for every Holding write database in the reviewed jobs
//! manifest that owns Directory work for the requested Company. The native
//! owner takes the connection advisory lock, rechecks current authority and
//! connector state, performs the installed-connector effect and verifies the
//! readback. The TypeScript job process only spawns this worker.
use erpx_identity_access_server::public::account_security::MFA_FRESH_MS;
use erpx_identity_access_server::public::directory_operation::{
    DirectoryDirectFreshness, DirectoryOperationFuture, drain_operations,
};
use erpx_identity_access_server::public::position_gpo::{PgPositionGpoDirectory, ReqwestConnector};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PoolLimits, connect_pool,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct DatabaseManifest {
    version: u8,
    databases: BTreeMap<String, String>,
    slots: Vec<DatabaseManifestSlot>,
}

#[derive(Deserialize)]
struct DatabaseManifestSlot {
    id: String,
    write: String,
}

struct ControlFreshness {
    control: Option<DatabasePool>,
}

impl DirectoryDirectFreshness for ControlFreshness {
    fn fresh<'a>(
        &'a self,
        user_id: &'a str,
        session_id: &'a str,
        now: i64,
    ) -> DirectoryOperationFuture<'a, bool> {
        Box::pin(async move {
            let current = fresh_now(now);
            let Some(control) = &self.control else {
                return Err(unavailable());
            };
            let mut connection = control.raw().acquire().await.map_err(|_| unavailable())?;
            let fresh: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM iam_mfa_sessions f \
                 JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled=true \
                 JOIN session s ON s.id=f.session_id AND s.\"userId\"=f.user_id \
                 WHERE f.user_id=$1 AND f.session_id=$2 AND f.verified_at>$3 \
                 AND s.\"expiresAt\"::timestamptz>to_timestamp($4::double precision/1000.0))",
            )
            .bind(user_id)
            .bind(session_id)
            .bind(current - MFA_FRESH_MS)
            .bind(current as f64)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            Ok(fresh)
        })
    }
}

fn note(first: &mut Option<&'static str>, error: &'static str) {
    if first.is_none() {
        *first = Some(error);
    }
}

fn unavailable() -> erpx_platform_shared_server::public::BusinessError {
    erpx_platform_shared_server::public::BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "DIRECTORY_UNAVAILABLE",
        "The approved directory endpoint is unavailable.",
    )
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn fresh_now(_passed: i64) -> i64 {
    now()
}

async fn open(url: &str) -> Result<DatabasePool, &'static str> {
    let config =
        DatabaseConfig::from_url(url).map_err(|_| "DIRECTORY_OPERATION_DATABASE_INVALID")?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "DIRECTORY_OPERATION_DATABASE_UNAVAILABLE")
}

/// CLI entry: `directory-operation-worker --once --database-manifest <path>
/// --company <id>`. The manifest is the reviewed jobs-role manifest already
/// used by the TypeScript job process.
pub async fn run_once_file(path: &Path, company: &str) -> Result<String, &'static str> {
    let document =
        std::fs::read_to_string(path).map_err(|_| "DIRECTORY_OPERATION_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "DIRECTORY_OPERATION_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("DIRECTORY_OPERATION_MANIFEST_VERSION");
    }
    let profile = std::env::var("ERPX_IAM_SECRET_PROFILES")
        .map(std::path::PathBuf::from)
        .map_err(|_| "DIRECTORY_OPERATION_PROFILE_REQUIRED")?;
    let control_url = control_url(&manifest);
    let mut truncated = false;
    let control = match control_url {
        Some(url) => match open(url).await {
            Ok(pool) => Some(pool),
            Err(_) => {
                truncated = true;
                None
            }
        },
        None => None,
    };
    let freshness = ControlFreshness {
        control: control.clone(),
    };
    let writes: Vec<&str> = manifest
        .slots
        .iter()
        .map(|slot| slot.write.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let started = Instant::now();
    let mut applied = Vec::new();
    let mut skipped = Vec::new();
    let mut first: Option<&'static str> = None;
    for (index, write) in writes.iter().enumerate() {
        let pending = || writes[index..].iter().map(|pending| (*pending).to_owned());
        let Some(global_left) = remaining(started.elapsed(), MAX_ELAPSED) else {
            truncated = true;
            skipped.extend(pending());
            break;
        };
        let Some(slice) = slice_for(global_left, writes.len() - index) else {
            truncated = true;
            skipped.extend(pending());
            break;
        };
        let Some(url) = manifest.databases.get(*write) else {
            note(&mut first, "DIRECTORY_OPERATION_DATABASE_NOT_CONFIGURED");
            continue;
        };
        let db_started = Instant::now();
        let pool = match tokio::time::timeout(slice, open(url)).await {
            Ok(Ok(pool)) => pool,
            Ok(Err(_)) | Err(_) => {
                truncated = true;
                skipped.push((*write).to_owned());
                continue;
            }
        };
        let outcome = drain_company(&pool, &profile, &freshness, company, db_started, slice).await;
        pool.close().await;
        if !within_deadline(db_started.elapsed(), slice) {
            truncated = true;
        }
        match outcome {
            Ok(Some(completed)) => applied.push(((*write).to_owned(), completed)),
            Ok(None) => {}
            Err(error) => note(&mut first, error),
        }
    }
    if let Some(control) = control {
        control.close().await;
    }
    if let Some(error) = first {
        return Err(error);
    }
    Ok(serde_json::json!({
        "truncated": truncated,
        "skippedDatabases": skipped,
        "companies": if applied.is_empty() {
            Vec::<serde_json::Value>::new()
        } else {
            vec![serde_json::json!({
                "companyId": company,
                "databases": applied.iter().map(|(database, _)| database).collect::<Vec<_>>(),
                "completed": applied.iter().map(|(_, completed)| *completed).sum::<usize>(),
            })]
        }
    })
    .to_string())
}

fn control_url(manifest: &DatabaseManifest) -> Option<&str> {
    manifest
        .slots
        .iter()
        .find(|slot| slot.id.eq_ignore_ascii_case("CONTROL_DB"))
        .and_then(|slot| manifest.databases.get(&slot.write))
        .or_else(|| manifest.databases.get("CONTROL_DB"))
        .or_else(|| {
            manifest
                .databases
                .iter()
                .find(|(id, _)| id.to_ascii_lowercase().contains("control"))
                .map(|(_, url)| url)
        })
        .map(String::as_str)
}

const MAX_CYCLES: usize = 25;
const MAX_EMPTY: usize = 2;
const MAX_ELAPSED: Duration = Duration::from_secs(100);
const BATCH: i64 = 25;
const FALLBACK_CHUNK: i64 = 2;

fn cycle_continues(attempts: usize, empty: usize) -> bool {
    attempts < MAX_CYCLES && empty < MAX_EMPTY
}

fn within_deadline(elapsed: Duration, budget: Duration) -> bool {
    elapsed < budget
}

fn remaining(elapsed: Duration, budget: Duration) -> Option<Duration> {
    budget
        .checked_sub(elapsed)
        .filter(|left| !left.is_zero())
}

fn slice_for(left: Duration, count: usize) -> Option<Duration> {
    if count == 0 {
        return None;
    }
    let slice = left / u32::try_from(count).unwrap_or(u32::MAX);
    (!slice.is_zero()).then_some(slice)
}

fn fallback_more(done: usize, last: usize) -> bool {
    continues(last) && done < BATCH as usize
}

fn fallback_chunk(done: usize) -> i64 {
    let left = (BATCH as usize).saturating_sub(done);
    i64::try_from(left.min(FALLBACK_CHUNK as usize)).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Progress,
    Empty,
    Blocked,
}

fn continues(one: usize) -> bool {
    one > 0
}

fn needs_fallback(done: usize, batched: bool) -> bool {
    done == 0 && batched
}

fn classify(completed: usize, batched: bool, due_remains: bool) -> Step {
    if completed > 0 {
        Step::Progress
    } else if batched || !due_remains {
        Step::Empty
    } else {
        Step::Blocked
    }
}

async fn drain_company(
    pool: &DatabasePool,
    profile: &Path,
    freshness: &ControlFreshness,
    company: &str,
    started: Instant,
    budget: Duration,
) -> Result<Option<usize>, &'static str> {
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| "DIRECTORY_OPERATION_DATABASE_UNAVAILABLE")?;
    let Some(left) = remaining(started.elapsed(), budget) else {
        return Ok(Some(0));
    };
    let relevant: Option<i32> = match tokio::time::timeout(
        left,
        sqlx::query_scalar("SELECT 1 FROM people_directory_operations WHERE company_id=$1 LIMIT 1")
            .bind(company)
            .fetch_optional(&mut *connection),
    )
    .await
    {
        Ok(result) => result.map_err(|_| "DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE")?,
        Err(_) => return Ok(Some(0)),
    };
    if relevant.is_none() {
        return Ok(None);
    }
    let connector = PgPositionGpoDirectory::new(profile, ReqwestConnector);
    let mut completed_total = 0usize;
    let mut attempts = 0usize;
    let mut empty = 0usize;
    let mut blocked = false;
    while cycle_continues(attempts, empty) && within_deadline(started.elapsed(), budget) {
        attempts += 1;
        let batched = blocked;
        let limit = if batched { BATCH } else { 1 };
        sqlx::query("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *connection)
            .await
            .map_err(|_| "DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE")?;
        let Some(left) = remaining(started.elapsed(), budget) else {
            let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
            break;
        };
        let sequence = async {
            let mut done = 0usize;
            for _ in 0..limit {
                let one = drain_operations(
                    &mut connection,
                    &connector,
                    freshness,
                    Some(company),
                    now(),
                    1,
                )
                .await?;
                done += one;
                if !continues(one) {
                    break;
                }
            }
            if needs_fallback(done, batched) {
                for _ in 0..BATCH {
                    let chunk = fallback_chunk(done);
                    if chunk == 0 {
                        break;
                    }
                    let one = drain_operations(
                        &mut connection,
                        &connector,
                        freshness,
                        Some(company),
                        now(),
                        chunk,
                    )
                    .await?;
                    done += one;
                    if !fallback_more(done, one) {
                        break;
                    }
                }
            }
            Ok::<usize, erpx_platform_runtime_server::public::postgres::PgTransactionError<
                erpx_platform_shared_server::public::BusinessError,
            >>(done)
        };
        let timed = tokio::time::timeout(left, sequence).await;
        let completed = match timed {
            Ok(Ok(completed)) => completed,
            Ok(Err(error)) => {
                let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                return Err(match error {
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
                        error.code
                    }
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                        "DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE"
                    }
                });
            }
            Err(_) => {
                let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                return Ok(Some(completed_total));
            }
        };
        sqlx::query("COMMIT")
            .execute(&mut *connection)
            .await
            .map_err(|_| "DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE")?;
        completed_total += completed;
        let step = if completed == 0 && !batched {
            classify(completed, batched, due_remains(&mut *connection, company).await?)
        } else {
            classify(completed, batched, false)
        };
        match step {
            Step::Progress => {
                empty = 0;
                blocked = false;
            }
            Step::Empty => {
                empty += 1;
                blocked = false;
            }
            Step::Blocked => {
                blocked = true;
            }
        }
    }
    Ok(Some(completed_total))
}

async fn due_remains(
    connection: &mut sqlx::PgConnection,
    company: &str,
) -> Result<bool, &'static str> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM people_directory_operations o \
         LEFT JOIN iam_reviews r ON r.id=o.review_id \
         WHERE ((o.status IN ('queued','retry','running') AND o.next_attempt_at<=$1) \
         OR (o.status='pending_review' AND r.status='approved')) \
         AND o.company_id=$2)",
    )
    .bind(now())
    .bind(company)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| "DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(entries: &[(&str, &str)], slots: Vec<DatabaseManifestSlot>) -> DatabaseManifest {
        DatabaseManifest {
            version: 1,
            databases: entries
                .iter()
                .map(|(id, url)| ((*id).to_owned(), (*url).to_owned()))
                .collect(),
            slots,
        }
    }

    #[test]
    fn control_prefers_exact_binding() {
        let found = manifest(
            &[
                ("0control", "postgres://other"),
                ("CONTROL_READ_DB", "postgres://read"),
                ("CONTROL_DB", "postgres://control"),
            ],
            vec![],
        );
        assert_eq!(control_url(&found), Some("postgres://control"));
    }

    #[test]
    fn control_uses_slot_write() {
        let found = manifest(
            &[("CONTROL_DB", "postgres://control")],
            vec![DatabaseManifestSlot {
                id: "control_db".to_owned(),
                write: "CONTROL_DB".to_owned(),
            }],
        );
        assert_eq!(control_url(&found), Some("postgres://control"));
    }

    #[test]
    fn cycle_bounds() {
        assert!(cycle_continues(0, 0));
        assert!(cycle_continues(MAX_CYCLES - 1, MAX_EMPTY - 1));
        assert!(!cycle_continues(MAX_CYCLES, 0));
        assert!(!cycle_continues(0, MAX_EMPTY));
    }

    #[test]
    fn deadline_bounds() {
        assert!(within_deadline(Duration::ZERO, MAX_ELAPSED));
        assert!(within_deadline(
            MAX_ELAPSED - Duration::from_millis(1),
            MAX_ELAPSED
        ));
        assert!(!within_deadline(MAX_ELAPSED, MAX_ELAPSED));
        assert!(!within_deadline(
            MAX_ELAPSED + Duration::from_secs(1),
            MAX_ELAPSED
        ));
        assert!(within_deadline(
            Duration::from_secs(4),
            Duration::from_secs(5)
        ));
        assert!(!within_deadline(
            Duration::from_secs(5),
            Duration::from_secs(5)
        ));
    }

    #[test]
    fn remaining_bounds() {
        assert_eq!(remaining(Duration::ZERO, MAX_ELAPSED), Some(MAX_ELAPSED));
        assert_eq!(
            remaining(MAX_ELAPSED - Duration::from_millis(1), MAX_ELAPSED),
            Some(Duration::from_millis(1))
        );
        assert_eq!(remaining(MAX_ELAPSED, MAX_ELAPSED), None);
        assert_eq!(
            remaining(MAX_ELAPSED + Duration::from_secs(1), MAX_ELAPSED),
            None
        );
        assert_eq!(
            remaining(Duration::from_secs(9), Duration::from_secs(10)),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            remaining(Duration::from_secs(11), Duration::from_secs(10)),
            None
        );
    }

    #[test]
    fn slice_shares_budget_with_later_databases() {
        assert_eq!(
            slice_for(MAX_ELAPSED, 4),
            Some(Duration::from_secs(25))
        );
        assert_eq!(slice_for(MAX_ELAPSED, 1), Some(MAX_ELAPSED));
        assert_eq!(slice_for(Duration::ZERO, 4), None);
        assert_eq!(slice_for(MAX_ELAPSED, 0), None);
        assert_eq!(slice_for(Duration::from_nanos(2), 4), None);
        let left = remaining(Duration::from_secs(25), MAX_ELAPSED).unwrap();
        assert_eq!(slice_for(left, 3), Some(Duration::from_secs(25)));
    }

    #[test]
    fn blocked_head_escalates_then_empties() {
        assert_eq!(classify(1, false, true), Step::Progress);
        assert_eq!(classify(0, false, false), Step::Empty);
        assert_eq!(classify(0, false, true), Step::Blocked);
        assert_eq!(classify(0, true, true), Step::Empty);
        assert_eq!(classify(3, true, true), Step::Progress);
    }

    #[test]
    fn fresh_now_reanchors_stale_passed_time() {
        let stale = 1;
        let anchored = fresh_now(stale);
        assert!(anchored > stale);
        assert!((now() - anchored).abs() < 60_000);
    }

    #[test]
    fn fallback_only_when_batched_zero() {
        assert!(needs_fallback(0, true));
        assert!(!needs_fallback(1, true));
        assert!(!needs_fallback(0, false));
        assert!(continues(1));
        assert!(!continues(0));
        assert!(FALLBACK_CHUNK >= 2 && FALLBACK_CHUNK < BATCH);
        assert!(fallback_more(1, 1));
        assert!(!fallback_more(0, 0));
        assert!(!fallback_more(BATCH as usize, 1));
        assert!(!fallback_more(BATCH as usize + 1, 2));
    }

    #[test]
    fn fallback_chunk_clamps_to_batch() {
        assert_eq!(fallback_chunk(0), FALLBACK_CHUNK);
        assert_eq!(fallback_chunk(1), FALLBACK_CHUNK);
        assert_eq!(fallback_chunk(BATCH as usize - 1), 1);
        assert_eq!(fallback_chunk(BATCH as usize), 0);
        assert_eq!(fallback_chunk(BATCH as usize + 1), 0);
    }

    #[test]
    fn first_error_survives_later_failures() {
        let mut first: Option<&'static str> = None;
        note(&mut first, "DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE");
        note(&mut first, "DIRECTORY_OPERATION_DATABASE_NOT_CONFIGURED");
        assert_eq!(
            first,
            Some("DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE")
        );
    }

    #[test]
    fn unavailable_is_retryable() {
        let error = unavailable();
        assert_eq!(error.code, "DIRECTORY_UNAVAILABLE");
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::Unavailable
        );
    }
}
