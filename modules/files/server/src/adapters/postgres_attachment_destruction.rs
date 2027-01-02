//! Files-owned Postgres port for retained legal destruction: the source,
//! link, ledger and sharing reads plus the retirement writes the legal
//! destruction bridge needs, executed on the caller's already-locked
//! transaction. This mirrors the transaction-bound Files primitives the
//! composition worker previously issued inline; sequencing (journal,
//! validate, byte deletion, seal) stays with the legal owner.
//!
//! Byte deletion itself is not this port: it is
//! [`OriginalDestructionStore`](crate::application::canonical_original::OriginalDestructionStore)
//! (`LocalOriginalStore` / `MinioDestructionStore`). This port only reads
//! current Files facts and retires rows after bytes are gone.
use std::future::Future;

use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

use crate::domain::files_wave1b::{
    RD_FILES_LEGAL_CANONICAL_SOURCE, RD_FILES_LEGAL_LINK_CURRENT, RD_FILES_LEGAL_LOCKED_SOURCE,
    RD_FILES_LEGAL_OBJECT_SHARED, RD_FILES_LEGAL_RETAINED_LEDGER, RD_FILES_LEGAL_SOURCE_SHARED,
    RD_FILES_LEGAL_STORED_LEDGER, sql,
};

type Error = PgTransactionError<BusinessError>;

/// Current Files source row for one attachment. Field-for-field mirror of
/// the legal owner's locked/current source facts; composition maps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentDestructionSource {
    pub object_key: String,
    pub checksum: String,
    pub state: String,
    pub legal_hold: bool,
}

/// One retained `attachment_storage_ledger` row, in ledger order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentDestructionLedgerEntry {
    pub id: String,
    pub object_key: String,
    pub bytes: i64,
    pub variant: String,
}

/// Transaction-bound Files destruction port. Every method runs on the
/// caller's serializable unit with owner locks already held; nothing here
/// re-derives legal authority from a key or a stored row.
pub struct RecordRetirement<'a> {
    pub action: &'a str,
    pub event_id: &'a str,
    pub details: &'a str,
    pub now: i64,
}

