//! R3 native read: `GET /api/v1/holdings/{holding_slug}/profiles/{user_id}/media/{kind}`.
//!
//! Additive owner module for the lead to mount; no router, composition, Cargo or
//! TypeScript file is changed here. The owner executes the retained
//! `member_profiles` SELECT with SQLx and resolves the stored object through a
//! composition-supplied holding FileStore, then writes the same byte response
//! and headers the retained Next handler returned. The two write routes
//! (`POST|DELETE .../profiles/me/media/{kind}`) live in
//! `native_r3_profile_media_writes`; this module's store traits carry the
//! widened write ports (default fail-closed) and `PgProfileMediaRowStore`
//! implements them through the Organization owner-write catalogue
//! (`owner_statement` guards + statements, `COMMAND_RECEIPT` ledger) so the
//! read and write routers share one per-Holding pool/store construction.

use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use erpx_identity_access_server::public::control_read_plan::plan as identity_read_plan;
use erpx_organization_server::public::organization_owner_write::{
    COMMAND_RECEIPT, OwnerWriteActor, PROFILE_MEDIA_IMAGE_AVATAR, PROFILE_MEDIA_IMAGE_COVER,
    PROFILE_MEDIA_REMOVE_AVATAR, PROFILE_MEDIA_REMOVE_COVER, PROFILE_MEDIA_UPDATE_AVATAR,
    PROFILE_MEDIA_UPDATE_COVER, PROFILE_MEDIA_UPLOAD_AVATAR, PROFILE_MEDIA_UPLOAD_COVER,
    PROFILE_MEDIA_VERSION, PROFILE_MEDIA_VERSION_ABSENT, PROFILE_MEDIA_VERSION_AVATAR,
    PROFILE_MEDIA_VERSION_COVER, execute_owner_write, owner_statement,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Arguments, PgConnection, Row};

// domain: pure types and invariants -----------------------------------------

pub type ProfileMediaStores = (Arc<dyn ProfileMediaRowStore>, Arc<dyn ProfileMediaFileStore>);
pub type ProfileMediaTargetEntry = (
    ProfileMediaTarget,
    Arc<dyn ProfileMediaRowStore>,
    Arc<dyn ProfileMediaFileStore>,
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaKind {
    Avatar,
    Cover,
}

impl MediaKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "avatar" => Some(Self::Avatar),
            "cover" => Some(Self::Cover),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Avatar => "avatar",
            Self::Cover => "cover",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaRow {
    pub key: Option<String>,
    pub media_type: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaBytes {
    pub bytes: Vec<u8>,
    pub media_type: String,
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PROFILE_MEDIA_NOT_FOUND",
        "Unknown profile image.",
    )
}

/// TS `assertProfileMedia` (organization domain `member-profiles.ts:15`):
/// a missing row, key or media type is the retained 404, while a missing
/// stored object stays the route's 503 (`route.ts:15`).
fn media_row_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PROFILE_MEDIA_NOT_FOUND",
        "Profile image unavailable.",
    )
}

/// TS `assertActiveProfile` (organization domain `member-profiles.ts:11`):
/// the target user must be an active Holding member before any media read.
fn profile_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PROFILE_NOT_FOUND",
        "This profile is unavailable.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROFILE_MEDIA_UNAVAILABLE",
        "Profile image temporarily unavailable.",
    )
}

fn valid_media_type(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value.contains('/')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' ')
}

// application: ports, no SQL ------------------------------------------------

pub type MediaFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-resolved, session-backed Work context. Nothing here is read
/// from the caller's query string or body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileMediaContext {
    pub company: String,
    pub holding_id: String,
}

/// The lead resolves the current Account session and active Holding membership
/// before the owner is allowed to read a member profile.
pub trait ProfileMediaAuthority: Send + Sync {
    fn context<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> MediaFuture<'a, ProfileMediaContext>;
}

/// Self-service write actor for `profiles/me/media/{kind}`. The user is the
/// gateway-proven session user (never a path parameter); `authority_json` is
/// the bounded context object written to the command receipt. Composition
/// builds it from the same `x-erpx-context-*` headers as the read context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileMediaWriteActor {
    pub company: String,
    pub holding_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub authority_json: String,
}

/// Own request fingerprint for workflow-style replay receipts
/// (`member.profile.media`). This is deliberately not the TS workflow
/// fingerprint (which also binds role/authority/iam the gateway does not
/// inject): a receipt written by the TS handler will not replay here.
pub fn upload_request_hash(
    user_id: &str,
    kind: MediaKind,
    expected_version: i64,
    digest: &str,
) -> String {
    hex::encode(Sha256::digest(
        format!(
            "member.profile.media|{user_id}|{}|{expected_version}|{digest}",
            kind.as_str()
        )
        .as_bytes(),
    ))
}

/// Own request fingerprint for removals (`member.profile.media.remove` input
/// is `{kind, version}` only, mirroring the TS receipt input shape).
pub fn removal_request_hash(user_id: &str, kind: MediaKind, version: i64) -> String {
    hex::encode(Sha256::digest(
        format!(
            "member.profile.media.remove|{user_id}|{}|{version}",
            kind.as_str()
        )
        .as_bytes(),
    ))
}

fn write_unavailable() -> BusinessError {
    unavailable()
}

