//! Native R3 owner for `GET|POST /api/v1/me/page-layouts/{page_key}` (account).
//!
//! The retained TypeScript route calls
//! `pageLayoutRequest(request, pageKey, undefined, true)`: no work context and
//! no platform context, so `company`/`base` come from the account workspace
//! (`account` / `/account` in the retained service), `canPublish` is always
//! false, and the request hash binds no assignment (`undefined` is omitted by
//! `JSON.stringify`). This module moves that handler into the owner: the read
//! runs the exact `page_layouts` SELECT, and POST mirrors the retained
//! holdings command (`PgPageLayoutCommand`) — advisory lock on
//! `company:base:pageKey`, idempotency receipt, version fence, layout upsert,
//! re-read and receipt insert in one transaction.
//!
//! Composition resolves the account session and widget allow-list through
//! [`MeLayoutAuthority`] / [`MeLayoutCommandAuthority`] and injects the pool;
//! the owner never reads a session from the request. Mount [`router`] to
//! serve GET and POST.
//!
//! Route-variant fences mirror the retained service exactly, in its order:
//! unknown page `404 PAGE_LAYOUT_UNKNOWN`, then (after the composition
//! session) cross-scope `403 LAYOUT_SCOPE` — this variant only admits
//! `account-` page keys — then the empty widget allow-list
//! `403 PAGE_LAYOUT_FORBIDDEN`. No current configurable key carries the
//! `account-` prefix, so every key fails one of the first two fences today,
//! exactly as in TypeScript; the data path below is retained unchanged for
//! when the configurable catalogue gains an account key. Publishing is
//! never granted on this variant (`canPublish` is forced false here).

use crate::adapters::account_switcher_launcher::{plan_args, positional_sql};
use crate::adapters::page_layouts_read::{PageLayoutRow, read_page_layout_rows, select_layouts};
use crate::domain::navigation_wire::canonical_envelope;
use crate::domain::page_layouts::{
    PageLayoutAction, PageLayoutInput, decode_layout, is_configurable_page, layout_snapshot_json,
    parse_page_layout_input,
};
use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, get, header,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::{collections::BTreeSet, future::Future, pin::Pin, sync::Arc};

// ---------------------------------------------------------------------------
// domain: pure validation and projection
// ---------------------------------------------------------------------------

/// Bounded owner-scope identifier, identical shape to the Work reads.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "ME_LAYOUT_READ_INVALID",
        "Use one bounded page-layout read.",
    )
}

/// Every authoritative fact the owner needs to execute the retained read.
/// Only `page_key` comes from the transport; all other facts are supplied by
/// the composition-resolved authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeLayoutQuery {
    pub company: String,
    pub page_key: String,
    pub user: String,
    pub base: String,
    pub allowed_widget_ids: BTreeSet<String>,
    pub can_publish: bool,
}

/// Fail closed before any SQL is planned, in the retained service's order:
/// unknown page first (`404 PAGE_LAYOUT_UNKNOWN`), then bounded scope
/// identifiers, then the role widget fence (`403 PAGE_LAYOUT_FORBIDDEN`).
pub fn validate(query: &MeLayoutQuery) -> Result<(), BusinessError> {
    if !is_configurable_page(&query.page_key) || query.page_key.chars().count() > 128 {
        return Err(unknown_page());
    }
    if !valid_id(&query.company)
        || !valid_id(&query.user)
        || query.base.is_empty()
        || query.base.chars().count() > 200
        || query.allowed_widget_ids.iter().any(|id| !valid_id(id))
    {
        return Err(invalid());
    }
    if query.allowed_widget_ids.is_empty() {
        return Err(forbidden(
            "PAGE_LAYOUT_FORBIDDEN",
            "This page is unavailable for your current role.",
        ));
    }
    Ok(())
}

fn unknown_page() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAGE_LAYOUT_UNKNOWN",
        "This page has no configurable widgets.",
    )
}

/// Retained cross-scope fence for this variant: only `account-` page keys
/// belong to the account workspace (`403 LAYOUT_SCOPE` in TypeScript).
pub fn scope_fence(page_key: &str) -> Result<(), BusinessError> {
    if !page_key.starts_with("account-") {
        return Err(forbidden(
            "LAYOUT_SCOPE",
            "This layout belongs to another workspace.",
        ));
    }
    Ok(())
}

/// Project owner rows into the exact retained `LayoutSnapshot`. Versions come
/// from the rows; stored widgets outside the role allow-list are dropped.
pub fn project(rows: &[PageLayoutRow], query: &MeLayoutQuery) -> Result<Value, BusinessError> {
    validate(query)?;
    let (personal_row, organization_row) = select_layouts(rows, &query.user);
    let personal = decode_layout(
        personal_row.and_then(|row| row.layout_json.as_deref()),
        &query.allowed_widget_ids,
    )?;
    let organization = decode_layout(
        organization_row.and_then(|row| row.layout_json.as_deref()),
        &query.allowed_widget_ids,
    )?;
    Ok(layout_snapshot_json(
        personal.as_ref(),
        organization.as_ref(),
        personal_row.map_or(0, |row| row.version),
        organization_row.map_or(0, |row| row.version),
        query.can_publish,
    ))
}

