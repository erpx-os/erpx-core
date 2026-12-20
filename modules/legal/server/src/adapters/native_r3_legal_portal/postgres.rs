//! Real sqlx execution for the native Legal portal list read.
//!
//! The statements are fixed apart from the purchase slot: the predicate is
//! the open `TRUE` fragment or a port-resolved enforced composition
//! validated by `domain::valid_predicate`, the binds are the verified
//! actor's lowercased email and user id, and the expiry clock is the same
//! PostgreSQL expression the retired read used. The enforced fragment is
//! bind-free, so bind numbering is identical on both branches.

use std::{collections::BTreeMap, sync::Arc};

use erpx_files_server::public::attachment_features::{
    ATTACHMENT_RESERVATION_MS, attachment_uploads_frozen, attachments_v2_read_only,
};
use erpx_files_server::public::canonical_original::ORIGINAL_LIMIT;
use erpx_identity_access_server::public::private_session_preferences::{
    SessionPreferenceActor, assert_session_preference_authority,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sqlx::{AssertSqlSafe, PgConnection, Row};

use sha2::{Digest, Sha256};

use super::application::{
    PortalActor, PortalByteStore, PortalCommandInput, PortalCommandStore, PortalDetailAudit,
    PortalDetailSource, PortalDownloadAudit, PortalDownloadDeniedFacts, PortalDownloadSource,
    PortalFileBytes, PortalFileBytesWire, PortalFileReadFacts, PortalFuture, PortalIdentifiers,
    PortalPreferences, PortalReceipt, PortalRecoveryReceipt, PortalRecoveryStageFacts,
    PortalSaveInput, PortalScanNow, PortalScanReadiness, PortalScanState, PortalSnapshotInput,
    PortalSnapshotSource, PortalSource, PortalStageByteStore, PortalStageInput,
    PortalStagePutOutcome, PortalUploadInput, PortalUploadRecoverySource, PortalUploadStage,
    PortalUploadStore, PortalViewFacts, StagedPortalAttachment, normalize_billing,
};
use super::domain::{
    PortalDocumentWire, PortalEnforcementMode, PortalPurchaseWire,
    PortalRecoveryStageWire, PortalShareFactsWire, PortalShareFullWire, PortalShareWire,
    PortalSnapshotDetailWire, PortalSnapshotUnitWire, QuickAccessPreferenceWire, valid_predicate,
    valid_upload_media,
};

pub const SHARES_SQL: &str = concat!(
    "SELECT s.id,s.document_id,s.expires_at,s.user_id,d.name,d.version,d.checksum ",
    "FROM legal_shares s JOIN legal_items i ON i.id=s.item_id ",
    "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "WHERE TRUE AND lower(s.email)=$1 AND (s.user_id IS NULL OR s.user_id=$2) ",
    "AND s.revoked_at IS NULL ",
    "AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint ",
    "ORDER BY s.created_at DESC LIMIT 100"
);

/// Pg-backed share reader, dispatched per Holding.
///
/// `legal_shares` lives in each Holding's own database (the retired
/// TypeScript read `holdingResources(binding.id)`), so composition supplies
/// one pool per Holding binding id (`PortalVerified.context_key`) and the
/// read never falls back to another Holding's pool.
pub struct PgPortalSource {
    pools: BTreeMap<String, DatabasePool>,
}

impl PgPortalSource {
    /// Build the per-Holding dispatch table. Empty keys, an empty table and
    /// duplicate Holding ids are configuration errors, rejected before any
    /// route can serve a read on the wrong database.
    pub fn for_holdings(entries: Vec<(String, DatabasePool)>) -> Result<Self, BusinessError> {
        let mut pools = BTreeMap::new();
        for (holding_id, pool) in entries {
            if holding_id.is_empty() || pools.insert(holding_id, pool).is_some() {
                return Err(BusinessError::invalid(
                    "LEGAL_PORTAL_CONFIG_INVALID",
                    "Use exact distinct per-Holding portal pools.",
                ));
            }
        }
        if pools.is_empty() {
            return Err(BusinessError::invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct per-Holding portal pools.",
            ));
        }
        Ok(Self { pools })
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_READ_UNAVAILABLE",
        "The shared Legal collection could not be read.",
    )
}

fn corrupt() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_CORRUPT_RECORD",
        "The shared Legal record is corrupt.",
    )
}

/// Splice a validated purchase predicate into the fixed `WHERE TRUE AND`
/// slot of one share statement. The open predicate returns the statement
/// byte-for-byte; anything `valid_predicate` rejects never reaches SQL.
fn purchase_sql(template: &str, predicate: &str) -> Result<String, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    Ok(template.replacen("WHERE TRUE AND", &format!("WHERE {predicate} AND"), 1))
}

/// The share-list statement under `predicate` (open or enforced).
pub fn shares_sql(predicate: &str) -> Result<String, BusinessError> {
    purchase_sql(SHARES_SQL, predicate)
}

/// The detail share statement under `predicate` (open or enforced).
pub fn share_detail_sql(predicate: &str) -> Result<String, BusinessError> {
    purchase_sql(SHARE_DETAIL_SQL, predicate)
}

/// The full share statement under `predicate` (open or enforced).
pub fn share_full_sql(predicate: &str) -> Result<String, BusinessError> {
    purchase_sql(SHARE_FULL_SQL, predicate)
}

impl PortalSource for PgPortalSource {
    fn shares<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        predicate: &'a str,
    ) -> PortalFuture<'a, Vec<PortalShareWire>> {
        let pool = self.pools.get(context_key).cloned();
        let email = actor.email.clone();
        let user_id = actor.user_id.clone();
        let sql = shares_sql(predicate);
        Box::pin(async move {
            // Fail closed when the verified Holding has no registered pool:
            // reading another Holding's `legal_shares` would leak its shares.
            let Some(pool) = pool else {
                return Err(unavailable());
            };
            let sql = sql?;
            let rows = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(email)
                .bind(user_id)
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.into_iter()
                .map(|r| {
                    Ok(PortalShareWire {
                        id: r.try_get("id").map_err(|_| corrupt())?,
                        document_id: r.try_get("document_id").map_err(|_| corrupt())?,
                        expires_at: r.try_get("expires_at").map_err(|_| corrupt())?,
                        user_id: r.try_get("user_id").map_err(|_| corrupt())?,
                        name: r.try_get("name").map_err(|_| corrupt())?,
                        version: i64::from(r.try_get::<i32, _>("version").map_err(|_| corrupt())?),
                        checksum: r.try_get("checksum").map_err(|_| corrupt())?,
                    })
                })
                .collect()
        })
    }
}

/// Consumed columns of `legal_rd_portal_share_open`; the expiry clock is
/// the PostgreSQL expression the list read uses instead of a bound `now`.
pub const SHARE_DETAIL_SQL: &str = concat!(
    "SELECT s.id,s.item_id,s.document_id,i.company_id,i.kind ",
    "FROM legal_shares s JOIN legal_items i ON i.id=s.item_id ",
    "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "WHERE TRUE AND s.id=$1 AND lower(s.email)=$2 AND (s.user_id IS NULL OR s.user_id=$3) ",
    "AND s.revoked_at IS NULL ",
    "AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint"
);
pub const RETENTION_FROZEN_SQL: &str =
    "SELECT 1 FROM legal_destructions WHERE item_id=$1 AND state IN ('executing','completed')";
pub const DOCUMENT_SUMMARY_SQL: &str =
    "SELECT id,name,body,version,checksum,media_type FROM legal_documents WHERE id=$1";
pub const COMMENTS_SQL: &str = concat!(
    "SELECT body,created_at,created_by FROM legal_comments ",
    "WHERE item_id=$1 AND document_id=$2 AND visibility='external' ",
    "ORDER BY created_at LIMIT 100"
);
pub const ENVELOPES_SQL: &str = concat!(
    "SELECT e.id,e.state,e.consent,e.expires_at,s.state signer_state,s.viewed_at ",
    "FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id ",
    "WHERE e.item_id=$1 AND e.document_id=$2 AND s.user_id=$3 ",
    "ORDER BY e.created_at DESC LIMIT 10"
);
pub const BILLING_SQL: &str = concat!(
    "SELECT id,title,state,data,version FROM legal_counsel_entries ",
    "WHERE item_id=$1 AND created_by=$2 ORDER BY updated_at DESC LIMIT 100"
);

fn detail_pool(
    pools: &BTreeMap<String, DatabasePool>,
    context_key: &str,
) -> Result<DatabasePool, BusinessError> {
    pools.get(context_key).cloned().ok_or_else(unavailable)
}

fn json_row(row: &sqlx::postgres::PgRow) -> Result<serde_json::Value, BusinessError> {
    use serde_json::{Map, Value};
    use sqlx::Column as _;
    let mut object = Map::new();
    for column in row.columns() {
        let name = column.name();
        let value: Value = match name {
            "version" => Value::from(i64::from(
                row.try_get::<i32, _>(name).map_err(|_| corrupt())?,
            )),
            "created_at" | "expires_at" => {
                Value::from(row.try_get::<i64, _>(name).map_err(|_| corrupt())?)
            }
            "viewed_at" => match row.try_get::<Option<i64>, _>(name).map_err(|_| corrupt())? {
                Some(at) => Value::from(at),
                None => Value::Null,
            },
            "data" => row.try_get::<Value, _>(name).map_err(|_| corrupt())?,
            _ => match row
                .try_get::<Option<String>, _>(name)
                .map_err(|_| corrupt())?
            {
                Some(text) => Value::String(text),
                None => Value::Null,
            },
        };
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

/// Per-Holding detail reader over the fixed statements above. The share
/// SELECT carries the same validated purchase slot as the list read.
pub struct PgPortalDetailSource {
    pools: BTreeMap<String, DatabasePool>,
}

impl PgPortalDetailSource {
    pub fn for_holdings(entries: Vec<(String, DatabasePool)>) -> Result<Self, BusinessError> {
        let mut pools = BTreeMap::new();
        for (holding_id, pool) in entries {
            if holding_id.is_empty() || pools.insert(holding_id, pool).is_some() {
                return Err(BusinessError::invalid(
                    "LEGAL_PORTAL_CONFIG_INVALID",
                    "Use exact distinct per-Holding portal pools.",
                ));
            }
        }
        if pools.is_empty() {
            return Err(BusinessError::invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct per-Holding portal pools.",
            ));
        }
        Ok(Self { pools })
    }
}

impl PortalDetailSource for PgPortalDetailSource {
    fn share<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        predicate: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalShareFactsWire>> {
        let pool = detail_pool(&self.pools, context_key);
        let email = actor.email.clone();
        let user_id = actor.user_id.clone();
        let share_id = share_id.to_owned();
        let sql = share_detail_sql(predicate);
        Box::pin(async move {
            let pool = pool?;
            let sql = sql?;
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(share_id)
                .bind(email)
                .bind(user_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| {
                Ok(PortalShareFactsWire {
                    id: r.try_get("id").map_err(|_| corrupt())?,
                    item_id: r.try_get("item_id").map_err(|_| corrupt())?,
                    document_id: r.try_get("document_id").map_err(|_| corrupt())?,
                    company_id: r.try_get("company_id").map_err(|_| corrupt())?,
                    kind: r.try_get("kind").map_err(|_| corrupt())?,
                })
            })
            .transpose()
        })
    }

    fn retention_frozen<'a>(
        &'a self,
        context_key: &'a str,
        item_id: &'a str,
    ) -> PortalFuture<'a, bool> {
        let pool = detail_pool(&self.pools, context_key);
        let item_id = item_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let row = sqlx::query(RETENTION_FROZEN_SQL)
                .bind(item_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn document_summary<'a>(
        &'a self,
        context_key: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Option<serde_json::Value>> {
        let pool = detail_pool(&self.pools, context_key);
        let document_id = document_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let row = sqlx::query(DOCUMENT_SUMMARY_SQL)
                .bind(document_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| json_row(&r)).transpose()
        })
    }

    fn comments<'a>(
        &'a self,
        context_key: &'a str,
        item_id: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Vec<serde_json::Value>> {
        let pool = detail_pool(&self.pools, context_key);
        let item_id = item_id.to_owned();
        let document_id = document_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let rows = sqlx::query(COMMENTS_SQL)
                .bind(item_id)
                .bind(document_id)
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(json_row).collect()
        })
    }

    fn envelopes<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        item_id: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Vec<serde_json::Value>> {
        let pool = detail_pool(&self.pools, context_key);
        let item_id = item_id.to_owned();
        let document_id = document_id.to_owned();
        let user_id = actor.user_id.clone();
        Box::pin(async move {
            let pool = pool?;
            let rows = sqlx::query(ENVELOPES_SQL)
                .bind(item_id)
                .bind(document_id)
                .bind(user_id)
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(json_row).collect()
        })
    }

    fn billing<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        item_id: &'a str,
    ) -> PortalFuture<'a, Vec<serde_json::Value>> {
        let pool = detail_pool(&self.pools, context_key);
        let item_id = item_id.to_owned();
        let user_id = actor.user_id.clone();
        Box::pin(async move {
            let pool = pool?;
            let rows = sqlx::query(BILLING_SQL)
                .bind(item_id)
                .bind(user_id)
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(json_row).collect()
        })
    }
}

/// The `portal.view` audit row: the retired TypeScript `viewRead` executed
/// the collaboration `legal_portal_access_event` statement
/// (`INSERT INTO legal_access_events VALUES(?,?,?,?,?,?)`, binds identifier,
/// item, document, actor, `portal.view`, now) on the Holding unit. The
/// named-column form below is that same insert on `legal_access_events`.
pub const DETAIL_VIEW_SQL: &str = concat!(
    "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) ",
    "VALUES($1,$2,$3,$4,'portal.view',$5)"
);

/// Per-Holding `portal.view` audit writer, dispatched exactly like
/// `PgPortalDetailSource`: the row lands on the verified Holding's own
/// database (`PortalViewFacts.context_key`), never another Holding's, and a
/// missing pool fails closed instead of skipping the audit. Composition
/// supplies the clock and identifier source the retired owner read its
/// `now` and event id from; this writer mints nothing on its own.
pub struct PgPortalDetailAudit {
    pools: BTreeMap<String, DatabasePool>,
    clock: Arc<dyn Clock + Send + Sync>,
    identifiers: Arc<dyn PortalIdentifiers>,
}

impl PgPortalDetailAudit {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool)>,
        clock: Arc<dyn Clock + Send + Sync>,
        identifiers: Arc<dyn PortalIdentifiers>,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            clock,
            identifiers,
        })
    }
}