/// The owner reads the retained media row from its own scoped pool. Write
/// methods are widened ports with fail-closed defaults so the read-only
/// construction in composition keeps compiling; `PgProfileMediaRowStore`
/// implements them.
#[allow(clippy::too_many_arguments)]
pub trait ProfileMediaRowStore: Send + Sync {
    fn row<'a>(
        &'a self,
        context: &ProfileMediaContext,
        user_id: &'a str,
        kind: MediaKind,
    ) -> MediaFuture<'a, Option<MediaRow>>;

    /// TS `readyUpload`/`readyRemoval` half that is DB-side: the actor must
    /// be an active Holding member (`activeHoldingMember`).
    fn ready_write<'a>(&'a self, _actor: &'a ProfileMediaWriteActor) -> MediaFuture<'a, ()> {
        Box::pin(async { Err(write_unavailable()) })
    }

    /// TS `replayUpload`: exact prior receipt for this key+input, else None.
    fn replay_upload<'a>(
        &'a self,
        _actor: &'a ProfileMediaWriteActor,
        _key: &'a str,
        _kind: MediaKind,
        _expected_version: i64,
        _digest: &'a str,
    ) -> MediaFuture<'a, Option<i64>> {
        Box::pin(async { Err(write_unavailable()) })
    }

    /// TS `replayRemoval`: exact prior receipt for this key+input, else None.
    fn replay_removal<'a>(
        &'a self,
        _actor: &'a ProfileMediaWriteActor,
        _key: &'a str,
        _kind: MediaKind,
        _version: i64,
    ) -> MediaFuture<'a, Option<i64>> {
        Box::pin(async { Err(write_unavailable()) })
    }

    /// TS `imageAtVersion`: the stored object key at exactly `version`.
    fn image_key_at_version<'a>(
        &'a self,
        _actor: &'a ProfileMediaWriteActor,
        _kind: MediaKind,
        _version: i64,
    ) -> MediaFuture<'a, Option<String>> {
        Box::pin(async { Err(write_unavailable()) })
    }

    /// TS `commitUpload`: guard + owner statement + workflow receipt in one
    /// serializable unit. Returns the committed profile `version`.
    fn commit_upload<'a>(
        &'a self,
        _actor: &'a ProfileMediaWriteActor,
        _key: &'a str,
        _kind: MediaKind,
        _expected_version: i64,
        _digest: &'a str,
        _object_key: &'a str,
        _media_type: &'a str,
        _next_version: i64,
        _now: i64,
    ) -> MediaFuture<'a, i64> {
        Box::pin(async { Err(write_unavailable()) })
    }

    /// TS `commitRemoval`: guard + owner statement + workflow receipt.
    fn commit_removal<'a>(
        &'a self,
        _actor: &'a ProfileMediaWriteActor,
        _key: &'a str,
        _kind: MediaKind,
        _version: i64,
        _object_key: &'a str,
        _next_version: i64,
        _now: i64,
    ) -> MediaFuture<'a, i64> {
        Box::pin(async { Err(write_unavailable()) })
    }
}

/// A holding-scoped object store. `get` returns the stored bytes only.
/// `put`/`remove` are the widened write ports (fail-closed defaults);
/// `MinioProfileMediaFileStore` implements them.
pub trait ProfileMediaFileStore: Send + Sync {
    /// TS `ready` (`profileMediaFileOperations.ready`): resolve the holding
    /// FileStore before mutations and again after a removal commit
    /// (`readyStoredRemoval`). Native composition constructs the store
    /// eagerly, so the default succeeds; a store that defers resolution
    /// overrides and fails here, and the write flow propagates that error
    /// exactly as TS propagates `files.ready()`.
    fn ready<'a>(&'a self) -> MediaFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }

    fn get<'a>(&'a self, key: &'a str) -> MediaFuture<'a, Option<Vec<u8>>>;

    /// TS `store`: put-if-absent (`onlyIf.etagDoesNotMatch:"*"`). `Ok(true)`
    /// when stored, `Ok(false)` when the key already exists (retained 503
    /// `PROFILE_IMAGE_STORAGE` at the handler).
    fn put<'a>(
        &'a self,
        _key: &'a str,
        _bytes: &'a [u8],
        _media_type: &'a str,
        _source_sha256: &'a str,
    ) -> MediaFuture<'a, bool> {
        Box::pin(async { Err(write_unavailable()) })
    }

    /// TS `removeStored`: delete the object (idempotent at the handler).
    fn remove<'a>(&'a self, _key: &'a str) -> MediaFuture<'a, ()> {
        Box::pin(async { Err(write_unavailable()) })
    }
}

/// Validate before any I/O, then execute the row read and object read. A
/// missing row, missing key or missing media type maps to the retained 404
/// `PROFILE_MEDIA_NOT_FOUND`; a missing object maps to the retained 503.
pub async fn handle(
    rows: &dyn ProfileMediaRowStore,
    files: &dyn ProfileMediaFileStore,
    context: &ProfileMediaContext,
    user_id: &str,
    kind: MediaKind,
) -> Result<MediaBytes, BusinessError> {
    if RecordId::new(user_id).is_err() {
        return Err(not_found());
    }
    let row = rows
        .row(context, user_id, kind)
        .await?
        .ok_or_else(media_row_missing)?;
    let key = row
        .key
        .filter(|key| !key.is_empty())
        .ok_or_else(media_row_missing)?;
    let media_type = row
        .media_type
        .filter(|value| valid_media_type(value))
        .ok_or_else(media_row_missing)?;
    let bytes = files.get(&key).await?.ok_or_else(unavailable)?;
    Ok(MediaBytes { bytes, media_type })
}