/// All facts the owner needs to execute the retained account-scoped command.
/// `company`, `user` and `base` are the exact hash and bind facts of the
/// retained service; there is no assignment fact (`work?.assignmentId ??
/// platform?.assignmentId` is `undefined` on this route, so the hash key is
/// omitted). `allowed_widget_ids` and `can_publish` are composition-resolved
/// authority facts (the retained service always resolves `canPublish` false
/// here), never caller input. `key` is the transport Idempotency-Key already
/// fenced by the HTTP adapter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeLayoutCommandQuery {
    pub company: String,
    pub page_key: String,
    pub user: String,
    pub base: String,
    pub allowed_widget_ids: BTreeSet<String>,
    pub can_publish: bool,
    /// Captured account session id rechecked inside the command
    /// transaction (retained `currentSession` effect). Never caller input.
    pub session_id: String,
    pub key: String,
    pub input: PageLayoutInput,
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// Pre-transaction command fence with the retained service's exact codes and
/// order: role widget fence, publish authority, required layout, widget
/// availability. Scope identifiers use the same bounds as the read fence.
pub fn validate_command(query: &MeLayoutCommandQuery) -> Result<(), BusinessError> {
    if !is_configurable_page(&query.page_key) || query.page_key.chars().count() > 128 {
        return Err(unknown_page());
    }
    if !valid_id(&query.company)
        || !valid_id(&query.user)
        || query.base.is_empty()
        || query.base.chars().count() > 200
        || query.allowed_widget_ids.iter().any(|id| !valid_id(id))
        // The retained account branch always carries a verified session;
        // without its id the in-transaction recheck cannot run.
        || !valid_id(&query.session_id)
    {
        return Err(invalid());
    }
    if query.allowed_widget_ids.is_empty() {
        return Err(forbidden(
            "PAGE_LAYOUT_FORBIDDEN",
            "This page is unavailable for your current role.",
        ));
    }
    if query.input.action == PageLayoutAction::Publish && !query.can_publish {
        return Err(forbidden(
            "LAYOUT_PUBLISH_FORBIDDEN",
            "Company organization management is required to publish a layout.",
        ));
    }
    if query.input.action != PageLayoutAction::Reset && query.input.layout.is_none() {
        return Err(BusinessError::invalid(
            "LAYOUT_REQUIRED",
            "Provide a layout.",
        ));
    }
    if query.input.layout.as_ref().is_some_and(|layout| {
        layout
            .widgets
            .iter()
            .any(|widget| !query.allowed_widget_ids.contains(&widget.id))
    }) {
        return Err(forbidden(
            "WIDGET_UNAVAILABLE",
            "A widget is unavailable for your current role.",
        ));
    }
    Ok(())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The retained layout serialization: struct field order is the Zod schema
/// order (`schemaVersion`, `widgets`; then `id`, `columns`, `height`,
/// `hidden`), matching `JSON.stringify(parsed.layout)` byte for byte.
pub fn layout_json(layout: &crate::domain::page_layouts::PageLayout) -> String {
    serde_json::to_string(layout).unwrap_or_default()
}

/// Exact `JSON.stringify({user,company,base,pageKey,input})` preimage of the
/// retained account service: `assignment` resolves to `undefined` and the key
/// is omitted entirely. Object key order is insertion order in JavaScript,
/// so it is assembled by hand here.
pub fn hash_preimage(query: &MeLayoutCommandQuery) -> String {
    let action = match query.input.action {
        PageLayoutAction::Save => "save",
        PageLayoutAction::Reset => "reset",
        PageLayoutAction::Publish => "publish",
    };
    let layout = query
        .input
        .layout
        .as_ref()
        .map(layout_json)
        .unwrap_or_else(|| "null".to_owned());
    let mut preimage = String::from("{");
    preimage.push_str(&format!("\"user\":{},", json_string(&query.user)));
    preimage.push_str(&format!("\"company\":{},", json_string(&query.company)));
    preimage.push_str(&format!("\"base\":{},", json_string(&query.base)));
    preimage.push_str(&format!("\"pageKey\":{}", json_string(&query.page_key)));
    preimage.push_str(&format!(
        ",\"input\":{{\"action\":{},\"expectedVersion\":{},\"layout\":{}}}",
        json_string(action),
        query.input.expected_version,
        layout,
    ));
    preimage.push('}');
    preimage
}

/// Lowercase hex SHA-256 of [`hash_preimage`], identical to the retained
/// `createHash("sha256").update(JSON.stringify(...)).digest("hex")`.
pub fn command_hash(query: &MeLayoutCommandQuery) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(hash_preimage(query).as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Receipt replay with the retained projection applied again: the stored
/// snapshot is re-fenced to the caller's current widget allow-list and its
/// `canPublish` is replaced by the current fact. A stored value that is not
/// a snapshot object fails closed as unavailable.
pub fn replay_snapshot(
    result_json: &str,
    allowed_widget_ids: &BTreeSet<String>,
    can_publish: bool,
) -> Result<Value, BusinessError> {
    let mut replay: Value = serde_json::from_str(result_json).map_err(|_| unavailable())?;
    let object = replay.as_object_mut().ok_or_else(unavailable)?;
    if object.len() != 5
        || [
            "personal",
            "organization",
            "version",
            "organizationVersion",
            "canPublish",
        ]
        .iter()
        .any(|key| !object.contains_key(*key))
    {
        return Err(unavailable());
    }
    for side in ["personal", "organization"] {
        let filtered = match object.get(side) {
            Some(Value::Object(layout)) => {
                let widgets = layout
                    .get("widgets")
                    .and_then(Value::as_array)
                    .ok_or_else(unavailable)?;
                Value::Object({
                    let mut kept = layout.clone();
                    kept.insert(
                        "widgets".to_owned(),
                        Value::Array(
                            widgets
                                .iter()
                                .filter(|widget| {
                                    widget
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .is_some_and(|id| allowed_widget_ids.contains(id))
                                })
                                .cloned()
                                .collect(),
                        ),
                    );
                    kept
                })
            }
            Some(Value::Null) | None => Value::Null,
            _ => return Err(unavailable()),
        };
        object.insert(side.to_owned(), filtered);
    }
    object.insert("canPublish".to_owned(), Value::Bool(can_publish));
    Ok(replay)
}

pub fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "Use the original command or a new key.",
    )
}

