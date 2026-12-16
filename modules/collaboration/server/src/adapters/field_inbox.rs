//! Only Collaboration's own notification tables are read here. Source ownership,
//! current IAM and Field Records witnesses are composed outside this owner.
use crate::domain::field_inbox::*;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, UserId};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
/// Utility preparation precedes the selected snapshot. Read leases must remain
/// compatible with unrelated delivery writers; the enclosing unit is SERIALIZABLE.
pub async fn lock_field_inbox_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("INBOX_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE inbox_events,inbox_deliveries IN ROW SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}
pub async fn read_field_inbox_candidates(
    c: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    query: &FieldInboxQuery,
) -> Result<Vec<FieldInboxCandidate>, Error> {
    query.validate()?;
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("INBOX_TRANSACTION_REQUIRED").into());
    }
    // Staff retains its original row data and archived visibility. Its page
    // cursor orders the historical text key, while the top list uses id ASC.
    let rows=sqlx::query(r#"
WITH source AS (
 SELECT d.id,d.event_id,d.company_id,d.user_id,
  CASE WHEN $9='inbox' THEN d.delivered_at ELSE n.created_at END delivered_at,
  CASE WHEN $9='inbox' THEN d.read_at ELSE n.read_at END read_at,d.archived_at,
  CASE WHEN $9='inbox' THEN e.source_type ELSE n.record_type END source_type,
  CASE WHEN $9='inbox' THEN e.source_id ELSE n.record_id END source_id,
  CASE WHEN $9='inbox' THEN e.source_version ELSE n.record_version END source_version,
  e.category,CASE WHEN $9='inbox' THEN e.preview ELSE n.message END preview
 FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id
 LEFT JOIN staff_notifications n ON n.id=d.id AND n.company_id=d.company_id AND n.user_id=d.user_id AND e.id='legacy:'||n.id
 WHERE d.company_id=$1 AND d.user_id=$2
  AND (($9='inbox' AND d.archived_at IS NULL) OR ($9<>'inbox' AND n.id IS NOT NULL))
), candidates AS (
 SELECT * FROM source WHERE source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal')
 AND erpx_field_push_source(source_type,source_id,company_id) AND ($3 OR read_at IS NULL)
 AND ($4::text IS NULL OR category=$4) AND preview ILIKE '%'||$5||'%'
)
SELECT * FROM candidates c WHERE $6::bigint IS NULL
 OR ($9='inbox' AND (c.delivered_at,c.id)<($6,$7))
 OR ($9='staff-list' AND (c.delivered_at<$6 OR (c.delivered_at=$6 AND c.id>$7)))
 OR ($9='staff-page' AND ((NOT $10 AND (c.delivered_at::text,c.id)<($11,$7)) OR ($10 AND (c.delivered_at::text,c.id)>($11,$7))))
ORDER BY CASE WHEN $9='staff-page' AND NOT $10 THEN delivered_at::text END DESC,
 CASE WHEN $9='staff-page' AND $10 THEN delivered_at::text END ASC,
 CASE WHEN $9<>'staff-page' THEN delivered_at END DESC,
 CASE WHEN $9='staff-list' OR $10 THEN id END ASC,
 CASE WHEN $9<>'staff-list' AND NOT $10 THEN id END DESC LIMIT $8
"#).bind(company.as_str()).bind(user.as_str()).bind(query.all).bind(&query.category).bind(&query.search)
 .bind(query.before.as_ref().map(|v|v.at)).bind(query.before.as_ref().map(|v|v.id.as_str())).bind(query.limit as i64)
 .bind(query.projection.as_str()).bind(query.reverse).bind(query.before.as_ref().map(|v|v.key.clone().unwrap_or_else(||v.at.to_string())))
 .fetch_all(c).await?;
    let mut result = Vec::with_capacity(rows.len());
    for r in rows {
        let item = FieldInboxCandidate {
            id: r.try_get("id")?,
            event_id: r.try_get("event_id")?,
            company_id: r.try_get("company_id")?,
            user_id: r.try_get("user_id")?,
            delivered_at: r.try_get("delivered_at")?,
            read_at: r.try_get("read_at")?,
            archived_at: r.try_get("archived_at")?,
            source_type: r.try_get("source_type")?,
            source_id: r.try_get("source_id")?,
            source_version: r.try_get("source_version")?,
            category: r.try_get("category")?,
            preview: r.try_get("preview")?,
        };
        item.validate()?;
        result.push(item);
    }
    Ok(result)
}