// adapters: SQLx execution and axum transport -------------------------------

const ACTIVE_MEMBER_KIND: &str = "pc_active_holding_profile_member";
const AVATAR_KIND: &str = "member_profile_media_avatar";
const COVER_KIND: &str = "member_profile_media_cover";

pub struct PgProfileMediaRowStore {
    pool: DatabasePool,
    owner_pool: Option<DatabasePool>,
}

impl PgProfileMediaRowStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            owner_pool: None,
        }
    }

    pub fn new_independent(pool: DatabasePool, owner_pool: DatabasePool) -> Self {
        Self {
            pool,
            owner_pool: Some(owner_pool),
        }
    }

    fn unit_pool(&self) -> DatabasePool {
        self.owner_pool.as_ref().unwrap_or(&self.pool).clone()
    }
}

type TxError = PgTransactionError<BusinessError>;

fn version_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PROFILE_VERSION_CHANGED",
        "Your profile changed. Reload and review before saving.",
    )
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn tx_business(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn now_millis() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(0)
}

/// Same `?` -> `$n` translation the Organization executor applies; the SQL
/// text itself always comes from `owner_statement`, never from a caller.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn bind_values(values: &[Value]) -> Result<sqlx::postgres::PgArguments, TxError> {
    let mut args = sqlx::postgres::PgArguments::default();
    for value in values {
        match value {
            Value::Null => args
                .add(Option::<String>::None)
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
            Value::Bool(flag) => args
                .add(*flag)
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
            Value::Number(number) => {
                if let Some(integer) = number.as_i64() {
                    args.add(integer)
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                } else if let Some(unsigned) = number.as_u64() {
                    args.add(unsigned as i64)
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                } else {
                    return Err(PgTransactionError::Business(unavailable()));
                }
            }
            Value::String(text) => args
                .add(text.clone())
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
            Value::Array(_) | Value::Object(_) => args
                .add(
                    serde_json::to_string(value)
                        .map_err(|_| PgTransactionError::Business(unavailable()))?,
                )
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
        };
    }
    Ok(args)
}

async fn exec_statement(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<u64, TxError> {
    let (statement, bound) = owner_statement(kind, values)?;
    let sql = positional(&statement);
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), bind_values(&bound)?)
        .execute(&mut *connection)
        .await
        .map_err(|error| {
            if error
                .as_database_error()
                .and_then(|db| db.code())
                .as_deref()
                == Some("23505")
            {
                PgTransactionError::Business(version_changed())
            } else {
                error.into()
            }
        })?
        .rows_affected();
    Ok(rows)
}

async fn guard_passes(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<bool, TxError> {
    let (statement, bound) = owner_statement(kind, values)?;
    let sql = format!("SELECT {}", positional(&statement));
    let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), bind_values(&bound)?)
        .fetch_one(&mut *connection)
        .await?;
    row.try_get::<bool, _>(0).map_err(TxError::from)
}

async fn require_active(
    connection: &mut PgConnection,
    user_id: &str,
    now: i64,
) -> Result<(), TxError> {
    let plan = identity_read_plan(
        ACTIVE_MEMBER_KIND,
        &[
            Value::String(user_id.to_owned()),
            Value::from(now),
            Value::from(now),
            Value::from(now),
            Value::from(now),
        ],
    )
    .map_err(PgTransactionError::Business)?;
    let sql = positional(plan.sql);
    let active = sqlx::query_with(sqlx::AssertSqlSafe(sql), bind_values(&plan.values)?)
        .fetch_optional(&mut *connection)
        .await?;
    if active.is_none() {
        return Err(PgTransactionError::Business(profile_not_found()));
    }
    Ok(())
}

fn receipt_owner_matches(
    actor_id: Option<&str>,
    authority_json: Option<&str>,
    actor: &ProfileMediaWriteActor,
) -> bool {
    if actor_id != Some(actor.user_id.as_str()) {
        return false;
    }
    let Some(authority_json) = authority_json else {
        return false;
    };
    let Ok(authority) = serde_json::from_str::<Value>(authority_json) else {
        return false;
    };
    authority.get("companyId").and_then(Value::as_str) == Some(actor.company.as_str())
        && authority.get("holdingId").and_then(Value::as_str) == Some(actor.holding_id.as_str())
}