impl PortalDetailAudit for PgPortalDetailAudit {
    fn record_view<'a>(&'a self, facts: &'a PortalViewFacts) -> PortalFuture<'a, ()> {
        let pool = detail_pool(&self.pools, &facts.context_key);
        let clock = self.clock.clone();
        let identifiers = self.identifiers.clone();
        let facts = facts.clone();
        Box::pin(async move {
            let pool = pool?;
            sqlx::query(DETAIL_VIEW_SQL)
                .bind(identifiers.next())
                .bind(facts.item_id)
                .bind(facts.document_id)
                .bind(facts.actor_id)
                .bind(clock.now().get())
                .execute(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

/// The snapshot source image (`legal_rd_portal_snapshot_image_open`):
/// the whole-collection JSON the retired snapshot read sampled before
/// and after its unit. Binds are the retired order — envelopes signer
/// user, billing creator, lowercased email, user, selected-null check
/// (`$5::text IS NULL`, always bound `NULL` by the snapshot read) and
/// the selected share id. The trailing `AND TRUE` is the purchase slot.
pub const SNAPSHOT_IMAGE_SQL: &str = concat!(
    "SELECT COALESCE(jsonb_agg(jsonb_build_object(",
    "'share',to_jsonb(s),'item',to_jsonb(i),'document',to_jsonb(d),",
    "'settings',(SELECT to_jsonb(settings) FROM legal_settings settings WHERE settings.company_id=i.company_id),",
    "'destructions',(SELECT jsonb_agg(to_jsonb(destruction) ORDER BY destruction.id) FROM legal_destructions destruction WHERE destruction.item_id=i.id),",
    "'comments',(SELECT jsonb_agg(to_jsonb(comment) ORDER BY comment.id) FROM legal_comments comment WHERE comment.item_id=i.id AND comment.document_id=d.id AND comment.visibility='external'),",
    "'envelopes',(SELECT jsonb_agg(jsonb_build_object('envelope',to_jsonb(envelope),'signer',to_jsonb(signer)) ORDER BY envelope.id) FROM legal_envelopes envelope JOIN legal_signers signer ON signer.envelope_id=envelope.id WHERE envelope.item_id=i.id AND envelope.document_id=d.id AND signer.user_id=$1),",
    "'billing',(SELECT jsonb_agg(to_jsonb(entry) ORDER BY entry.id) FROM legal_counsel_entries entry WHERE entry.item_id=i.id AND entry.created_by=$2)",
    ") ORDER BY s.id),'[]'::jsonb)::text image ",
    "FROM legal_shares s JOIN legal_items i ON i.id=s.item_id JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "WHERE lower(s.email)=$3 AND (s.user_id IS NULL OR s.user_id=$4) AND ($5::text IS NULL OR s.id=$6) AND s.revoked_at IS NULL ",
    "AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND TRUE"
);

/// The snapshot-image statement under `predicate` (open or enforced):
/// only the trailing purchase slot is spliced; binds are identical.
pub fn snapshot_image_sql(predicate: &str) -> Result<String, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    Ok(SNAPSHOT_IMAGE_SQL.replacen("AND TRUE", &format!("AND {predicate}"), 1))
}

fn snapshot_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_SHARE_CHANGED",
        "The shared Legal collection changed.",
    )
}

async fn snapshot_image_on(
    connection: &mut PgConnection,
    actor: &PortalActor,
    sql: &str,
) -> Result<String, BusinessError> {
    let row = sqlx::query(AssertSqlSafe(sql))
        .bind(actor.user_id.clone())
        .bind(actor.user_id.clone())
        .bind(actor.email.clone())
        .bind(actor.user_id.clone())
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    row.try_get("image").map_err(|_| corrupt())
}

/// The commercial purchase-controls read (`legalPortalPurchaseControls`)
/// on the snapshot transaction connection: company purchase facts and
/// capability decisions stay commercial-owned; composition supplies
/// this store. Runs only when the mode is not `disabled`.
pub trait PortalPurchaseControlStore: Send + Sync {
    fn controls<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        kind: &'a str,
        mode: PortalEnforcementMode,
    ) -> PortalFuture<'a, PortalPurchaseWire>;
}

/// Per-Holding atomic snapshot source. One transaction on the verified
/// Holding's pool: image, list, optional detail + `portal.view` audit +
/// purchase controls, image again (a change conflicts and rolls the
/// audit back), then the control-pool session re-assertion before
/// commit. The retired cross-owner read locks and finance flush stay
/// censused composition blockers (see `ENFORCED_PREDICATE_BLOCKERS`).
pub struct PgPortalSnapshotSource {
    pools: BTreeMap<String, DatabasePool>,
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    identifiers: Arc<dyn PortalIdentifiers>,
    controls: Option<Arc<dyn PortalPurchaseControlStore>>,
}

impl PgPortalSnapshotSource {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool)>,
        control: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        identifiers: Arc<dyn PortalIdentifiers>,
        controls: Option<Arc<dyn PortalPurchaseControlStore>>,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            control,
            clock,
            identifiers,
            controls,
        })
    }
}

fn snapshot_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

impl PortalSnapshotSource for PgPortalSnapshotSource {
    fn snapshot<'a>(
        &'a self,
        input: &'a PortalSnapshotInput<'a>,
    ) -> PortalFuture<'a, PortalSnapshotUnitWire> {
        let pool = detail_pool(&self.pools, input.context_key);
        let control = self.control.clone();
        let clock = self.clock.clone();
        let identifiers = self.identifiers.clone();
        let controls = self.controls.clone();
        let actor = input.actor.clone();
        let audience = input.audience.map(ToOwned::to_owned);
        let environment = input.environment.map(ToOwned::to_owned);
        let predicate = input.predicate.to_owned();
        let selected = input.selected.map(ToOwned::to_owned);
        let purchase_mode = input.purchase_mode;
        Box::pin(async move {
            let pool = pool?;
            let shares = shares_sql(&predicate)?;
            let detail_sql = share_detail_sql(&predicate)?;
            let image_sql = snapshot_image_sql(&predicate)?;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let control = control.clone();
                    let clock = clock.clone();
                    let identifiers = identifiers.clone();
                    let controls = controls.clone();
                    let actor = actor.clone();
                    let audience = audience.clone();
                    let environment = environment.clone();
                    let shares = shares.clone();
                    let detail_sql = detail_sql.clone();
                    let image_sql = image_sql.clone();
                    let selected = selected.clone();
                    Box::pin(async move {
                        let before =
                            snapshot_image_on(&mut *connection, &actor, &image_sql).await?;
                        let rows = sqlx::query(AssertSqlSafe(shares.as_str()))
                            .bind(actor.email.clone())
                            .bind(actor.user_id.clone())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let mut initial = Vec::with_capacity(rows.len());
                        for row in &rows {
                            initial.push(PortalShareWire {
                                id: row.try_get("id").map_err(|_| corrupt())?,
                                document_id: row.try_get("document_id").map_err(|_| corrupt())?,
                                expires_at: row.try_get("expires_at").map_err(|_| corrupt())?,
                                user_id: row.try_get("user_id").map_err(|_| corrupt())?,
                                name: row.try_get("name").map_err(|_| corrupt())?,
                                version: i64::from(
                                    row.try_get::<i32, _>("version").map_err(|_| corrupt())?,
                                ),
                                checksum: row.try_get("checksum").map_err(|_| corrupt())?,
                            });
                        }
                        let initial_detail = match &selected {
                            None => None,
                            Some(share_id) => {
                                let row = sqlx::query(AssertSqlSafe(detail_sql.as_str()))
                                    .bind(share_id.clone())
                                    .bind(actor.email.clone())
                                    .bind(actor.user_id.clone())
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .ok_or_else(share_unavailable)?;
                                let share = PortalShareFactsWire {
                                    id: row.try_get("id").map_err(|_| corrupt())?,
                                    item_id: row.try_get("item_id").map_err(|_| corrupt())?,
                                    document_id: row
                                        .try_get("document_id")
                                        .map_err(|_| corrupt())?,
                                    company_id: row.try_get("company_id").map_err(|_| corrupt())?,
                                    kind: row.try_get("kind").map_err(|_| corrupt())?,
                                };
                                let frozen = sqlx::query(RETENTION_FROZEN_SQL)
                                    .bind(share.item_id.clone())
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                                if frozen.is_some() {
                                    return Err(PgTransactionError::Business(retention_frozen()));
                                }
                                let doc = sqlx::query(DOCUMENT_SUMMARY_SQL)
                                    .bind(share.document_id.clone())
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .map(|row| json_row(&row))
                                    .transpose()?;
                                let comment_rows = sqlx::query(COMMENTS_SQL)
                                    .bind(share.item_id.clone())
                                    .bind(share.document_id.clone())
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                                let comments = comment_rows
                                    .iter()
                                    .map(json_row)
                                    .collect::<Result<_, _>>()?;
                                let envelope_rows = sqlx::query(ENVELOPES_SQL)
                                    .bind(share.item_id.clone())
                                    .bind(share.document_id.clone())
                                    .bind(actor.user_id.clone())
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                                let envelopes = envelope_rows
                                    .iter()
                                    .map(json_row)
                                    .collect::<Result<_, _>>()?;
                                sqlx::query(DETAIL_VIEW_SQL)
                                    .bind(identifiers.next())
                                    .bind(share.item_id.clone())
                                    .bind(share.document_id.clone())
                                    .bind(actor.user_id.clone())
                                    .bind(clock.now().get())
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                                let billing = if share.kind == "counsel" {
                                    let billing_rows = sqlx::query(BILLING_SQL)
                                        .bind(share.item_id.clone())
                                        .bind(actor.user_id.clone())
                                        .fetch_all(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    let raw = billing_rows
                                        .iter()
                                        .map(json_row)
                                        .collect::<Result<_, _>>()?;
                                    normalize_billing(raw).map_err(PgTransactionError::Business)?
                                } else {
                                    Vec::new()
                                };
                                let purchase = match purchase_mode {
                                    None => None,
                                    Some(mode) => {
                                        let store = controls.as_ref().ok_or_else(|| {
                                            PgTransactionError::Business(unavailable())
                                        })?;
                                        Some(
                                            store
                                                .controls(
                                                    &mut *connection,
                                                    &share.company_id,
                                                    &share.kind,
                                                    mode,
                                                )
                                                .await
                                                .map_err(PgTransactionError::Business)?,
                                        )
                                    }
                                };
                                Some(PortalSnapshotDetailWire {
                                    share_id: share.id,
                                    doc,
                                    comments,
                                    envelopes,
                                    kind: share.kind,
                                    billing,
                                    signing_enabled: false,
                                    purchase,
                                })
                            }
                        };
                        let after = snapshot_image_on(&mut *connection, &actor, &image_sql).await?;
                        if after != before {
                            return Err(PgTransactionError::Business(snapshot_changed()));
                        }
                        let session_actor = SessionPreferenceActor {
                            user_id: actor.user_id.clone(),
                            session_id: actor.session_id.clone(),
                            audience,
                            environment,
                            verified_recipient: true,
                            email: Some(actor.email.clone()),
                        };
                        let now = clock.now().get();
                        PgUnitOfWork::new(control)
                            .run::<_, BusinessError, _>(
                                TransactionOptions::default(),
                                move |session| {
                                    let session_actor = session_actor.clone();
                                    Box::pin(async move {
                                        assert_session_preference_authority(
                                            &mut *session,
                                            &session_actor,
                                            now,
                                        )
                                        .await
                                        .map_err(PgTransactionError::Business)
                                    })
                                },
                            )
                            .await
                            .map_err(snapshot_business)
                            .map_err(PgTransactionError::Business)?;
                        Ok(PortalSnapshotUnitWire {
                            initial,
                            initial_detail,
                        })
                    })
                })
                .await
                .map_err(snapshot_business)
        })
    }
}

/// The existing quick-access preference SQL, executed on the caller's
/// transaction connection. Composition supplies this store (the Work
/// Projection owner); this crate owns the transaction and its session
/// re-assertions, never the preference statements.
pub trait PortalPreferenceStore: Send + Sync {
    fn read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire>;
    fn save<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        input: &'a PortalSaveInput,
        now: i64,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire>;
}

fn preferences_persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_PREFERENCES_PERSISTENCE",
        "Your Legal portal shortcuts could not be saved.",
    )
}

fn preferences_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => preferences_persistence(),
    }
}

/// The verified-recipient session authority for one portal save, judged by
/// the identity-access owner inside the save transaction (fresh `now` per
/// assertion, exactly like the sibling session-preference transaction).
fn preference_actor(input: &PortalSaveInput) -> SessionPreferenceActor {
    SessionPreferenceActor {
        user_id: input.user_id.clone(),
        session_id: input.session_id.clone(),
        audience: input.audience.clone(),
        environment: input.environment.clone(),
        verified_recipient: true,
        email: Some(input.email.clone()),
    }
}

/// Control-pool `PortalPreferences` over the composition-supplied store.
///
/// `save` enforces the deferred session-expiry sequence of the sibling
/// session-preference transaction: lock the session/binding/preference
/// tables, re-assert authority, write through the store,
/// `SET CONSTRAINTS ALL IMMEDIATE`, then re-assert with a fresh clock
/// read — expiry or a verification withdrawal landing in between rolls
/// the preference and its receipt back with `SESSION_REVOKED`.
pub struct PgPortalPreferences {
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    store: Arc<dyn PortalPreferenceStore>,
}

impl PgPortalPreferences {
    pub fn new(
        control: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        store: Arc<dyn PortalPreferenceStore>,
    ) -> Self {
        Self {
            control,
            clock,
            store,
        }
    }
}

impl PortalPreferences for PgPortalPreferences {
    fn read<'a>(
        &'a self,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
        let control = self.control.clone();
        let store = self.store.clone();
        let user_id = user_id.to_owned();
        let context_key = context_key.to_owned();
        Box::pin(async move {
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let store = store.clone();
                    let user_id = user_id.clone();
                    let context_key = context_key.clone();
                    Box::pin(async move {
                        store
                            .read(&mut *connection, &user_id, &context_key)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(preferences_business)
        })
    }

    fn save<'a>(
        &'a self,
        input: &'a PortalSaveInput,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
        let control = self.control.clone();
        let clock = self.clock.clone();
        let store = self.store.clone();
        let input = input.clone();
        Box::pin(async move {
            let now = clock.now().get();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let clock = clock.clone();
                    let store = store.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let actor = preference_actor(&input);
                        for statement in [
                            "SET LOCAL lock_timeout='5s'",
                            "LOCK TABLE session IN EXCLUSIVE MODE",
                            "LOCK TABLE sso_session_bindings IN SHARE MODE",
                            "LOCK TABLE quick_access_preferences,quick_access_preference_receipts IN SHARE ROW EXCLUSIVE MODE",
                        ] {
                            sqlx::query(statement)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| preferences_persistence())?;
                        }
                        assert_session_preference_authority(
                            &mut *connection,
                            &actor,
                            clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let saved = store
                            .save(&mut *connection, &input, now)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| preferences_persistence())?;
                        assert_session_preference_authority(
                            &mut *connection,
                            &actor,
                            clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        Ok(saved)
                    })
                })
                .await
                .map_err(preferences_business)
        })
    }
}

/// Full share row behind download/command/upload
/// (`legal_rd_portal_share_open` consumed columns, list-read clock).
pub const SHARE_FULL_SQL: &str = concat!(
    "SELECT s.id,s.item_id,s.document_id,i.company_id,i.branch_id,i.department_id,i.version AS item_version,i.kind ",
    "FROM legal_shares s JOIN legal_items i ON i.id=s.item_id ",
    "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "WHERE TRUE AND s.id=$1 AND lower(s.email)=$2 AND (s.user_id IS NULL OR s.user_id=$3) ",
    "AND s.revoked_at IS NULL ",
    "AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint"
);
pub const DOCUMENT_SQL: &str =
    "SELECT id,name,object_key,attachment_link_id FROM legal_documents WHERE id=$1";
/// `legal_lock_company_advisory` with the `legal:{company}` key.
pub const LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
pub const COMMAND_RECEIPT_SQL: &str =
    "SELECT user_id,request_hash,result_json FROM legal_portal_receipts WHERE id=$1";
pub const UPLOAD_RECEIPT_SQL: &str =
    "SELECT request_hash,result_json FROM legal_portal_receipts WHERE id=$1 AND user_id=$2";
pub const ENABLED_SQL: &str = "SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled";
pub const ACCEPT_SQL: &str = "UPDATE legal_shares SET user_id=$1,version=version+1 WHERE id=$2";
pub const COMMENT_SQL: &str = concat!(
    "INSERT INTO legal_comments(id,item_id,document_id,body,visibility,created_by,created_at) ",
    "VALUES($1,$2,$3,$4,'external',$5,$6)"
);
pub const COUNSEL_ENTRY_SQL: &str = concat!(
    "INSERT INTO legal_counsel_entries(id,item_id,category,title,owner_id,state,version,data,created_by,updated_by,updated_at) ",
    "VALUES($1,$2,'counsel_entry',$3,$4,'submitted',1,$5::jsonb,$6,$7,$8)"
);
pub const COUNSEL_HISTORY_SQL: &str = concat!(
    "INSERT INTO legal_feature_history(id,item_id,feature_id,category,version,snapshot,actor_id,reason,created_at) ",
    "VALUES($1,$2,$3,'counsel_entry',1,$4::jsonb,$5,'External counsel submission',$6)"
);
pub const ADVANCE_ITEM_SQL: &str =
    "UPDATE legal_items SET version=version+1,updated_at=$1 WHERE id=$2";
