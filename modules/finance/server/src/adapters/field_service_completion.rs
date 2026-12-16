//! Journal status set for the retained Service completion predicate. No Finance grant is minted.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
pub struct CurrentServiceCompletionJournals {
    ids: Vec<String>,
    digest: String,
    posted: bool,
    unit: Unit,
}
impl CurrentServiceCompletionJournals {
    pub async fn require_posted(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.require_current(c).await?;
        require_posted_flag(self.posted)
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_same_unit(&unit(c).await?, &self.unit)?;
        let (digest, posted) = read(c, &self.ids).await?;
        require_same_image(&digest, &self.digest, posted, self.posted)
    }
}
fn require_same_unit(now: &Unit, captured: &Unit) -> Result<(), Error> {
    if now != captured {
        return Err(changed());
    }
    Ok(())
}
fn require_same_image(
    now_digest: &str,
    captured_digest: &str,
    now_posted: bool,
    captured_posted: bool,
) -> Result<(), Error> {
    if now_digest != captured_digest || now_posted != captured_posted {
        return Err(changed());
    }
    Ok(())
}
fn require_posted_flag(posted: bool) -> Result<(), Error> {
    if !posted {
        return Err(BusinessError::new(FailureKind::Conflict,"CONFLICT","The record changed, a reference is unavailable, or this value already exists. Refresh and review again.").into());
    }
    Ok(())
}
pub async fn inspect_service_completion_journals(
    c: &mut PgConnection,
    ids: &[String],
) -> Result<CurrentServiceCompletionJournals, Error> {
    let unit = unit(c).await?;
    let (digest, posted) = read(c, ids).await?;
    Ok(CurrentServiceCompletionJournals {
        ids: ids.to_vec(),
        digest,
        posted,
        unit,
    })
}
/// Retained journal set image: full-row digest ordered by id plus the
/// all-posted flag. The empty set is vacuously posted; caller ids come
/// from `operational_inventory_consumptions.journal_id`, a NOT NULL FK
/// to `finance_journals(id)`, and `status` is NOT NULL, so no row can be
/// missing or status-less inside the sole completion caller.
fn read_sql() -> &'static str {
    "SELECT encode(sha256(convert_to(coalesce(jsonb_agg(to_jsonb(j) ORDER BY j.id),'[]'::jsonb)::text,'UTF8')),'hex') digest,coalesce(bool_and(j.status='posted'),true) posted FROM finance_journals j WHERE j.id=ANY($1)"
}
async fn read(c: &mut PgConnection, ids: &[String]) -> Result<(String, bool), Error> {
    let r = sqlx::query(read_sql()).bind(ids).fetch_one(c).await?;
    Ok((r.try_get("digest")?, r.try_get("posted")?))
}
fn require_serializable(isolation: Option<&str>) -> Result<(), Error> {
    match isolation {
        Some("serializable") => Ok(()),
        _ => Err(invalid()),
    }
}
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    let isolation = if c.is_in_transaction() {
        Some(
            sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *c)
                .await?,
        )
    } else {
        None
    };
    require_serializable(isolation.as_deref())?;
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
fn invalid() -> Error {
    PersistenceError::new("FINANCE_SERVICE_COMPLETION_INVALID").into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SERVICE_SOURCE_CHANGED",
        "The original Service journal set changed.",
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_unit() -> Unit {
        ("db".to_owned(), 1, "xact".to_owned(), "start".to_owned())
    }
    fn persistence_code(error: &Error) -> &'static str {
        match error {
            PgTransactionError::Persistence(error) => error.code,
            other => panic!("expected a persistence refusal, got {other:?}"),
        }
    }
    fn business_error(error: &Error) -> (FailureKind, &'static str, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code, error.message),
            other => panic!("expected a business refusal, got {other:?}"),
        }
    }
    fn changed_error() -> (FailureKind, &'static str, &'static str) {
        (
            FailureKind::Conflict,
            "FIELD_SERVICE_SOURCE_CHANGED",
            "The original Service journal set changed.",
        )
    }

    #[test]
    fn serializable_gate_requires_an_in_transaction_serializable_unit() {
        // Outside a transaction the caller never queries the isolation
        // level, so None refuses exactly like a non-serializable value.
        assert_eq!(
            persistence_code(&require_serializable(None).unwrap_err()),
            "FINANCE_SERVICE_COMPLETION_INVALID"
        );
        for isolation in ["read committed", "repeatable read", "SERIALIZABLE", ""] {
            assert_eq!(
                persistence_code(&require_serializable(Some(isolation)).unwrap_err()),
                "FINANCE_SERVICE_COMPLETION_INVALID",
                "{isolation:?}"
            );
        }
        assert!(require_serializable(Some("serializable")).is_ok());
    }

    #[test]
    fn unchanged_requires_the_same_unit_identity() {
        let unit = sample_unit();
        assert!(require_same_unit(&unit, &unit.clone()).is_ok());
        for drifted in [
            (
                "other-db".to_owned(),
                1,
                "xact".to_owned(),
                "start".to_owned(),
            ),
            ("db".to_owned(), 2, "xact".to_owned(), "start".to_owned()),
            (
                "db".to_owned(),
                1,
                "other-xact".to_owned(),
                "start".to_owned(),
            ),
            (
                "db".to_owned(),
                1,
                "xact".to_owned(),
                "other-start".to_owned(),
            ),
        ] {
            assert_eq!(
                business_error(&require_same_unit(&drifted, &unit).unwrap_err()),
                changed_error()
            );
        }
    }

    #[test]
    fn unchanged_requires_the_same_digest_and_posted_flag() {
        assert!(require_same_image("digest", "digest", true, true).is_ok());
        assert!(require_same_image("digest", "digest", false, false).is_ok());
        for (now_digest, now_posted) in [("other", true), ("digest", false)] {
            assert_eq!(
                business_error(
                    &require_same_image(now_digest, "digest", now_posted, true).unwrap_err()
                ),
                changed_error()
            );
        }
        assert_eq!(
            business_error(&require_same_image("digest", "digest", true, false).unwrap_err()),
            changed_error()
        );
    }

    #[test]
    fn posted_flag_gates_completion_with_the_generic_conflict() {
        assert!(require_posted_flag(true).is_ok());
        assert_eq!(
            business_error(&require_posted_flag(false).unwrap_err()),
            (
                FailureKind::Conflict,
                "CONFLICT",
                "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
            )
        );
    }

    #[test]
    fn read_sql_images_the_full_journal_rows_in_id_order() {
        // Digest covers every column of rows whose id is in the bound set,
        // in id order; posted is the all-rows conjunction and defaults to
        // true only for the empty set. Ids are the consumptions journal
        // FKs, never free-standing input.
        assert_eq!(
            read_sql(),
            "SELECT encode(sha256(convert_to(coalesce(jsonb_agg(to_jsonb(j) ORDER BY j.id),'[]'::jsonb)::text,'UTF8')),'hex') digest,coalesce(bool_and(j.status='posted'),true) posted FROM finance_journals j WHERE j.id=ANY($1)"
        );
    }
}
