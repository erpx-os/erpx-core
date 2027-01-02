//! Production read unit for the workplace Inbox.
//!
//! Notices and Work-projection delivery rows are read directly from the
//! collaboration-owned Inbox tables. Every other record destination is a
//! composition port; when that port is absent the unit fails closed with
//! `INBOX_TARGET_PORT_UNAVAILABLE` rather than inventing a link.
use crate::adapters::command_ledger::{Error, source_changed};
use crate::adapters::inbox_http::{
    InboxCategoryCounts, InboxItemData, InboxPageData, InboxSummaryData,
};
use crate::adapters::inbox_qualification::{
    CandidateFacts, CandidateVerdict, ResolveProofs, is_staff_notification_source_type,
    qualify_candidate, qualify_page,
};
use crate::domain::field_inbox::FieldInboxCandidate;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

pub type InboxTargetFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<InboxTarget>, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Default)]
pub struct InboxTarget {
    pub href: Option<String>,
    pub source: Option<Value>,
}

/// Cross-owner destination resolver. Composition binds it to the owning
/// read models; the Inbox unit never guesses a URL.
pub trait InboxTargetPort: Send {
    fn target<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        source_type: &'a str,
        source_id: &'a str,
        source_version: i64,
    ) -> InboxTargetFuture<'a>;
}

/// The Field partition requires original owner evidence, rather than the
/// similarly named generic targets.
pub trait InboxFieldTargetPort: Send {
    fn target<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        source_type: &'a str,
        source_id: &'a str,
    ) -> InboxFieldTargetFuture<'a>;

    fn require_current<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
    ) -> InboxFieldRecheckFuture<'a>;
}

pub type InboxFieldTargetFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<InboxTarget>, Error>> + Send + 'a>>;

pub type InboxFieldRecheckFuture<'a> = Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;

/// Fail-closed resolver used when composition has not supplied owner targets.
pub struct UnavailableInboxTargets;

impl InboxTargetPort for UnavailableInboxTargets {
    fn target<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        _source_type: &'a str,
        _source_id: &'a str,
        _source_version: i64,
    ) -> InboxTargetFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "INBOX_TARGET_PORT_UNAVAILABLE",
                "This Inbox destination requires its owning workspace.",
            ))
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InboxCursor {
    pub at: i64,
    pub id: String,
}

// An encoded cursor must be able to carry the entire 512 UTF-16-unit ID
// even when JSON escapes every character.
pub const MAX_INBOX_CURSOR_LENGTH: usize = 4_224;

const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(BASE64URL[((n >> 18) & 63) as usize] as char);
        out.push(BASE64URL[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64URL[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(BASE64URL[(n & 63) as usize] as char);
        }
    }
    out
}