async fn read_receipt(
    connection: &mut PgConnection,
    actor: &ProfileMediaWriteActor,
    key: &str,
    operation: &str,
    request_hash: &str,
) -> Result<Option<i64>, TxError> {
    let row = sqlx::query(
        "SELECT request_hash,result_json,operation,record_id,actor_id,authority_json::text AS authority_json \
         FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored_hash: String = row.try_get("request_hash")?;
    let stored_operation: String = row.try_get("operation")?;
    let stored_record: String = row.try_get("record_id")?;
    if stored_hash != request_hash
        || stored_operation != operation
        || stored_record != actor.user_id
    {
        return Err(PgTransactionError::Business(idempotency_conflict()));
    }
    let stored_actor: Option<String> = row.try_get("actor_id")?;
    let stored_authority: Option<String> = row.try_get("authority_json")?;
    if !receipt_owner_matches(stored_actor.as_deref(), stored_authority.as_deref(), actor) {
        return Err(PgTransactionError::Business(idempotency_conflict()));
    }
    let result_json: Option<String> = row.try_get("result_json")?;
    let Some(result_json) = result_json else {
        return Err(PgTransactionError::Business(unavailable()));
    };
    let parsed: Value = serde_json::from_str(&result_json)
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let version = parsed
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
    Ok(Some(version))
}

async fn write_receipt(
    connection: &mut PgConnection,
    actor: &ProfileMediaWriteActor,
    key: &str,
    operation: &str,
    request_hash: &str,
    version: i64,
    now: i64,
) -> Result<(), TxError> {
    let company = CompanyId::new(actor.company.clone())
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let owner_actor = OwnerWriteActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        company_id: company.clone(),
        authority_json: actor.authority_json.clone(),
    };
    let result = serde_json::json!({"version": version}).to_string();
    execute_owner_write(
        connection,
        &company,
        &owner_actor,
        COMMAND_RECEIPT,
        &[
            Value::String(operation.to_owned()),
            Value::String(actor.user_id.clone()),
            Value::String(request_hash.to_owned()),
            Value::String(result),
            Value::String(actor.authority_json.clone()),
        ],
        key,
        now,
    )
    .await?;
    Ok(())
}