pub trait PgAttachmentDestructionPort: Send {
    fn locked_source(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
    ) -> impl Future<Output = Result<Option<AttachmentDestructionSource>, Error>> + Send;
    fn link_current(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
        link_id: &str,
    ) -> impl Future<Output = Result<bool, Error>> + Send;
    fn source_shared(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
    ) -> impl Future<Output = Result<bool, Error>> + Send;
    fn retained_ledger(
        &mut self,
        connection: &mut PgConnection,
        source_id: &str,
    ) -> impl Future<Output = Result<Vec<AttachmentDestructionLedgerEntry>, Error>> + Send;
    fn object_shared(
        &mut self,
        connection: &mut PgConnection,
        source_id: &str,
        object_key: &str,
    ) -> impl Future<Output = Result<bool, Error>> + Send;
    fn canonical_source(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
    ) -> impl Future<Output = Result<Option<AttachmentDestructionSource>, Error>> + Send;
    fn stored_ledger(
        &mut self,
        connection: &mut PgConnection,
        source_id: &str,
    ) -> impl Future<Output = Result<Vec<AttachmentDestructionLedgerEntry>, Error>> + Send;
    fn retire_source(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        source_id: &str,
        now: i64,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    fn retire_ledger(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        source_id: &str,
        now: i64,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    fn record_retirement(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        source_id: &str,
        call: RecordRetirement<'_>,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Stateless Postgres adapter over the `RD_FILES_LEGAL_*` owner reads.
/// Composition holds one instance in its legal destruction bridge and
/// delegates the bridge's Files methods to it.
#[derive(Debug, Default, Clone, Copy)]
pub struct PgAttachmentDestruction;

fn unavailable() -> Error {
    // Same code/message the composition worker surfaces today for a
    // missing owner statement, so the port is a drop-in replacement.
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_DESTRUCTION_STORE_UNAVAILABLE",
        "The retained destruction byte store is unavailable.",
    )
    .into()
}

fn statement(kind: &str) -> Result<&'static str, Error> {
    sql(kind).ok_or_else(unavailable)
}

fn source(row: &sqlx::postgres::PgRow) -> Result<AttachmentDestructionSource, Error> {
    Ok(AttachmentDestructionSource {
        object_key: row.try_get("object_key")?,
        checksum: row.try_get("checksum_sha256")?,
        state: row.try_get("source_state")?,
        legal_hold: row.try_get::<i64, _>("legal_hold")? != 0,
    })
}

fn ledger(
    rows: Vec<sqlx::postgres::PgRow>,
) -> Result<Vec<AttachmentDestructionLedgerEntry>, Error> {
    rows.into_iter()
        .map(|row| {
            Ok(AttachmentDestructionLedgerEntry {
                id: row.try_get("id")?,
                object_key: row.try_get("object_key")?,
                bytes: row.try_get("bytes")?,
                variant: row.try_get("variant")?,
            })
        })
        .collect()
}

impl PgAttachmentDestructionPort for PgAttachmentDestruction {
    async fn locked_source(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
    ) -> Result<Option<AttachmentDestructionSource>, Error> {
        let row = sqlx::query(statement(RD_FILES_LEGAL_LOCKED_SOURCE)?)
            .bind(source_id)
            .bind(company_id)
            .bind(item_id)
            .fetch_optional(&mut *connection)
            .await?;
        row.map(|row| source(&row)).transpose()
    }

    async fn link_current(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
        link_id: &str,
    ) -> Result<bool, Error> {
        Ok(sqlx::query(statement(RD_FILES_LEGAL_LINK_CURRENT)?)
            .bind(link_id)
            .bind(source_id)
            .bind(company_id)
            .bind(item_id)
            .fetch_optional(&mut *connection)
            .await?
            .is_some())
    }

    async fn source_shared(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
    ) -> Result<bool, Error> {
        Ok(sqlx::query(statement(RD_FILES_LEGAL_SOURCE_SHARED)?)
            .bind(source_id)
            .bind(item_id)
            .bind(company_id)
            .bind(source_id)
            .bind(item_id)
            .bind(source_id)
            .bind(item_id)
            .bind(source_id)
            .fetch_optional(&mut *connection)
            .await?
            .is_some())
    }

    async fn retained_ledger(
        &mut self,
        connection: &mut PgConnection,
        source_id: &str,
    ) -> Result<Vec<AttachmentDestructionLedgerEntry>, Error> {
        let rows = sqlx::query(statement(RD_FILES_LEGAL_RETAINED_LEDGER)?)
            .bind(source_id)
            .fetch_all(&mut *connection)
            .await?;
        ledger(rows)
    }

    async fn object_shared(
        &mut self,
        connection: &mut PgConnection,
        source_id: &str,
        object_key: &str,
    ) -> Result<bool, Error> {
        Ok(sqlx::query(statement(RD_FILES_LEGAL_OBJECT_SHARED)?)
            .bind(object_key)
            .bind(source_id)
            .fetch_optional(&mut *connection)
            .await?
            .is_some())
    }

    async fn canonical_source(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        item_id: &str,
        source_id: &str,
    ) -> Result<Option<AttachmentDestructionSource>, Error> {
        let row = sqlx::query(statement(RD_FILES_LEGAL_CANONICAL_SOURCE)?)
            .bind(source_id)
            .bind(company_id)
            .bind(item_id)
            .fetch_optional(&mut *connection)
            .await?;
        row.map(|row| source(&row)).transpose()
    }

    async fn stored_ledger(
        &mut self,
        connection: &mut PgConnection,
        source_id: &str,
    ) -> Result<Vec<AttachmentDestructionLedgerEntry>, Error> {
        let rows = sqlx::query(statement(RD_FILES_LEGAL_STORED_LEDGER)?)
            .bind(source_id)
            .fetch_all(&mut *connection)
            .await?;
        ledger(rows)
    }

    async fn retire_source(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        source_id: &str,
        now: i64,
    ) -> Result<(), Error> {
        // Company-scoped and availability-guarded; deliberately not the
        // wave-1b `SR_051` kind (no company predicate there).
        sqlx::query(
            "UPDATE attachments SET source_state='destroyed',destroyed_at=$1 WHERE id=$2 AND company_id=$3 AND source_state='available' AND legal_hold=0",
        )
        .bind(now)
        .bind(source_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn retire_ledger(
        &mut self,
        connection: &mut PgConnection,
        _company_id: &str,
        source_id: &str,
        now: i64,
    ) -> Result<(), Error> {
        // Only `stored` rows retire (a replay after sealing is a no-op);
        // deliberately not the wave-1b `SR_052` kind, which also re-stamps
        // already-destroyed rows. Ledger rows are keyed by attachment, so
        // there is no company predicate.
        sqlx::query(
            "UPDATE attachment_storage_ledger SET state='destroyed',destroyed_at=$1 WHERE attachment_id=$2 AND state='stored'",
        )
        .bind(now)
        .bind(source_id)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn record_retirement(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        source_id: &str,
        call: RecordRetirement<'_>,
    ) -> Result<(), Error> {
        let RecordRetirement {
            action,
            event_id,
            details,
            now,
        } = call;
        // Actor `system:legal` with caller-built action/details and
        // replay-safe conflict handling; deliberately not the wave-1b
        // `SR_053` kind (`system:jobs`, fixed action, no conflict guard).
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,'system:legal',$4,$5::jsonb,$6) ON CONFLICT(id) DO NOTHING",
        )
        .bind(event_id)
        .bind(company_id)
        .bind(source_id)
        .bind(action)
        .bind(details)
        .bind(now)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_read_kind_resolves_to_owner_sql() {
        for kind in [
            RD_FILES_LEGAL_LOCKED_SOURCE,
            RD_FILES_LEGAL_LINK_CURRENT,
            RD_FILES_LEGAL_SOURCE_SHARED,
            RD_FILES_LEGAL_RETAINED_LEDGER,
            RD_FILES_LEGAL_OBJECT_SHARED,
            RD_FILES_LEGAL_CANONICAL_SOURCE,
            RD_FILES_LEGAL_STORED_LEDGER,
        ] {
            assert!(statement(kind).is_ok(), "{kind}");
        }
        assert!(statement("RD_FILES_LEGAL_MISSING").is_err());
    }
}