fn base64url_decode(input: &str) -> Result<Vec<u8>, ()> {
    fn value(byte: u8) -> Result<u32, ()> {
        match byte {
            b'A'..=b'Z' => Ok((byte - b'A') as u32),
            b'a'..=b'z' => Ok((byte - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((byte - b'0' + 52) as u32),
            b'-' => Ok(62),
            b'_' => Ok(63),
            _ => Err(()),
        }
    }
    let bytes = input.as_bytes();
    if bytes.len() % 4 == 1 {
        return Err(());
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut n = 0_u32;
        for (index, byte) in chunk.iter().enumerate() {
            n |= value(*byte)? << (18 - index * 6);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

impl InboxCursor {
    pub fn encode(&self) -> String {
        base64url_encode(
            serde_json::json!({"at": self.at, "id": self.id})
                .to_string()
                .as_bytes(),
        )
    }

    pub fn decode(value: &str) -> Result<Self, BusinessError> {
        if value.is_empty() || value.len() > MAX_INBOX_CURSOR_LENGTH {
            return Err(cursor_invalid());
        }
        let bytes = base64url_decode(value).map_err(|_| cursor_invalid())?;
        let parsed: Value = serde_json::from_slice(&bytes).map_err(|_| cursor_invalid())?;
        let at = parsed["at"]
            .as_i64()
            .filter(|value| (0..=9_007_199_254_740_991).contains(value))
            .ok_or_else(cursor_invalid)?;
        let id = parsed["id"]
            .as_str()
            .filter(|value| !value.is_empty() && value.chars().count() <= 512)
            .ok_or_else(cursor_invalid)?;
        Ok(Self { at, id: id.into() })
    }
}

fn cursor_invalid() -> BusinessError {
    BusinessError::invalid("INVALID_CURSOR", "Restart the Inbox list.")
}

/// Selected Work facts supplied by composition.
#[derive(Clone, Debug)]
pub struct InboxScope {
    pub user_id: UserId,
    pub company_id: CompanyId,
    pub assignment_id: AssignmentId,
    pub assignment_version: i64,
    pub now: i64,
}

impl InboxScope {
    pub fn new(
        company_id: impl Into<String>,
        user_id: impl Into<String>,
        assignment_id: impl Into<String>,
        now: i64,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            user_id: UserId::new(user_id)?,
            company_id: CompanyId::new(company_id)?,
            assignment_id: AssignmentId::new(assignment_id)?,
            assignment_version: 0,
            now,
        })
    }

    pub fn assignment_version(mut self, version: i64) -> Self {
        self.assignment_version = version;
        self
    }
}

#[derive(Clone, Debug)]
pub struct InboxNotificationQuery {
    pub view: Option<String>,
    pub category: Option<String>,
    pub search: String,
    pub cursor: Option<String>,
    pub limit: usize,
}

pub struct NoticesPage {
    pub items: Vec<Value>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

fn notice_limit(limit: usize) -> usize {
    limit.clamp(1, 100)
}

fn shape_notices(rows: Vec<Value>, limit: usize) -> NoticesPage {
    let limit = notice_limit(limit);
    let has_more = rows.len() > limit;
    let mut items = rows;
    items.truncate(limit);
    let next_cursor = if has_more {
        items.last().and_then(|item| {
            Some(
                InboxCursor {
                    at: item["created_at"].as_i64()?,
                    id: item["id"].as_str()?.to_owned(),
                }
                .encode(),
            )
        })
    } else {
        None
    };
    let has_more = has_more && next_cursor.is_some();
    NoticesPage {
        items,
        next_cursor,
        has_more,
    }
}

pub struct PgInboxUnit<'c> {
    connection: &'c mut PgConnection,
    scope: InboxScope,
    targets: &'c mut dyn InboxTargetPort,
    field: Option<&'c mut dyn InboxFieldTargetPort>,
    personal_deliveries: bool,
}

impl<'c> PgInboxUnit<'c> {
    /// The caller must already hold its Holding connection transaction and all
    /// owner read locks required by its route.
    pub fn new(
        connection: &'c mut PgConnection,
        scope: InboxScope,
        targets: &'c mut dyn InboxTargetPort,
    ) -> Self {
        Self {
            connection,
            scope,
            targets,
            field: None,
            personal_deliveries: false,
        }
    }

    /// Personal-delivery readers evaluate the same owner-signed proofs as
    /// every other read: notices and Calendar rows are proved on this
    /// connection, and staff rows stand or fall with the bound port's
    /// visible verdict. The flag only changes the port-unavailable case —
    /// when composition bound no delegate for a staff source, that row
    /// drops instead of failing the whole read.
    pub fn for_personal_deliveries(mut self) -> Self {
        self.personal_deliveries = true;
        self
    }

    pub fn with_field_targets(mut self, field: &'c mut dyn InboxFieldTargetPort) -> Self {
        self.field = Some(field);
        self
    }

    async fn verify(&mut self) -> Result<(), Error> {
        use sqlx::Connection;
        if !self.connection.is_in_transaction() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "INBOX_TRANSACTION_REQUIRED",
                "The Inbox read requires its retained connection transaction.",
            )
            .into());
        }
        let row = sqlx::query(
            "SELECT a.version FROM assignments a \
             WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.revoked_at IS NULL \
             AND a.valid_from<=$4 AND a.valid_until>$4 \
             AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4)",
        )
        .bind(self.scope.assignment_id.as_str())
        .bind(self.scope.company_id.as_str())
        .bind(self.scope.user_id.as_str())
        .bind(self.scope.now)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MEMBERSHIP_REQUIRED",
                "Current Company membership is required.",
            )
            .into());
        };
        let version: i64 = row.try_get(0)?;
        require_assignment_version(self.scope.assignment_version, version)
    }

    pub async fn summary(&mut self) -> Result<InboxSummaryData, Error> {
        self.verify().await?;
        // Filtered counts mirror the retained TypeScript summary, which walks
        // fully visibility-filtered pages: denied, unknown and missing rows do
        // not inflate the badge. The same Field authority resolves both the
        // count and the page before either reaches the caller.
        let mut categories = InboxCategoryCounts::default();
        let mut batch_at: Option<i64> = None;
        let mut batch_id: Option<String> = None;
        loop {
            self.verify().await?;
            let rows = sqlx::query(
                "SELECT d.id,d.event_id,d.delivered_at,e.source_type,e.source_id,\
                        e.source_version,e.category,d.read_at,d.archived_at,e.preview, \
                        erpx_field_push_source(e.source_type,e.source_id,e.company_id) field_owned \
                 FROM inbox_deliveries d \
                 JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id \
                 WHERE d.company_id=$1 AND d.user_id=$2 AND d.archived_at IS NULL AND d.read_at IS NULL \
                 AND ($3::bigint IS NULL OR (d.delivered_at,d.id)<($3,$4)) \
                 ORDER BY d.delivered_at DESC,d.id DESC LIMIT 100",
            )
            .bind(self.scope.company_id.as_str())
            .bind(self.scope.user_id.as_str())
            .bind(batch_at)
            .bind(batch_id.as_deref())
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.is_empty() {
                break;
            }
            let full = rows.len() == 100;
            for row in rows {
                let at: i64 = row.try_get(2)?;
                let id: String = row.try_get(0)?;
                batch_at = Some(at);
                batch_id = Some(id);
                let mut facts = candidate_facts(&row)?;
                let Some(proofs) = self.proofs(&row, &mut facts).await? else {
                    continue;
                };
                if !matches!(qualify_candidate(&facts, &proofs)?, CandidateVerdict::Drop) {
                    let category = facts.category.clone();
                    count_category(&mut categories, &category, 1);
                }
            }
            if !full {
                break;
            }
        }
        let unread = categories.work
            + categories.calendar
            + categories.mention
            + categories.notice
            + categories.system;
        self.require_current_field_targets().await?;
        Ok(InboxSummaryData { unread, categories })
    }

    pub async fn notifications(
        &mut self,
        query: InboxNotificationQuery,
    ) -> Result<InboxPageData, Error> {
        self.verify().await?;
        let limit = query.limit.clamp(1, 100);
        let cursor = query
            .cursor
            .as_deref()
            .map(InboxCursor::decode)
            .transpose()?;
        let category = match query.category.as_deref() {
            None | Some("") => None,
            Some(value @ ("work" | "calendar" | "mention" | "notice" | "system")) => {
                Some(value.to_owned())
            }
            Some(_) => {
                return Err(BusinessError::invalid(
                    "INBOX_CATEGORY_INVALID",
                    "Choose a valid Inbox category.",
                )
                .into());
            }
        };
        let all = query.view.as_deref() == Some("all");
        // Refill batches mirror the retained TypeScript page loop: dropped
        // rows must not shorten the page, and the overflow item decides
        // hasMore with the cursor of the last returned item.
        let mut items: Vec<InboxItemData> = Vec::new();
        let mut batch_at = cursor.as_ref().map(|cursor| cursor.at);
        let mut batch_id = cursor.as_ref().map(|cursor| cursor.id.clone());
        let mut has_more = false;
        'batches: loop {
            self.verify().await?;
            let rows = sqlx::query(
                "SELECT d.id,d.event_id,d.delivered_at,d.read_at,d.archived_at,\
                        e.source_type,e.source_id,e.source_version,e.category,e.preview, \
                        erpx_field_push_source(e.source_type,e.source_id,e.company_id) field_owned \
                 FROM inbox_deliveries d \
                 JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id \
                 WHERE d.company_id=$1 AND d.user_id=$2 AND d.archived_at IS NULL \
                 AND ($3 OR d.read_at IS NULL) \
                 AND ($4::text IS NULL OR e.category=$4) \
                 AND ($5='' OR e.preview ILIKE '%'||$5||'%' ESCAPE '\\') \
                 AND ($6::bigint IS NULL OR (d.delivered_at,d.id)<($6,$7)) \
                 ORDER BY d.delivered_at DESC,d.id DESC LIMIT 100",
            )
            .bind(self.scope.company_id.as_str())
            .bind(self.scope.user_id.as_str())
            .bind(all)
            .bind(category.as_deref())
            .bind(escape_like(&query.search))
            .bind(batch_at)
            .bind(batch_id.as_deref())
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.is_empty() {
                break;
            }
            let full = rows.len() == 100;
            let mut candidates: Vec<CandidateFacts> = Vec::new();
            let mut proofs: Vec<ResolveProofs> = Vec::new();
            for row in rows {
                let at: i64 = row.try_get(2)?;
                let id: String = row.try_get(0)?;
                batch_at = Some(at);
                batch_id = Some(id);
                let mut facts = candidate_facts(&row)?;
                if let Some(proof) = self.proofs(&row, &mut facts).await? {
                    candidates.push(facts);
                    proofs.push(proof);
                }
            }
            // A zero remaining page still probes one item: its presence is
            // hasMore, and a legacy Field row in it still fails the read.
            let remaining = limit.saturating_sub(items.len());
            let outcome = qualify_page(&candidates, &proofs, remaining.max(1))?;
            if outcome.has_more || (remaining == 0 && !outcome.accepted.is_empty()) {
                has_more = true;
            }
            for verdict in outcome.accepted {
                if items.len() >= limit {
                    break;
                }
                items.push(verdict_item(verdict)?);
            }
            if has_more {
                break 'batches;
            }
            if !full {
                break;
            }
        }
        let page: Vec<InboxItemData> = items.into_iter().take(limit).collect();
        let next_cursor = if has_more {
            page.last().map(|item| {
                InboxCursor {
                    at: item.created_at,
                    id: item.id.clone(),
                }
                .encode()
            })
        } else {
            None
        };
        self.require_current_field_targets().await?;
        Ok(InboxPageData {
            items: page,
            next_cursor,
            has_more,
        })
    }

    async fn require_current_field_targets(&mut self) -> Result<(), Error> {
        if let Some(field) = self.field.as_deref_mut() {
            field.require_current(self.connection).await?;
        }
        Ok(())
    }

    /// Evaluate the owner-signed proofs for one candidate row on this
    /// connection. `None` is a row the native Field owner does not claim:
    /// it drops before qualification and never counts toward the page.
    async fn proofs(
        &mut self,
        row: &sqlx::postgres::PgRow,
        facts: &mut CandidateFacts,
    ) -> Result<Option<ResolveProofs>, Error> {
        self.verify().await?;
        if row.try_get::<bool, _>("field_owned")? {
            let Some(field) = self.field.as_deref_mut() else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "NATIVE_FIELD_INBOX_REQUIRED",
                    "This Field Inbox operation requires its native owner.",
                )
                .into());
            };
            let candidate = FieldInboxCandidate {
                id: facts.id.clone(),
                event_id: facts.event_id.clone(),
                company_id: self.scope.company_id.as_str().into(),
                user_id: self.scope.user_id.as_str().into(),
                delivered_at: facts.delivered_at,
                read_at: facts.read_at,
                archived_at: facts.archived_at,
                source_type: facts.source_type.clone(),
                source_id: facts.source_id.clone(),
                source_version: facts.source_version,
                category: facts.category.clone(),
                preview: facts.preview.clone(),
            };
            candidate.validate()?;
            let (source_type, source_id) = (facts.source_type.clone(), facts.source_id.clone());
            let Some(target) = field
                .target(self.connection, &source_type, &source_id)
                .await?
            else {
                return Ok(None);
            };
            facts.native_field_item = Some(
                serde_json::to_value(InboxItemData {
                    id: facts.id.clone(),
                    event_id: facts.event_id.clone(),
                    category: facts.category.clone(),
                    message: facts.preview.clone(),
                    href: target.href,
                    created_at: facts.delivered_at,
                    read_at: facts.read_at,
                    archived_at: facts.archived_at,
                    source_type: facts.source_type.clone(),
                    source_id: facts.source_id.clone(),
                    source: target.source,
                })
                .map_err(|_| {
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "INBOX_TARGET_QUERY_FAILED",
                        "The Inbox destination is unavailable.",
                    )
                })?,
            );
            return Ok(Some(ResolveProofs::default()));
        }
        match facts.source_type.as_str() {
            "notice" => {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM inbox_notices WHERE id=$1 AND company_id=$2)",
                )
                .bind(&facts.source_id)
                .bind(self.scope.company_id.as_str())
                .fetch_one(&mut *self.connection)
                .await?;
                Ok(Some(ResolveProofs {
                    notice_exists: exists,
                    ..ResolveProofs::default()
                }))
            }
            "calendar_appointment" | "calendar_removed" => {
                let appointment_row = sqlx::query(
                    "SELECT id,version FROM calendar_appointments WHERE id=$1 AND company_id=$2",
                )
                .bind(&facts.source_id)
                .bind(self.scope.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
                let appointment = match appointment_row {
                    Some(row) => Some((row.try_get("id")?, row.try_get("version")?)),
                    None => None,
                };
                let invited = facts.source_type == "calendar_appointment"
                    && sqlx::query_scalar::<_, i32>(
                        "SELECT 1 FROM calendar_attendees \
                          WHERE appointment_id=$1 AND company_id=$2 AND user_id=$3 \
                          UNION ALL SELECT 1 FROM calendar_appointments \
                          WHERE id=$4 AND company_id=$5 AND created_by=$6 LIMIT 1",
                    )
                    .bind(&facts.source_id)
                    .bind(self.scope.company_id.as_str())
                    .bind(self.scope.user_id.as_str())
                    .bind(&facts.source_id)
                    .bind(self.scope.company_id.as_str())
                    .bind(self.scope.user_id.as_str())
                    .fetch_optional(&mut *self.connection)
                    .await?
                    .is_some();
                Ok(Some(ResolveProofs {
                    appointment,
                    invited,
                    ..ResolveProofs::default()
                }))
            }
            source_type if is_staff_notification_source_type(source_type) => {
                // `field_service_order` is staff-listed but qualification
                // throws for it before the visible proof is read; the
                // legacy row reaches the same 503 with default proofs.
                if source_type == "field_service_order" {
                    return Ok(Some(ResolveProofs::default()));
                }
                let (source_type, source_id) = (facts.source_type.clone(), facts.source_id.clone());
                let visible = match self
                    .targets
                    .target(
                        &mut *self.connection,
                        self.scope.company_id.as_str(),
                        self.scope.user_id.as_str(),
                        &source_type,
                        &source_id,
                        facts.source_version,
                    )
                    .await
                {
                    Ok(target) => target.map(|target| (target.href, target.source)),
                    // A denied source disappears from this projection; it
                    // must not interrupt the whole Inbox page. Mirrors the
                    // retained TypeScript per-row 403/404 catch. Personal
                    // readers also drop a source no bound delegate owns,
                    // while every other read fails closed on it.
                    Err(error)
                        if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
                            || error.code == "INBOX_TARGET_SOURCE_UNSUPPORTED"
                            || (self.personal_deliveries
                                && error.code == "INBOX_TARGET_PORT_UNAVAILABLE") =>
                    {
                        None
                    }
                    Err(error) => return Err(error.into()),
                };
                Ok(Some(ResolveProofs {
                    visible,
                    ..ResolveProofs::default()
                }))
            }
            _ => Ok(Some(ResolveProofs::default())),
        }
    }

    /// Active People rows in this Company.
    pub async fn people(&mut self, query: &str) -> Result<Vec<Value>, Error> {
        self.verify().await?;
        let rows = sqlx::query(
            "SELECT p.user_id,COALESCE(NULLIF(p.preferred_name,''),p.legal_name),p.email \
             FROM hr_people p \
             WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL \
             AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=p.company_id AND a.user_id=p.user_id \
               AND a.revoked_at IS NULL AND a.valid_from<=$2 AND a.valid_until>$2 \
               AND iam_assignment_active(a.id,$2) AND iam_principal_active(a.user_id,a.company_id,$2)) \
             AND ($3='' OR COALESCE(NULLIF(p.preferred_name,''),p.legal_name) ILIKE '%'||$3||'%' ESCAPE '\\' OR p.email ILIKE '%'||$3||'%' ESCAPE '\\') \
             ORDER BY COALESCE(NULLIF(p.preferred_name,''),p.legal_name),p.user_id LIMIT 100",
        )
        .bind(self.scope.company_id.as_str())
        .bind(self.scope.now)
        .bind(escape_like(query))
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(serde_json::json!({
                    "id": row.try_get::<String, _>(0)?,
                    "name": row.try_get::<String, _>(1)?,
                    "email": row.try_get::<Option<String>, _>(2)?,
                }))
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(Into::into)
    }

    pub async fn notices_page(
        &mut self,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<NoticesPage, Error> {
        self.verify().await?;
        let limit = notice_limit(limit);
        let cursor = cursor.map(InboxCursor::decode).transpose()?;
        let rows = sqlx::query(
            "SELECT n.id,n.title,n.recipient_count::bigint,n.created_at,\
               (SELECT count(*)::bigint FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id \
                WHERE e.company_id=n.company_id AND e.event_key='notice:'||n.id) delivered_count \
             FROM inbox_notices n WHERE n.company_id=$1 AND n.sender_user_id=$2 \
             AND ($3::bigint IS NULL OR (n.created_at,n.id)<($3,$4)) \
             ORDER BY n.created_at DESC,n.id DESC LIMIT $5",
        )
        .bind(self.scope.company_id.as_str())
        .bind(self.scope.user_id.as_str())
        .bind(cursor.as_ref().map(|cursor| cursor.at))
        .bind(cursor.as_ref().map(|cursor| cursor.id.as_str()))
        .bind((limit + 1) as i64)
        .fetch_all(&mut *self.connection)
        .await?;
        let rows = rows
            .into_iter()
            .map(|row| {
                Ok(serde_json::json!({
                    "id": row.try_get::<String, _>(0)?,
                    "title": row.try_get::<String, _>(1)?,
                    "accepted_count": row.try_get::<i64, _>(2)?,
                    "created_at": row.try_get::<i64, _>(3)?,
                    "delivered_count": row.try_get::<i64, _>(4)?,
                }))
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        Ok(shape_notices(rows, limit))
    }

    pub async fn notices(&mut self) -> Result<Vec<Value>, Error> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = self.notices_page(cursor.as_deref(), 100).await?;
            let done = !page.has_more;
            out.extend(page.items);
            cursor = page.next_cursor;
            if done {
                break;
            }
        }
        Ok(out)
    }

    pub async fn notice(&mut self, id: &str) -> Result<Option<Value>, Error> {
        self.verify().await?;
        let row = sqlx::query(
            "SELECT n.id,n.title,n.body,n.recipient_count::bigint,n.created_at,
               (SELECT count(*)::bigint FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id
                WHERE e.company_id=n.company_id AND e.event_key='notice:'||n.id) completed_count
             FROM inbox_notices n WHERE n.id=$1 AND n.company_id=$2 AND n.sender_user_id=$3",
        )
        .bind(id)
        .bind(self.scope.company_id.as_str())
        .bind(self.scope.user_id.as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let recipient_count: i64 = row.try_get(3)?;
        Ok(Some(serde_json::json!({
            "id": row.try_get::<String, _>(0)?,
            "title": row.try_get::<String, _>(1)?,
            "body": row.try_get::<String, _>(2)?,
            "recipient_count": recipient_count,
            "created_at": row.try_get::<i64, _>(4)?,
            "acceptedCount": recipient_count,
            "completedCount": row.try_get::<i64, _>("completed_count")?,
        })))
    }
}

/// Delivery/event columns shared by the page and summary queries, read by
/// name because the two selects order them differently.
fn candidate_facts(row: &sqlx::postgres::PgRow) -> Result<CandidateFacts, Error> {
    Ok(CandidateFacts {
        id: row.try_get("id")?,
        event_id: row.try_get("event_id")?,
        delivered_at: row.try_get("delivered_at")?,
        read_at: row.try_get("read_at")?,
        archived_at: row.try_get("archived_at")?,
        source_type: row.try_get("source_type")?,
        source_id: row.try_get("source_id")?,
        source_version: row.try_get("source_version")?,
        category: row.try_get("category")?,
        preview: row.try_get("preview")?,
        native_field_item: None,
    })
}

fn verdict_item(verdict: CandidateVerdict) -> Result<InboxItemData, Error> {
    match verdict {
        CandidateVerdict::Item(item) => Ok(*item),
        CandidateVerdict::Native(value) => serde_json::from_value(value).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "INBOX_TARGET_QUERY_FAILED",
                "The Inbox destination is unavailable.",
            )
            .into()
        }),
        CandidateVerdict::Drop => Err(BusinessError::new(
            FailureKind::Unavailable,
            "INBOX_TARGET_QUERY_FAILED",
            "The Inbox destination is unavailable.",
        )
        .into()),
    }
}