pub const ACTIONABLE_ENVELOPE_SQL: &str = concat!(
    "SELECT e.id FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id ",
    "WHERE e.id=$1 AND e.item_id=$2 AND e.document_id=$3 AND s.user_id=$4 ",
    "AND e.state='sent' AND s.state='pending' AND e.expires_at>$5"
);
pub const SIGNER_VIEW_SQL: &str =
    "UPDATE legal_signers SET viewed_at=$1 WHERE envelope_id=$2 AND user_id=$3";
pub const INTERACTION_EVENT_SQL: &str = concat!(
    "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) ",
    "SELECT $1,id,$2,$3,$4,version,$5 FROM legal_items WHERE id=$6"
);
pub const RECEIPT_INSERT_SQL: &str = "INSERT INTO legal_portal_receipts VALUES($1,$2,$3,$4,$5)";
pub const ITEM_SQL: &str =
    "SELECT company_id,branch_id,department_id,version FROM legal_items WHERE id=$1";
pub const AUDIT_SQL: &str = concat!(
    "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) ",
    "VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"
);
pub const OUTBOX_SQL: &str = concat!(
    "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) ",
    "VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
);
pub const EXTERNAL_UPLOAD_SQL: &str = concat!(
    "INSERT INTO legal_external_uploads(id,share_id,object_key,checksum,name,media_type,bytes,created_by,created_at,attachment_link_id,attachment_source_id) ",
    "VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"
);
pub const BIND_LINK_SQL: &str = concat!(
    "UPDATE attachment_links SET state='bound',bound_at=$1,binding_type='legal_portal_submission',binding_id=$2 ",
    "WHERE id=$3 AND state='draft' AND attachment_id=$4"
);
pub const BIND_SET_SQL: &str = concat!(
    "UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,updated_at=$3 ",
    "WHERE id=$4 AND state='draft' AND expected_target_version=$5"
);
pub const ADVANCE_UPLOAD_SQL: &str = "UPDATE legal_items SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4";
pub const BIND_EVENT_SQL: &str = concat!(
    "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) ",
    "VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"
);
pub const UPLOAD_EVENT_SQL: &str = concat!(
    "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) ",
    "SELECT $1,id,'portal.upload',$2,$3,version,$4 FROM legal_items WHERE id=$5"
);

fn share_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_SHARE_UNAVAILABLE",
        "This share expired or is unavailable.",
    )
}

fn retention_frozen() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_RETENTION_FROZEN",
        "Document retention is in progress.",
    )
}

fn store_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("LEGAL_INVALID", message)
}

fn pools_for_holdings(
    entries: Vec<(String, DatabasePool)>,
) -> Result<BTreeMap<String, DatabasePool>, BusinessError> {
    let mut pools = BTreeMap::new();
    for (holding_id, pool) in entries {
        if holding_id.is_empty() || pools.insert(holding_id, pool).is_some() {
            return Err(BusinessError::invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct per-Holding portal pools.",
            ));
        }
    }
    if pools.is_empty() {
        return Err(BusinessError::invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use exact distinct per-Holding portal pools.",
        ));
    }
    Ok(pools)
}

fn share_full_row(row: &sqlx::postgres::PgRow) -> Result<PortalShareFullWire, BusinessError> {
    Ok(PortalShareFullWire {
        id: row.try_get("id").map_err(|_| corrupt())?,
        item_id: row.try_get("item_id").map_err(|_| corrupt())?,
        document_id: row.try_get("document_id").map_err(|_| corrupt())?,
        company_id: row.try_get("company_id").map_err(|_| corrupt())?,
        branch_id: row.try_get("branch_id").map_err(|_| corrupt())?,
        department_id: row.try_get("department_id").map_err(|_| corrupt())?,
        item_version: i64::from(
            row.try_get::<i32, _>("item_version")
                .map_err(|_| corrupt())?,
        ),
        kind: row.try_get("kind").map_err(|_| corrupt())?,
    })
}

async fn share_full_on(
    connection: &mut PgConnection,
    actor: &PortalActor,
    share_id: &str,
) -> Result<PortalShareFullWire, BusinessError> {
    let row = sqlx::query(SHARE_FULL_SQL)
        .bind(share_id.to_owned())
        .bind(actor.email.clone())
        .bind(actor.user_id.clone())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(share_unavailable)?;
    let share = share_full_row(&row)?;
    let frozen = sqlx::query(RETENTION_FROZEN_SQL)
        .bind(share.item_id.clone())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if frozen.is_some() {
        return Err(retention_frozen());
    }
    Ok(share)
}

async fn lock_company(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<(), BusinessError> {
    sqlx::query(LOCK_SQL)
        .bind(format!("legal:{company_id}"))
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

struct ReceiptRow {
    user_id: String,
    request_hash: String,
    result_json: String,
}

async fn receipt_on(
    connection: &mut PgConnection,
    key: &str,
) -> Result<Option<ReceiptRow>, BusinessError> {
    let row = sqlx::query(COMMAND_RECEIPT_SQL)
        .bind(key.to_owned())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.map(|r| {
        Ok(ReceiptRow {
            user_id: r.try_get("user_id").map_err(|_| corrupt())?,
            request_hash: r.try_get("request_hash").map_err(|_| corrupt())?,
            result_json: r.try_get("result_json").map_err(|_| corrupt())?,
        })
    })
    .transpose()
}

async fn enabled_on(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<bool, BusinessError> {
    let row = sqlx::query(ENABLED_SQL)
        .bind(company_id.to_owned())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

fn parse_result(result_json: &str) -> Result<serde_json::Value, BusinessError> {
    serde_json::from_str(result_json).map_err(|_| corrupt())
}

/// The `portalOutbox` journal: one audit row and one outbox row for the
/// verified external-share actor, on the caller's transaction.
#[allow(clippy::too_many_arguments)]
async fn write_audit_outbox(
    connection: &mut PgConnection,
    actor: &PortalActor,
    item_id: &str,
    key: &str,
    action: &str,
    audit_id: &str,
    outbox_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let item = sqlx::query(ITEM_SQL)
        .bind(item_id.to_owned())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(|| store_invalid("Record unavailable."))?;
    let company_id: String = item.try_get("company_id").map_err(|_| corrupt())?;
    let branch_id: Option<String> = item.try_get("branch_id").map_err(|_| corrupt())?;
    let department_id: Option<String> = item.try_get("department_id").map_err(|_| corrupt())?;
    let version = i64::from(item.try_get::<i32, _>("version").map_err(|_| corrupt())?);
    let authority = serde_json::json!({
        "kind": "external-share",
        "userId": actor.user_id,
        "sessionId": actor.session_id,
    })
    .to_string();
    sqlx::query(AUDIT_SQL)
        .bind(audit_id.to_owned())
        .bind(key.to_owned())
        .bind(actor.user_id.clone())
        .bind("external-share")
        .bind(format!("portal.{action}"))
        .bind("legal")
        .bind(item_id.to_owned())
        .bind(version)
        .bind("Shared document interaction")
        .bind(now)
        .bind(authority)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let payload = serde_json::json!({
        "id": item_id,
        "companyId": company_id,
        "branchId": branch_id,
        "departmentId": department_id,
        "version": version,
    })
    .to_string();
    sqlx::query(OUTBOX_SQL)
        .bind(outbox_id.to_owned())
        .bind(key.to_owned())
        .bind(format!("legal.portal.{action}"))
        .bind("legal")
        .bind(item_id.to_owned())
        .bind(version)
        .bind(payload)
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

fn execute_one(result: sqlx::postgres::PgQueryResult) -> Result<(), BusinessError> {
    if result.rows_affected() == 1 {
        Ok(())
    } else {
        Err(unavailable())
    }
}

/// Per-Holding download reader over the fixed statements above.
pub struct PgPortalDownloadSource {
    pools: BTreeMap<String, DatabasePool>,
}

impl PgPortalDownloadSource {
    pub fn for_holdings(entries: Vec<(String, DatabasePool)>) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
        })
    }
}

impl PortalDownloadSource for PgPortalDownloadSource {
    fn share_full<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        predicate: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalShareFullWire>> {
        let pool = detail_pool(&self.pools, context_key);
        let actor = actor.clone();
        let share_id = share_id.to_owned();
        let sql = share_full_sql(predicate);
        Box::pin(async move {
            let pool = pool?;
            let sql = sql?;
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(share_id)
                .bind(actor.email)
                .bind(actor.user_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| share_full_row(&r)).transpose()
        })
    }

    fn retention_frozen<'a>(
        &'a self,
        context_key: &'a str,
        item_id: &'a str,
    ) -> PortalFuture<'a, bool> {
        let pool = detail_pool(&self.pools, context_key);
        let item_id = item_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let row = sqlx::query(RETENTION_FROZEN_SQL)
                .bind(item_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn document<'a>(
        &'a self,
        context_key: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalDocumentWire>> {
        let pool = detail_pool(&self.pools, context_key);
        let document_id = document_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let row = sqlx::query(DOCUMENT_SQL)
                .bind(document_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| {
                Ok(PortalDocumentWire {
                    id: r.try_get("id").map_err(|_| corrupt())?,
                    name: r.try_get("name").map_err(|_| corrupt())?,
                    object_key: r.try_get("object_key").map_err(|_| corrupt())?,
                    attachment_link_id: r.try_get("attachment_link_id").map_err(|_| corrupt())?,
                })
            })
            .transpose()
        })
    }
}

/// The readable canonical source (`RD_FILES_LEGAL_PORTAL_READABLE` plus the
/// attachment byte length the verified byte store needs): a bound
/// `legal_document` link to an available attachment on the verified item.
pub const FILE_READABLE_SQL: &str = concat!(
    "SELECT l.id AS link_id,l.attachment_id,a.object_key,a.media_type,a.checksum_sha256,a.bytes ",
    "FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id ",
    "JOIN attachments a ON a.id=l.attachment_id ",
    "WHERE l.id=$1 AND l.state='bound' AND s.company_id=$2 AND s.target_type='legal_item' ",
    "AND s.target_id=$3 AND s.purpose_key=$4 AND a.source_state='available'"
);
/// The Files allowed original read (`legal_access_allowed`): variant
/// `original`, outcome `allowed`, no reason.
pub const FILE_ALLOWED_SQL: &str = concat!(
    "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,created_at) ",
    "VALUES($1,$2,$3,$4,$5,'original','allowed',$6)"
);
/// The Files denied original read (`legal_access_denied`), with the refused
/// read's error code in `reason`.
pub const FILE_DENIED_SQL: &str = concat!(
    "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,reason,created_at) ",
    "VALUES($1,$2,$3,$4,$5,'original','denied',$6,$7)"
);
/// The attachment behind a bound `legal_document` link, resolved for the
/// denied row (the handler knows the link, never the attachment id).
pub const FILE_DENIED_ATTACHMENT_SQL: &str = concat!(
    "SELECT l.attachment_id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id ",
    "WHERE l.id=$1 AND l.state='bound' AND s.company_id=$2 AND s.target_type='legal_item' ",
    "AND s.target_id=$3 AND s.purpose_key=$4"
);

fn file_link_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_LINK_NOT_FOUND",
        "File link not found.",
    )
}

fn file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The private file is temporarily unavailable.",
    )
}

/// Per-Holding canonical byte reader (`portalAttachmentBytes`): readable
/// source and allowed audit on the verified Holding's pool, verified bytes
/// from that Holding's composition-supplied byte store. A missing readable
/// source refuses with `ATTACHMENT_LINK_NOT_FOUND` and writes no audit,
/// exactly like the TS read; a store refusal surfaces as the TS missing-
/// object denial (`FILE_UNAVAILABLE`) because the verified store does not
/// distinguish a missing object from corrupt bytes, and the handler records
/// the denied audit for it.
pub struct PgPortalFileBytes {
    pools: BTreeMap<String, DatabasePool>,
    stores: BTreeMap<String, Arc<dyn PortalByteStore>>,
    clock: Arc<dyn Clock + Send + Sync>,
    identifiers: Arc<dyn PortalIdentifiers>,
}

impl PgPortalFileBytes {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool, Arc<dyn PortalByteStore>)>,
        clock: Arc<dyn Clock + Send + Sync>,
        identifiers: Arc<dyn PortalIdentifiers>,
    ) -> Result<Self, BusinessError> {
        let mut pools = BTreeMap::new();
        let mut stores = BTreeMap::new();
        for (holding_id, pool, store) in entries {
            if holding_id.is_empty()
                || pools.insert(holding_id.clone(), pool).is_some()
                || stores.insert(holding_id, store).is_some()
            {
                return Err(BusinessError::invalid(
                    "LEGAL_PORTAL_CONFIG_INVALID",
                    "Use exact distinct per-Holding portal pools.",
                ));
            }
        }
        if pools.is_empty() {
            return Err(BusinessError::invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct per-Holding portal pools.",
            ));
        }
        Ok(Self {
            pools,
            stores,
            clock,
            identifiers,
        })
    }
}

impl PortalFileBytes for PgPortalFileBytes {
    fn read_canonical<'a>(
        &'a self,
        facts: &'a PortalFileReadFacts,
    ) -> PortalFuture<'a, PortalFileBytesWire> {
        let pool = detail_pool(&self.pools, &facts.context_key);
        let store = self.stores.get(&facts.context_key).cloned();
        let clock = self.clock.clone();
        let identifiers = self.identifiers.clone();
        let facts = facts.clone();
        Box::pin(async move {
            let pool = pool?;
            let store = store.ok_or_else(unavailable)?;
            let row = sqlx::query(FILE_READABLE_SQL)
                .bind(facts.link_id.clone())
                .bind(facts.company_id.clone())
                .bind(facts.item_id.clone())
                .bind("legal_document")
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?
                .ok_or_else(file_link_not_found)?;
            let attachment_id: String = row.try_get("attachment_id").map_err(|_| corrupt())?;
            let object_key: String = row.try_get("object_key").map_err(|_| corrupt())?;
            let media_type: String = row.try_get("media_type").map_err(|_| corrupt())?;
            let checksum: String = row.try_get("checksum_sha256").map_err(|_| corrupt())?;
            let stored_bytes: i64 = row.try_get("bytes").map_err(|_| corrupt())?;
            let Ok(size) = usize::try_from(stored_bytes) else {
                return Err(file_unavailable());
            };
            if size == 0 || size > ORIGINAL_LIMIT {
                return Err(file_unavailable());
            }
            let bytes = store
                .read_verified(&object_key, size, &checksum, ORIGINAL_LIMIT)
                .await
                .map_err(|_| file_unavailable())?;
            sqlx::query(FILE_ALLOWED_SQL)
                .bind(format!("attachment-access-{}", identifiers.next()))
                .bind(facts.company_id.clone())
                .bind(attachment_id)
                .bind(facts.link_id.clone())
                .bind(facts.actor_id.clone())
                .bind(clock.now().get())
                .execute(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(PortalFileBytesWire { bytes, media_type })
        })
    }
}

/// The `portal.download` audit row: the retired TS `downloadRead` executed
/// the collaboration `legal_portal_access_event` statement
/// (`INSERT INTO legal_access_events VALUES(?,?,?,?,?,?)`, binds identifier,
/// item, document, actor, `portal.download`, now) on the Holding unit. The
/// named-column form below is that same insert on `legal_access_events`.
pub const DOWNLOAD_SQL: &str = concat!(
    "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) ",
    "VALUES($1,$2,$3,$4,'portal.download',$5)"
);