impl ProfileMediaRowStore for PgProfileMediaRowStore {
    fn row<'a>(
        &'a self,
        _context: &ProfileMediaContext,
        user_id: &'a str,
        kind: MediaKind,
    ) -> MediaFuture<'a, Option<MediaRow>> {
        let unit = PgUnitOfWork::new(self.unit_pool());
        let user = user_id.to_owned();
        let media_kind = match kind {
            MediaKind::Avatar => AVATAR_KIND,
            MediaKind::Cover => COVER_KIND,
        };
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let user = user.clone();
                Box::pin(async move {
                    require_active(connection, &user, now_millis()).await?;
                    let (statement, bound) = owner_statement(
                        media_kind,
                        &[Value::String(user.clone())],
                    )?;
                    let sql = positional(&statement);
                    let found =
                        sqlx::query_with(sqlx::AssertSqlSafe(sql), bind_values(&bound)?)
                            .fetch_optional(&mut *connection)
                            .await?;
                    Ok(found.map(|row| MediaRow {
                        key: row.try_get::<Option<String>, _>("key").ok().flatten(),
                        media_type: row
                            .try_get::<Option<String>, _>("media_type")
                            .ok()
                            .flatten(),
                    }))
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn ready_write<'a>(&'a self, actor: &'a ProfileMediaWriteActor) -> MediaFuture<'a, ()> {
        let unit = PgUnitOfWork::new(self.unit_pool());
        let user = actor.user_id.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let user = user.clone();
                Box::pin(async move {
                    require_active(connection, &user, now_millis()).await?;
                    Ok(())
                })
            })
            .await
            .map_err(tx_business)
        })
    }

    fn replay_upload<'a>(
        &'a self,
        actor: &'a ProfileMediaWriteActor,
        key: &'a str,
        kind: MediaKind,
        expected_version: i64,
        digest: &'a str,
    ) -> MediaFuture<'a, Option<i64>> {
        let unit = PgUnitOfWork::new(self.unit_pool());
        let actor = actor.clone();
        let key = key.to_owned();
        let digest = digest.to_owned();
        Box::pin(async move {
            let hash = upload_request_hash(&actor.user_id, kind, expected_version, &digest);
            let user = actor.user_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let hash = hash.clone();
                let key = key.clone();
                let user = user.clone();
                Box::pin(async move {
                    require_active(connection, &user, now_millis()).await?;
                    read_receipt(connection, &actor, &key, "member.profile.media", &hash).await
                })
            })
            .await
            .map_err(tx_business)
        })
    }

    fn replay_removal<'a>(
        &'a self,
        actor: &'a ProfileMediaWriteActor,
        key: &'a str,
        kind: MediaKind,
        version: i64,
    ) -> MediaFuture<'a, Option<i64>> {
        let unit = PgUnitOfWork::new(self.unit_pool());
        let actor = actor.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let hash = removal_request_hash(&actor.user_id, kind, version);
            let user = actor.user_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let hash = hash.clone();
                let key = key.clone();
                let user = user.clone();
                Box::pin(async move {
                    require_active(connection, &user, now_millis()).await?;
                    read_receipt(connection, &actor, &key, "member.profile.media.remove", &hash)
                        .await
                })
            })
            .await
            .map_err(tx_business)
        })
    }

    fn image_key_at_version<'a>(
        &'a self,
        actor: &'a ProfileMediaWriteActor,
        kind: MediaKind,
        version: i64,
    ) -> MediaFuture<'a, Option<String>> {
        let unit = PgUnitOfWork::new(self.unit_pool());
        let actor = actor.clone();
        Box::pin(async move {
            let user = actor.user_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let user = user.clone();
                Box::pin(async move {
                    require_active(connection, &user, now_millis()).await?;
                    let (statement, bound) = owner_statement(
                        match kind {
                            MediaKind::Avatar => PROFILE_MEDIA_IMAGE_AVATAR,
                            MediaKind::Cover => PROFILE_MEDIA_IMAGE_COVER,
                        },
                        &[Value::String(user.clone()), Value::from(version)],
                    )?;
                    let sql = positional(&statement);
                    let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), bind_values(&bound)?)
                        .fetch_optional(&mut *connection)
                        .await?;
                    Ok(row
                        .and_then(|found| found.try_get::<Option<String>, _>("key").ok())
                        .flatten())
                })
            })
            .await
            .map_err(tx_business)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_upload<'a>(
        &'a self,
        actor: &'a ProfileMediaWriteActor,
        key: &'a str,
        kind: MediaKind,
        expected_version: i64,
        digest: &'a str,
        object_key: &'a str,
        media_type: &'a str,
        next_version: i64,
        now: i64,
    ) -> MediaFuture<'a, i64> {
        let unit = PgUnitOfWork::new(self.unit_pool());
        let actor = actor.clone();
        let key = key.to_owned();
        let digest = digest.to_owned();
        let object_key = object_key.to_owned();
        let media_type = media_type.to_owned();
        Box::pin(async move {
            let hash = upload_request_hash(&actor.user_id, kind, expected_version, &digest);
            let user = actor.user_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let hash = hash.clone();
                let key = key.clone();
                let user = user.clone();
                let object_key = object_key.clone();
                let media_type = media_type.clone();
                Box::pin(async move {
                    require_active(connection, &user, now).await?;
                    if let Some(version) =
                        read_receipt(connection, &actor, &key, "member.profile.media", &hash).await?
                    {
                        return Ok(version);
                    }
                    let (guard_kind, guard_values) = if expected_version == 0 {
                        (
                            PROFILE_MEDIA_VERSION_ABSENT,
                            vec![Value::String(user.clone())],
                        )
                    } else {
                        (
                            PROFILE_MEDIA_VERSION,
                            vec![Value::String(user.clone()), Value::from(expected_version)],
                        )
                    };
                    if !guard_passes(connection, guard_kind, &guard_values).await? {
                        return Err(PgTransactionError::Business(version_changed()));
                    }
                    let (statement_kind, values) = match (kind, expected_version == 0) {
                        (MediaKind::Avatar, true) => (
                            PROFILE_MEDIA_UPLOAD_AVATAR,
                            vec![
                                Value::String(user.clone()),
                                Value::String(object_key.clone()),
                                Value::String(media_type.clone()),
                                Value::from(next_version),
                                Value::from(now),
                            ],
                        ),
                        (MediaKind::Cover, true) => (
                            PROFILE_MEDIA_UPLOAD_COVER,
                            vec![
                                Value::String(user.clone()),
                                Value::String(object_key.clone()),
                                Value::String(media_type.clone()),
                                Value::from(next_version),
                                Value::from(now),
                            ],
                        ),
                        (MediaKind::Avatar, false) => (
                            PROFILE_MEDIA_UPDATE_AVATAR,
                            vec![
                                Value::String(object_key.clone()),
                                Value::String(media_type.clone()),
                                Value::from(next_version),
                                Value::from(now),
                                Value::String(user.clone()),
                                Value::from(expected_version),
                            ],
                        ),
                        (MediaKind::Cover, false) => (
                            PROFILE_MEDIA_UPDATE_COVER,
                            vec![
                                Value::String(object_key.clone()),
                                Value::String(media_type.clone()),
                                Value::from(next_version),
                                Value::from(now),
                                Value::String(user.clone()),
                                Value::from(expected_version),
                            ],
                        ),
                    };
                    if exec_statement(connection, statement_kind, &values).await? != 1 {
                        return Err(PgTransactionError::Business(version_changed()));
                    }
                    write_receipt(
                        &mut *connection,
                        &actor,
                        &key,
                        "member.profile.media",
                        &hash,
                        next_version,
                        now,
                    )
                    .await?;
                    Ok(next_version)
                })
            })
            .await
            .map_err(tx_business)
        })
    }

    fn commit_removal<'a>(
        &'a self,
        actor: &'a ProfileMediaWriteActor,
        key: &'a str,
        kind: MediaKind,
        version: i64,
        object_key: &'a str,
        next_version: i64,
        now: i64,
    ) -> MediaFuture<'a, i64> {
        let unit = PgUnitOfWork::new(self.unit_pool());
        let actor = actor.clone();
        let key = key.to_owned();
        let object_key = object_key.to_owned();
        Box::pin(async move {
            let hash = removal_request_hash(&actor.user_id, kind, version);
            let user = actor.user_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let hash = hash.clone();
                let key = key.clone();
                let user = user.clone();
                let object_key = object_key.clone();
                Box::pin(async move {
                    require_active(connection, &user, now).await?;
                    if let Some(prior) = read_receipt(
                        connection,
                        &actor,
                        &key,
                        "member.profile.media.remove",
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let (guard_kind, statement_kind) = match kind {
                        MediaKind::Avatar => {
                            (PROFILE_MEDIA_VERSION_AVATAR, PROFILE_MEDIA_REMOVE_AVATAR)
                        }
                        MediaKind::Cover => {
                            (PROFILE_MEDIA_VERSION_COVER, PROFILE_MEDIA_REMOVE_COVER)
                        }
                    };
                    let guard_values = vec![
                        Value::String(user.clone()),
                        Value::from(version),
                        Value::String(object_key.clone()),
                    ];
                    if !guard_passes(connection, guard_kind, &guard_values).await? {
                        return Err(PgTransactionError::Business(version_changed()));
                    }
                    let values = vec![
                        Value::from(next_version),
                        Value::from(now),
                        Value::String(user.clone()),
                        Value::from(version),
                    ];
                    if exec_statement(connection, statement_kind, &values).await? != 1 {
                        return Err(PgTransactionError::Business(version_changed()));
                    }
                    write_receipt(
                        &mut *connection,
                        &actor,
                        &key,
                        "member.profile.media.remove",
                        &hash,
                        next_version,
                        now,
                    )
                    .await?;
                    Ok(next_version)
                })
            })
            .await
            .map_err(tx_business)
        })
    }
}

