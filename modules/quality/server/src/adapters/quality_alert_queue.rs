//! Native PostgreSQL execution for the Quality escalation queue read.
//!
//! This is the only layer that prepares and executes SQL. The statement is the
//! retained workspace escalation read: Quality alert/hold rows joined to the
//! current Commercial product and warehouse labels, with the live Identity
//! recipient existence probe and bounded recipient count. Cross-owner purchase
//! visibility remains a composition port and is never inferred from the wire.
use crate::adapters::quality_purchase_source::{
    PurchaseAxesResolver, QualityOriginResolver, QualitySourceActor, quality_source_access_pg,
};
use crate::adapters::quality_work::MappedSourceAccess;
use crate::application::quality::{QualitySourceAccess, SourceAccess};
use crate::application::quality_alert_queue::{
    QualityAlertQueueFuture, QualityAlertQueuePort, QualityAlertQueueQuery,
};
use crate::domain::quality_alert_queue::{AlertPhase, QualityAlertRow};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Explicit column projections shared with the retained source. Every join is
/// on a closed, fixed column list; no caller supplies SQL or a relation name.
const ASSIGNMENTS: &str = "SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments";
const PRODUCTS: &str = "SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\" FROM commerce_products";
const WAREHOUSES: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses";
const RECIPIENT: &str = "m.company_id=h.company_id \
  AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
  AND iam_role_allows(m.role,m.company_id,CASE WHEN h.status IN ('awaiting_release','cancel_pending') THEN 'quality.release' ELSE 'quality.inspect' END) \
  AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=h.branch_id)) \
  AND NOT iam_same_person(m.user_id,h.created_by,h.company_id) \
  AND (h.status<>'cancel_pending' OR NOT iam_same_person(m.user_id,h.cancel_requested_by,h.company_id)) \
  AND (h.status<>'awaiting_release' OR NOT iam_same_person(m.user_id,h.last_inspector,h.company_id))";

/// `$1` actor, `$2` company, `$3` branch. The bounded `LIMIT 1001` lets the
/// application distinguish an unbounded snapshot from a complete queue. The
/// statement is assembled only from these closed literals; no caller text is
/// ever concatenated into it.
pub fn quality_alert_queue_sql() -> String {
    format!(
        "SELECT a.id,a.hold_id,a.phase,a.source_version,h.version hold_version,
                a.due_date::text due_date,a.detected_at,a.version,a.acknowledged_by,a.acknowledged_at,a.reason,
                h.company_id,h.branch_id,h.status,p.name product_name,w.name warehouse_name,
                CASE WHEN EXISTS(SELECT 1 FROM ({}) m WHERE {} AND m.user_id=$1) THEN 1::bigint ELSE 0 END can_ack,
                (SELECT COUNT(DISTINCT m.user_id) FROM ({}) m WHERE {}) recipients
         FROM inventory_quality_alerts a
         JOIN inventory_quality_holds h ON h.id=a.hold_id
         JOIN ({}) p ON p.id=h.product_id AND p.company_id=h.company_id
         JOIN ({}) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
         WHERE h.company_id=$2 AND ($3::text IS NULL OR h.branch_id=$3)
         ORDER BY a.due_date,CASE WHEN a.phase='overdue' THEN 0 ELSE 1 END,a.id LIMIT 1001",
        ASSIGNMENTS,
        RECIPIENT,
        ASSIGNMENTS,
        RECIPIENT,
        PRODUCTS,
        WAREHOUSES,
    )
}

#[cfg(test)]
#[test]
fn queue_sql_preserves_clause_spacing_and_acknowledgement_width() {
    let statement = quality_alert_queue_sql();
    let sql = statement.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(sql.contains("THEN 1::bigint ELSE 0 END can_ack,"));
    assert!(sql.contains("recipients FROM inventory_quality_alerts a JOIN inventory_quality_holds"));
    assert!(sql.contains("w.company_id=h.company_id WHERE h.company_id=$2"));
    assert!(sql.contains("h.branch_id=$3) ORDER BY a.due_date"));
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_ALERT_QUEUE_INVALID",
        "The Quality escalation source is invalid.",
    )
}