/// Per-Holding download audit writer, dispatched exactly like
/// `PgPortalDetailAudit`: both rows land on the verified Holding's own
/// database (`context_key`), never another Holding's, and a missing pool
/// fails closed instead of skipping the audit. `record_denied` resolves the
/// attachment behind the bound link before inserting the denied original
/// read; the handler treats that write as best-effort, exactly like the TS.
pub struct PgPortalDownloadAudit {
    pools: BTreeMap<String, DatabasePool>,
    clock: Arc<dyn Clock + Send + Sync>,
    identifiers: Arc<dyn PortalIdentifiers>,
}

impl PgPortalDownloadAudit {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool)>,
        clock: Arc<dyn Clock + Send + Sync>,
        identifiers: Arc<dyn PortalIdentifiers>,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            clock,
            identifiers,
        })
    }
}

impl PortalDownloadAudit for PgPortalDownloadAudit {
    fn record_download<'a>(&'a self, facts: &'a PortalViewFacts) -> PortalFuture<'a, ()> {
        let pool = detail_pool(&self.pools, &facts.context_key);
        let clock = self.clock.clone();
        let identifiers = self.identifiers.clone();
        let facts = facts.clone();
        Box::pin(async move {
            let pool = pool?;
            sqlx::query(DOWNLOAD_SQL)
                .bind(identifiers.next())
                .bind(facts.item_id)
                .bind(facts.document_id)
                .bind(facts.actor_id)
                .bind(clock.now().get())
                .execute(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn record_denied<'a>(&'a self, facts: &'a PortalDownloadDeniedFacts) -> PortalFuture<'a, ()> {
        let pool = detail_pool(&self.pools, &facts.context_key);
        let clock = self.clock.clone();
        let identifiers = self.identifiers.clone();
        let facts = facts.clone();
        Box::pin(async move {
            let pool = pool?;
            let attachment_id: String = sqlx::query(FILE_DENIED_ATTACHMENT_SQL)
                .bind(facts.link_id.clone())
                .bind(facts.company_id.clone())
                .bind(facts.item_id.clone())
                .bind("legal_document")
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?
                .map(|r| r.try_get("attachment_id").map_err(|_| corrupt()))
                .transpose()?
                .ok_or_else(unavailable)?;
            sqlx::query(FILE_DENIED_SQL)
                .bind(format!("attachment-access-{}", identifiers.next()))
                .bind(facts.company_id)
                .bind(attachment_id)
                .bind(facts.link_id)
                .bind(facts.actor_id)
                .bind(facts.reason)
                .bind(clock.now().get())
                .execute(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

fn store_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Per-Holding transactional command store. The transaction runs on the
/// verified Holding's own pool; the company lock key comes from the share
/// row, never from caller input.
pub struct PgPortalCommandStore {
    pools: BTreeMap<String, DatabasePool>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgPortalCommandStore {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool)>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            clock,
        })
    }
}

impl PortalCommandStore for PgPortalCommandStore {
    fn execute<'a>(&'a self, input: &'a PortalCommandInput) -> PortalFuture<'a, serde_json::Value> {
        let pool = detail_pool(&self.pools, &input.context_key);
        let clock = self.clock.clone();
        let input = input.clone();
        Box::pin(async move {
            let pool = pool?;
            let now = clock.now().get();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let input = input.clone();
                    Box::pin(async move {
                        let connection = &mut *connection;
                        let first =
                            share_full_on(connection, &input.actor, &input.share_id).await?;
                        lock_company(connection, &first.company_id).await?;
                        let share =
                            share_full_on(connection, &input.actor, &input.share_id).await?;
                        if let Some(prior) = receipt_on(connection, &input.key).await? {
                            if prior.user_id != input.actor.user_id
                                || prior.request_hash != input.digest
                            {
                                return Err(PgTransactionError::Business(BusinessError::new(
                                    FailureKind::Conflict,
                                    "IDEMPOTENCY_CONFLICT",
                                    "This command key belongs to another request.",
                                )));
                            }
                            return parse_result(&prior.result_json)
                                .map_err(PgTransactionError::Business);
                        }
                        if !enabled_on(connection, &share.company_id).await? {
                            return Err(PgTransactionError::Business(store_invalid(
                                "Legal is currently read-only.",
                            )));
                        }
                        match input.action.as_str() {
                            "accept" => {
                                sqlx::query(ACCEPT_SQL)
                                    .bind(input.actor.user_id.clone())
                                    .bind(share.id.clone())
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                            }
                            "comment" => {
                                let body = input
                                    .body
                                    .clone()
                                    .ok_or_else(|| store_invalid("Enter a comment."))?;
                                sqlx::query(COMMENT_SQL)
                                    .bind(input.comment_id.clone())
                                    .bind(share.item_id.clone())
                                    .bind(share.document_id.clone())
                                    .bind(body)
                                    .bind(input.actor.user_id.clone())
                                    .bind(now)
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                            }
                            "billing.submit" => {
                                if share.kind != "counsel" {
                                    return Err(PgTransactionError::Business(store_invalid(
                                        "Billing submissions require a counsel engagement share.",
                                    )));
                                }
                                let billing = input
                                    .billing
                                    .clone()
                                    .ok_or_else(|| store_invalid("Invalid billing submission."))?;
                                let title: String = billing.description.chars().take(200).collect();
                                let data = serde_json::json!({
                                    "entryType": billing.entry_type,
                                    "description": billing.description,
                                    "minutes": billing.minutes.to_string(),
                                    "amount": billing.amount.to_string(),
                                    "evidence": billing.evidence,
                                });
                                sqlx::query(COUNSEL_ENTRY_SQL)
                                    .bind(input.key.clone())
                                    .bind(share.item_id.clone())
                                    .bind(title.clone())
                                    .bind(input.actor.user_id.clone())
                                    .bind(data.to_string())
                                    .bind(input.actor.user_id.clone())
                                    .bind(input.actor.user_id.clone())
                                    .bind(now)
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                                let entry = serde_json::json!({
                                    "id": input.key,
                                    "item_id": share.item_id,
                                    "category": "counsel_entry",
                                    "title": title,
                                    "owner_id": input.actor.user_id,
                                    "due_date": serde_json::Value::Null,
                                    "state": "submitted",
                                    "version": 1,
                                    "data": data,
                                    "created_by": input.actor.user_id,
                                    "updated_by": input.actor.user_id,
                                    "updated_at": now,
                                });
                                sqlx::query(COUNSEL_HISTORY_SQL)
                                    .bind(input.key.clone())
                                    .bind(share.item_id.clone())
                                    .bind(input.key.clone())
                                    .bind(entry.to_string())
                                    .bind(input.actor.user_id.clone())
                                    .bind(now)
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                                sqlx::query(ADVANCE_ITEM_SQL)
                                    .bind(now)
                                    .bind(share.item_id.clone())
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                            }
                            "view" => {
                                let row = sqlx::query(ACTIONABLE_ENVELOPE_SQL)
                                    .bind(input.envelope_id.clone())
                                    .bind(share.item_id.clone())
                                    .bind(share.document_id.clone())
                                    .bind(input.actor.user_id.clone())
                                    .bind(now)
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .ok_or_else(|| {
                                        BusinessError::new(
                                            FailureKind::Conflict,
                                            "LEGAL_ENVELOPE_STATE",
                                            "Envelope is no longer actionable.",
                                        )
                                    })?;
                                let envelope_id: String =
                                    row.try_get("id").map_err(|_| corrupt())?;
                                sqlx::query(SIGNER_VIEW_SQL)
                                    .bind(now)
                                    .bind(envelope_id)
                                    .bind(input.actor.user_id.clone())
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                            }
                            _ => {
                                return Err(PgTransactionError::Business(store_invalid(
                                    "Invalid portal command.",
                                )));
                            }
                        }
                        sqlx::query(INTERACTION_EVENT_SQL)
                            .bind(input.interaction_id.clone())
                            .bind(format!("portal.{}", input.action))
                            .bind(input.actor.user_id.clone())
                            .bind(share.document_id.clone())
                            .bind(now)
                            .bind(share.item_id.clone())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        sqlx::query(RECEIPT_INSERT_SQL)
                            .bind(input.key.clone())
                            .bind(input.actor.user_id.clone())
                            .bind(input.digest.clone())
                            .bind(serde_json::json!({"id": share.id}).to_string())
                            .bind(now)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        write_audit_outbox(
                            connection,
                            &input.actor,
                            &share.item_id,
                            &input.key,
                            &input.action,
                            &input.audit_id,
                            &input.outbox_id,
                            now,
                        )
                        .await?;
                        Ok(serde_json::json!({"id": share.id}))
                    })
                })
                .await
                .map_err(store_business)
        })
    }
}

/// The Files-owned staged-source read (`RD_FILES_LEGAL_PORTAL_STAGED`),
/// byte-for-byte the retired statement. Binds are the retired order:
/// item, actor, object key, name, upload, link, set, command, share,
/// source, company.
pub const STAGED_SOURCE_SQL: &str = "SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes,s.expected_target_version,\n CASE WHEN s.state='draft' AND l.state='draft' AND i.status='ready' AND a.source_state='available' AND a.revoked_at IS NULL THEN 1 ELSE 0 END recovery_draft,\n jsonb_build_object('source',to_jsonb(a),'upload',to_jsonb(i),'link',to_jsonb(l),'set',to_jsonb(s))::text image,\n CASE WHEN a.owner_type='legal_item' AND a.owner_id=$1 AND a.purpose='legal_portal_submission' AND a.created_by=$2 AND a.object_key=$3 AND a.original_name=$4\n  AND i.id=$5 AND i.company_id=a.company_id AND i.owner_type=a.owner_type AND i.owner_id=a.owner_id AND i.purpose=a.purpose\n  AND i.created_by=a.created_by AND i.owner_version=s.expected_target_version AND i.final_key=a.object_key AND i.original_name=a.original_name\n  AND i.attachment_set_id=s.id AND i.attachment_link_id=l.id\n  AND l.id=$6 AND l.created_by=a.created_by AND l.attachment_id=a.id\n  AND s.id=$7 AND s.company_id=a.company_id AND s.target_type=a.owner_type AND s.target_id=a.owner_id\n  AND s.component_kind='action' AND s.component_ref=$8 AND s.purpose_key=a.purpose AND s.created_by=a.created_by\n  AND s.audience_json::jsonb->>'portalShareId'=$9 THEN 1 ELSE 0 END scope_matches\n FROM attachments a LEFT JOIN upload_intents i ON i.id=a.upload_id\n LEFT JOIN attachment_links l ON l.id=i.attachment_link_id LEFT JOIN attachment_sets s ON s.id=l.set_id\n WHERE a.id=$10 AND a.company_id=$11";
/// The Files used-storage read (`RD_FILES_USED_STORAGE`).
pub const STAGED_USED_STORAGE_SQL: &str = "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger WHERE company_id=$1 AND state IN ('reserved','stored')";
/// The Files pending-storage read (`RD_FILES_PENDING_STORAGE`).
pub const STAGED_PENDING_STORAGE_SQL: &str = "SELECT COALESCE(sum(declared_bytes),0)::bigint FROM upload_intents WHERE company_id=$1 AND status='pending' AND expires_at>$2";
/// The company storage allowance (`manage_rd_beta_policy_point_storage`).
pub const STORAGE_ALLOWANCE_SQL: &str = "SELECT storage_bytes FROM beta_policy WHERE company_id=$1";
/// The `legal_draft_set` staging write.
pub const STAGE_DRAFT_SET_SQL: &str = "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,retention_policy_key,required_count,max_files,state,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,'draft',$17,$18,$19)";
/// The `legal_draft_link` staging write.
pub const STAGE_DRAFT_LINK_SQL: &str = "INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at) VALUES($1,$2,'draft',$3,$4,$5)";
/// The `legal_uploaded_intent` staging write.
pub const STAGE_UPLOADED_INTENT_SQL: &str = "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id,detected_media_type,quarantine_key) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'uploaded',$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)";
/// The `legal_quarantined_source` staging write.
pub const STAGE_QUARANTINED_SOURCE_SQL: &str = "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state) VALUES($1,$2,$3,$4,$5,$6,1,$7,$8,$9,$10,$11,$12,$13,$14,'quarantined')";
/// The `legal_link_upload` staging write.
pub const STAGE_LINK_UPLOAD_SQL: &str =
    "UPDATE attachment_links SET upload_intent_id=$1,attachment_id=$2 WHERE id=$3";
/// The `legal_pending_scan` staging write.
pub const STAGE_PENDING_SCAN_SQL: &str = "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) VALUES($1,$2,1,'pending',$3)";
/// The `legal_stored_original` staging write.
pub const STAGE_STORED_ORIGINAL_SQL: &str = "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'original',$4,$5,'stored',$6)";
/// The `legal_quarantine_event` staging write.
pub const STAGE_QUARANTINE_EVENT_SQL: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";

/// The retired `attachmentPolicy("legal_item", "legal_portal_submission",
/// "action")` facts the draft-set write carries.
const STAGE_POLICY_VERSION: i64 = 1;
const STAGE_POLICY_CLASSIFICATION: &str = "restricted";
const STAGE_RETENTION_POLICY_KEY: &str = "legal-managed";
const STAGE_REQUIRED_COUNT: i64 = 0;
const STAGE_MAX_FILES: i64 = 10;
/// `Number.MAX_SAFE_INTEGER`: the unlimited allowance when no beta policy
/// row exists, exactly like the retired quota read.
const STAGE_MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// The eleven staged-source scope facts, in the retired bind order.
#[derive(Clone, Debug, Eq, PartialEq)]
struct StageScopeIds {
    item_id: String,
    actor_id: String,
    object_key: String,
    name: String,
    upload_id: String,
    link_id: String,
    set_id: String,
    command_id: String,
    share_id: String,
    source_id: String,
    company_id: String,
}

impl StageScopeIds {
    /// The deterministic ids `stagePortalAttachment` derives from the
    /// command key, and the quarantined object key built from them.
    fn for_stage(input: &PortalStageInput<'_>) -> Self {
        let upload_id = format!("attachment-upload-legal-portal-{}", input.key);
        Self {
            item_id: input.item_id.to_owned(),
            actor_id: input.actor_id.to_owned(),
            object_key: format!(
                "legal/{}/{}/quarantine/{upload_id}/original",
                input.company_id, input.item_id
            ),
            name: input.name.to_owned(),
            upload_id: upload_id.clone(),
            link_id: format!("attachment-link-legal-portal-{}", input.key),
            set_id: format!("attachment-set-legal-portal-{}", input.key),
            command_id: input.key.to_owned(),
            share_id: input.share_id.to_owned(),
            source_id: format!("attachment-{upload_id}"),
            company_id: input.company_id.to_owned(),
        }
    }

    fn for_recovery(facts: &PortalRecoveryStageFacts) -> Self {
        Self {
            item_id: facts.item_id.clone(),
            actor_id: facts.actor_id.clone(),
            object_key: facts.object_key.clone(),
            name: facts.name.clone(),
            upload_id: facts.upload_id.clone(),
            link_id: facts.link_id.clone(),
            set_id: facts.set_id.clone(),
            command_id: facts.command_id.clone(),
            share_id: facts.share_id.clone(),
            source_id: facts.source_id.clone(),
            company_id: facts.company_id.clone(),
        }
    }
}

/// Consumed columns of one `STAGED_SOURCE_SQL` row.
#[derive(Clone, Debug, Eq, PartialEq)]
struct StagedSourceRow {
    checksum_sha256: String,
    media_type: String,
    bytes: i64,
    expected_target_version: Option<i64>,
    recovery_draft: i64,
    scope_matches: i64,
    image: Option<String>,
}

fn staged_row(row: &sqlx::postgres::PgRow) -> Result<StagedSourceRow, BusinessError> {
    Ok(StagedSourceRow {
        checksum_sha256: row.try_get("checksum_sha256").map_err(|_| corrupt())?,
        media_type: row.try_get("media_type").map_err(|_| corrupt())?,
        bytes: row.try_get("bytes").map_err(|_| corrupt())?,
        expected_target_version: row
            .try_get("expected_target_version")
            .map_err(|_| corrupt())?,
        recovery_draft: i64::from(
            row.try_get::<i32, _>("recovery_draft")
                .map_err(|_| corrupt())?,
        ),
        scope_matches: i64::from(
            row.try_get::<i32, _>("scope_matches")
                .map_err(|_| corrupt())?,
        ),
        image: row.try_get("image").map_err(|_| corrupt())?,
    })
}

async fn staged_source_on(
    connection: &mut PgConnection,
    scope: &StageScopeIds,
) -> Result<Option<StagedSourceRow>, BusinessError> {
    let row = sqlx::query(STAGED_SOURCE_SQL)
        .bind(scope.item_id.clone())
        .bind(scope.actor_id.clone())
        .bind(scope.object_key.clone())
        .bind(scope.name.clone())
        .bind(scope.upload_id.clone())
        .bind(scope.link_id.clone())
        .bind(scope.set_id.clone())
        .bind(scope.command_id.clone())
        .bind(scope.share_id.clone())
        .bind(scope.source_id.clone())
        .bind(scope.company_id.clone())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.map(|r| staged_row(&r)).transpose()
}

/// The recovery wire for one staged row, field for field.
fn recovery_wire(row: StagedSourceRow) -> PortalRecoveryStageWire {
    PortalRecoveryStageWire {
        scope_matches: row.scope_matches,
        recovery_draft: row.recovery_draft,
        checksum_sha256: row.checksum_sha256,
        media_type: row.media_type,
        bytes: row.bytes,
        expected_target_version: row.expected_target_version,
        image: row.image,
    }
}

fn stage_read_only() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENTS_READ_ONLY",
        "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
    )
}

fn stage_upload_frozen() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_UPLOAD_FREEZE",
        "File intake is briefly paused for storage reconciliation.",
    )
}

