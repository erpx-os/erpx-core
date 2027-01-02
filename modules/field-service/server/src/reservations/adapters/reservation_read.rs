//! Service-owned scoped order and exact reservation readback. No actor is constructed here.
use crate::reservations::application::reservation_read::{
    FieldServiceReservationRead, FieldServiceReserveEvent, FieldServiceReserveResult,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::record_origin::{
    PgRawRecordOrigin, RawRecordOriginRequest, read_raw_record_origin_result_with_limit,
    verify_raw_record_origin,
};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
fn denied() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "FIELD_SERVICE_ORDER_NOT_FOUND",
        "Service order not found in this scope.",
    )
    .into()
}
fn invalid() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SERVICE_SOURCE_CHANGED",
        "The original Field Service source changed.",
    )
    .into()
}
fn unit_required(c: &PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FIELD_SERVICE_OWNER_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}
async fn unit(c: &mut PgConnection) -> Result<(String, i32, String, String), Error> {
    unit_required(c)?;
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FIELD_SERVICE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
/// Acquire the owner absence/source fence before the Identity snapshot.
pub async fn lock_field_service_reservation_read_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    unit_required(c)?;
    sqlx::query("LOCK TABLE field_service_orders,field_service_order_events,field_service_part_reservations IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}
#[derive(PartialEq, Eq)]
struct Image {
    order: FieldServiceReserveResult,
    reservation: FieldServiceReservationRead,
    creator: String,
    reason: String,
    branch: String,
    digest: String,
    bytes: usize,
}
async fn image(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    order: &str,
    reservation: &str,
    budget: usize,
) -> Result<Image, Error> {
    let scope = current.selection().workspace();
    let row=sqlx::query("SELECT CASE WHEN b.bytes<=$6 THEN o.id END id,CASE WHEN b.bytes<=$6 THEN o.status END status,o.version,CASE WHEN b.bytes<=$6 THEN r.id END reservation_id,CASE WHEN b.bytes<=$6 THEN r.warehouse_id END warehouse_id,CASE WHEN b.bytes<=$6 THEN r.product_id END product_id,CASE WHEN b.bytes<=$6 THEN r.created_by END creator,CASE WHEN b.bytes<=$6 THEN r.reason END reason,CASE WHEN b.bytes<=$6 THEN o.branch_id END branch_id,b.bytes,r.quantity_milli,r.consumed_milli,r.released_milli,r.expires_at,encode(sha256(convert_to((to_jsonb(o)||jsonb_build_object('reservation',to_jsonb(r)))::text,'UTF8')),'hex') digest FROM field_service_orders o JOIN field_service_part_reservations r ON r.order_id=o.id CROSS JOIN LATERAL (SELECT (2*octet_length(o.id)::bigint+octet_length(o.status)+octet_length(r.id)+octet_length(r.warehouse_id)+octet_length(r.product_id)+octet_length(r.created_by)+octet_length(r.reason)+octet_length(o.branch_id)+1024) bytes) b WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$4) AND r.id=$5 FOR SHARE OF o,r")
        .bind(order).bind(scope.company_id.as_str()).bind(scope.branch_id.as_ref().map(|v|v.as_str())).bind(scope.department_id.as_ref().map(|v|v.as_str())).bind(reservation).bind(i64::try_from(budget).unwrap_or(i64::MAX)).fetch_optional(c).await?.ok_or_else(denied)?;
    let bounded = |name| -> Result<String, Error> {
        row.try_get::<Option<String>, _>(name)?.ok_or_else(invalid)
    };
    let id = bounded("id")?;
    let status = bounded("status")?;
    let version: i64 = row.try_get("version")?;
    let quantity: i64 = row.try_get("quantity_milli")?;
    let consumed: i64 = row.try_get("consumed_milli")?;
    let released: i64 = row.try_get("released_milli")?;
    let expires: i64 = row.try_get("expires_at")?;
    if !(1..=9_007_199_254_740_991).contains(&version)
        || !(1..=9_007_199_254_740_991).contains(&quantity)
        || !(0..=quantity).contains(&consumed)
        || !(0..=quantity).contains(&released)
        || consumed.checked_add(released).is_none_or(|n| n > quantity)
        || !(1..=9_007_199_254_740_991).contains(&expires)
    {
        return Err(invalid());
    }
    Ok(Image {
        order: FieldServiceReserveResult {
            id: id.clone(),
            status,
            version,
        },
        reservation: FieldServiceReservationRead {
            id: bounded("reservation_id")?,
            order_id: id,
            warehouse_id: bounded("warehouse_id")?,
            product_id: bounded("product_id")?,
            quantity_milli: quantity,
            consumed_milli: consumed,
            released_milli: released,
            expires_at: expires,
        },
        creator: bounded("creator")?,
        reason: bounded("reason")?,
        branch: bounded("branch_id")?,
        digest: row.try_get("digest")?,
        bytes: usize::try_from(row.try_get::<i64, _>("bytes")?).map_err(|_| invalid())?,
    })
}
/// Read-only retained source and the actual Workflow receipt; neither grants permission.
pub struct CurrentFieldServiceReservationRead {
    unit: (String, i32, String, String),
    image: Image,
    origin: PgRawRecordOrigin,
    receipt: FieldServiceReserveResult,
    event_digest: String,
}
async fn event(
    c: &mut PgConnection,
    image: &Image,
    receipt: &FieldServiceReserveResult,
) -> Result<String, Error> {
    let key = image
        .reservation
        .id
        .strip_prefix("field-part-")
        .ok_or_else(invalid)?;
    let digest:Option<String>=sqlx::query_scalar("SELECT encode(sha256(convert_to(to_jsonb(e)::text,'UTF8')),'hex') FROM field_service_order_events e JOIN field_service_part_reservations r ON r.id=$2 AND r.order_id=e.order_id WHERE e.id=$1 AND e.order_id=$3 AND e.version=$4 AND e.action='reserve-part' AND e.actor_id=r.created_by AND e.reason=r.reason AND e.created_at=r.created_at AND e.status=$5 AND e.details_json->>'warehouseId'=r.warehouse_id AND e.details_json->>'productId'=r.product_id AND e.details_json->'quantityMilli'=to_jsonb(r.quantity_milli) FOR SHARE OF e,r").bind(format!("service-order-event-{key}")).bind(&image.reservation.id).bind(&image.order.id).bind(receipt.version).bind(&receipt.status).fetch_optional(c).await?;
    digest.ok_or_else(invalid)
}
impl CurrentFieldServiceReservationRead {
    pub fn order(&self) -> &FieldServiceReserveResult {
        &self.image.order
    }
    pub fn reservation(&self) -> &FieldServiceReservationRead {
        &self.image.reservation
    }
    pub fn receipt(&self) -> &FieldServiceReserveResult {
        &self.receipt
    }
    pub fn event(&self) -> FieldServiceReserveEvent {
        FieldServiceReserveEvent {
            version: self.receipt.version,
            actor_id: self.image.creator.clone(),
            reason: self.image.reason.clone(),
            status: self.receipt.status.clone(),
        }
    }
    pub fn branch_id(&self) -> &str {
        &self.image.branch
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        current: &AuthorizedWorkContext,
        remaining: usize,
    ) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || image(
                c,
                current,
                &self.image.order.id,
                &self.image.reservation.id,
                remaining.saturating_sub(
                    self.image
                        .bytes
                        .saturating_add(self.receipt.id.chars().count())
                        .saturating_add(self.receipt.status.chars().count())
                        .saturating_add(self.image.creator.chars().count())
                        .saturating_add(self.image.reservation.id.chars().count())
                        .saturating_add(2048),
                ),
            )
            .await?
                != self.image
        {
            return Err(invalid());
        }
        if event(c, &self.image, &self.receipt).await? != self.event_digest {
            return Err(invalid());
        }
        verify_raw_record_origin(c, &self.origin).await
    }
}
pub async fn read_field_service_reservation(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    order: &str,
    reservation: &str,
) -> Result<CurrentFieldServiceReservationRead, Error> {
    current.require_permission("records.read")?;
    if !current.modules().iter().any(|m| m == "field_service") {
        return Err(denied());
    }
    let witness = unit(c).await?;
    let image = image(c, current, order, reservation, 2 * 1024 * 1024).await?;
    let key = reservation
        .strip_prefix("field-part-")
        .filter(|v| !v.is_empty())
        .ok_or_else(denied)?;
    let (origin, result) = read_raw_record_origin_result_with_limit(
        c,
        RawRecordOriginRequest {
            command_key: key.into(),
            operation: "field.order.reserve-part".into(),
            record_id: order.into(),
            creator_user_id: image.creator.clone(),
            company_id: current.selection().workspace().company_id.clone(),
        },
        (2 * 1024 * 1024_usize).saturating_sub(image.bytes),
    )
    .await?
    .ok_or_else(denied)?;
    let original_id = result
        .property("id")?
        .and_then(|v| v.string_utf16_units().ok().flatten())
        .ok_or_else(invalid)?;
    if original_id != order.encode_utf16().collect::<Vec<_>>() {
        return Err(invalid());
    }
    let status = result
        .property("status")?
        .and_then(|v| v.string_utf8_storage().ok().flatten())
        .ok_or_else(invalid)?;
    let version = result
        .property("version")?
        .and_then(|v| v.as_str().parse::<i64>().ok())
        .ok_or_else(invalid)?;
    let receipt = FieldServiceReserveResult {
        id: order.into(),
        status,
        version,
    };
    if receipt.id != image.order.id
        || receipt.version < 2
        || receipt.version > image.order.version
        || !matches!(receipt.status.as_str(), "open" | "scheduled")
    {
        return Err(invalid());
    }
    let event_digest = event(c, &image, &receipt).await?;
    Ok(CurrentFieldServiceReservationRead {
        unit: witness,
        image,
        origin,
        receipt,
        event_digest,
    })
}

/// Scoped issue confirmation. The original event and Workflow receipt identify
/// the exact command independently of the current order/reservation image.
pub struct CurrentFieldServiceIssueRead {
    unit: (String, i32, String, String),
    reservation: CurrentIssueReservation,
    receipt: FieldServiceReserveResult,
    event: crate::reservations::application::reservation_read::FieldServiceIssueEvent,
    event_digest: String,
    origin: PgRawRecordOrigin,
    key: String,
}
/// The current scoped reservation image is evidence for an issue, including
/// reservations created before native reserve receipts existed.
pub struct CurrentIssueReservation {
    image: Image,
}
impl CurrentIssueReservation {
    pub fn order(&self) -> &FieldServiceReserveResult {
        &self.image.order
    }
    pub fn reservation(&self) -> &FieldServiceReservationRead {
        &self.image.reservation
    }
    pub fn branch_id(&self) -> &str {
        &self.image.branch
    }
}
async fn issue_event(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    order: &str,
    key: &str,
) -> Result<
    (
        crate::reservations::application::reservation_read::FieldServiceIssueEvent,
        String,
    ),
    Error,
> {
    use crate::reservations::application::reservation_read::FieldServiceIssueEvent;
    let scope = current.selection().workspace();
    let row=sqlx::query("SELECT CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.actor_id END actor_id, CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.reason END reason, CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.status END status, CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.details_json->>'reservationId' END reservation_id, CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.details_json->>'consumptionId' END consumption_id, CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.details_json->>'journalId' END journal_id, e.version, CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.details_json->>'quantityMilli' END quantity, CASE WHEN octet_length(to_jsonb(e)::text)<=262144 THEN e.details_json->>'costMinor' END cost, encode(sha256(convert_to(to_jsonb(e)::text,'UTF8')),'hex') digest FROM field_service_order_events e JOIN field_service_orders o ON o.id=e.order_id WHERE e.id=$1 AND e.order_id=$2 AND e.action='issue-part' AND o.company_id=$3 AND ($4::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$5) AND o.version>=e.version FOR SHARE OF e,o")
        .bind(format!("service-order-event-{key}")).bind(order).bind(scope.company_id.as_str()).bind(scope.branch_id.as_ref().map(|v|v.as_str())).bind(scope.department_id.as_ref().map(|v|v.as_str())).fetch_optional(c).await?.ok_or_else(denied)?;
    let text = |name| -> Result<String, Error> {
        row.try_get::<Option<String>, _>(name)?
            .filter(|v| !v.is_empty())
            .ok_or_else(invalid)
    };
    let number = |name| -> Result<i64, Error> {
        let n = text(name)?.parse::<i64>().map_err(|_| invalid())?;
        if !(1..=9_007_199_254_740_991).contains(&n) {
            return Err(invalid());
        }
        Ok(n)
    };
    let version: i64 = row.try_get("version")?;
    if !(1..=9_007_199_254_740_991).contains(&version) {
        return Err(invalid());
    }
    let event = FieldServiceIssueEvent {
        version,
        actor_id: text("actor_id")?,
        reason: text("reason")?,
        status: text("status")?,
        reservation_id: text("reservation_id")?,
        consumption_id: text("consumption_id")?,
        journal_id: text("journal_id")?,
        quantity_milli: number("quantity")?,
        cost_minor: number("cost")?,
    };
    if event.consumption_id != format!("operational-part-{key}") {
        return Err(invalid());
    }
    Ok((event, row.try_get("digest")?))
}
impl CurrentFieldServiceIssueRead {
    pub fn reservation(&self) -> &CurrentIssueReservation {
        &self.reservation
    }
    pub fn receipt(&self) -> &FieldServiceReserveResult {
        &self.receipt
    }
    pub fn event(&self) -> &crate::reservations::application::reservation_read::FieldServiceIssueEvent {
        &self.event
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        current: &AuthorizedWorkContext,
        remaining: usize,
    ) -> Result<(), Error> {
        if unit(c).await? != self.unit {
            return Err(invalid());
        }
        if image(
            c,
            current,
            &self.receipt.id,
            &self.event.reservation_id,
            remaining,
        )
        .await?
            != self.reservation.image
        {
            return Err(invalid());
        }
        let (event, digest) = issue_event(c, current, &self.receipt.id, &self.key).await?;
        if event != self.event || digest != self.event_digest {
            return Err(invalid());
        }
        verify_raw_record_origin(c, &self.origin).await
    }
}
pub async fn read_field_service_issue(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    order: &str,
    key: &str,
) -> Result<CurrentFieldServiceIssueRead, Error> {
    current.require_permission("records.read")?;
    if !current.modules().iter().any(|m| m == "field_service") {
        return Err(denied());
    }
    erpx_platform_shared_server::public::CommandKey::new(key.to_owned())?;
    let witness = unit(c).await?;
    let (event, event_digest) = issue_event(c, current, order, key).await?;
    let reservation = CurrentIssueReservation {
        image: image(c, current, order, &event.reservation_id, 2 * 1024 * 1024).await?,
    };
    let (origin, result) = read_raw_record_origin_result_with_limit(
        c,
        RawRecordOriginRequest {
            command_key: key.into(),
            operation: "field.order.issue-part".into(),
            record_id: order.into(),
            creator_user_id: event.actor_id.clone(),
            company_id: current.selection().workspace().company_id.clone(),
        },
        1024 * 1024,
    )
    .await?
    .ok_or_else(denied)?;
    let result_id = result
        .property("id")?
        .and_then(|v| v.string_utf16_units().ok().flatten())
        .ok_or_else(invalid)?;
    let status = result
        .property("status")?
        .and_then(|v| v.string_utf8_storage().ok().flatten())
        .ok_or_else(invalid)?;
    let version = result
        .property("version")?
        .and_then(|v| v.as_str().parse::<i64>().ok())
        .ok_or_else(invalid)?;
    if result_id != order.encode_utf16().collect::<Vec<_>>()
        || version != event.version
        || status != event.status
        || event.version > reservation.order().version
        || reservation.reservation().consumed_milli < event.quantity_milli
    {
        return Err(invalid());
    }
    Ok(CurrentFieldServiceIssueRead {
        unit: witness,
        reservation,
        receipt: FieldServiceReserveResult {
            id: order.into(),
            status,
            version,
        },
        event,
        event_digest,
        origin,
        key: key.into(),
    })
}

#[derive(PartialEq, Eq)]
struct VisitImage {
    has_asset: bool,
    order: FieldServiceReserveResult,
    event: crate::reservations::application::reservation_read::FieldServiceVisitEvent,
    digest: String,
}
async fn visit_image(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    order: &str,
    key: &str,
) -> Result<VisitImage, Error> {
    let scope = current.selection().workspace();
    let row=sqlx::query("SELECT b.bounded,coalesce(o.asset_id<>'',false) has_asset,CASE WHEN b.bounded THEN o.id END order_id,CASE WHEN b.bounded THEN o.status END order_status,o.version::bigint order_version,CASE WHEN b.bounded THEN e.action END action,CASE WHEN b.bounded THEN e.actor_id END actor_id,CASE WHEN b.bounded THEN e.reason END reason,CASE WHEN b.bounded THEN e.status END event_status,CASE WHEN b.bounded THEN e.technician_id END technician_id,e.scheduled_at::bigint scheduled_at,e.version::bigint event_version,CASE WHEN b.bounded AND e.action='complete' THEN e.details_json->>'laborMinutes' END labor_minutes,CASE WHEN b.bounded AND e.action='complete' THEN e.details_json->>'evidence' END evidence,CASE WHEN b.bounded AND e.action='complete' THEN e.details_json->>'customerConfirmation' END confirmation,encode(sha256(convert_to(jsonb_build_array(to_jsonb(o),to_jsonb(e))::text,'UTF8')),'hex') digest FROM field_service_orders o JOIN field_service_order_events e ON e.order_id=o.id CROSS JOIN LATERAL (SELECT octet_length(o.id)::bigint+octet_length(o.status)::bigint+octet_length(e.action)::bigint+octet_length(e.actor_id)::bigint+octet_length(e.reason)::bigint+octet_length(e.status)::bigint+octet_length(e.technician_id)::bigint+coalesce(octet_length(e.details_json->>'laborMinutes'),0)::bigint+coalesce(octet_length(e.details_json->>'evidence'),0)::bigint+coalesce(octet_length(e.details_json->>'customerConfirmation'),0)::bigint<=2097152 AS bounded) b WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$4) AND e.id=$5 AND e.action IN ('schedule','dispatch','start','complete','exception','resume','cancel','release-billing') AND (e.action<>'complete' OR (jsonb_typeof(e.details_json->'laborMinutes')='number' AND jsonb_typeof(e.details_json->'evidence')='string' AND jsonb_typeof(e.details_json->'customerConfirmation')='string')) FOR SHARE OF o,e").bind(order).bind(scope.company_id.as_str()).bind(scope.branch_id.as_ref().map(|v|v.as_str())).bind(scope.department_id.as_ref().map(|v|v.as_str())).bind(format!("service-order-event-{key}")).fetch_optional(c).await?.ok_or_else(denied)?;
    if !row.try_get::<bool, _>("bounded")? {
        return Err(invalid());
    }
    let text =
        |n| -> Result<String, Error> { row.try_get::<Option<String>, _>(n)?.ok_or_else(invalid) };
    let order = FieldServiceReserveResult {
        id: text("order_id")?,
        status: text("order_status")?,
        version: row.try_get("order_version")?,
    };
    let event = crate::reservations::application::reservation_read::FieldServiceVisitEvent {
        version: row.try_get("event_version")?,
        action: text("action")?,
        actor_id: text("actor_id")?,
        reason: text("reason")?,
        status: text("event_status")?,
        technician_id: text("technician_id")?,
        scheduled_at: row.try_get("scheduled_at")?,
        labor_minutes: if text("action")? == "complete" {
            Some(text("labor_minutes")?.parse().map_err(|_| invalid())?)
        } else {
            None
        },
        evidence: if text("action")? == "complete" {
            Some(text("evidence")?)
        } else {
            None
        },
        customer_confirmation: if text("action")? == "complete" {
            Some(text("confirmation")?)
        } else {
            None
        },
    };
    if !(1..=9_007_199_254_740_991).contains(&order.version)
        || !(1..=order.version).contains(&event.version)
        || event
            .scheduled_at
            .is_some_and(|n| !(1..=9_007_199_254_740_991).contains(&n))
        || event
            .labor_minutes
            .is_some_and(|n| !(0..=9_007_199_254_740_991).contains(&n))
        || event.status
            != match event.action.as_str() {
                "schedule" => "scheduled",
                "dispatch" => "dispatched",
                "start" => "in_visit",
                "complete" => "completed",
                "exception" => "exception",
                "resume" => "in_visit",
                "cancel" => "cancelled",
                "release-billing" => "billed",
                _ => return Err(invalid()),
            }
    {
        return Err(invalid());
    }
    Ok(VisitImage {
        has_asset: row.try_get("has_asset")?,
        order,
        event,
        digest: row.try_get("digest")?,
    })
}
pub struct CurrentFieldServiceVisitRead {
    unit: (String, i32, String, String),
    image: VisitImage,
    origin: PgRawRecordOrigin,
    receipt: FieldServiceReserveResult,
    key: String,
}
impl CurrentFieldServiceVisitRead {
    pub fn has_asset(&self) -> bool {
        self.image.has_asset
    }
    pub fn order(&self) -> &FieldServiceReserveResult {
        &self.image.order
    }
    pub fn receipt(&self) -> &FieldServiceReserveResult {
        &self.receipt
    }
    pub fn event(&self) -> &crate::reservations::application::reservation_read::FieldServiceVisitEvent {
        &self.image.event
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        current: &AuthorizedWorkContext,
    ) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || visit_image(c, current, &self.image.order.id, &self.key).await? != self.image
        {
            return Err(invalid());
        }
        verify_raw_record_origin(c, &self.origin).await
    }
}
pub async fn read_field_service_visit(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    order: &str,
    key: &str,
) -> Result<CurrentFieldServiceVisitRead, Error> {
    current.require_permission("records.read")?;
    if !current.modules().iter().any(|m| m == "field_service") {
        return Err(denied());
    }
    erpx_platform_shared_server::public::CommandKey::new(key.to_owned())?;
    let unit = unit(c).await?;
    let image = visit_image(c, current, order, key).await?;
    let (origin, result) = read_raw_record_origin_result_with_limit(
        c,
        RawRecordOriginRequest {
            command_key: key.into(),
            operation: format!("field.order.{}", image.event.action),
            record_id: order.into(),
            creator_user_id: image.event.actor_id.clone(),
            company_id: current.selection().workspace().company_id.clone(),
        },
        2 * 1024 * 1024,
    )
    .await?
    .ok_or_else(denied)?;
    let id = result
        .property("id")?
        .and_then(|v| v.string_utf16_units().ok().flatten())
        .ok_or_else(invalid)?;
    let status = result
        .property("status")?
        .and_then(|v| v.string_utf8_storage().ok().flatten())
        .ok_or_else(invalid)?;
    let version = result
        .property("version")?
        .and_then(|v| v.as_str().parse::<i64>().ok())
        .ok_or_else(invalid)?;
    if id != order.encode_utf16().collect::<Vec<_>>()
        || version != image.event.version
        || status != image.event.status
    {
        return Err(invalid());
    }
    Ok(CurrentFieldServiceVisitRead {
        unit,
        image,
        origin,
        receipt: FieldServiceReserveResult {
            id: order.into(),
            status,
            version,
        },
        key: key.into(),
    })
}