fn map(row: &sqlx::postgres::PgRow) -> Result<QualityAlertRow, Error> {
    let raw_phase: String = row.try_get("phase")?;
    let phase = AlertPhase::parse(&raw_phase).ok_or_else(invalid)?;
    Ok(QualityAlertRow {
        id: row.try_get("id")?,
        hold_id: row.try_get("hold_id")?,
        phase,
        source_version: row.try_get("source_version")?,
        hold_version: row.try_get("hold_version")?,
        due_date: row.try_get("due_date")?,
        detected_at: row.try_get("detected_at")?,
        version: row.try_get("version")?,
        acknowledged_by: row.try_get("acknowledged_by")?,
        acknowledged_at: row.try_get("acknowledged_at")?,
        reason: row.try_get("reason")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        status: row.try_get("status")?,
        product_name: row.try_get("product_name")?,
        warehouse_name: row.try_get("warehouse_name")?,
        can_ack: row.try_get("can_ack")?,
        recipients: row.try_get("recipients")?,
    })
}

/// Execute the queue read on the caller's already-open Holding unit. The
/// identity and commercial source locks belong to the surrounding composition
/// transaction, exactly as they do for the retained TypeScript read.
pub async fn read_quality_alert_queue(
    c: &mut PgConnection,
    query: &QualityAlertQueueQuery,
) -> Result<Vec<QualityAlertRow>, Error> {
    let sql = quality_alert_queue_sql();
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(query.actor.as_str())
        .bind(query.company.as_str())
        .bind(query.branch.as_ref().map(|branch| branch.as_str()))
        .fetch_all(&mut *c)
        .await?;
    rows.iter().map(map).collect()
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "QUALITY_ALERT_QUEUE_UNAVAILABLE",
            "The Quality escalation queue is unavailable.",
        ),
    }
}

/// Adapter implementing the owner port on a composition-owned transaction.
pub struct PgQualityAlertQueue<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgQualityAlertQueue<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