#[derive(Clone)]
pub struct ProfileMediaTarget {
    pub host: String,
    pub holding_slug: String,
}

struct ProfileMediaState {
    targets: BTreeMap<(String, String), ProfileMediaStores>,
    authority: Arc<dyn ProfileMediaAuthority>,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bytes_response(value: MediaBytes) -> Response {
    let mut response = (StatusCode::OK, value.bytes).into_response();
    let media_type = HeaderValue::from_str(&value.media_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    for (name, header_value) in [
        (header::CONTENT_TYPE, media_type),
        (
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("default-src 'none'; sandbox"),
        ),
    ] {
        response.headers_mut().insert(name, header_value);
    }
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unavailable());
    }
    first
        .map(|value| value.to_str().map_err(|_| unavailable()))
        .transpose()
}

/// Exact distinct registered Holding targets; no wildcard host or slug.
pub fn router(
    targets: Vec<ProfileMediaTarget>,
    authority: Arc<dyn ProfileMediaAuthority>,
    rows: Arc<dyn ProfileMediaRowStore>,
    files: Arc<dyn ProfileMediaFileStore>,
) -> Result<Router, BusinessError> {
    router_per_target(
        targets
            .into_iter()
            .map(|target| (target, rows.clone(), files.clone()))
            .collect(),
        authority,
    )
}