const VISIT_ORDER_SQL: &str = "SELECT CASE WHEN char_length(o.id)<=2097152 THEN o.id END FROM field_service_orders o JOIN field_service_order_events e ON e.order_id=o.id WHERE e.id=$1 AND e.action IN ('schedule','dispatch','start','complete','exception','resume','cancel') AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$4) FOR SHARE OF o,e";

/// Resolve the physical order only from its actual scoped immutable event; the
/// subsequent read verifies the matching Workflow origin and full images.
pub async fn read_field_service_visit_by_key(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    key: &str,
) -> Result<CurrentFieldServiceVisitRead, Error> {
    current.require_permission("records.read")?;
    erpx_platform_shared_server::public::CommandKey::new(key.to_owned())?;
    let scope = current.selection().workspace();
    let row:Option<Option<String>>=sqlx::query_scalar(VISIT_ORDER_SQL).bind(format!("service-order-event-{key}")).bind(scope.company_id.as_str()).bind(scope.branch_id.as_ref().map(|v|v.as_str())).bind(scope.department_id.as_ref().map(|v|v.as_str())).fetch_optional(&mut *c).await?;
    let order = row.ok_or_else(denied)?.ok_or_else(invalid)?;
    read_field_service_visit(c, current, &order, key).await
}

/// Fence Agreement and its immutable events before the authorization snapshot.
pub async fn lock_agreement_review_read_sources(c: &mut PgConnection) -> Result<(), Error> {
    unit_required(c)?;
    sqlx::query("LOCK TABLE field_service_agreements,field_service_agreement_events IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}
#[derive(PartialEq, Eq)]
struct AgreementImage {
    has_asset: bool,
    agreement: FieldServiceReserveResult,
    event: crate::reservations::application::reservation_read::FieldServiceAgreementReviewEvent,
    digest: String,
}
async fn agreement_image(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    key: &str,
    create: bool,
) -> Result<AgreementImage, Error> {
    let scope = current.selection().workspace();
    let grant = current.selection().assignment();
    let kind = match grant.scope_kind {
        erpx_identity_access_server::public::work_context::WorkScopeKind::Holding => "holding",
        erpx_identity_access_server::public::work_context::WorkScopeKind::Branch => "branch",
        erpx_identity_access_server::public::work_context::WorkScopeKind::Department => {
            "department"
        }
    };
    let row=sqlx::query("SELECT b.bounded,coalesce(g.asset_id<>'',false) has_asset,CASE WHEN b.bounded THEN g.id END agreement_id,CASE WHEN b.bounded THEN g.status END agreement_status,g.version::bigint agreement_version,CASE WHEN b.bounded THEN e.action END action,CASE WHEN b.bounded THEN e.actor_id END actor_id,CASE WHEN b.bounded THEN e.reason END reason,CASE WHEN b.bounded THEN e.status END event_status,e.version::bigint event_version,encode(sha256(convert_to(jsonb_build_array(to_jsonb(g),to_jsonb(e))::text,'UTF8')),'hex') digest FROM field_service_agreements g JOIN field_service_agreement_events e ON e.agreement_id=g.id CROSS JOIN LATERAL (SELECT octet_length(g.id)::bigint+octet_length(g.status)::bigint+octet_length(e.action)::bigint+octet_length(e.actor_id)::bigint+octet_length(e.reason)::bigint+octet_length(e.status)::bigint<=2097152 AS bounded) b WHERE e.id=$1 AND (($7::bool AND e.action='create') OR (NOT $7::bool AND e.action IN ('activate','reject','retire'))) AND g.company_id=$2 AND ($3::text IS NULL OR g.branch_id=$3) AND ($4::text IS NULL OR g.department_id=$4) AND ($5::text='holding' OR ($5='branch' AND g.branch_id=$6) OR ($5='department' AND g.department_id=$6)) FOR SHARE OF g,e")
        .bind(format!("service-agreement-event-{key}")).bind(scope.company_id.as_str()).bind(scope.branch_id.as_ref().map(|v|v.as_str())).bind(scope.department_id.as_ref().map(|v|v.as_str())).bind(kind).bind(grant.scope_node_id.as_ref().map(|v|v.as_str())).bind(create).fetch_optional(c).await?.ok_or_else(denied)?;
    if !row.try_get::<bool, _>("bounded")? {
        return Err(invalid());
    }
    let text =
        |n| -> Result<String, Error> { row.try_get::<Option<String>, _>(n)?.ok_or_else(invalid) };
    let agreement = FieldServiceReserveResult {
        id: text("agreement_id")?,
        status: text("agreement_status")?,
        version: row.try_get("agreement_version")?,
    };
    let event = crate::reservations::application::reservation_read::FieldServiceAgreementReviewEvent {
        version: row.try_get("event_version")?,
        action: text("action")?,
        actor_id: text("actor_id")?,
        reason: text("reason")?,
        status: text("event_status")?,
    };
    if !(1..=9_007_199_254_740_991).contains(&agreement.version)
        || !(1..=agreement.version).contains(&event.version)
        || event.status
            != match event.action.as_str() {
                "create"
                    if event.version == 1
                        && event.reason == "Agreement drafted for independent review" =>
                {
                    "draft"
                }
                "activate" => "active",
                "reject" => "rejected",
                "retire" => "retired",
                _ => return Err(invalid()),
            }
    {
        return Err(invalid());
    }
    Ok(AgreementImage {
        has_asset: row.try_get("has_asset")?,
        agreement,
        event,
        digest: row.try_get("digest")?,
    })
}
pub struct CurrentAgreementReviewRead {
    unit: (String, i32, String, String),
    image: AgreementImage,
    origin: PgRawRecordOrigin,
    receipt: FieldServiceReserveResult,
    key: String,
    create: bool,
}
impl CurrentAgreementReviewRead {
    pub fn has_asset(&self) -> bool {
        self.image.has_asset
    }
    pub fn agreement(&self) -> &FieldServiceReserveResult {
        &self.image.agreement
    }
    pub fn receipt(&self) -> &FieldServiceReserveResult {
        &self.receipt
    }
    pub fn event(&self) -> &crate::reservations::application::reservation_read::FieldServiceAgreementReviewEvent {
        &self.image.event
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        current: &AuthorizedWorkContext,
    ) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || agreement_image(c, current, &self.key, self.create).await? != self.image
        {
            return Err(invalid());
        }
        verify_raw_record_origin(c, &self.origin).await
    }
}
pub async fn read_agreement_review_by_key(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    key: &str,
) -> Result<CurrentAgreementReviewRead, Error> {
    read_agreement_by_key(c, current, key, false).await
}
pub async fn read_agreement_create_by_key(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    key: &str,
) -> Result<CurrentAgreementReviewRead, Error> {
    read_agreement_by_key(c, current, key, true).await
}
async fn read_agreement_by_key(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    key: &str,
    create: bool,
) -> Result<CurrentAgreementReviewRead, Error> {
    current.require_permission("records.read")?;
    if !current.modules().iter().any(|m| m == "field_service") {
        return Err(denied());
    }
    erpx_platform_shared_server::public::CommandKey::new(key.to_owned())?;
    let unit = unit(c).await?;
    let image = agreement_image(c, current, key, create).await?;
    let (origin, result) = read_raw_record_origin_result_with_limit(
        c,
        RawRecordOriginRequest {
            command_key: key.into(),
            operation: format!("field.agreement.{}", image.event.action),
            record_id: image.agreement.id.clone(),
            creator_user_id: image.event.actor_id.clone(),
            company_id: current.selection().workspace().company_id.clone(),
        },
        2 * 1024 * 1024,
    )
    .await?
    .ok_or_else(denied)?;
    let id = result
        .property("id")?
        .and_then(|v| v.string_utf16_units().ok().flatten())
        .ok_or_else(invalid)?;
    let status = result
        .property("status")?
        .and_then(|v| v.string_utf8_storage().ok().flatten())
        .ok_or_else(invalid)?;
    let version = result
        .property("version")?
        .and_then(|v| v.as_str().parse::<i64>().ok())
        .ok_or_else(invalid)?;
    if id != image.agreement.id.encode_utf16().collect::<Vec<_>>()
        || version != image.event.version
        || status != image.event.status
    {
        return Err(invalid());
    }
    let receipt = FieldServiceReserveResult {
        id: image.agreement.id.clone(),
        status,
        version,
    };
    Ok(CurrentAgreementReviewRead {
        unit,
        image,
        origin,
        receipt,
        key: key.into(),
        create,
    })
}

/// Lock the release evidence before taking the authorization snapshot.
pub async fn lock_field_service_billing_read_sources(c: &mut PgConnection) -> Result<(), Error> {
    unit_required(c)?;
    sqlx::query("LOCK TABLE field_service_agreements,field_service_orders,field_service_order_events,field_service_part_reservations,field_service_billing_releases IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

pub struct CurrentFieldServiceBillingRead {
    visit: CurrentFieldServiceVisitRead,
    release: crate::visits::adapters::billing::FieldServiceBillingRelease,
    digest: String,
    has_asset: bool,
}
impl CurrentFieldServiceBillingRead {
    pub fn visit(&self) -> &CurrentFieldServiceVisitRead {
        &self.visit
    }
    pub fn release(&self) -> &crate::visits::adapters::billing::FieldServiceBillingRelease {
        &self.release
    }
    pub fn has_asset(&self) -> bool {
        self.has_asset
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        current: &AuthorizedWorkContext,
    ) -> Result<(), Error> {
        self.visit.require_current(c, current).await?;
        let (release, digest, has_asset) =
            billing_release_image(c, current, self.visit.order().id.as_str(), &self.release.id)
                .await?;
        if release != self.release || digest != self.digest || has_asset != self.has_asset {
            return Err(invalid());
        }
        Ok(())
    }
}
async fn billing_release_image(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    order: &str,
    release_id: &str,
) -> Result<
    (
        crate::visits::adapters::billing::FieldServiceBillingRelease,
        String,
        bool,
    ),
    Error,
> {
    use crate::visits::adapters::billing::FieldServiceBillingRelease;
    let scope = current.selection().workspace();
    let row=sqlx::query("SELECT b.bounded, CASE WHEN b.bounded THEN r.id END id, CASE WHEN b.bounded THEN r.order_id END order_id, CASE WHEN b.bounded THEN r.agreement_id END agreement_id, CASE WHEN b.bounded THEN r.customer_id END customer_id, CASE WHEN b.bounded THEN r.currency END currency, r.amount_minor::bigint amount_minor, r.warranty_applied, r.warranty_discount_bps::bigint warranty_discount_bps, CASE WHEN b.bounded THEN r.warranty_end_snapshot END warranty_end_snapshot, CASE WHEN b.bounded THEN r.pricing_date END pricing_date, r.source_order_version::bigint source_order_version, CASE WHEN b.bounded THEN r.released_by END released_by, CASE WHEN b.bounded THEN r.reason END reason, (o.asset_id IS NOT NULL OR g.asset_id IS NOT NULL) has_asset, encode(sha256(convert_to(jsonb_build_array(to_jsonb(r),to_jsonb(g))::text,'UTF8')),'hex') digest FROM field_service_billing_releases r JOIN field_service_orders o ON o.id=r.order_id JOIN field_service_agreements g ON g.id=o.agreement_id AND g.company_id=o.company_id CROSS JOIN LATERAL (SELECT octet_length(r.id)::bigint+octet_length(r.order_id)::bigint+octet_length(r.agreement_id)::bigint+octet_length(r.customer_id)::bigint+octet_length(r.currency)::bigint+coalesce(octet_length(r.warranty_end_snapshot),0)::bigint+octet_length(r.pricing_date)::bigint+octet_length(r.released_by)::bigint+octet_length(r.reason)::bigint<=2097152 bounded) b WHERE r.id=$1 AND o.id=$2 AND r.agreement_id=o.agreement_id AND r.customer_id=g.customer_id AND r.status='released' AND o.company_id=$3 AND ($4::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$5) FOR SHARE OF r,o,g").bind(release_id).bind(order).bind(scope.company_id.as_str()).bind(scope.branch_id.as_ref().map(|v|v.as_str())).bind(scope.department_id.as_ref().map(|v|v.as_str())).fetch_optional(c).await?.ok_or_else(denied)?;
    if !row.try_get::<bool, _>("bounded")? {
        return Err(invalid());
    }
    let text =
        |n| -> Result<String, Error> { row.try_get::<Option<String>, _>(n)?.ok_or_else(invalid) };
    let release = FieldServiceBillingRelease {
        id: text("id")?,
        order_id: text("order_id")?,
        agreement_id: text("agreement_id")?,
        customer_id: text("customer_id")?,
        currency: text("currency")?,
        amount_minor: row.try_get("amount_minor")?,
        warranty_applied: row.try_get("warranty_applied")?,
        warranty_discount_bps: row.try_get("warranty_discount_bps")?,
        warranty_end_snapshot: row.try_get("warranty_end_snapshot")?,
        pricing_date: text("pricing_date")?,
        source_order_version: row.try_get("source_order_version")?,
        released_by: text("released_by")?,
        reason: text("reason")?,
    };
    if !(0..=9_007_199_254_740_991).contains(&release.amount_minor)
        || !(0..=10000).contains(&release.warranty_discount_bps)
    {
        return Err(invalid());
    }
    Ok((release, row.try_get("digest")?, row.try_get("has_asset")?))
}
const BILLING_ORDER_SQL: &str = "SELECT CASE WHEN char_length(o.id)<=2097152 THEN o.id END FROM field_service_orders o JOIN field_service_order_events e ON e.order_id=o.id WHERE e.id=$1 AND e.action='release-billing' AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$4) FOR SHARE OF o,e";
pub async fn read_field_service_billing_by_key(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    key: &str,
) -> Result<CurrentFieldServiceBillingRead, Error> {
    current.require_permission("records.read")?;
    erpx_platform_shared_server::public::CommandKey::new(key.to_owned())?;
    let scope = current.selection().workspace();
    let order: Option<Option<String>>=sqlx::query_scalar(BILLING_ORDER_SQL).bind(format!("service-order-event-{key}")).bind(scope.company_id.as_str()).bind(scope.branch_id.as_ref().map(|v|v.as_str())).bind(scope.department_id.as_ref().map(|v|v.as_str())).fetch_optional(&mut *c).await?;
    let order = order.ok_or_else(denied)?.ok_or_else(invalid)?;
    let visit = read_field_service_visit(c, current, &order, key).await?;
    let (release, digest, has_asset) =
        billing_release_image(c, current, &order, &format!("field-billing-{key}")).await?;
    if release.source_order_version != visit.event().version
        || release.released_by != visit.event().actor_id
        || release.reason != visit.event().reason
    {
        return Err(invalid());
    }
    Ok(CurrentFieldServiceBillingRead {
        visit,
        release,
        digest,
        has_asset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_id_bounds_count_unicode_scalars() {
        for sql in [VISIT_ORDER_SQL, BILLING_ORDER_SQL] {
            assert!(sql.contains("char_length(o.id)<=2097152"), "{sql}");
            assert!(!sql.contains("octet_length(o.id)"), "{sql}");
            assert!(sql.contains("o.company_id=$2"), "{sql}");
        }
    }
}