pub fn version_conflict() -> BusinessError {
    conflict(
        "VERSION_CONFLICT",
        "The saved layout changed. Reload the latest layout before saving.",
    )
}

/// Retained in-transaction session recheck failure (`401 SESSION_EXPIRED`).
pub fn session_expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_EXPIRED",
        "Sign in again.",
    )
}

// ---------------------------------------------------------------------------
// application: ports, no SQL
// ---------------------------------------------------------------------------

pub type LayoutFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
pub type ContextFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reader. Composition injects the sqlx-backed implementation; the HTTP
/// adapter never sees a connection.
pub trait MeLayoutRead: Send + Sync {
    fn read(&self, query: MeLayoutQuery) -> LayoutFuture<'_, Vec<PageLayoutRow>>;
}

/// Composition-resolved account authority facts. Never caller input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeLayoutContext {
    pub company: String,
    pub user: String,
    pub base: String,
    pub allowed_widget_ids: BTreeSet<String>,
    pub can_publish: bool,
}

pub trait MeLayoutAuthority: Send + Sync {
    fn context<'a>(
        &'a self,
        host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> ContextFuture<'a, MeLayoutContext>;
}

/// Composition-resolved facts for one account layout command. Mirrors
/// [`MeLayoutContext`]; the retained service binds no assignment identity on
/// this route. None of these are caller input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeLayoutCommandContext {
    pub company: String,
    pub user: String,
    pub base: String,
    pub allowed_widget_ids: BTreeSet<String>,
    pub can_publish: bool,
    /// Captured account session id rechecked inside the command
    /// transaction (`pc_session_local_share`). Never caller input.
    pub session_id: String,
}

/// Composition resolves the current account session, workspace scope and
/// widget allow-list from the request headers. The command cannot be reached
/// without a fact set from this trait.
pub trait MeLayoutCommandAuthority: Send + Sync {
    fn context<'a>(
        &'a self,
        host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> ContextFuture<'a, MeLayoutCommandContext>;
}

/// The owner executes the retained command in one transaction: advisory
/// lock, idempotency receipt, version fence, layout upsert, re-read and
/// receipt insert. Composition injects the Pg implementation; the HTTP
/// adapter never sees a connection.
pub trait MeLayoutCommand: Send + Sync {
    fn command(
        &self,
        query: MeLayoutCommandQuery,
        request_hash: String,
        now: i64,
    ) -> LayoutFuture<'_, Value>;
}

/// Validate once at the application boundary, hash with the retained
/// preimage, then dispatch to the injected owner writer.
pub async fn handle_command(
    port: &dyn MeLayoutCommand,
    query: MeLayoutCommandQuery,
    now: i64,
) -> Result<Value, BusinessError> {
    validate_command(&query)?;
    let request_hash = command_hash(&query);
    port.command(query, request_hash, now).await
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_LAYOUT_UNAVAILABLE",
        "The native Work layout is unavailable.",
    )
}

fn transaction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

// ---------------------------------------------------------------------------
// adapters: sqlx execution
// ---------------------------------------------------------------------------

/// Pg-backed owner reader.
pub struct PgMeLayoutRead {
    pool: DatabasePool,
}

impl PgMeLayoutRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl MeLayoutRead for PgMeLayoutRead {
    fn read(&self, query: MeLayoutQuery) -> LayoutFuture<'_, Vec<PageLayoutRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = query.company;
        let page_key = query.page_key;
        let user = query.user;
        let base = query.base;
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let page_key = page_key.clone();
                let user = user.clone();
                let base = base.clone();
                Box::pin(async move {
                    read_page_layout_rows(&mut *connection, &company, &page_key, &user, &base).await
                })
            })
            .await
            .map_err(transaction)
        })
    }
}

/// Retained `wp_lock_page_layout` plan (`LOCK_PAGE_LAYOUT` in
/// `domain/native_read_registry.rs`) with `?` rewritten to `$1`.
pub const PAGE_LAYOUT_LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";

/// Retained `wp_rd_page_layout_receipt` plan with `?` rewritten to `$1`.
pub const PAGE_LAYOUT_RECEIPT_SQL: &str =
    "SELECT request_hash,result_json FROM page_layout_receipts WHERE id=$1";

/// Retained `wp_page_layout_save` statement (`adapters/owner_write_postgres.rs`
/// `WP_PAGE_LAYOUT_SAVE`), including its conflict target.
pub const PAGE_LAYOUT_SAVE_SQL: &str = "INSERT INTO page_layouts(company_id,owner_id,workspace_base,page_key,layout_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,owner_id,workspace_base,page_key) DO UPDATE SET layout_json=excluded.layout_json,version=excluded.version,updated_at=excluded.updated_at";