/// Per-Holding constructor: each target owns its own row/file stores while
/// the single route serves every Holding slug. Composition must use this
/// (never merge per-Holding `router()` copies: identical method+path
/// registrations panic in Axum).
pub fn router_per_target(
    targets: Vec<ProfileMediaTargetEntry>,
    authority: Arc<dyn ProfileMediaAuthority>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, rows, files) in targets {
        if target.host.is_empty() || !valid_slug(&target.holding_slug) {
            return Err(BusinessError::invalid(
                "FILES_PROFILE_MEDIA_ROUTE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
        if configured
            .insert((target.host, target.holding_slug), (rows, files))
            .is_some()
        {
            return Err(BusinessError::invalid(
                "FILES_PROFILE_MEDIA_ROUTE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "FILES_PROFILE_MEDIA_ROUTE_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/profiles/{user_id}/media/{kind}",
            get(media),
        )
        .with_state(Arc::new(ProfileMediaState {
            targets: configured,
            authority,
        })))
}

async fn media(
    State(state): State<Arc<ProfileMediaState>>,
    Path((slug, user_id, kind)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
        let Some((rows, files)) = state.targets.get(&(host.to_owned(), slug.clone())) else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        };
        let kind = MediaKind::parse(&kind).ok_or_else(not_found)?;
        let context = state.authority.context(host, &slug, &headers).await?;
        handle(rows.as_ref(), files.as_ref(), &context, &user_id, kind).await
    }
    .await;
    match result {
        Ok(value) => bytes_response(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn row() -> MediaRow {
        MediaRow {
            key: Some("profile/avatar-1".into()),
            media_type: Some("image/png".into()),
        }
    }

    struct Store {
        seen: Arc<Mutex<Vec<String>>>,
        row: Option<MediaRow>,
    }

    impl ProfileMediaRowStore for Store {
        fn row<'a>(
            &'a self,
            context: &ProfileMediaContext,
            user_id: &'a str,
            kind: MediaKind,
        ) -> MediaFuture<'a, Option<MediaRow>> {
            let seen = self.seen.clone();
            let value = format!(
                "{}:{}:{}:{}",
                context.company,
                context.holding_id,
                user_id,
                kind.as_str()
            );
            let row = self.row.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(value);
                Ok(row)
            })
        }
    }

    struct Files {
        objects: Vec<(String, Vec<u8>)>,
    }

    impl ProfileMediaFileStore for Files {
        fn get<'a>(&'a self, key: &'a str) -> MediaFuture<'a, Option<Vec<u8>>> {
            let found = self
                .objects
                .iter()
                .find(|(stored, _)| stored == key)
                .map(|(_, bytes)| bytes.clone());
            Box::pin(async move { Ok(found) })
        }
    }

    struct Authority;

    impl ProfileMediaAuthority for Authority {
        fn context<'a>(
            &'a self,
            _host: &'a str,
            _slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> MediaFuture<'a, ProfileMediaContext> {
            Box::pin(async {
                Ok(ProfileMediaContext {
                    company: "acme-co".into(),
                    holding_id: "holding-1".into(),
                })
            })
        }
    }

    fn target() -> ProfileMediaTarget {
        ProfileMediaTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
        }
    }

    fn build(row: Option<MediaRow>, objects: Vec<(String, Vec<u8>)>) -> Router {
        let store = Arc::new(Store {
            seen: Arc::new(Mutex::new(Vec::new())),
            row,
        });
        let files = Arc::new(Files { objects });
        router(vec![target()], Arc::new(Authority), store, files).expect("router")
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        (status, head.to_owned(), body.to_owned())
    }

    fn get(host: &str, slug: &str, user: &str, kind: &str) -> String {
        format!(
            "GET /api/v1/holdings/{slug}/profiles/{user}/media/{kind} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn statement_and_kind_are_owner_bounded() {
        assert!(MediaKind::parse("avatar").is_some());
        assert!(MediaKind::parse("cover").is_some());
        assert!(MediaKind::parse("people-directory").is_none());
        let (statement, bound) =
            owner_statement(AVATAR_KIND, &[Value::String("user-1".into())]).expect("avatar");
        assert_eq!(bound.len(), 1);
        assert_eq!(positional(&statement).matches('$').count(), 1);
        assert!(positional(&statement).contains("avatar_key AS key"));
        let (statement, bound) =
            owner_statement(COVER_KIND, &[Value::String("user-1".into())]).expect("cover");
        assert_eq!(bound.len(), 1);
        assert_eq!(positional(&statement).matches('$').count(), 1);
        assert!(positional(&statement).contains("cover_media_type AS media_type"));
        let active = identity_read_plan(
            ACTIVE_MEMBER_KIND,
            &[
                Value::String("user-1".into()),
                Value::from(1),
                Value::from(1),
                Value::from(1),
                Value::from(1),
            ],
        )
        .expect("active member");
        assert_eq!(active.values.len(), 5);
        assert_eq!(positional(active.sql).matches('$').count(), 5);
        assert!(positional(active.sql).starts_with("SELECT 1 FROM"));
    }

    #[tokio::test]
    async fn handle_requires_row_key_media_type_and_object() {
        let store = Store {
            seen: Arc::new(Mutex::new(Vec::new())),
            row: Some(row()),
        };
        let files = Files {
            objects: vec![("profile/avatar-1".into(), b"png-bytes".to_vec())],
        };
        let context = ProfileMediaContext {
            company: "acme-co".into(),
            holding_id: "holding-1".into(),
        };
        let value = handle(&store, &files, &context, "user-1", MediaKind::Avatar)
            .await
            .unwrap();
        assert_eq!(value.bytes, b"png-bytes");
        assert_eq!(value.media_type, "image/png");

        let empty = Files { objects: vec![] };
        assert_eq!(
            handle(&store, &empty, &context, "user-1", MediaKind::Avatar)
                .await
                .unwrap_err()
                .code,
            "PROFILE_MEDIA_UNAVAILABLE"
        );
        let no_row = Store {
            seen: Arc::new(Mutex::new(Vec::new())),
            row: None,
        };
        assert!(
            handle(&no_row, &files, &context, "user-1", MediaKind::Avatar)
                .await
                .is_err()
        );
        assert!(
            handle(&store, &files, &context, "", MediaKind::Avatar)
                .await
                .is_err()
        );
    }

    #[test]
    fn receipt_replay_never_matches_foreign_company_or_principal() {
        let actor = ProfileMediaWriteActor {
            company: "acme-co".into(),
            holding_id: "holding-1".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            authority_json: "{}".into(),
        };
        let own = serde_json::json!({
            "companyId": "acme-co",
            "holdingId": "holding-1",
            "userId": "user-1",
            "assignmentId": "assignment-1"
        })
        .to_string();
        let other_company = serde_json::json!({
            "companyId": "other-co",
            "holdingId": "holding-1",
            "userId": "user-1",
            "assignmentId": "assignment-1"
        })
        .to_string();
        let other_holding = serde_json::json!({
            "companyId": "acme-co",
            "holdingId": "holding-2",
            "userId": "user-1",
            "assignmentId": "assignment-1"
        })
        .to_string();
        assert!(receipt_owner_matches(Some("user-1"), Some(own.as_str()), &actor));
        assert!(!receipt_owner_matches(
            Some("user-1"),
            Some(other_company.as_str()),
            &actor
        ));
        assert!(!receipt_owner_matches(
            Some("user-1"),
            Some(other_holding.as_str()),
            &actor
        ));
        assert!(!receipt_owner_matches(
            Some("user-2"),
            Some(own.as_str()),
            &actor
        ));
        assert!(!receipt_owner_matches(Some("user-1"), None, &actor));
        assert!(!receipt_owner_matches(None, Some(own.as_str()), &actor));
        assert!(!receipt_owner_matches(
            Some("user-1"),
            Some("not-json"),
            &actor
        ));
        let missing_holding = serde_json::json!({
            "companyId": "acme-co",
            "userId": "user-1",
            "assignmentId": "assignment-1"
        })
        .to_string();
        assert!(!receipt_owner_matches(
            Some("user-1"),
            Some(missing_holding.as_str()),
            &actor
        ));
        let numeric_holding = serde_json::json!({
            "companyId": "acme-co",
            "holdingId": 1,
            "userId": "user-1",
            "assignmentId": "assignment-1"
        })
        .to_string();
        assert!(!receipt_owner_matches(
            Some("user-1"),
            Some(numeric_holding.as_str()),
            &actor
        ));
        let missing_company = serde_json::json!({
            "holdingId": "holding-1",
            "userId": "user-1",
            "assignmentId": "assignment-1"
        })
        .to_string();
        assert!(!receipt_owner_matches(
            Some("user-1"),
            Some(missing_company.as_str()),
            &actor
        ));
    }

    #[tokio::test]
    async fn native_get_returns_exact_bytes_and_headers() {
        let (addr, server) = serve(build(
            Some(row()),
            vec![("profile/avatar-1".into(), b"png-bytes".to_vec())],
        ))
        .await;
        let (status, head, body) =
            http(addr, get("acme.jesadakorn.com", "acme", "user-1", "avatar")).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body, "png-bytes");
        let lower = head.to_ascii_lowercase();
        assert!(lower.contains("content-type: image/png"));
        assert!(lower.contains("cache-control: private, no-store"));
        assert!(lower.contains("x-content-type-options: nosniff"));
        assert!(lower.contains("content-security-policy: default-src 'none'; sandbox"));
    }

    #[tokio::test]
    async fn wrong_host_unknown_kind_and_missing_object_fail_closed() {
        let (addr, server) = serve(build(
            Some(row()),
            vec![("profile/avatar-1".into(), b"png-bytes".to_vec())],
        ))
        .await;
        let (status, _, body) = http(
            addr,
            get("other.jesadakorn.com", "acme", "user-1", "avatar"),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        let (status, _, body) =
            http(addr, get("acme.jesadakorn.com", "acme", "user-1", "banner")).await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            r#"{"error":{"code":"PROFILE_MEDIA_NOT_FOUND","message":"Unknown profile image."}}"#
        );
        let (addr2, server2) = serve(build(Some(row()), vec![])).await;
        let (status, _, body) = http(
            addr2,
            get("acme.jesadakorn.com", "acme", "user-1", "avatar"),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            body,
            r#"{"error":{"code":"PROFILE_MEDIA_UNAVAILABLE","message":"Profile image temporarily unavailable."}}"#
        );
        server.abort();
        server2.abort();
    }

    #[tokio::test]
    async fn missing_row_and_cover_pin_exact_bodies() {
        // TS domain `assertProfileMedia`: a missing row is the retained
        // 404 `PROFILE_MEDIA_NOT_FOUND` / "Profile image unavailable.".
        let (addr, server) = serve(build(
            None,
            vec![("profile/avatar-1".into(), b"png-bytes".to_vec())],
        ))
        .await;
        let (status, _, body) =
            http(addr, get("acme.jesadakorn.com", "acme", "user-1", "avatar")).await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(
            body,
            r#"{"error":{"code":"PROFILE_MEDIA_NOT_FOUND","message":"Profile image unavailable."}}"#
        );

        let (addr, server) = serve(build(
            Some(row()),
            vec![("profile/avatar-1".into(), b"png-bytes".to_vec())],
        ))
        .await;
        let (status, head, body) =
            http(addr, get("acme.jesadakorn.com", "acme", "user-1", "cover")).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body, "png-bytes");
        assert!(
            head.to_ascii_lowercase()
                .contains("content-type: image/png")
        );
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(
            router(
                vec![],
                Arc::new(Authority),
                Arc::new(Store {
                    seen: Arc::new(Mutex::new(Vec::new())),
                    row: None
                }),
                Arc::new(Files { objects: vec![] }),
            )
            .is_err()
        );
        let mut bad = target();
        bad.holding_slug = "ACME".into();
        assert!(
            router(
                vec![bad],
                Arc::new(Authority),
                Arc::new(Store {
                    seen: Arc::new(Mutex::new(Vec::new())),
                    row: None
                }),
                Arc::new(Files { objects: vec![] }),
            )
            .is_err()
        );
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config =
            DatabaseConfig::from_url("postgres://postgres:postgres@127.0.0.1:1/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_millis(50),
            },
        )
        .unwrap()
    }

    fn same_pool(left: &DatabasePool, right: &DatabasePool) -> bool {
        Arc::ptr_eq(
            &left.raw().connect_options(),
            &right.raw().connect_options(),
        )
    }

    #[tokio::test]
    async fn shared_store_runs_on_own_pool() {
        let pool = lazy_pool();
        let store = PgProfileMediaRowStore::new(pool.clone());
        assert!(same_pool(&store.unit_pool(), &pool));
    }

    #[tokio::test]
    async fn independent_store_runs_on_owner_pool_never_files_pool() {
        let files = lazy_pool();
        let owner = lazy_pool();
        let store = PgProfileMediaRowStore::new_independent(files.clone(), owner.clone());
        assert!(same_pool(&store.unit_pool(), &owner));
        assert!(!same_pool(&store.unit_pool(), &files));
    }

    #[tokio::test]
    async fn independent_store_fails_closed_without_files_fallback() {
        let store = PgProfileMediaRowStore::new_independent(lazy_pool(), lazy_pool());
        let actor = ProfileMediaWriteActor {
            company: "acme-co".into(),
            holding_id: "holding-1".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            authority_json: "{}".into(),
        };
        let error = store.ready_write(&actor).await.unwrap_err();
        assert_eq!(error.code, "PROFILE_MEDIA_UNAVAILABLE");
    }
}