fn changed() -> Error {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        "INBOX_SOURCE_CHANGED",
        "Refresh the Inbox and retry.",
    )
    .into()
}
fn not_found() -> Error {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::NotFound,
        "INBOX_ITEM_NOT_FOUND",
        "This update is unavailable.",
    )
    .into()
}
type Unit = (String, i32, String, String);
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("INBOX_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
async fn delivery_image(
    c: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    id: &str,
) -> Result<Option<String>, Error> {
    let image:Option<String>=sqlx::query_scalar("SELECT jsonb_build_object('delivery',to_jsonb(d),'event',to_jsonb(e),'staff',(SELECT to_jsonb(n) FROM staff_notifications n WHERE n.id=d.id AND n.company_id=d.company_id AND n.user_id=d.user_id AND e.id='legacy:'||n.id))::text FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3 AND e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id)").bind(id).bind(company.as_str()).bind(user.as_str()).fetch_optional(c).await?;
    if image.as_ref().is_some_and(|v| v.len() > 2 * 1024 * 1024) {
        return Err(changed());
    }
    Ok(image)
}
/// Opaque exact row witness bound to one SERIALIZABLE transaction.
pub struct CurrentFieldInboxDelivery {
    unit: Unit,
    company: CompanyId,
    user: UserId,
    id: String,
    image: String,
    candidate: FieldInboxCandidate,
}
impl CurrentFieldInboxDelivery {
    pub fn candidate(&self) -> &FieldInboxCandidate {
        &self.candidate
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || delivery_image(c, &self.company, &self.user, &self.id)
                .await?
                .as_deref()
                != Some(self.image.as_str())
        {
            return Err(changed());
        }
        Ok(())
    }
}
/// Unknown and oversize ids are misses, as in the retained candidate
/// lookup (404 `INBOX_ITEM_NOT_FOUND`); only a well-formed id is queried.
fn delivery_id(id: &str) -> Result<(), Error> {
    if id.is_empty() || id.len() > 512 {
        return Err(not_found());
    }
    Ok(())
}
fn candidate_from_image(
    image: &str,
    company: &CompanyId,
    user: &UserId,
    id: &str,
) -> Result<FieldInboxCandidate, Error> {
    let v: serde_json::Value = serde_json::from_str(image).map_err(|_| changed())?;
    // A misshapen witness is a source-changed conflict, never a panic or a
    // silently re-identified candidate: the retained reader requires object
    // rows whose id/Company/user equal the requested candidate.
    let event = v["event"].as_object().ok_or_else(changed)?;
    let mut value = v["delivery"].clone();
    let delivery = value.as_object().ok_or_else(changed)?;
    if delivery.get("id").and_then(serde_json::Value::as_str) != Some(id)
        || delivery
            .get("company_id")
            .and_then(serde_json::Value::as_str)
            != Some(company.as_str())
        || delivery.get("user_id").and_then(serde_json::Value::as_str) != Some(user.as_str())
    {
        return Err(changed());
    }
    for key in [
        "source_type",
        "source_id",
        "source_version",
        "category",
        "preview",
    ] {
        value[key] = event.get(key).cloned().unwrap_or(serde_json::Value::Null);
    }
    let candidate = FieldInboxCandidate {
        id: id.into(),
        event_id: value["event_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(changed)?
            .into(),
        company_id: company.as_str().into(),
        user_id: user.as_str().into(),
        delivered_at: value["delivered_at"].as_i64().ok_or_else(changed)?,
        read_at: optional_time(&value, "read_at")?,
        archived_at: optional_time(&value, "archived_at")?,
        source_type: value["source_type"].as_str().ok_or_else(changed)?.into(),
        source_id: value["source_id"].as_str().ok_or_else(changed)?.into(),
        source_version: value["source_version"].as_i64().ok_or_else(changed)?,
        category: value["category"].as_str().ok_or_else(changed)?.into(),
        preview: value["preview"].as_str().ok_or_else(changed)?.into(),
    };
    candidate.validate()?;
    Ok(candidate)
}
pub async fn read_field_inbox_delivery(
    c: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    id: &str,
) -> Result<CurrentFieldInboxDelivery, Error> {
    delivery_id(id)?;
    let token = unit(c).await?;
    let image = delivery_image(c, company, user, id)
        .await?
        .ok_or_else(not_found)?;
    let candidate = candidate_from_image(&image, company, user, id)?;
    Ok(CurrentFieldInboxDelivery {
        unit: token,
        company: company.clone(),
        user: user.clone(),
        id: id.into(),
        image,
        candidate,
    })
}
fn optional_time(v: &serde_json::Value, key: &str) -> Result<Option<i64>, Error> {
    // Retained nullable-integer: explicit null or a safe integer only. A
    // missing key is a misshapen witness, not a null timestamp.
    match v.as_object().and_then(|o| o.get(key)) {
        Some(serde_json::Value::Null) => Ok(None),
        Some(v) => v.as_i64().map(Some).ok_or_else(changed),
        None => Err(changed()),
    }
}
/// The exact image the writes must produce: delivery state always, and the
/// legacy staff read timestamp only when a staff row is part of the image.
fn expected_after(old: &serde_json::Value, state: &FieldInboxState) -> serde_json::Value {
    let mut expected = old.clone();
    expected["delivery"]["read_at"] = serde_json::json!(state.read_at);
    expected["delivery"]["archived_at"] = serde_json::json!(state.archived_at);
    if !old["staff"].is_null() {
        expected["staff"]["read_at"] = serde_json::json!(state.read_at);
    }
    expected
}
pub async fn apply_field_inbox_state(
    c: &mut PgConnection,
    before: &CurrentFieldInboxDelivery,
    state: &FieldInboxState,
) -> Result<CurrentFieldInboxDelivery, Error> {
    before.require_current(c).await?;
    if state.id != before.id {
        return Err(changed());
    }
    let old: serde_json::Value = serde_json::from_str(&before.image).map_err(|_| changed())?;
    let expected = expected_after(&old, state);
    let marker: Option<String> =
        sqlx::query_scalar("SELECT current_setting('erpx.inbox_state_runtime',true)")
            .fetch_one(&mut *c)
            .await?;
    sqlx::query("SELECT set_config('erpx.inbox_state_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    let changed_count=sqlx::query("UPDATE inbox_deliveries SET read_at=$1,archived_at=$2 WHERE id=$3 AND company_id=$4 AND user_id=$5").bind(state.read_at).bind(state.archived_at).bind(&before.id).bind(before.company.as_str()).bind(before.user.as_str()).execute(&mut *c).await?.rows_affected();
    if changed_count != 1 {
        return Err(changed());
    }
    if !old["staff"].is_null() {
        let n=sqlx::query("UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4 AND record_type=$5").bind(state.read_at).bind(&before.id).bind(before.company.as_str()).bind(before.user.as_str())
            .bind(&before.candidate.source_type).execute(&mut *c).await?.rows_affected();
        if n != 1 {
            return Err(changed());
        }
    }
    sqlx::query("SELECT set_config('erpx.inbox_state_runtime',$1,true)")
        .bind(marker.unwrap_or_default())
        .execute(&mut *c)
        .await?;
    let after = read_field_inbox_delivery(c, &before.company, &before.user, &before.id).await?;
    let observed: serde_json::Value = serde_json::from_str(&after.image).map_err(|_| changed())?;
    if observed != expected {
        return Err(changed());
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(error) => panic!("persistence error: {error:?}"),
        }
    }
    fn delivery() -> serde_json::Value {
        serde_json::json!({
            "id": "d-1",
            "event_id": "e-1",
            "company_id": "co-1",
            "user_id": "u-1",
            "delivered_at": 1_700_000_000_000_i64,
            "read_at": null,
            "archived_at": null,
            "preview": "stale-delivery-preview"
        })
    }
    fn event() -> serde_json::Value {
        serde_json::json!({
            "id": "e-1",
            "source_type": "field_service_order",
            "source_id": "order-1",
            "source_version": 3,
            "category": "work",
            "preview": "Order updated"
        })
    }
    fn image(delivery: serde_json::Value, event: serde_json::Value) -> String {
        serde_json::json!({"delivery": delivery, "event": event, "staff": null}).to_string()
    }
    fn candidate(delivery: serde_json::Value, event: serde_json::Value) -> FieldInboxCandidate {
        candidate_from_image(
            &image(delivery, event),
            &CompanyId::new("co-1").unwrap(),
            &UserId::new("u-1").unwrap(),
            "d-1",
        )
        .unwrap()
    }

    #[test]
    fn changed_is_the_exact_conflict_parity() {
        let error = business(changed());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "INBOX_SOURCE_CHANGED");
        assert_eq!(error.message, "Refresh the Inbox and retry.");
    }

    #[test]
    fn missing_or_oversize_id_is_not_found_never_invalid_state() {
        // Retained TS: an unknown id (any length) is a candidate miss, so
        // 404 INBOX_ITEM_NOT_FOUND, not 422 INVALID_INBOX_STATE.
        for id in ["".to_string(), "a".repeat(513), "é".repeat(257)] {
            let error = business(delivery_id(&id).unwrap_err());
            assert_eq!(error.kind, FailureKind::NotFound, "id: {id:?}");
            assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");
            assert_eq!(error.message, "This update is unavailable.");
        }
        assert!(delivery_id("d-1").is_ok());
        assert!(delivery_id(&"a".repeat(512)).is_ok());
    }

    fn assert_changed(error: Error) {
        let error = business(error);
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "INBOX_SOURCE_CHANGED");
        assert_eq!(error.message, "Refresh the Inbox and retry.");
    }

    #[test]
    fn optional_time_is_the_retained_nullable_integer() {
        assert_eq!(optional_time(&serde_json::json!({"v": null}), "v").unwrap(), None);
        // Retained nullableNumber rejects undefined: a missing key is a
        // misshapen witness (source-changed), never a null timestamp.
        assert_changed(optional_time(&serde_json::json!({}), "v").unwrap_err());
        assert_changed(optional_time(&serde_json::json!([1]), "v").unwrap_err());
        assert_eq!(
            optional_time(&serde_json::json!({"v": 0}), "v").unwrap(),
            Some(0)
        );
        assert_eq!(
            optional_time(&serde_json::json!({"v": 9_007_199_254_740_991_i64}), "v").unwrap(),
            Some(9_007_199_254_740_991)
        );
        for value in [
            serde_json::json!({"v": 1.5}),
            serde_json::json!({"v": "5"}),
            serde_json::json!({"v": true}),
        ] {
            let error = business(optional_time(&value, "v").unwrap_err());
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "INBOX_SOURCE_CHANGED");
        }
    }

    #[test]
    fn candidate_from_image_merges_event_fields_over_delivery() {
        let candidate = candidate(delivery(), event());
        assert_eq!(candidate.id, "d-1");
        assert_eq!(candidate.event_id, "e-1");
        assert_eq!(candidate.company_id, "co-1");
        assert_eq!(candidate.user_id, "u-1");
        assert_eq!(candidate.delivered_at, 1_700_000_000_000);
        assert_eq!(candidate.read_at, None);
        assert_eq!(candidate.archived_at, None);
        assert_eq!(candidate.source_type, "field_service_order");
        assert_eq!(candidate.source_id, "order-1");
        assert_eq!(candidate.source_version, 3);
        assert_eq!(candidate.category, "work");
        // The event preview is the candidate preview, never the delivery's.
        assert_eq!(candidate.preview, "Order updated");
    }

    #[test]
    fn candidate_from_image_splits_changed_from_domain_invalid() {
        // Unparseable or misshapen witness images are source-changed conflicts.
        let company = CompanyId::new("co-1").unwrap();
        let user = UserId::new("u-1").unwrap();
        let error = business(candidate_from_image("not-json", &company, &user, "d-1").unwrap_err());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "INBOX_SOURCE_CHANGED");

        let mut misshapen = event();
        misshapen["source_version"] = serde_json::json!("3");
        let error = business(
            candidate_from_image(&image(delivery(), misshapen), &company, &user, "d-1")
                .unwrap_err(),
        );
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "INBOX_SOURCE_CHANGED");

        // Well-shaped but domain-invalid rows keep the 422 source code.
        let mut zero_version = event();
        zero_version["source_version"] = serde_json::json!(0);
        let error = business(
            candidate_from_image(&image(delivery(), zero_version), &company, &user, "d-1")
                .unwrap_err(),
        );
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INBOX_SOURCE_INVALID");

        let mut negative_read = delivery();
        negative_read["read_at"] = serde_json::json!(-1);
        let error = business(
            candidate_from_image(&image(negative_read, event()), &company, &user, "d-1")
                .unwrap_err(),
        );
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INBOX_SOURCE_INVALID");
    }

    #[test]
    fn expected_after_patches_delivery_and_legacy_staff_read_only() {
        let state = FieldInboxState {
            id: "d-1".into(),
            read_at: Some(9),
            archived_at: None,
        };
        let legacy = serde_json::json!({
            "delivery": {"read_at": null, "archived_at": 5},
            "staff": {"read_at": null, "message": "hi"}
        });
        let expected = expected_after(&legacy, &state);
        assert_eq!(expected["delivery"]["read_at"], 9);
        assert_eq!(expected["delivery"]["archived_at"], serde_json::Value::Null);
        assert_eq!(expected["staff"]["read_at"], 9);
        assert_eq!(expected["staff"]["message"], "hi");
        // The witness image itself is not mutated.
        assert_eq!(legacy["delivery"]["read_at"], serde_json::Value::Null);

        let native = serde_json::json!({
            "delivery": {"read_at": null, "archived_at": 5},
            "staff": null
        });
        let expected = expected_after(&native, &state);
        assert_eq!(expected["delivery"]["read_at"], 9);
        assert_eq!(expected["delivery"]["archived_at"], serde_json::Value::Null);
        assert_eq!(expected["staff"], serde_json::Value::Null);
    }

    #[test]
    fn candidate_from_image_rejects_misshapen_witness_shapes_as_changed() {
        // Retained reader: object rows only. Every misshapen witness shape is
        // the exact source-changed conflict, never a panic (a non-object
        // delivery used to panic in serde_json IndexMut).
        let company = CompanyId::new("co-1").unwrap();
        let user = UserId::new("u-1").unwrap();
        for img in [
            serde_json::json!({"delivery": "x", "event": event(), "staff": null}).to_string(),
            serde_json::json!({"delivery": [1], "event": event(), "staff": null}).to_string(),
            serde_json::json!({"delivery": 1, "event": event(), "staff": null}).to_string(),
            serde_json::json!({"delivery": null, "event": event(), "staff": null}).to_string(),
            serde_json::json!({"event": event(), "staff": null}).to_string(),
            serde_json::json!({"delivery": delivery(), "event": "x", "staff": null}).to_string(),
            serde_json::json!({"delivery": delivery(), "event": [1], "staff": null}).to_string(),
            serde_json::json!({"delivery": delivery(), "event": null, "staff": null}).to_string(),
            serde_json::json!({"delivery": delivery(), "staff": null}).to_string(),
            "[]".into(),
            "null".into(),
            "\"x\"".into(),
            "1".into(),
        ] {
            assert_changed(candidate_from_image(&img, &company, &user, "d-1").unwrap_err());
        }
    }

    #[test]
    fn candidate_from_image_binds_the_witness_identity() {
        // Retained reader requires the row id/Company/user to equal the
        // requested candidate; a witness for another row (or missing its
        // identity) is source-changed, never silently re-identified.
        let company = CompanyId::new("co-1").unwrap();
        let user = UserId::new("u-1").unwrap();
        for (key, other) in [
            ("id", "other"),
            ("company_id", "other-co"),
            ("user_id", "other-u"),
        ] {
            let mut d = delivery();
            d[key] = serde_json::json!(other);
            assert_changed(
                candidate_from_image(&image(d, event()), &company, &user, "d-1").unwrap_err(),
            );
        }
        for key in ["id", "company_id", "user_id", "event_id", "delivered_at"] {
            let mut d = delivery();
            d.as_object_mut().unwrap().remove(key);
            assert_changed(
                candidate_from_image(&image(d, event()), &company, &user, "d-1").unwrap_err(),
            );
        }
    }

    #[test]
    fn candidate_from_image_rejects_missing_times_and_empty_event_id() {
        // Retained text and nullable-integer shapes: missing read or archived
        // keys and an empty event id are misshapen witnesses, not nulls.
        let company = CompanyId::new("co-1").unwrap();
        let user = UserId::new("u-1").unwrap();
        for key in ["read_at", "archived_at"] {
            let mut d = delivery();
            d.as_object_mut().unwrap().remove(key);
            assert_changed(
                candidate_from_image(&image(d, event()), &company, &user, "d-1").unwrap_err(),
            );
        }
        let mut d = delivery();
        d["event_id"] = serde_json::json!("");
        assert_changed(
            candidate_from_image(&image(d, event()), &company, &user, "d-1").unwrap_err(),
        );
    }
}