fn stage_scanner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_SCANNER_UNAVAILABLE",
        "File intake is unavailable until the malware scanner, current signatures, and preview tools are ready.",
    )
}

/// The retired readiness gate: intake refuses until the scanner is enabled
/// and ready and the preview tools are ready.
fn require_scan_ready(readiness: PortalScanReadiness) -> Result<(), BusinessError> {
    if !readiness.scanner_enabled || !readiness.scanner_ready || !readiness.preview_ready {
        return Err(stage_scanner_unavailable());
    }
    Ok(())
}

/// The retired post-staging scan verdict: only `available` proceeds;
/// `malware_rejected` is the caller's 422 and every other settled state
/// (pending, quarantined, scan error) is the 503.
fn require_scan_available(state: PortalScanState) -> Result<(), BusinessError> {
    match state {
        PortalScanState::Available => Ok(()),
        PortalScanState::MalwareRejected => Err(BusinessError::invalid(
            "LEGAL_UPLOAD_REJECTED",
            "The upload was rejected by malware scanning.",
        )),
        PortalScanState::Unavailable => Err(BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_SCAN_UNAVAILABLE",
            "The upload could not pass malware scanning.",
        )),
    }
}

fn stage_idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This upload key was already used for another file.",
    )
}

fn stage_version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_VERSION_CONFLICT",
        "The legal record changed after this upload was staged. Upload it again with a new key.",
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The retired `stagedVersion` gate: the existing staged draft must be the
/// exact scoped draft for these bytes at a safe-integer captured version,
/// and that version must still be the item version the caller staged
/// against. Returns the captured expected target version.
fn staged_expected_version(
    row: &StagedSourceRow,
    checksum: &str,
    media_type: &str,
    byte_len: usize,
    item_version: i64,
) -> Result<i64, BusinessError> {
    let expected = row.expected_target_version;
    if row.checksum_sha256 != checksum
        || row.media_type != media_type
        || row.bytes != byte_len as i64
        || row.scope_matches != 1
        || expected.is_none_or(|version| {
            !(-STAGE_MAX_SAFE_INTEGER..=STAGE_MAX_SAFE_INTEGER).contains(&version)
        })
    {
        return Err(stage_idempotency_conflict());
    }
    let expected = expected.expect("safe-integer gate above");
    if expected != item_version {
        return Err(stage_version_conflict());
    }
    Ok(expected)
}

/// The retired quota gate: `used + pending + bytes > limit` refuses, with
/// no allowance row leaving the limit at `Number.MAX_SAFE_INTEGER`.
fn storage_quota_refused(used: i64, pending: i64, bytes: i64, limit: Option<i64>) -> bool {
    let limit = i128::from(limit.unwrap_or(STAGE_MAX_SAFE_INTEGER));
    i128::from(used) + i128::from(pending) + i128::from(bytes) > limit
}

/// One exclusive quarantine put: stored and already-stored-identical both
/// proceed; the writer's refusal (different existing bytes, or a backend
/// failure) propagates unchanged.
async fn put_stage_bytes(
    store: &dyn PortalStageByteStore,
    key: &str,
    bytes: &[u8],
    media_type: &str,
    checksum: &str,
    now: i64,
) -> Result<(), BusinessError> {
    match store
        .put_once(key, bytes, media_type, checksum, now)
        .await?
    {
        PortalStagePutOutcome::Stored | PortalStagePutOutcome::AlreadyStored => Ok(()),
    }
}

/// Per-Holding Files staging owner (`stagePortalAttachment`): the intake
/// freeze gates, the scanner/preview readiness gate, the existing-draft
/// read and storage quota, the exclusive quarantined put, then one
/// transaction that re-reads the raced draft and writes the draft
/// set/link, upload intent, quarantined source, link upload, pending
/// scan, stored-original ledger and quarantine event, and finally the
/// synchronous scan-now attestation (on the already-staged replay path
/// too, exactly like the retired unconditional scan). Dispatch is the
/// verified Holding (`context_key`) and its composition-supplied stage
/// byte store.
pub struct PgPortalUploadStage {
    pools: BTreeMap<String, DatabasePool>,
    stores: BTreeMap<String, Arc<dyn PortalStageByteStore>>,
    clock: Arc<dyn Clock + Send + Sync>,
    identifiers: Arc<dyn PortalIdentifiers>,
    scan_now: Arc<dyn PortalScanNow>,
}

impl PgPortalUploadStage {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool, Arc<dyn PortalStageByteStore>)>,
        clock: Arc<dyn Clock + Send + Sync>,
        identifiers: Arc<dyn PortalIdentifiers>,
        scan_now: Arc<dyn PortalScanNow>,
    ) -> Result<Self, BusinessError> {
        let mut pools = BTreeMap::new();
        let mut stores = BTreeMap::new();
        for (holding_id, pool, store) in entries {
            if holding_id.is_empty()
                || pools.insert(holding_id.clone(), pool).is_some()
                || stores.insert(holding_id, store).is_some()
            {
                return Err(BusinessError::invalid(
                    "LEGAL_PORTAL_CONFIG_INVALID",
                    "Use exact distinct per-Holding portal pools.",
                ));
            }
        }
        if pools.is_empty() {
            return Err(BusinessError::invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct per-Holding portal pools.",
            ));
        }
        Ok(Self {
            pools,
            stores,
            clock,
            identifiers,
            scan_now,
        })
    }
}

impl PortalUploadStage for PgPortalUploadStage {
    fn stage<'a>(
        &'a self,
        input: &'a PortalStageInput<'a>,
    ) -> PortalFuture<'a, StagedPortalAttachment> {
        let pool = detail_pool(&self.pools, input.context_key);
        let store = self.stores.get(input.context_key).cloned();
        let clock = self.clock.clone();
        let identifiers = self.identifiers.clone();
        let scan_now = self.scan_now.clone();
        Box::pin(async move {
            if attachments_v2_read_only() {
                return Err(stage_read_only());
            }
            if attachment_uploads_frozen() {
                return Err(stage_upload_frozen());
            }
            require_scan_ready(scan_now.readiness().await?)?;
            if !valid_upload_media(input.media_type, input.bytes) {
                return Err(BusinessError::invalid(
                    "LEGAL_UPLOAD_TYPE",
                    "The file contents do not match the selected type.",
                ));
            }
            let pool = pool?;
            let store = store.ok_or_else(unavailable)?;
            let scope = StageScopeIds::for_stage(input);
            let checksum = sha256_hex(input.bytes);
            let byte_len = input.bytes.len();
            let item_version = input.item_version;
            let media_type = input.media_type.to_owned();
            let existing = {
                let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
                staged_source_on(&mut connection, &scope).await?
            };
            let expected_target_version = match &existing {
                Some(row) => {
                    staged_expected_version(row, &checksum, &media_type, byte_len, item_version)?
                }
                None => {
                    let company_id = scope.company_id.clone();
                    let used: i64 = sqlx::query_scalar(STAGED_USED_STORAGE_SQL)
                        .bind(company_id.clone())
                        .fetch_one(pool.raw())
                        .await
                        .map_err(|_| unavailable())?;
                    let pending: i64 = sqlx::query_scalar(STAGED_PENDING_STORAGE_SQL)
                        .bind(company_id.clone())
                        .bind(clock.now().get())
                        .fetch_one(pool.raw())
                        .await
                        .map_err(|_| unavailable())?;
                    let allowance: Option<i64> = sqlx::query_scalar(STORAGE_ALLOWANCE_SQL)
                        .bind(company_id)
                        .fetch_optional(pool.raw())
                        .await
                        .map_err(|_| unavailable())?;
                    if storage_quota_refused(used, pending, byte_len as i64, allowance) {
                        return Err(BusinessError::invalid(
                            "STORAGE_QUOTA",
                            "Company file storage is full.",
                        ));
                    }
                    put_stage_bytes(
                        &*store,
                        &scope.object_key,
                        input.bytes,
                        &media_type,
                        &checksum,
                        clock.now().get(),
                    )
                    .await?;
                    let now = clock.now().get();
                    let expires_at = now
                        .checked_add(ATTACHMENT_RESERVATION_MS)
                        .ok_or_else(unavailable)?;
                    let branch_id = input.branch_id.map(ToOwned::to_owned);
                    let department_id = input.department_id.map(ToOwned::to_owned);
                    let tx_scope = scope.clone();
                    let tx_checksum = checksum.clone();
                    let tx_media_type = media_type.clone();
                    PgUnitOfWork::new(pool)
                        .run::<_, BusinessError, _>(
                            TransactionOptions::default(),
                            move |connection| {
                                let scope = tx_scope.clone();
                                let checksum = tx_checksum.clone();
                                let media_type = tx_media_type.clone();
                                let identifiers = identifiers.clone();
                                let branch_id = branch_id.clone();
                                let department_id = department_id.clone();
                                Box::pin(async move {
                                    let connection = &mut *connection;
                                    if let Some(raced) =
                                        staged_source_on(connection, &scope).await?
                                    {
                                        return staged_expected_version(
                                            &raced,
                                            &checksum,
                                            &media_type,
                                            byte_len,
                                            item_version,
                                        )
                                        .map_err(PgTransactionError::Business);
                                    }
                                    let scan_id = format!("attachment-scan-{}", identifiers.next());
                                    let storage_id =
                                        format!("attachment-storage-{}", identifiers.next());
                                    let event_id =
                                        format!("attachment-event-{}", identifiers.next());
                                    let audience = serde_json::json!({
                                        "classification": STAGE_POLICY_CLASSIFICATION,
                                        "portalShareId": scope.share_id,
                                        "policyVersion": STAGE_POLICY_VERSION,
                                    })
                                    .to_string();
                                    sqlx::query(STAGE_DRAFT_SET_SQL)
                                        .bind(scope.set_id.clone())
                                        .bind(scope.company_id.clone())
                                        .bind(branch_id)
                                        .bind(department_id)
                                        .bind("legal_item")
                                        .bind(scope.item_id.clone())
                                        .bind("action")
                                        .bind(scope.command_id.clone())
                                        .bind("legal_portal_submission")
                                        .bind(item_version)
                                        .bind(STAGE_POLICY_VERSION)
                                        .bind(STAGE_POLICY_CLASSIFICATION)
                                        .bind(audience)
                                        .bind(STAGE_RETENTION_POLICY_KEY)
                                        .bind(STAGE_REQUIRED_COUNT)
                                        .bind(STAGE_MAX_FILES)
                                        .bind(scope.actor_id.clone())
                                        .bind(now)
                                        .bind(now)
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    sqlx::query(STAGE_DRAFT_LINK_SQL)
                                        .bind(scope.link_id.clone())
                                        .bind(scope.set_id.clone())
                                        .bind(scope.actor_id.clone())
                                        .bind(now)
                                        .bind(expires_at)
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    sqlx::query(STAGE_UPLOADED_INTENT_SQL)
                                        .bind(scope.upload_id.clone())
                                        .bind("legal_item")
                                        .bind(scope.item_id.clone())
                                        .bind("legal_portal_submission")
                                        .bind(scope.name.clone())
                                        .bind(media_type.clone())
                                        .bind(byte_len as i64)
                                        .bind(byte_len as i64)
                                        .bind(checksum.clone())
                                        .bind(scope.object_key.clone())
                                        .bind(scope.object_key.clone())
                                        .bind(scope.actor_id.clone())
                                        .bind(expires_at)
                                        .bind(now)
                                        .bind(now)
                                        .bind(item_version)
                                        .bind(scope.set_id.clone())
                                        .bind(scope.link_id.clone())
                                        .bind(scope.company_id.clone())
                                        .bind(media_type.clone())
                                        .bind(scope.object_key.clone())
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    sqlx::query(STAGE_QUARANTINED_SOURCE_SQL)
                                        .bind(scope.source_id.clone())
                                        .bind(scope.upload_id.clone())
                                        .bind("legal_item")
                                        .bind(scope.item_id.clone())
                                        .bind("legal_portal_submission")
                                        .bind(scope.object_key.clone())
                                        .bind(scope.name.clone())
                                        .bind(media_type.clone())
                                        .bind(byte_len as i64)
                                        .bind(checksum.clone())
                                        .bind(scope.actor_id.clone())
                                        .bind(now)
                                        .bind(scope.company_id.clone())
                                        .bind(media_type.clone())
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    sqlx::query(STAGE_LINK_UPLOAD_SQL)
                                        .bind(scope.upload_id.clone())
                                        .bind(scope.source_id.clone())
                                        .bind(scope.link_id.clone())
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    sqlx::query(STAGE_PENDING_SCAN_SQL)
                                        .bind(scan_id)
                                        .bind(scope.source_id.clone())
                                        .bind(now)
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    sqlx::query(STAGE_STORED_ORIGINAL_SQL)
                                        .bind(storage_id)
                                        .bind(scope.company_id.clone())
                                        .bind(scope.source_id.clone())
                                        .bind(scope.object_key.clone())
                                        .bind(byte_len as i64)
                                        .bind(now)
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    let details = serde_json::json!({
                                        "checksum": checksum,
                                        "bytes": byte_len,
                                        "detectedMediaType": media_type,
                                        "portalShareId": scope.share_id,
                                    })
                                    .to_string();
                                    sqlx::query(STAGE_QUARANTINE_EVENT_SQL)
                                        .bind(event_id)
                                        .bind(scope.company_id.clone())
                                        .bind(scope.source_id.clone())
                                        .bind(scope.link_id.clone())
                                        .bind(scope.set_id.clone())
                                        .bind(scope.actor_id.clone())
                                        .bind("file.quarantined")
                                        .bind(details)
                                        .bind(now)
                                        .execute(&mut *connection)
                                        .await
                                        .map_err(|_| unavailable())?;
                                    Ok(item_version)
                                })
                            },
                        )
                        .await
                        .map_err(store_business)?
                }
            };
            require_scan_available(
                scan_now
                    .scan_now(input.context_key, &scope.source_id)
                    .await?,
            )?;
            Ok(StagedPortalAttachment {
                set_id: scope.set_id.clone(),
                link_id: scope.link_id.clone(),
                source_id: scope.source_id.clone(),
                object_key: scope.object_key.clone(),
                checksum,
                media_type,
                bytes: byte_len as i64,
                expected_target_version,
            })
        })
    }
}