/// Retained `wp_page_layout_receipt_save` statement
/// (`WP_PAGE_LAYOUT_RECEIPT_SAVE` in the owner-write adapter).
pub const PAGE_LAYOUT_RECEIPT_SAVE_SQL: &str = "INSERT INTO page_layout_receipts(id,request_hash,result_json,actor_id,company_id,workspace_base,page_key,action,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";

fn action_str(action: PageLayoutAction) -> &'static str {
    match action {
        PageLayoutAction::Save => "save",
        PageLayoutAction::Reset => "reset",
        PageLayoutAction::Publish => "publish",
    }
}

async fn plan_row_exists(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<bool, PgTransactionError<BusinessError>> {
    let planned = identity_plan(kind, values)?;
    let row = sqlx::query_with(
        sqlx::AssertSqlSafe(positional_sql(planned.sql)),
        plan_args(&planned.values)?,
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(row.is_some())
}

/// Retained account-branch recheck inside the command transaction: the
/// captured session must still be current. Failure returns before the
/// receipt read, so the unit rolls back with no write.
async fn stage_me_session_recheck(
    connection: &mut PgConnection,
    query: &MeLayoutCommandQuery,
) -> Result<(), PgTransactionError<BusinessError>> {
    let current = plan_row_exists(
        connection,
        "pc_session_local_share",
        &[json!(query.session_id), json!(query.user)],
    )
    .await?;
    if !current {
        return Err(session_expired().into());
    }
    Ok(())
}

fn read_query(query: &MeLayoutCommandQuery) -> MeLayoutQuery {
    MeLayoutQuery {
        company: query.company.clone(),
        page_key: query.page_key.clone(),
        user: query.user.clone(),
        base: query.base.clone(),
        allowed_widget_ids: query.allowed_widget_ids.clone(),
        can_publish: query.can_publish,
    }
}

/// Pg-backed owner writer. One transaction proves the retained account
/// command sequence: advisory lock on `company:base:pageKey`, in-tx session
/// recheck, receipt replay/conflict, expected-version fence, layout upsert,
/// re-read and receipt insert. `run_once` keeps the admitted transaction
/// single-shot, matching the retained `db.transaction` call. No authority
/// is granted here: composition resolved the verified context (and its
/// session bind) before dispatch; the recheck revalidates it in-unit.
pub struct PgMeLayoutCommand {
    pool: DatabasePool,
}

impl PgMeLayoutCommand {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl MeLayoutCommand for PgMeLayoutCommand {
    fn command(
        &self,
        query: MeLayoutCommandQuery,
        request_hash: String,
        now: i64,
    ) -> LayoutFuture<'_, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let query = query.clone();
                let request_hash = request_hash.clone();
                Box::pin(async move {
                    let scope = format!("{}:{}:{}", query.company, query.base, query.page_key);
                    sqlx::query(PAGE_LAYOUT_LOCK_SQL)
                        .bind(scope)
                        .execute(&mut *connection)
                        .await?;
                    // Retained order: session recheck stages before the
                    // receipt read, inside this same unit.
                    stage_me_session_recheck(&mut *connection, &query).await?;
                    let prior = sqlx::query(PAGE_LAYOUT_RECEIPT_SQL)
                        .bind(&query.key)
                        .fetch_optional(&mut *connection)
                        .await?;
                    if let Some(prior) = prior {
                        let prior_hash: String = prior.try_get("request_hash")?;
                        if prior_hash != request_hash {
                            return Err(idempotency_conflict().into());
                        }
                        let result_json: String = prior.try_get("result_json")?;
                        return replay_snapshot(
                            &result_json,
                            &query.allowed_widget_ids,
                            query.can_publish,
                        )
                        .map_err(PgTransactionError::from);
                    }
                    let before_rows = read_page_layout_rows(
                        &mut *connection,
                        &query.company,
                        &query.page_key,
                        &query.user,
                        &query.base,
                    )
                    .await?;
                    let (personal_row, organization_row) =
                        select_layouts(&before_rows, &query.user);
                    let publish = query.input.action == PageLayoutAction::Publish;
                    let current = if publish {
                        organization_row.map_or(0, |row| row.version)
                    } else {
                        personal_row.map_or(0, |row| row.version)
                    };
                    if current != query.input.expected_version {
                        return Err(version_conflict().into());
                    }
                    let value = if query.input.action == PageLayoutAction::Reset {
                        None
                    } else {
                        query.input.layout.as_ref().map(layout_json)
                    };
                    let owner = if publish {
                        "organization"
                    } else {
                        query.user.as_str()
                    };
                    let owner_base = if publish { "*" } else { query.base.as_str() };
                    sqlx::query(PAGE_LAYOUT_SAVE_SQL)
                        .bind(&query.company)
                        .bind(owner)
                        .bind(owner_base)
                        .bind(&query.page_key)
                        .bind(value)
                        .bind(current + 1)
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    let after_rows = read_page_layout_rows(
                        &mut *connection,
                        &query.company,
                        &query.page_key,
                        &query.user,
                        &query.base,
                    )
                    .await?;
                    let after = project(&after_rows, &read_query(&query))?;
                    sqlx::query(PAGE_LAYOUT_RECEIPT_SAVE_SQL)
                        .bind(&query.key)
                        .bind(&request_hash)
                        .bind(serde_json::to_string(&after).unwrap_or_default())
                        .bind(&query.user)
                        .bind(&query.company)
                        .bind(&query.base)
                        .bind(&query.page_key)
                        .bind(action_str(query.input.action))
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    Ok(after)
                })
            })
            .await
            .map_err(transaction)
        })
    }
}