impl QualityAlertQueuePort for PgQualityAlertQueue<'_> {
    fn alerts<'a>(
        &'a mut self,
        query: &'a QualityAlertQueueQuery,
    ) -> QualityAlertQueueFuture<'a, Vec<QualityAlertRow>> {
        Box::pin(async move {
            read_quality_alert_queue(&mut *self.connection, query)
                .await
                .map_err(business)
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourcedQualityAlert {
    pub alert: QualityAlertRow,
    pub access: Option<QualitySourceAccess>,
}

impl SourcedQualityAlert {
    pub fn settle_existing(&self) -> Option<bool> {
        self.access.as_ref().map(|access| access.settle_existing)
    }
}

pub fn visible_quality_alerts(
    alerts: Vec<QualityAlertRow>,
    source_access: &dyn SourceAccess,
) -> Result<Vec<QualityAlertRow>, BusinessError> {
    let mut visible = Vec::with_capacity(alerts.len());
    for alert in alerts {
        let access = source_access.source_access(&alert.hold_id)?;
        if access.is_some_and(|access| !access.history) {
            continue;
        }
        visible.push(alert);
    }
    Ok(visible)
}

pub fn source_quality_alerts(
    alerts: Vec<QualityAlertRow>,
    source_access: &dyn SourceAccess,
) -> Result<Vec<SourcedQualityAlert>, BusinessError> {
    let mut sourced = Vec::with_capacity(alerts.len());
    for alert in alerts {
        let access = source_access.source_access(&alert.hold_id)?;
        if access.as_ref().is_some_and(|access| !access.history) {
            continue;
        }
        sourced.push(SourcedQualityAlert { alert, access });
    }
    Ok(sourced)
}

pub async fn read_quality_alert_work_rows(
    connection: &mut PgConnection,
    query: &QualityAlertQueueQuery,
    source_actor: &QualitySourceActor,
    origin: &mut dyn QualityOriginResolver,
    axes: &dyn PurchaseAxesResolver,
) -> Result<Vec<SourcedQualityAlert>, Error> {
    let rows = {
        let mut port = PgQualityAlertQueue::new(&mut *connection);
        crate::application::quality_alert_queue::quality_alert_queue(query, &mut port)
            .await
            .map_err(Error::Business)?
    };
    let mut mapped = MappedSourceAccess::new();
    let mut seen = std::collections::BTreeSet::new();
    for row in &rows {
        if !seen.insert(row.hold_id.as_str().to_owned()) {
            continue;
        }
        let access = quality_source_access_pg(
            connection,
            source_actor,
            Some(row.hold_id.as_str()),
            origin,
            axes,
        )
        .await?;
        mapped = mapped.with(&row.hold_id, Some(access));
    }
    source_quality_alerts(rows, &mapped).map_err(Error::Business)
}

pub struct PgQualityAlertWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgQualityAlertWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn work_rows(
        &mut self,
        query: &QualityAlertQueueQuery,
        source_actor: &QualitySourceActor,
        origin: &mut dyn QualityOriginResolver,
        axes: &dyn PurchaseAxesResolver,
    ) -> Result<Vec<SourcedQualityAlert>, Error> {
        read_quality_alert_work_rows(
            &mut *self.connection,
            query,
            source_actor,
            origin,
            axes,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(id: &str, hold_id: &str, due_date: &str, phase: AlertPhase) -> QualityAlertRow {
        QualityAlertRow {
            id: id.to_owned(),
            hold_id: hold_id.to_owned(),
            phase,
            source_version: 1,
            hold_version: 1,
            due_date: due_date.to_owned(),
            detected_at: 1,
            version: 1,
            acknowledged_by: None,
            acknowledged_at: None,
            reason: None,
            company_id: "company".to_owned(),
            branch_id: "branch".to_owned(),
            status: "held".to_owned(),
            product_name: "Packaged goods".to_owned(),
            warehouse_name: "Main warehouse".to_owned(),
            can_ack: 1,
            recipients: 2,
        }
    }

    fn access(settle_existing: bool, history: bool) -> QualitySourceAccess {
        QualitySourceAccess {
            new_work: true,
            settle_existing,
            history,
            revision: "revision-1".to_owned(),
        }
    }

    fn alerts() -> Vec<QualityAlertRow> {
        vec![
            alert("alert-a", "hold-a", "2026-11-10", AlertPhase::Overdue),
            alert("alert-b", "hold-b", "2026-11-11", AlertPhase::DueSoon),
        ]
    }

    struct Failing;

    impl SourceAccess for Failing {
        fn source_access(&self, _hold_id: &str) -> Result<Option<QualitySourceAccess>, BusinessError> {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_SOURCE_TEST",
                "source unavailable",
            ))
        }
    }

    #[test]
    fn history_denied_lineage_hides_only_its_alerts() {
        let mapped = MappedSourceAccess::new()
            .with("hold-a", Some(access(true, false)))
            .with("hold-b", Some(access(true, true)));
        let sourced = source_quality_alerts(alerts(), &mapped).unwrap();
        assert_eq!(sourced.len(), 1);
        assert_eq!(sourced[0].alert.id, "alert-b");
        assert_eq!(sourced[0].settle_existing(), Some(true));
        let visible = visible_quality_alerts(alerts(), &mapped).unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].hold_id, "hold-b");
    }

    #[test]
    fn disabled_enforcement_admits_alerts_without_access_facts() {
        let mapped = MappedSourceAccess::new();
        let sourced = source_quality_alerts(alerts(), &mapped).unwrap();
        assert_eq!(sourced.len(), 2);
        assert!(sourced.iter().all(|row| row.access.is_none()));
        assert!(sourced.iter().all(|row| row.settle_existing().is_none()));
        assert_eq!(visible_quality_alerts(alerts(), &mapped).unwrap().len(), 2);
    }

    #[test]
    fn settle_existing_fact_is_carried_per_alert_lineage() {
        let mapped = MappedSourceAccess::new()
            .with("hold-a", Some(access(false, true)))
            .with("hold-b", Some(access(true, true)));
        let sourced = source_quality_alerts(alerts(), &mapped).unwrap();
        assert_eq!(sourced.len(), 2);
        assert_eq!(sourced[0].settle_existing(), Some(false));
        assert_eq!(sourced[1].settle_existing(), Some(true));
    }

    #[test]
    fn alerts_sharing_a_hold_follow_the_same_lineage_decision() {
        let shared = vec![
            alert("alert-a", "hold-a", "2026-11-10", AlertPhase::Overdue),
            alert("alert-c", "hold-a", "2026-11-10", AlertPhase::DueSoon),
        ];
        let mapped = MappedSourceAccess::new().with("hold-a", Some(access(true, false)));
        assert!(source_quality_alerts(shared.clone(), &mapped).unwrap().is_empty());
        assert!(visible_quality_alerts(shared, &mapped).unwrap().is_empty());
    }

    #[test]
    fn source_access_error_propagates_fail_closed() {
        assert_eq!(
            source_quality_alerts(alerts(), &Failing).unwrap_err().code,
            "QUALITY_SOURCE_TEST"
        );
        assert_eq!(
            visible_quality_alerts(alerts(), &Failing).unwrap_err().code,
            "QUALITY_SOURCE_TEST"
        );
    }
}