/// Per-Holding transactional upload binding store (see
/// `PortalUploadStore`); staging itself stays with the Files port.
pub struct PgPortalUploadStore {
    pools: BTreeMap<String, DatabasePool>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgPortalUploadStore {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool)>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            clock,
        })
    }
}

impl PortalUploadStore for PgPortalUploadStore {
    fn receipt<'a>(
        &'a self,
        context_key: &'a str,
        key: &'a str,
        actor_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalReceipt>> {
        let pool = detail_pool(&self.pools, context_key);
        let key = key.to_owned();
        let actor_id = actor_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let row = sqlx::query(UPLOAD_RECEIPT_SQL)
                .bind(key)
                .bind(actor_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| {
                Ok(PortalReceipt {
                    request_hash: r.try_get("request_hash").map_err(|_| corrupt())?,
                    result_json: r.try_get("result_json").map_err(|_| corrupt())?,
                })
            })
            .transpose()
        })
    }

    fn execute<'a>(&'a self, input: &'a PortalUploadInput) -> PortalFuture<'a, serde_json::Value> {
        let pool = detail_pool(&self.pools, &input.context_key);
        let clock = self.clock.clone();
        let input = input.clone();
        Box::pin(async move {
            let pool = pool?;
            let now = clock.now().get();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let input = input.clone();
                    Box::pin(async move {
                        let connection = &mut *connection;
                        let first =
                            share_full_on(connection, &input.actor, &input.share_id).await?;
                        lock_company(connection, &first.company_id).await?;
                        let current =
                            share_full_on(connection, &input.actor, &input.share_id).await?;
                        let Some(staged) = &input.staged else {
                            if current.company_id != first.company_id
                                || current.item_id != first.item_id
                                || current.document_id != first.document_id
                            {
                                return Err(PgTransactionError::Business(BusinessError::new(
                                    FailureKind::Conflict,
                                    "LEGAL_SHARE_CHANGED",
                                    "The original shared upload source changed.",
                                )));
                            }
                            let prior = receipt_on(connection, &input.key).await?;
                            let Some(prior) = prior.filter(|row| {
                                row.user_id == input.actor.user_id
                            }) else {
                                return Err(PgTransactionError::Business(store_invalid("Upload key conflict.")));
                            };
                            if prior.request_hash != input.digest {
                                return Err(PgTransactionError::Business(store_invalid("Upload key conflict.")));
                            }
                            return parse_result(&prior.result_json).map_err(PgTransactionError::Business);
                        };
                        if !enabled_on(connection, &current.company_id).await? {
                            return Err(PgTransactionError::Business(store_invalid("Legal is read-only.")));
                        }
                        if let Some(prior) = receipt_on(connection, &input.key).await? {
                            if prior.user_id == input.actor.user_id
                                && prior.request_hash == input.digest
                            {
                                return parse_result(&prior.result_json).map_err(PgTransactionError::Business);
                            }
                            return Err(PgTransactionError::Business(store_invalid("Upload key conflict.")));
                        }
                        if current.item_version != staged.expected_target_version {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::Conflict,
                                "LEGAL_VERSION_CONFLICT",
                                "The legal record changed while the upload was being scanned. Upload it again.",
                            )));
                        }
                        sqlx::query(EXTERNAL_UPLOAD_SQL)
                            .bind(input.key.clone())
                            .bind(input.share_id.clone())
                            .bind(staged.object_key.clone())
                            .bind(staged.checksum.clone())
                            .bind(input.name.clone())
                            .bind(input.media_type.clone())
                            .bind(staged.bytes)
                            .bind(input.actor.user_id.clone())
                            .bind(now)
                            .bind(staged.link_id.clone())
                            .bind(staged.source_id.clone())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        execute_one(
                            sqlx::query(BIND_LINK_SQL)
                                .bind(now)
                                .bind(input.key.clone())
                                .bind(staged.link_id.clone())
                                .bind(staged.source_id.clone())
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?,
                        )?;
                        execute_one(
                            sqlx::query(BIND_SET_SQL)
                                .bind(now)
                                .bind(input.key.clone())
                                .bind(now)
                                .bind(staged.set_id.clone())
                                .bind(staged.expected_target_version)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?,
                        )?;
                        let advanced = sqlx::query(ADVANCE_UPLOAD_SQL)
                            .bind(now)
                            .bind(current.item_id.clone())
                            .bind(current.company_id.clone())
                            .bind(staged.expected_target_version)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        if advanced.rows_affected() != 1 {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::Conflict,
                                "LEGAL_VERSION_CONFLICT",
                                "The legal record changed while the upload was being scanned. Upload it again.",
                            )));
                        }
                        let binding = serde_json::json!({
                            "bindingType": "legal_portal_submission",
                            "bindingId": input.key,
                            "portalShareId": input.share_id,
                        })
                        .to_string();
                        sqlx::query(BIND_EVENT_SQL)
                            .bind(format!("attachment-bind-{}", input.key))
                            .bind(current.company_id.clone())
                            .bind(staged.source_id.clone())
                            .bind(staged.link_id.clone())
                            .bind(staged.set_id.clone())
                            .bind(input.actor.user_id.clone())
                            .bind("set.bound")
                            .bind(binding)
                            .bind(now)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        sqlx::query(UPLOAD_EVENT_SQL)
                            .bind(input.upload_event_id.clone())
                            .bind(input.actor.user_id.clone())
                            .bind(format!(
                                "{} · {}",
                                input.name, staged.checksum
                            ))
                            .bind(now)
                            .bind(current.item_id.clone())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        sqlx::query(RECEIPT_INSERT_SQL)
                            .bind(input.key.clone())
                            .bind(input.actor.user_id.clone())
                            .bind(input.digest.clone())
                            .bind(serde_json::json!({"id": input.key}).to_string())
                            .bind(now)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        write_audit_outbox(
                            connection,
                            &input.actor,
                            &current.item_id,
                            &input.key,
                            "upload",
                            &input.audit_id,
                            &input.outbox_id,
                            now,
                        )
                        .await?;
                        Ok(serde_json::json!({"id": input.key}))
                    })
                })
                .await
                .map_err(store_business)
        })
    }
}

/// Per-Holding recovery reader: the key-scoped receipt read over its fixed
/// statement, and the staged-source read (`RD_FILES_LEGAL_PORTAL_STAGED`)
/// byte-for-byte on the verified Holding's pool.
pub struct PgPortalUploadRecoverySource {
    pools: BTreeMap<String, DatabasePool>,
}

impl PgPortalUploadRecoverySource {
    pub fn for_holdings(entries: Vec<(String, DatabasePool)>) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
        })
    }
}