// ---------------------------------------------------------------------------
// http: exact envelope, headers and transport guards
// ---------------------------------------------------------------------------

const BODY_LIMIT: usize = 192_000;

fn command_invalid() -> BusinessError {
    BusinessError::invalid(
        "LAYOUT_REQUEST_INVALID",
        "Use the current page-layout route.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Provide valid JSON.")
}

fn input_too_large() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "INPUT_TOO_LARGE",
        "Shorten the content before saving.",
    )
}

/// `serviceCommandBody` accepts exactly `[A-Za-z0-9:_.-]`, 8..=180 characters.
fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

struct MeLayoutState {
    hosts: BTreeSet<String>,
    read: Arc<dyn MeLayoutRead>,
    authority: Arc<dyn MeLayoutAuthority>,
    command: Arc<dyn MeLayoutCommand>,
    command_authority: Arc<dyn MeLayoutCommandAuthority>,
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn secured(mut response: Response) -> Response {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    // Retained `serviceCommandBody` oversize failure is HTTP 413, not 422.
    let status = if error.code == "INPUT_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    };
    json_response(
        status,
        serde_json::json!({"error": {"code": error.code, "message": error.message}}),
    )
}

fn validate_snapshot(data: &Value) -> Result<(), BusinessError> {
    let Value::Object(map) = data else {
        return Err(unavailable());
    };
    if map.len() != 5
        || [
            "personal",
            "organization",
            "version",
            "organizationVersion",
            "canPublish",
        ]
        .iter()
        .any(|key| !map.contains_key(*key))
    {
        return Err(unavailable());
    }
    Ok(())
}

fn host_of<'a>(state: &MeLayoutState, headers: &'a HeaderMap) -> Result<&'a str, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    if !state.hosts.contains(host) {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Not found.",
        ));
    }
    Ok(host)
}

impl MeLayoutState {
    async fn read(
        &self,
        headers: &HeaderMap,
        page_key: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(invalid());
        }
        if !is_configurable_page(page_key) || page_key.chars().count() > 128 {
            return Err(unknown_page());
        }
        let host = host_of(self, headers)?;
        let context = self.authority.context(host, page_key, headers).await?;
        scope_fence(page_key)?;
        let query = MeLayoutQuery {
            company: context.company,
            page_key: page_key.to_owned(),
            user: context.user,
            base: context.base,
            allowed_widget_ids: context.allowed_widget_ids,
            // The retained account variant never grants publishing.
            can_publish: false,
        };
        validate(&query)?;
        let rows = self.read.read(query.clone()).await?;
        let data = project(&rows, &query)?;
        validate_snapshot(&data)?;
        Ok(json_response(StatusCode::OK, canonical_envelope(data)))
    }

    async fn command(
        &self,
        headers: &HeaderMap,
        page_key: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(command_invalid());
        }
        if !is_configurable_page(page_key) || page_key.chars().count() > 128 {
            return Err(unknown_page());
        }
        let host = host_of(self, headers)?;
        // `serviceCommandBody`: a present Origin must be the application
        // origin for this Host; an absent Origin is admitted.
        if let Some(origin) = unique_header(headers, header::ORIGIN)? {
            let authority = origin.split_once("://").map(|(_, rest)| rest);
            if authority != Some(host) {
                return Err(origin_forbidden());
            }
        }
        let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| valid_command_key(value))
            .ok_or_else(command_key_required)?;
        if body.len() > BODY_LIMIT {
            return Err(input_too_large());
        }
        let value: Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
        let input = parse_page_layout_input(&value)?;
        let context = self
            .command_authority
            .context(host, page_key, headers)
            .await?;
        scope_fence(page_key)?;
        let query = MeLayoutCommandQuery {
            company: context.company,
            page_key: page_key.to_owned(),
            user: context.user,
            base: context.base,
            allowed_widget_ids: context.allowed_widget_ids,
            // The retained account variant never grants publishing.
            can_publish: false,
            session_id: context.session_id,
            key: key.to_owned(),
            input,
        };
        let data = handle_command(self.command.as_ref(), query, now_millis()).await?;
        validate_snapshot(&data)?;
        Ok(json_response(StatusCode::OK, canonical_envelope(data)))
    }
}