fn require_assignment_version(expected: i64, actual: i64) -> Result<(), Error> {
    if expected > 0 && actual != expected {
        return Err(source_changed(
            "INBOX_SOURCE_CHANGED",
            "Your selected assignment changed. Refresh and retry.",
        ));
    }
    Ok(())
}

fn escape_like(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn count_category(counts: &mut InboxCategoryCounts, category: &str, count: i64) {
    match category {
        "work" => counts.work += count,
        "calendar" => counts.calendar += count,
        "mention" => counts.mention += count,
        "notice" => counts.notice += count,
        "system" => counts.system += count,
        _ => counts.system += count,
    }
}

/// Convenience for composition: a read-only unit with no cross-owner targets.
pub fn unavailable_targets() -> UnavailableInboxTargets {
    UnavailableInboxTargets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips_and_rejects_foreign_data() {
        let cursor = InboxCursor {
            at: 1_700_000_000_000,
            id: "delivery-1".into(),
        };
        assert_eq!(InboxCursor::decode(&cursor.encode()).unwrap(), cursor);
        assert_eq!(
            InboxCursor::decode("not-base64").unwrap_err().code,
            "INVALID_CURSOR"
        );
        assert_eq!(InboxCursor::decode("").unwrap_err().code, "INVALID_CURSOR");
    }

    #[test]
    fn cursor_bounds_ids_in_unicode_scalars() {
        for id in ["a".repeat(512), "ก".repeat(512), "😀".repeat(512)] {
            let cursor = InboxCursor { at: 0, id };
            assert_eq!(InboxCursor::decode(&cursor.encode()).unwrap(), cursor);
        }
        let invalid = InboxCursor {
            at: 0,
            id: "😀".repeat(513),
        };
        assert_eq!(
            InboxCursor::decode(&invalid.encode()).unwrap_err().code,
            "INVALID_CURSOR"
        );
    }

    #[test]
    fn category_counts_fold_unknown_values_into_system() {
        let mut counts = InboxCategoryCounts::default();
        count_category(&mut counts, "mention", 2);
        count_category(&mut counts, "work", 1);
        count_category(&mut counts, "future_category", 3);
        assert_eq!(counts.mention, 2);
        assert_eq!(counts.work, 1);
        assert_eq!(counts.system, 3);
    }

    #[test]
    fn assignment_version_mismatch_fails_closed() {
        use erpx_platform_runtime_server::public::postgres::PgTransactionError;
        assert!(require_assignment_version(3, 3).is_ok());
        assert!(require_assignment_version(0, 0).is_ok());
        assert!(require_assignment_version(0, 1).is_ok());
        for (expected, actual) in [(3, 4), (1, 0)] {
            let PgTransactionError::Business(error) =
                require_assignment_version(expected, actual).unwrap_err()
            else {
                panic!("expected business error");
            };
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "INBOX_SOURCE_CHANGED");
        }
    }

    #[test]
    fn escape_like_escapes_wildcards_and_escape_character() {
        assert_eq!(escape_like(""), "");
        assert_eq!(escape_like("alice"), "alice");
        assert_eq!(escape_like("a%b_c\\d"), "a\\%b\\_c\\\\d");
        assert_eq!(escape_like("%"), "\\%");
        assert_eq!(escape_like("_"), "\\_");
        assert_eq!(escape_like("\\"), "\\\\");
    }

    #[test]
    fn scope_requires_current_identifiers() {
        assert!(InboxScope::new("company", "user", "assignment", 1).is_ok());
        assert!(InboxScope::new("company", "", "assignment", 1).is_err());
    }

    #[test]
    fn notice_pages_beyond_fifty_without_truncation() {
        assert_eq!(notice_limit(0), 1);
        assert_eq!(notice_limit(1), 1);
        assert_eq!(notice_limit(50), 50);
        assert_eq!(notice_limit(100), 100);
        assert_eq!(notice_limit(101), 100);
        assert_eq!(notice_limit(usize::MAX), 100);
        let rows: Vec<Value> = (0..51)
            .map(|index| {
                serde_json::json!({
                    "id": format!("notice-{index:02}"),
                    "created_at": 5_100_i64 - index,
                    "title": "t",
                    "accepted_count": 1,
                    "delivered_count": 1,
                })
            })
            .collect();
        let first = shape_notices(rows[..51].to_vec(), 50);
        assert_eq!(first.items.len(), 50);
        assert!(first.has_more);
        assert_eq!(
            InboxCursor::decode(first.next_cursor.as_deref().unwrap()).unwrap(),
            InboxCursor {
                at: 5_100 - 49,
                id: "notice-49".into(),
            }
        );
        assert_eq!(first.items[0]["id"], "notice-00");
        assert_eq!(first.items[49]["id"], "notice-49");
        let second = shape_notices(rows[50..].to_vec(), 50);
        assert_eq!(second.items.len(), 1);
        assert!(!second.has_more);
        assert_eq!(second.next_cursor, None);
        assert_eq!(second.items[0]["id"], "notice-50");
        let exact = shape_notices(rows[..50].to_vec(), 50);
        assert_eq!(exact.items.len(), 50);
        assert!(!exact.has_more);
        assert_eq!(exact.next_cursor, None);
        let empty = shape_notices(Vec::new(), 50);
        assert!(empty.items.is_empty());
        assert!(!empty.has_more);
        assert_eq!(empty.next_cursor, None);
    }
}