impl PortalUploadRecoverySource for PgPortalUploadRecoverySource {
    fn receipt_by_key<'a>(
        &'a self,
        context_key: &'a str,
        key: &'a str,
    ) -> PortalFuture<'a, Option<PortalRecoveryReceipt>> {
        let pool = detail_pool(&self.pools, context_key);
        let key = key.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let row = sqlx::query(COMMAND_RECEIPT_SQL)
                .bind(key)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| {
                Ok(PortalRecoveryReceipt {
                    user_id: r.try_get("user_id").map_err(|_| corrupt())?,
                    request_hash: r.try_get("request_hash").map_err(|_| corrupt())?,
                    result_json: r.try_get("result_json").map_err(|_| corrupt())?,
                })
            })
            .transpose()
        })
    }

    fn stage_source<'a>(
        &'a self,
        facts: &'a PortalRecoveryStageFacts,
    ) -> PortalFuture<'a, Option<PortalRecoveryStageWire>> {
        let pool = detail_pool(&self.pools, &facts.context_key);
        let scope = StageScopeIds::for_recovery(facts);
        Box::pin(async move {
            let pool = pool?;
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            let row = staged_source_on(&mut connection, &scope).await?;
            Ok(row.map(recovery_wire))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_list_statement_is_fixed_read_only_and_two_bind() {
        assert_eq!(
            SHARES_SQL,
            concat!(
                "SELECT s.id,s.document_id,s.expires_at,s.user_id,d.name,d.version,d.checksum ",
                "FROM legal_shares s JOIN legal_items i ON i.id=s.item_id ",
                "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
                "WHERE TRUE AND lower(s.email)=$1 AND (s.user_id IS NULL OR s.user_id=$2) ",
                "AND s.revoked_at IS NULL ",
                "AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint ",
                "ORDER BY s.created_at DESC LIMIT 100"
            )
        );
        assert_eq!(SHARES_SQL.matches('$').count(), 2);
        assert!(SHARES_SQL.contains("lower(s.email)=$1"));
        assert!(SHARES_SQL.contains("s.user_id=$2"));
        assert!(SHARES_SQL.contains("s.revoked_at IS NULL"));
        assert!(
            SHARES_SQL
                .contains("s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
        );
        assert!(SHARES_SQL.ends_with("ORDER BY s.created_at DESC LIMIT 100"));
        for write in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
            "pg_advisory",
        ] {
            assert!(!SHARES_SQL.contains(write), "{write}");
        }
        assert!(super::super::PURCHASE_PREDICATE_OPEN == "TRUE");
    }

    #[test]
    fn detail_statements_are_fixed_reads_with_bound_parameters() {
        assert!(SHARE_DETAIL_SQL.contains("s.id=$1 AND lower(s.email)=$2"));
        assert!(SHARE_DETAIL_SQL.contains("s.user_id=$3"));
        assert!(SHARE_DETAIL_SQL.contains("s.revoked_at IS NULL"));
        assert_eq!(
            RETENTION_FROZEN_SQL,
            "SELECT 1 FROM legal_destructions WHERE item_id=$1 AND state IN ('executing','completed')"
        );
        assert_eq!(
            DOCUMENT_SUMMARY_SQL,
            "SELECT id,name,body,version,checksum,media_type FROM legal_documents WHERE id=$1"
        );
        assert!(COMMENTS_SQL.contains("visibility='external'"));
        assert!(COMMENTS_SQL.ends_with("ORDER BY created_at LIMIT 100"));
        assert!(ENVELOPES_SQL.contains("s.state signer_state"));
        assert!(ENVELOPES_SQL.ends_with("ORDER BY e.created_at DESC LIMIT 10"));
        assert!(BILLING_SQL.ends_with("ORDER BY updated_at DESC LIMIT 100"));
        for sql in [
            SHARE_DETAIL_SQL,
            RETENTION_FROZEN_SQL,
            DOCUMENT_SUMMARY_SQL,
            COMMENTS_SQL,
            ENVELOPES_SQL,
            BILLING_SQL,
        ] {
            for write in [
                "INSERT INTO",
                "DELETE FROM",
                "UPDATE ",
                "FOR UPDATE",
                "LOCK TABLE",
            ] {
                assert!(!sql.contains(write), "{write} in {sql}");
            }
        }
    }

    #[test]
    fn detail_view_statement_is_the_fixed_portal_view_access_insert() {
        assert_eq!(
            DETAIL_VIEW_SQL,
            concat!(
                "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) ",
                "VALUES($1,$2,$3,$4,'portal.view',$5)"
            )
        );
        assert_eq!(DETAIL_VIEW_SQL.matches('$').count(), 5);
        assert!(DETAIL_VIEW_SQL.contains("'portal.view'"));
        assert!(!DETAIL_VIEW_SQL.contains("company_id"));
    }

    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
            erpx_platform_shared_server::public::TimestampMillis::new(self.0)
        }
    }

    struct FixedIdentifiers;
    impl PortalIdentifiers for FixedIdentifiers {
        fn next(&self) -> String {
            "event-1".into()
        }
    }

    #[test]
    fn detail_audit_for_holdings_rejects_an_empty_dispatch_table() {
        let result = PgPortalDetailAudit::for_holdings(
            Vec::new(),
            Arc::new(FixedClock(7)),
            Arc::new(FixedIdentifiers),
        );
        assert!(matches!(result, Err(error) if error.code == "LEGAL_PORTAL_CONFIG_INVALID"));
    }

    #[test]
    fn download_statements_are_fixed_with_exact_binds() {
        assert_eq!(
            DOWNLOAD_SQL,
            concat!(
                "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) ",
                "VALUES($1,$2,$3,$4,'portal.download',$5)"
            )
        );
        assert_eq!(DOWNLOAD_SQL.matches('$').count(), 5);
        assert!(FILE_READABLE_SQL.contains("l.id=$1 AND l.state='bound'"));
        assert!(FILE_READABLE_SQL.contains("s.company_id=$2 AND s.target_type='legal_item'"));
        assert!(FILE_READABLE_SQL.contains("s.target_id=$3 AND s.purpose_key=$4"));
        assert!(FILE_READABLE_SQL.contains("a.source_state='available'"));
        assert!(FILE_READABLE_SQL.contains("l.attachment_id"));
        assert!(FILE_READABLE_SQL.contains("a.object_key"));
        assert!(FILE_READABLE_SQL.contains("a.checksum_sha256"));
        assert_eq!(FILE_READABLE_SQL.matches('$').count(), 4);
        for (sql, binds) in [
            (FILE_ALLOWED_SQL, 6),
            (FILE_DENIED_SQL, 7),
            (FILE_DENIED_ATTACHMENT_SQL, 4),
        ] {
            assert_eq!(sql.matches('$').count(), binds, "{sql}");
        }
        assert!(FILE_ALLOWED_SQL.contains("'original','allowed'"));
        assert!(FILE_DENIED_SQL.contains("'original','denied'"));
        assert!(FILE_DENIED_SQL.contains("outcome,reason,created_at"));
        assert!(FILE_DENIED_ATTACHMENT_SQL.contains("l.attachment_id"));
        assert!(!FILE_DENIED_ATTACHMENT_SQL.contains("source_state"));
    }

    #[test]
    fn download_audit_for_holdings_rejects_an_empty_dispatch_table() {
        let result = PgPortalDownloadAudit::for_holdings(
            Vec::new(),
            Arc::new(FixedClock(7)),
            Arc::new(FixedIdentifiers),
        );
        assert!(matches!(result, Err(error) if error.code == "LEGAL_PORTAL_CONFIG_INVALID"));
    }

    #[test]
    fn file_bytes_for_holdings_rejects_an_empty_dispatch_table() {
        let result = PgPortalFileBytes::for_holdings(
            Vec::new(),
            Arc::new(FixedClock(7)),
            Arc::new(FixedIdentifiers),
        );
        assert!(matches!(result, Err(error) if error.code == "LEGAL_PORTAL_CONFIG_INVALID"));
    }

    #[test]
    fn preference_actor_carries_the_verified_recipient_authority() {
        let actor = preference_actor(&PortalSaveInput {
            user_id: "user-1".into(),
            session_id: "session-1".into(),
            email: "reader@example.test".into(),
            audience: Some("holding:development:h001:legal.example.test".into()),
            environment: Some("development".into()),
            surface: "legal_portal".into(),
            context_key: "holding-1".into(),
            pinned_ids: None,
            expected_version: 0,
            available_ids: Vec::new(),
            request_key: "key-1".into(),
        });
        assert!(actor.verified_recipient);
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.session_id, "session-1");
        assert_eq!(actor.email.as_deref(), Some("reader@example.test"));
        assert_eq!(
            actor.audience.as_deref(),
            Some("holding:development:h001:legal.example.test")
        );
        assert_eq!(actor.environment.as_deref(), Some("development"));
    }

    #[test]
    fn save_reasserts_around_the_deferred_flush() {
        let source = include_str!("postgres.rs");
        // Scoped to the preference save impl: the snapshot unit asserts
        // the same authority function on its own path (see
        // `snapshot_unit_images_around_detail_and_asserts_before_commit`).
        let start = source
            .find("impl PortalPreferences for PgPortalPreferences")
            .expect("preferences impl");
        let end = source
            .find("/// Full share row behind download/command/upload")
            .expect("preferences impl end");
        let unit = &source[start..end];
        let at = |needle: &str| unit.find(needle).expect(needle);
        let asserts: Vec<usize> = unit
            .match_indices(concat!("assert_session_preference_authority", "("))
            .map(|(index, _)| index)
            .collect();
        // The two in-transaction assertions (the import carries no call paren).
        assert_eq!(asserts.len(), 2, "{asserts:?}");
        let lock = at("LOCK TABLE session IN EXCLUSIVE MODE");
        let save = at(".save(&mut *connection, &input, now)");
        let flush = at("sqlx::query(\"SET CONSTRAINTS ALL IMMEDIATE\")");
        assert!(lock < asserts[0] && asserts[0] < save, "first re-assert");
        assert!(save < flush && flush < asserts[1], "deferred re-assert");
    }

    #[test]
    fn action_statements_are_fixed_with_exact_binds() {
        assert!(SHARE_FULL_SQL.contains("s.id=$1 AND lower(s.email)=$2"));
        assert!(SHARE_FULL_SQL.contains("i.version AS item_version"));
        assert_eq!(
            DOCUMENT_SQL,
            "SELECT id,name,object_key,attachment_link_id FROM legal_documents WHERE id=$1"
        );
        assert_eq!(
            LOCK_SQL,
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
        assert_eq!(
            UPLOAD_RECEIPT_SQL,
            "SELECT request_hash,result_json FROM legal_portal_receipts WHERE id=$1 AND user_id=$2"
        );
        // Recovery judges the receipt owner itself, so its read is key-scoped.
        assert_eq!(
            COMMAND_RECEIPT_SQL,
            "SELECT user_id,request_hash,result_json FROM legal_portal_receipts WHERE id=$1"
        );
        assert!(ACCEPT_SQL.contains("UPDATE legal_shares SET user_id=$1"));
        assert!(COMMENT_SQL.contains("visibility,created_by,created_at"));
        assert!(COMMENT_SQL.contains("'external'"));
        assert!(COUNSEL_ENTRY_SQL.contains("'counsel_entry'"));
        assert!(COUNSEL_ENTRY_SQL.contains("$5::jsonb"));
        assert!(COUNSEL_HISTORY_SQL.contains("'External counsel submission'"));
        assert!(ACTIONABLE_ENVELOPE_SQL.contains("e.state='sent' AND s.state='pending'"));
        assert!(SIGNER_VIEW_SQL.contains("UPDATE legal_signers SET viewed_at=$1"));
        assert!(INTERACTION_EVENT_SQL.contains("SELECT $1,id,$2,$3,$4,version,$5"));
        assert_eq!(
            RECEIPT_INSERT_SQL,
            "INSERT INTO legal_portal_receipts VALUES($1,$2,$3,$4,$5)"
        );
        assert!(AUDIT_SQL.contains("assignment_id,action,record_type"));
        assert!(OUTBOX_SQL.contains("legal.portal") || OUTBOX_SQL.contains("event_type"));
        assert!(EXTERNAL_UPLOAD_SQL.contains("attachment_link_id,attachment_source_id"));
        assert!(BIND_LINK_SQL.contains("binding_type='legal_portal_submission'"));
        assert!(BIND_LINK_SQL.contains("state='draft' AND attachment_id=$4"));
        assert!(BIND_SET_SQL.contains("expected_target_version=$5"));
        assert!(ADVANCE_UPLOAD_SQL.contains("company_id=$3 AND version=$4"));
        assert!(BIND_EVENT_SQL.contains("INSERT INTO attachment_events"));
        assert!(UPLOAD_EVENT_SQL.contains("'portal.upload'"));
        for (sql, binds) in [
            (SHARE_FULL_SQL, 3),
            (DOCUMENT_SQL, 1),
            (LOCK_SQL, 1),
            (COMMAND_RECEIPT_SQL, 1),
            (UPLOAD_RECEIPT_SQL, 2),
            (ENABLED_SQL, 1),
            (ACCEPT_SQL, 2),
            (COMMENT_SQL, 6),
            (COUNSEL_ENTRY_SQL, 8),
            (COUNSEL_HISTORY_SQL, 6),
            (ADVANCE_ITEM_SQL, 2),
            (ACTIONABLE_ENVELOPE_SQL, 5),
            (SIGNER_VIEW_SQL, 3),
            (INTERACTION_EVENT_SQL, 6),
            (RECEIPT_INSERT_SQL, 5),
            (ITEM_SQL, 1),
            (AUDIT_SQL, 11),
            (OUTBOX_SQL, 8),
            (EXTERNAL_UPLOAD_SQL, 11),
            (BIND_LINK_SQL, 4),
            (BIND_SET_SQL, 5),
            (ADVANCE_UPLOAD_SQL, 4),
            (BIND_EVENT_SQL, 9),
            (UPLOAD_EVENT_SQL, 5),
        ] {
            assert_eq!(sql.matches('$').count(), binds, "{sql}");
        }
    }

    #[test]
    fn snapshot_image_statement_is_fixed_with_six_binds_in_retired_order() {
        assert!(SNAPSHOT_IMAGE_SQL.starts_with("SELECT COALESCE(jsonb_agg(jsonb_build_object("));
        assert!(SNAPSHOT_IMAGE_SQL.contains(")::text image "));
        assert!(SNAPSHOT_IMAGE_SQL.contains("signer.user_id=$1"));
        assert!(SNAPSHOT_IMAGE_SQL.contains("entry.created_by=$2"));
        assert!(SNAPSHOT_IMAGE_SQL.contains("lower(s.email)=$3"));
        assert!(SNAPSHOT_IMAGE_SQL.contains("s.user_id=$4"));
        assert!(SNAPSHOT_IMAGE_SQL.contains("($5::text IS NULL OR s.id=$6)"));
        assert!(SNAPSHOT_IMAGE_SQL.ends_with("AND TRUE"));
        assert_eq!(SNAPSHOT_IMAGE_SQL.matches('$').count(), 6);
        for write in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "LOCK TABLE",
        ] {
            assert!(!SNAPSHOT_IMAGE_SQL.contains(write), "{write}");
        }
        assert_eq!(snapshot_image_sql("TRUE").unwrap(), SNAPSHOT_IMAGE_SQL);
        use super::super::domain::{PortalPurchaseFragments, portal_purchase_predicate};
        let probe =
            "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))";
        let fragments = PortalPurchaseFragments {
            contracts: probe.into(),
            matters: probe.into(),
            obligations: probe.into(),
            documents: probe.into(),
            access: probe.into(),
            scheduled: "TRUE".into(),
        };
        let predicate = portal_purchase_predicate("i", &fragments).unwrap();
        let enforced = snapshot_image_sql(&predicate).unwrap();
        assert!(
            enforced.ends_with(&format!("AND {predicate}")),
            "{enforced}"
        );
        assert!(!enforced.ends_with("AND TRUE"));
        assert_eq!(enforced.matches('$').count(), 6);
        assert_eq!(
            snapshot_image_sql("TRUE OR 1=1").unwrap_err().code,
            "LEGAL_PORTAL_READ_UNAVAILABLE"
        );
    }

    #[test]
    fn snapshot_unit_images_around_detail_and_asserts_before_commit() {
        let source = include_str!("postgres.rs");
        let start = source
            .find("impl PortalSnapshotSource for PgPortalSnapshotSource")
            .expect("snapshot impl");
        let end = source
            .find("/// The existing quick-access preference SQL")
            .expect("snapshot impl end");
        let unit = &source[start..end];
        let at = |needle: &str| unit.find(needle).expect(needle);
        let images: Vec<usize> = unit
            .match_indices(concat!("snapshot_image_on(&mut *", "connection"))
            .map(|(index, _)| index)
            .collect();
        assert_eq!(images.len(), 2, "{images:?}");
        let view = at("sqlx::query(DETAIL_VIEW_SQL)");
        let assert_at = at(concat!("assert_session_preference_authority", "("));
        assert!(
            images[0] < view && view < images[1],
            "image-detail-audit-image"
        );
        assert!(images[1] < assert_at, "session assert before commit");
    }

    #[test]
    fn enforced_builders_splice_only_the_where_slot_with_identical_binds() {
        use super::super::domain::{PortalPurchaseFragments, portal_purchase_predicate};
        assert_eq!(shares_sql("TRUE").unwrap(), SHARES_SQL);
        assert_eq!(share_detail_sql("TRUE").unwrap(), SHARE_DETAIL_SQL);
        assert_eq!(share_full_sql("TRUE").unwrap(), SHARE_FULL_SQL);
        let probe =
            "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))";
        let fragments = PortalPurchaseFragments {
            contracts: probe.into(),
            matters: probe.into(),
            obligations: probe.into(),
            documents: probe.into(),
            access: probe.into(),
            scheduled: "TRUE".into(),
        };
        let enforced = portal_purchase_predicate("i", &fragments).unwrap();
        for (built, open, binds) in [
            (shares_sql(&enforced).unwrap(), SHARES_SQL, 2),
            (share_detail_sql(&enforced).unwrap(), SHARE_DETAIL_SQL, 3),
            (share_full_sql(&enforced).unwrap(), SHARE_FULL_SQL, 3),
        ] {
            assert!(built.contains(&format!("WHERE {enforced} AND")), "{built}");
            assert!(!built.contains("WHERE TRUE AND"), "{built}");
            assert_eq!(built.matches(&enforced).count(), 1, "{built}");
            assert_eq!(built.matches('$').count(), binds, "{built}");
            // Everything after the purchase slot is the open statement tail.
            let tail = open.splitn(2, "WHERE TRUE AND").nth(1).unwrap();
            assert!(built.ends_with(tail), "{built}");
        }
        for invalid in [
            "TRUE OR 1=1",
            "TRUE; DROP TABLE legal_shares",
            "EXISTS(SELECT 1) AND TRUE; DELETE FROM legal_shares",
            "",
        ] {
            for build in [shares_sql, share_detail_sql, share_full_sql] {
                assert_eq!(
                    build(invalid).unwrap_err().code,
                    "LEGAL_PORTAL_READ_UNAVAILABLE"
                );
            }
        }
    }

    #[test]
    fn staged_source_statement_is_byte_for_byte_the_files_read() {
        assert_eq!(
            STAGED_SOURCE_SQL,
            concat!(
                "SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes,s.expected_target_version,\n ",
                "CASE WHEN s.state='draft' AND l.state='draft' AND i.status='ready' AND a.source_state='available' AND a.revoked_at IS NULL THEN 1 ELSE 0 END recovery_draft,\n ",
                "jsonb_build_object('source',to_jsonb(a),'upload',to_jsonb(i),'link',to_jsonb(l),'set',to_jsonb(s))::text image,\n ",
                "CASE WHEN a.owner_type='legal_item' AND a.owner_id=$1 AND a.purpose='legal_portal_submission' AND a.created_by=$2 AND a.object_key=$3 AND a.original_name=$4\n",
                "  AND i.id=$5 AND i.company_id=a.company_id AND i.owner_type=a.owner_type AND i.owner_id=a.owner_id AND i.purpose=a.purpose\n",
                "  AND i.created_by=a.created_by AND i.owner_version=s.expected_target_version AND i.final_key=a.object_key AND i.original_name=a.original_name\n",
                "  AND i.attachment_set_id=s.id AND i.attachment_link_id=l.id\n",
                "  AND l.id=$6 AND l.created_by=a.created_by AND l.attachment_id=a.id\n",
                "  AND s.id=$7 AND s.company_id=a.company_id AND s.target_type=a.owner_type AND s.target_id=a.owner_id\n",
                "  AND s.component_kind='action' AND s.component_ref=$8 AND s.purpose_key=a.purpose AND s.created_by=a.created_by\n",
                "  AND s.audience_json::jsonb->>'portalShareId'=$9 THEN 1 ELSE 0 END scope_matches\n",
                " FROM attachments a LEFT JOIN upload_intents i ON i.id=a.upload_id\n",
                " LEFT JOIN attachment_links l ON l.id=i.attachment_link_id LEFT JOIN attachment_sets s ON s.id=l.set_id\n",
                " WHERE a.id=$10 AND a.company_id=$11"
            )
        );
        assert_eq!(STAGED_SOURCE_SQL.matches('$').count(), 11);
        assert!(
            STAGED_SOURCE_SQL.contains("s.state='draft' AND l.state='draft' AND i.status='ready'")
        );
        assert!(STAGED_SOURCE_SQL.contains("s.audience_json::jsonb->>'portalShareId'=$9"));
        assert!(STAGED_SOURCE_SQL.ends_with("WHERE a.id=$10 AND a.company_id=$11"));
        for write in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "LOCK TABLE",
        ] {
            assert!(!STAGED_SOURCE_SQL.contains(write), "{write}");
        }
    }

    #[test]
    fn stage_write_and_quota_statements_are_fixed_with_exact_binds() {
        assert_eq!(
            STAGED_USED_STORAGE_SQL,
            "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger WHERE company_id=$1 AND state IN ('reserved','stored')"
        );
        assert_eq!(
            STAGED_PENDING_STORAGE_SQL,
            "SELECT COALESCE(sum(declared_bytes),0)::bigint FROM upload_intents WHERE company_id=$1 AND status='pending' AND expires_at>$2"
        );
        assert_eq!(
            STORAGE_ALLOWANCE_SQL,
            "SELECT storage_bytes FROM beta_policy WHERE company_id=$1"
        );
        assert_eq!(
            STAGE_DRAFT_LINK_SQL,
            "INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at) VALUES($1,$2,'draft',$3,$4,$5)"
        );
        assert_eq!(
            STAGE_LINK_UPLOAD_SQL,
            "UPDATE attachment_links SET upload_intent_id=$1,attachment_id=$2 WHERE id=$3"
        );
        assert_eq!(
            STAGE_PENDING_SCAN_SQL,
            "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) VALUES($1,$2,1,'pending',$3)"
        );
        assert_eq!(
            STAGE_STORED_ORIGINAL_SQL,
            "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'original',$4,$5,'stored',$6)"
        );
        assert_eq!(
            STAGE_QUARANTINE_EVENT_SQL,
            "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"
        );
        assert!(STAGE_DRAFT_SET_SQL.starts_with("INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,retention_policy_key,required_count,max_files,state,"));
        assert!(STAGE_DRAFT_SET_SQL.contains("'draft',$17,$18,$19)"));
        assert!(
            STAGE_UPLOADED_INTENT_SQL
                .contains("'uploaded',$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)")
        );
        assert!(
            STAGE_QUARANTINED_SOURCE_SQL.contains("1,$7,$8,$9,$10,$11,$12,$13,$14,'quarantined')")
        );
        for (sql, binds) in [
            (STAGED_USED_STORAGE_SQL, 1),
            (STAGED_PENDING_STORAGE_SQL, 2),
            (STORAGE_ALLOWANCE_SQL, 1),
            (STAGE_DRAFT_SET_SQL, 19),
            (STAGE_DRAFT_LINK_SQL, 5),
            (STAGE_UPLOADED_INTENT_SQL, 21),
            (STAGE_QUARANTINED_SOURCE_SQL, 14),
            (STAGE_LINK_UPLOAD_SQL, 3),
            (STAGE_PENDING_SCAN_SQL, 3),
            (STAGE_STORED_ORIGINAL_SQL, 6),
            (STAGE_QUARANTINE_EVENT_SQL, 9),
        ] {
            assert_eq!(sql.matches('$').count(), binds, "{sql}");
        }
    }

    fn stage_input(bytes: &[u8]) -> PortalStageInput<'_> {
        PortalStageInput {
            context_key: "holding-1",
            actor_id: "user-1",
            company_id: "company-1",
            branch_id: Some("branch-1"),
            department_id: None,
            item_id: "item-1",
            item_version: 3,
            share_id: "share-1",
            name: "Reply.pdf",
            media_type: "application/pdf",
            bytes,
            key: "8f3b2c1e-4a5d-4e6f-9a0b-1c2d3e4f5a6b",
        }
    }

    #[test]
    fn stage_scope_derives_the_retired_ids_object_key_and_checksum() {
        let input = stage_input(b"%PDF-1.7");
        let scope = StageScopeIds::for_stage(&input);
        let key = "8f3b2c1e-4a5d-4e6f-9a0b-1c2d3e4f5a6b";
        assert_eq!(scope.set_id, format!("attachment-set-legal-portal-{key}"));
        assert_eq!(scope.link_id, format!("attachment-link-legal-portal-{key}"));
        assert_eq!(
            scope.upload_id,
            format!("attachment-upload-legal-portal-{key}")
        );
        assert_eq!(
            scope.source_id,
            format!("attachment-attachment-upload-legal-portal-{key}")
        );
        assert_eq!(
            scope.object_key,
            format!(
                "legal/company-1/item-1/quarantine/attachment-upload-legal-portal-{key}/original"
            )
        );
        assert_eq!(scope.command_id, key);
        assert_eq!(scope.share_id, "share-1");
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    fn staged_test_row(checksum: &str) -> StagedSourceRow {
        StagedSourceRow {
            checksum_sha256: checksum.to_owned(),
            media_type: "application/pdf".into(),
            bytes: 8,
            expected_target_version: Some(3),
            recovery_draft: 1,
            scope_matches: 1,
            image: Some("img".into()),
        }
    }

    #[test]
    fn staged_version_gates_match_the_retired_stage() {
        let checksum = sha256_hex(b"%PDF-1.7");
        let row = staged_test_row(&checksum);
        assert_eq!(
            staged_expected_version(&row, &checksum, "application/pdf", 8, 3).unwrap(),
            3
        );
        let conflict = |mutate: &dyn Fn(&mut StagedSourceRow)| {
            let mut row = staged_test_row(&checksum);
            mutate(&mut row);
            staged_expected_version(&row, &checksum, "application/pdf", 8, 3).unwrap_err()
        };
        assert_eq!(
            conflict(&|row| row.checksum_sha256 = "other".into()).code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(
            conflict(&|row| row.media_type = "image/png".into()).code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(conflict(&|row| row.bytes = 9).code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            conflict(&|row| row.scope_matches = 0).code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(
            conflict(&|row| row.expected_target_version = None).code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(
            conflict(&|row| row.expected_target_version = Some(STAGE_MAX_SAFE_INTEGER + 1)).code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(
            conflict(&|row| row.expected_target_version = Some(-STAGE_MAX_SAFE_INTEGER - 1)).code,
            "IDEMPOTENCY_CONFLICT"
        );
        let moved = staged_expected_version(
            &staged_test_row(&checksum),
            &checksum,
            "application/pdf",
            8,
            4,
        )
        .unwrap_err();
        assert_eq!(moved.code, "LEGAL_VERSION_CONFLICT");
        assert_eq!(moved.kind, FailureKind::Conflict);
    }

    #[test]
    fn storage_quota_boundary_matches_the_retired_sum() {
        assert!(!storage_quota_refused(90, 9, 1, Some(100)));
        assert!(storage_quota_refused(90, 9, 2, Some(100)));
        assert!(storage_quota_refused(5, 5, 5, Some(14)));
        assert!(!storage_quota_refused(0, 0, 10, None));
        assert!(storage_quota_refused(STAGE_MAX_SAFE_INTEGER, 1, 0, None));
    }

    #[derive(Clone, Default)]
    struct FakeStageStore {
        objects: Arc<std::sync::Mutex<BTreeMap<String, String>>>,
        fail_with: Option<BusinessError>,
    }

    impl PortalStageByteStore for FakeStageStore {
        fn put_once<'a>(
            &'a self,
            key: &'a str,
            _bytes: &'a [u8],
            _media_type: &'a str,
            checksum: &'a str,
            _now: i64,
        ) -> PortalFuture<'a, PortalStagePutOutcome> {
            if let Some(error) = &self.fail_with {
                let error = error.clone();
                return Box::pin(async move { Err(error) });
            }
            let mut objects = self.objects.lock().unwrap();
            if let Some(existing) = objects.get(key) {
                if existing == checksum {
                    return Box::pin(async move { Ok(PortalStagePutOutcome::AlreadyStored) });
                }
                return Box::pin(async move {
                    Err(BusinessError::new(
                        FailureKind::Conflict,
                        "UPLOAD_CONFLICT",
                        "This upload key already contains different bytes.",
                    ))
                });
            }
            objects.insert(key.to_owned(), checksum.to_owned());
            Box::pin(async move { Ok(PortalStagePutOutcome::Stored) })
        }
    }

    #[tokio::test]
    async fn stage_put_stores_once_then_reports_already_stored() {
        let store = FakeStageStore::default();
        let key = "legal/company-1/item-1/quarantine/u/original";
        assert_eq!(
            store
                .put_once(key, b"%PDF-1.7", "application/pdf", "sum-1", 7)
                .await
                .unwrap(),
            PortalStagePutOutcome::Stored
        );
        assert_eq!(
            store
                .put_once(key, b"%PDF-1.7", "application/pdf", "sum-1", 8)
                .await
                .unwrap(),
            PortalStagePutOutcome::AlreadyStored
        );
        assert_eq!(
            store
                .put_once(key, b"%PDF-2", "application/pdf", "sum-2", 9)
                .await
                .unwrap_err()
                .code,
            "UPLOAD_CONFLICT"
        );
        // The Pg stage put proceeds on stored and already-stored alike.
        let store = FakeStageStore::default();
        put_stage_bytes(&store, key, b"%PDF-1.7", "application/pdf", "sum-1", 7)
            .await
            .unwrap();
        put_stage_bytes(&store, key, b"%PDF-1.7", "application/pdf", "sum-1", 8)
            .await
            .unwrap();
        let error = put_stage_bytes(&store, key, b"%PDF-2", "application/pdf", "sum-2", 9)
            .await
            .unwrap_err();
        assert_eq!(error.code, "UPLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[tokio::test]
    async fn stage_put_propagates_the_writer_backend_refusal() {
        let store = FakeStageStore {
            fail_with: Some(unavailable()),
            ..FakeStageStore::default()
        };
        let error = put_stage_bytes(&store, "k", b"%PDF-1.7", "application/pdf", "sum-1", 7)
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_READ_UNAVAILABLE");
    }

    #[derive(Clone, Default)]
    struct FakePortalScanNow {
        readiness: Option<PortalScanReadiness>,
        state: Option<PortalScanState>,
        calls: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl PortalScanNow for FakePortalScanNow {
        fn readiness<'a>(&'a self) -> PortalFuture<'a, PortalScanReadiness> {
            let readiness = self.readiness;
            Box::pin(async move { Ok(readiness.expect("fake readiness configured")) })
        }
        fn scan_now<'a>(
            &'a self,
            context_key: &'a str,
            source_id: &'a str,
        ) -> PortalFuture<'a, PortalScanState> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("{context_key}|{source_id}"));
            let state = self.state;
            Box::pin(async move { Ok(state.expect("fake scan state configured")) })
        }
    }

    fn scan_ready() -> PortalScanReadiness {
        PortalScanReadiness {
            scanner_enabled: true,
            scanner_ready: true,
            preview_ready: true,
        }
    }

    #[test]
    fn scan_readiness_gate_refuses_until_scanner_and_preview_are_ready() {
        assert!(require_scan_ready(scan_ready()).is_ok());
        for readiness in [
            PortalScanReadiness {
                scanner_enabled: false,
                ..scan_ready()
            },
            PortalScanReadiness {
                scanner_ready: false,
                ..scan_ready()
            },
            PortalScanReadiness {
                preview_ready: false,
                ..scan_ready()
            },
        ] {
            let error = require_scan_ready(readiness).unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_SCANNER_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(
                error.message,
                "File intake is unavailable until the malware scanner, current signatures, and preview tools are ready."
            );
        }
    }

    #[test]
    fn scan_verdict_maps_available_rejected_and_unavailable() {
        assert!(require_scan_available(PortalScanState::Available).is_ok());
        let rejected = require_scan_available(PortalScanState::MalwareRejected).unwrap_err();
        assert_eq!(rejected.code, "LEGAL_UPLOAD_REJECTED");
        assert_eq!(rejected.kind, FailureKind::InvalidInput);
        assert_eq!(
            rejected.message,
            "The upload was rejected by malware scanning."
        );
        let unavailable = require_scan_available(PortalScanState::Unavailable).unwrap_err();
        assert_eq!(unavailable.code, "LEGAL_SCAN_UNAVAILABLE");
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(
            unavailable.message,
            "The upload could not pass malware scanning."
        );
    }

    #[tokio::test]
    async fn fake_scan_port_reports_readiness_and_records_the_staged_source() {
        let scan = FakePortalScanNow {
            readiness: Some(scan_ready()),
            state: Some(PortalScanState::Available),
            ..FakePortalScanNow::default()
        };
        assert_eq!(scan.readiness().await.unwrap(), scan_ready());
        assert_eq!(
            scan.scan_now("holding-1", "source-1").await.unwrap(),
            PortalScanState::Available
        );
        assert_eq!(
            scan.calls.lock().unwrap().as_slice(),
            ["holding-1|source-1".to_owned()]
        );
        // The unmounted port refuses readiness, so the gate fires before
        // any staging write can happen through it.
        use crate::adapters::native_r3_legal_portal::UnavailablePortalScanNow;
        let error =
            require_scan_ready(UnavailablePortalScanNow.readiness().await.unwrap()).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_SCANNER_UNAVAILABLE");
    }

    #[test]
    fn recovery_wire_mapping_carries_the_staged_facts() {
        let wire = recovery_wire(staged_test_row(&sha256_hex(b"%PDF-1.7")));
        assert_eq!(
            wire,
            PortalRecoveryStageWire {
                scope_matches: 1,
                recovery_draft: 1,
                checksum_sha256: sha256_hex(b"%PDF-1.7"),
                media_type: "application/pdf".into(),
                bytes: 8,
                expected_target_version: Some(3),
                image: Some("img".into()),
            }
        );
        let key = "8f3b2c1e-4a5d-4e6f-9a0b-1c2d3e4f5a6b";
        let facts = PortalRecoveryStageFacts {
            context_key: "holding-1".into(),
            source_id: format!("attachment-attachment-upload-legal-portal-{key}"),
            company_id: "company-1".into(),
            item_id: "item-1".into(),
            share_id: "share-1".into(),
            actor_id: "user-1".into(),
            set_id: format!("attachment-set-legal-portal-{key}"),
            link_id: format!("attachment-link-legal-portal-{key}"),
            upload_id: format!("attachment-upload-legal-portal-{key}"),
            command_id: key.into(),
            object_key: format!(
                "legal/company-1/item-1/quarantine/attachment-upload-legal-portal-{key}/original"
            ),
            name: "Reply.pdf".into(),
        };
        let recovery_scope = StageScopeIds::for_recovery(&facts);
        let stage_scope = StageScopeIds::for_stage(&stage_input(b"%PDF-1.7"));
        assert_eq!(recovery_scope, stage_scope);
    }

    #[test]
    fn upload_stage_for_holdings_rejects_an_empty_dispatch_table() {
        use crate::adapters::native_r3_legal_portal::UnavailablePortalScanNow;
        let result = PgPortalUploadStage::for_holdings(
            Vec::new(),
            Arc::new(FixedClock(7)),
            Arc::new(FixedIdentifiers),
            Arc::new(UnavailablePortalScanNow),
        );
        assert!(matches!(result, Err(error) if error.code == "LEGAL_PORTAL_CONFIG_INVALID"));
    }

    #[test]
    fn stage_runs_the_retired_order_and_binds_the_staged_scope_in_order() {
        let source = include_str!("postgres.rs");
        let start = source
            .find("impl PortalUploadStage for PgPortalUploadStage")
            .expect("stage impl");
        let end = source
            .find("/// Per-Holding transactional upload binding store")
            .expect("stage impl end");
        let unit = &source[start..end];
        let at = |needle: &str| unit.find(needle).expect(needle);
        assert!(at("attachments_v2_read_only()") < at("attachment_uploads_frozen()"));
        assert!(at("attachment_uploads_frozen()") < at("scan_now.readiness().await?"));
        assert!(
            at("scan_now.readiness().await?")
                < at("valid_upload_media(input.media_type, input.bytes)")
        );
        assert!(
            at("attachment_uploads_frozen()")
                < at("valid_upload_media(input.media_type, input.bytes)")
        );
        assert!(
            at("valid_upload_media(input.media_type, input.bytes)")
                < at("staged_source_on(&mut connection, &scope)")
        );
        assert!(at("staged_source_on(&mut connection, &scope)") < at("put_stage_bytes("));
        assert!(at("put_stage_bytes(") < at("PgUnitOfWork::new(pool)"));
        assert!(at("PgUnitOfWork::new(pool)") < at("STAGE_DRAFT_SET_SQL"));
        assert!(at("STAGE_DRAFT_SET_SQL") < at("STAGE_DRAFT_LINK_SQL"));
        assert!(at("STAGE_DRAFT_LINK_SQL") < at("STAGE_UPLOADED_INTENT_SQL"));
        assert!(at("STAGE_UPLOADED_INTENT_SQL") < at("STAGE_QUARANTINED_SOURCE_SQL"));
        assert!(at("STAGE_QUARANTINED_SOURCE_SQL") < at("STAGE_LINK_UPLOAD_SQL"));
        assert!(at("STAGE_LINK_UPLOAD_SQL") < at("STAGE_PENDING_SCAN_SQL"));
        assert!(at("STAGE_PENDING_SCAN_SQL") < at("STAGE_STORED_ORIGINAL_SQL"));
        assert!(at("STAGE_STORED_ORIGINAL_SQL") < at("STAGE_QUARANTINE_EVENT_SQL"));
        // Scan-now attestation runs after the staging transaction, on the
        // already-staged replay path too (the retired scan was unconditional).
        assert!(at("STAGE_QUARANTINE_EVENT_SQL") < at(".scan_now("));
        assert!(at(".scan_now(") < at("Ok(StagedPortalAttachment {"));
        let binds_start = source
            .find("async fn staged_source_on")
            .expect("staged_source_on");
        let binds_end = source
            .find("/// The recovery wire for one staged row")
            .expect("staged_source_on end");
        let binds = &source[binds_start..binds_end];
        let mut last = 0;
        for needle in [
            "scope.item_id",
            "scope.actor_id",
            "scope.object_key",
            "scope.name",
            "scope.upload_id",
            "scope.link_id",
            "scope.set_id",
            "scope.command_id",
            "scope.share_id",
            "scope.source_id",
            "scope.company_id",
        ] {
            let at = binds.find(needle).expect(needle);
            assert!(at > last, "{needle}");
            last = at;
        }
        let recovery_start = source
            .find("impl PortalUploadRecoverySource for PgPortalUploadRecoverySource")
            .expect("recovery impl");
        let recovery_end = source.find("#[cfg(test)]").expect("recovery impl end");
        let recovery = &source[recovery_start..recovery_end];
        assert!(recovery.contains("staged_source_on(&mut connection, &scope)"));
        assert!(recovery.contains("row.map(recovery_wire)"));
        assert!(!recovery.contains("Box::pin(async move { Err(unavailable()) })"));
    }
}