async fn read_handler(
    State(state): State<Arc<MeLayoutState>>,
    Path(page_key): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    match state
        .read(request.headers(), &page_key, query.as_deref())
        .await
    {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn command_handler(
    State(state): State<Arc<MeLayoutState>>,
    Path(page_key): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(input_too_large()),
    };
    match state
        .command(&headers, &page_key, query.as_deref(), &body)
        .await
    {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

fn route(
    hosts: Vec<String>,
    read: Arc<dyn MeLayoutRead>,
    authority: Arc<dyn MeLayoutAuthority>,
    command: Arc<dyn MeLayoutCommand>,
    command_authority: Arc<dyn MeLayoutCommandAuthority>,
) -> Result<Router, BusinessError> {
    let configured: BTreeSet<String> = hosts.into_iter().collect();
    if configured.is_empty() || configured.iter().any(|host| host.is_empty()) {
        return Err(BusinessError::invalid(
            "ME_LAYOUT_CONFIGURATION_INVALID",
            "Use exact distinct registered Account hosts.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/me/page-layouts/{page_key}",
            get(read_handler).post(command_handler),
        )
        .with_state(Arc::new(MeLayoutState {
            hosts: configured,
            read,
            authority,
            command,
            command_authority,
        })))
}

/// Composition-facing constructor: exact registered Account hosts share one
/// pool owned by this crate, serving both the owner read and the owner
/// command. The lead mounts the returned Router.
pub fn router(
    hosts: Vec<String>,
    pool: DatabasePool,
    authority: Arc<dyn MeLayoutAuthority>,
    command_authority: Arc<dyn MeLayoutCommandAuthority>,
) -> Result<Router, BusinessError> {
    route(
        hosts,
        Arc::new(PgMeLayoutRead::new(pool.clone())) as Arc<dyn MeLayoutRead>,
        authority,
        Arc::new(PgMeLayoutCommand::new(pool)) as Arc<dyn MeLayoutCommand>,
        command_authority,
    )
}

/// Test-facing constructor with deterministic owner reader and writer.
pub fn router_with_ports(
    hosts: Vec<String>,
    read: Arc<dyn MeLayoutRead>,
    authority: Arc<dyn MeLayoutAuthority>,
    command: Arc<dyn MeLayoutCommand>,
    command_authority: Arc<dyn MeLayoutCommandAuthority>,
) -> Result<Router, BusinessError> {
    route(hosts, read, authority, command, command_authority)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::page_layouts_read::PAGE_LAYOUTS_READ_SQL;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    struct Fixed {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl MeLayoutRead for Fixed {
        fn read(&self, query: MeLayoutQuery) -> LayoutFuture<'_, Vec<PageLayoutRow>> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    query.company, query.user, query.page_key, query.base
                ));
                Ok(vec![
                    PageLayoutRow {
                        owner_id: "user-1".into(),
                        layout_json: Some(
                            r#"{"schemaVersion":1,"widgets":[{"id":"w2","columns":12,"height":null,"hidden":false}]}"#
                                .into(),
                        ),
                        version: 2,
                    },
                    PageLayoutRow {
                        owner_id: "organization".into(),
                        layout_json: Some(
                            r#"{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false},{"id":"gone","columns":6,"height":null,"hidden":false}]}"#
                                .into(),
                        ),
                        version: 5,
                    },
                ])
            })
        }
    }

    struct Authority;

    impl MeLayoutAuthority for Authority {
        fn context<'a>(
            &'a self,
            _host: &'a str,
            _page_key: &'a str,
            _headers: &'a HeaderMap,
        ) -> ContextFuture<'a, MeLayoutContext> {
            Box::pin(async {
                Ok(MeLayoutContext {
                    company: "account".into(),
                    user: "user-1".into(),
                    base: "/account".into(),
                    allowed_widget_ids: BTreeSet::from(["w1".to_owned(), "w2".to_owned()]),
                    can_publish: false,
                })
            })
        }
    }

    struct FixedCommand {
        seen: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl MeLayoutCommand for FixedCommand {
        fn command(
            &self,
            query: MeLayoutCommandQuery,
            request_hash: String,
            _now: i64,
        ) -> LayoutFuture<'_, Value> {
            self.seen
                .lock()
                .unwrap()
                .push((query.key.clone(), request_hash));
            Box::pin(async move {
                Ok(json!({
                    "personal": {"schemaVersion": 1, "widgets": [{"id": "w1", "columns": 6, "height": null, "hidden": false}]},
                    "organization": null,
                    "version": 3,
                    "organizationVersion": 0,
                    "canPublish": false,
                }))
            })
        }
    }

    struct CommandAuthority;

    impl MeLayoutCommandAuthority for CommandAuthority {
        fn context<'a>(
            &'a self,
            _host: &'a str,
            _page_key: &'a str,
            _headers: &'a HeaderMap,
        ) -> ContextFuture<'a, MeLayoutCommandContext> {
            Box::pin(async {
                Ok(MeLayoutCommandContext {
                    company: "account".into(),
                    user: "user-1".into(),
                    base: "/account".into(),
                    allowed_widget_ids: BTreeSet::from(["w1".to_owned(), "w2".to_owned()]),
                    can_publish: false,
                    session_id: "session-1".into(),
                })
            })
        }
    }

    fn router_with_ports_for_tests(
        seen: Arc<Mutex<Vec<String>>>,
        command_seen: Arc<Mutex<Vec<(String, String)>>>,
    ) -> Router {
        router_with_ports(
            vec!["account.jesadakorn.com".into()],
            Arc::new(Fixed { seen }),
            Arc::new(Authority),
            Arc::new(FixedCommand { seen: command_seen }),
            Arc::new(CommandAuthority),
        )
        .unwrap()
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Value) {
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
        let value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
        (status, head.to_owned(), value)
    }

    async fn spawn(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, server)
    }

    fn get(host: &str, path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    fn post(host: &str, path: &str, key: Option<&str>, origin: Option<&str>, body: &str) -> String {
        let mut raw =
            format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n");
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        ));
        raw
    }

    #[tokio::test]
    async fn cross_scope_page_fails_closed_before_the_read() {
        // TS parity: a configurable key outside the `account-` scope is
        // `403 LAYOUT_SCOPE` and never reaches the owner read.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = spawn(router_with_ports_for_tests(
            seen.clone(),
            Arc::new(Mutex::new(Vec::new())),
        ))
        .await;
        let (status, head, value) = http(
            addr,
            get(
                "account.jesadakorn.com",
                "/api/v1/me/page-layouts/people-directory",
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "LAYOUT_SCOPE");
        let head = head.to_ascii_lowercase();
        assert!(head.contains("cache-control: private, no-store"));
        assert!(head.contains("referrer-policy: no-referrer"));
        assert!(head.contains("x-content-type-options: nosniff"));
        assert!(seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[test]
    fn scope_and_read_validation_use_the_retained_codes_in_order() {
        assert_eq!(
            scope_fence("people-directory").unwrap_err().code,
            "LAYOUT_SCOPE"
        );
        assert!(scope_fence("account-home").is_ok());
        let mut query = MeLayoutQuery {
            company: "account".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/account".into(),
            allowed_widget_ids: BTreeSet::from(["w1".to_owned()]),
            can_publish: false,
        };
        assert!(validate(&query).is_ok());
        query.page_key = "account-home".into();
        assert_eq!(validate(&query).unwrap_err().code, "PAGE_LAYOUT_UNKNOWN");
        query.page_key = "people-directory".into();
        query.allowed_widget_ids.clear();
        assert_eq!(validate(&query).unwrap_err().code, "PAGE_LAYOUT_FORBIDDEN");
    }

    #[tokio::test]
    async fn cross_scope_post_fails_closed_before_dispatch() {
        // TS parity: the scope fence precedes command validation and the
        // owner writer is never dispatched for a cross-scope key.
        let command_seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = spawn(router_with_ports_for_tests(
            Arc::new(Mutex::new(Vec::new())),
            command_seen.clone(),
        ))
        .await;
        let body = r#"{"action":"save","expectedVersion":2,"layout":{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false}]}}"#;
        let (status, head, value) = http(
            addr,
            post(
                "account.jesadakorn.com",
                "/api/v1/me/page-layouts/people-directory",
                Some("wp-layout:save:1"),
                Some("https://account.jesadakorn.com"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "LAYOUT_SCOPE");
        assert!(
            head.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
        assert!(command_seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn post_transport_guards_fail_closed_before_dispatch() {
        let command_seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = spawn(router_with_ports_for_tests(
            Arc::new(Mutex::new(Vec::new())),
            command_seen.clone(),
        ))
        .await;
        let body = r#"{"action":"publish","expectedVersion":0,"layout":{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false}]}}"#;
        let (status, _, value) = http(
            addr,
            post(
                "account.jesadakorn.com",
                "/api/v1/me/page-layouts/people-directory",
                Some("wp-layout:publish:1"),
                Some("https://account.jesadakorn.com"),
                body,
            ),
        )
        .await;
        // The retained scope fence precedes the publish fence.
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "LAYOUT_SCOPE");
        let save = r#"{"action":"save","expectedVersion":2,"layout":{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false}]}}"#;
        let (status, _, value) = http(
            addr,
            post(
                "account.jesadakorn.com",
                "/api/v1/me/page-layouts/people-directory",
                None,
                Some("https://account.jesadakorn.com"),
                save,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, _, value) = http(
            addr,
            post(
                "account.jesadakorn.com",
                "/api/v1/me/page-layouts/people-directory",
                Some("wp-layout:save:1"),
                Some("https://other.example.test"),
                save,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        let oversize = "x".repeat(BODY_LIMIT + 1);
        let (status, _, value) = http(
            addr,
            post(
                "account.jesadakorn.com",
                "/api/v1/me/page-layouts/people-directory",
                Some("wp-layout:save:1"),
                Some("https://account.jesadakorn.com"),
                &oversize,
            ),
        )
        .await;
        assert_eq!(status, 413);
        assert_eq!(value["error"]["code"], "INPUT_TOO_LARGE");
        assert!(command_seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn unknown_page_query_and_wrong_host_fail_closed() {
        let (addr, server) = spawn(router_with_ports_for_tests(
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(Vec::new())),
        ))
        .await;
        assert_eq!(
            http(
                addr,
                get(
                    "account.jesadakorn.com",
                    "/api/v1/me/page-layouts/account-home"
                )
            )
            .await
            .0,
            404
        );
        assert_eq!(
            http(
                addr,
                get(
                    "account.jesadakorn.com",
                    "/api/v1/me/page-layouts/people-directory?x=1"
                )
            )
            .await
            .0,
            422
        );
        assert_eq!(
            http(
                addr,
                get(
                    "other.jesadakorn.com",
                    "/api/v1/me/page-layouts/people-directory"
                )
            )
            .await
            .0,
            404
        );
        let _ = server.abort();
    }

    fn command_query() -> MeLayoutCommandQuery {
        use crate::domain::page_layouts::{
            LayoutItem, PageLayout, PageLayoutAction, PageLayoutInput,
        };
        MeLayoutCommandQuery {
            company: "account".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/account".into(),
            allowed_widget_ids: BTreeSet::from(["w1".to_owned(), "w2".to_owned()]),
            can_publish: false,
            session_id: "session-1".into(),
            key: "wp-layout:save:1".into(),
            input: PageLayoutInput {
                action: PageLayoutAction::Save,
                expected_version: 2,
                layout: Some(PageLayout {
                    schema_version: 1,
                    widgets: vec![
                        LayoutItem {
                            id: "w1".into(),
                            columns: 6,
                            height: None,
                            hidden: false,
                        },
                        LayoutItem {
                            id: "w2".into(),
                            columns: 12,
                            height: Some(400),
                            hidden: true,
                        },
                    ],
                }),
            },
        }
    }

    #[test]
    fn hash_preimage_omits_the_assignment_key() {
        assert_eq!(
            hash_preimage(&command_query()),
            r#"{"user":"user-1","company":"account","base":"/account","pageKey":"people-directory","input":{"action":"save","expectedVersion":2,"layout":{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false},{"id":"w2","columns":12,"height":400,"hidden":true}]}}}"#
        );
        assert_eq!(command_hash(&command_query()).len(), 64);
    }

    #[test]
    fn command_validation_uses_the_retained_codes_in_order() {
        use crate::domain::page_layouts::PageLayoutAction;
        assert!(validate_command(&command_query()).is_ok());
        let mut bad = command_query();
        bad.allowed_widget_ids.clear();
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "PAGE_LAYOUT_FORBIDDEN"
        );
        let mut bad = command_query();
        bad.input.action = PageLayoutAction::Publish;
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "LAYOUT_PUBLISH_FORBIDDEN"
        );
        let mut bad = command_query();
        bad.input.layout = None;
        assert_eq!(validate_command(&bad).unwrap_err().code, "LAYOUT_REQUIRED");
        let mut bad = command_query();
        bad.input.action = PageLayoutAction::Reset;
        assert!(validate_command(&bad).is_ok());
        let mut bad = command_query();
        bad.input.layout.as_mut().unwrap().widgets[0].id = "gone".into();
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "WIDGET_UNAVAILABLE"
        );
    }

    #[test]
    fn command_validation_fails_closed_without_session_bind() {
        let mut bad = command_query();
        bad.session_id.clear();
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "ME_LAYOUT_READ_INVALID"
        );
        let expired = session_expired();
        assert_eq!(expired.code, "SESSION_EXPIRED");
        assert_eq!(expired.kind, FailureKind::Unauthenticated);
        assert_eq!(expired.message, "Sign in again.");
    }

    #[test]
    fn replay_refilters_widgets_and_replaces_can_publish() {
        let stored = r#"{"personal":{"schemaVersion":1,"widgets":[{"id":"w2","columns":12,"height":null,"hidden":false},{"id":"gone","columns":6,"height":null,"hidden":false}]},"organization":null,"version":3,"organizationVersion":0,"canPublish":false}"#;
        let allowed = BTreeSet::from(["w2".to_owned()]);
        let replay = replay_snapshot(stored, &allowed, false).unwrap();
        assert_eq!(replay["personal"]["widgets"].as_array().unwrap().len(), 1);
        assert_eq!(replay["canPublish"], false);
        assert!(replay_snapshot("not-json", &allowed, false).is_err());
    }

    #[test]
    fn command_statements_are_the_retained_owner_sql() {
        assert_eq!(
            PAGE_LAYOUTS_READ_SQL,
            "SELECT owner_id,layout_json,version FROM page_layouts WHERE company_id=$1 AND page_key=$2 AND ((owner_id=$3 AND workspace_base=$4) OR (owner_id=$5 AND workspace_base=$6))"
        );
        assert_eq!(
            PAGE_LAYOUT_LOCK_SQL,
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
        assert_eq!(
            PAGE_LAYOUT_RECEIPT_SQL,
            "SELECT request_hash,result_json FROM page_layout_receipts WHERE id=$1"
        );
        assert_eq!(
            PAGE_LAYOUT_SAVE_SQL,
            "INSERT INTO page_layouts(company_id,owner_id,workspace_base,page_key,layout_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,owner_id,workspace_base,page_key) DO UPDATE SET layout_json=excluded.layout_json,version=excluded.version,updated_at=excluded.updated_at"
        );
        assert_eq!(
            PAGE_LAYOUT_RECEIPT_SAVE_SQL,
            "INSERT INTO page_layout_receipts(id,request_hash,result_json,actor_id,company_id,workspace_base,page_key,action,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"
        );
        assert_eq!(idempotency_conflict().code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(version_conflict().code, "VERSION_CONFLICT");
    }

    #[tokio::test]
    async fn command_validates_hashes_and_dispatches() {
        use crate::domain::page_layouts::{PageLayoutAction, PageLayoutInput};
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = FixedCommand { seen: seen.clone() };
        let mut query = command_query();
        query.input = PageLayoutInput {
            action: PageLayoutAction::Reset,
            expected_version: 2,
            layout: None,
        };
        let expected_hash = command_hash(&query);
        let value = handle_command(&port, query, 42).await.unwrap();
        assert_eq!(value["version"], 3);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [("wp-layout:save:1".to_owned(), expected_hash)]
        );
        let mut bad = command_query();
        bad.input.action = PageLayoutAction::Publish;
        assert_eq!(
            handle_command(&port, bad, 42).await.unwrap_err().code,
            "LAYOUT_PUBLISH_FORBIDDEN"
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn hosts_must_be_exact_and_distinct() {
        assert!(
            route(
                vec![],
                Arc::new(Fixed {
                    seen: Arc::new(Mutex::new(Vec::new()))
                }),
                Arc::new(Authority),
                Arc::new(FixedCommand {
                    seen: Arc::new(Mutex::new(Vec::new()))
                }),
                Arc::new(CommandAuthority),
            )
            .is_err()
        );
    }
}
