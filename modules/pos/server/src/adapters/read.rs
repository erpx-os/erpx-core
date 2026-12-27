//! PostgreSQL adapter for the native POS workspace/day read.
//!
//! All owner SQL is POS-owned (`pos_settings`, `pos_registers`, `pos_shifts`,
//! `pos_cash_movements`, `pos_day_closes`, `pos_sales`, `pos_lines`,
//! `pos_fulfillments`, `pos_payments`). The only cross-owner read is the
//! bounded `commerce_warehouses.name` label the retained read already joined
//! for the register row; no Commerce, Finance, Inventory, Organization or PMS
//! business row is written. The caller owns the serializable Holding
//! transaction and this adapter never commits.
use crate::application::read::{PosReadFuture, PosWorkspaceRepository};
use crate::domain::read::{
    MAX_CASH_MOVEMENTS, MAX_LINES, MAX_PAYMENTS, MAX_REGISTERS, MAX_SHIFTS, PosCashMovementRow,
    PosCashSummary, PosDayCloseRow, PosLineRow, PosPaymentRow, PosReadActor, PosRegisterRow,
    PosSaleRow, PosSalesCursor, PosSettingsRow, PosShiftRow, PosShiftTenderRow, PosWorkspaceQuery,
    PosWorkspaceSource, SALES_PAGE_SIZE, decode_sales_cursor, sales_page_scope,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("POS_WORKSPACE_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("POS_WORKSPACE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Resolve the Company's civil date using the PostgreSQL IANA database in the
/// same transaction as the command/read. Companies without POS settings retain
/// the historical Bangkok date while their setup screen is being prepared.
pub(crate) async fn company_business_date(
    connection: &mut PgConnection,
    company: &CompanyId,
    now: TimestampMillis,
) -> Result<String, Error> {
    sqlx::query_scalar(
        "SELECT to_char(to_timestamp($2::double precision/1000.0) AT TIME ZONE z.name,'YYYY-MM-DD') \
         FROM pg_timezone_names z WHERE z.name=COALESCE(\
         (SELECT timezone FROM pos_settings WHERE company_id=$1),'Asia/Bangkok')",
    )
    .bind(company.as_str())
    .bind(now.get())
    .fetch_optional(connection)
    .await?
    .ok_or_else(|| BusinessError::invalid("POS_TIMEZONE_INVALID", "Choose a valid IANA timezone.").into())
}

fn tender_totals_of(text: String) -> Result<Vec<PosShiftTenderRow>, Error> {
    let invalid: fn() -> Error =
        || PersistenceError::new("POS_WORKSPACE_SHIFT_TENDER_INVALID").into();
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| invalid())?;
    let rows = value
        .as_array()
        .ok_or_else(invalid)?;
    let mut totals = Vec::new();
    for row in rows {
        let method = row
            .get("method")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(invalid)?;
        let received_minor = row
            .get("received_minor")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(invalid)?;
        let returned_minor = row
            .get("returned_minor")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(invalid)?;
        totals.push(PosShiftTenderRow {
            method: method.to_owned(),
            received_minor,
            returned_minor,
        });
    }
    Ok(totals)
}

pub struct PgPosWorkspaceRead<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPosWorkspaceRead<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn registers(&mut self, actor: &PosReadActor) -> Result<Vec<PosRegisterRow>, Error> {
        let rows = sqlx::query(
            "SELECT r.id,r.company_id,r.branch_id,r.warehouse_id,r.name,r.mode,r.active,\
             r.version,w.name warehouse_name \
             FROM pos_registers r JOIN commerce_warehouses w ON w.id=r.warehouse_id \
             WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2) \
             ORDER BY r.name,r.id LIMIT $3",
        )
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .bind(MAX_REGISTERS as i64 + 1)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, Error>(PosRegisterRow {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    warehouse_id: row.try_get("warehouse_id")?,
                    name: row.try_get("name")?,
                    mode: row.try_get("mode")?,
                    active: row.try_get("active")?,
                    version: row.try_get("version")?,
                    warehouse_name: row.try_get("warehouse_name")?,
                })
            })
            .collect()
    }

    async fn settings(&mut self, actor: &PosReadActor) -> Result<Option<PosSettingsRow>, Error> {
        let row = sqlx::query(
            "SELECT enabled,currency,timezone,cashier_discount_bps,catalogue_schedules_json,version \
             FROM pos_settings WHERE company_id=$1",
        )
        .bind(actor.company_id().as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| {
            Ok::<_, Error>(PosSettingsRow {
                catalogue_schedules_json: row.try_get("catalogue_schedules_json")?,
                enabled: row.try_get("enabled")?,
                currency: row.try_get("currency")?,
                timezone: row.try_get("timezone")?,
                cashier_discount_bps: row.try_get("cashier_discount_bps")?,
                version: row.try_get("version")?,
            })
        })
        .transpose()
    }

    async fn shifts(&mut self, actor: &PosReadActor) -> Result<Vec<PosShiftRow>, Error> {
        let rows = sqlx::query(
            "SELECT s.id,s.register_id,r.name register_name,s.company_id,s.branch_id,\
             s.business_date,s.opened_by,s.opened_at,s.opening_minor,s.state,s.counted_minor,\
             s.expected_minor,s.variance_minor,s.closed_by,s.closed_at,s.version,\
             (s.opening_minor \
             +COALESCE((SELECT SUM(p.amount_minor) FROM pos_payments p \
               JOIN pos_sales b ON b.id=p.sale_id \
               WHERE b.shift_id=s.id AND p.method='cash' AND p.state='succeeded'),0) \
             -COALESCE((SELECT SUM(rp.amount_minor) FROM pos_refund_payments rp \
               JOIN pos_refunds rf ON rf.id=rp.refund_id \
               JOIN pos_payments p ON p.id=rp.payment_id \
               WHERE rf.payout_shift_id=s.id AND p.method='cash' AND rp.state='succeeded'),0) \
             +COALESCE((SELECT SUM(m.amount_minor) FROM pos_cash_movements m \
               WHERE m.shift_id=s.id AND m.approved_by IS NOT NULL),0))::bigint cash_expected_minor,\
             COALESCE((SELECT jsonb_agg(to_jsonb(t) ORDER BY t.method) FROM (\
               SELECT p.method AS method,SUM(p.amount_minor)::bigint AS received_minor,\
               SUM(COALESCE((SELECT SUM(rp.amount_minor) FROM pos_refund_payments rp WHERE rp.payment_id=p.id AND rp.state='succeeded'),0))::bigint AS returned_minor \
               FROM pos_payments p JOIN pos_sales b ON b.id=p.sale_id \
               WHERE b.shift_id=s.id AND p.state='succeeded' GROUP BY p.method) t),'[]'::jsonb)::text AS tender_totals_text \
             FROM pos_shifts s JOIN pos_registers r ON r.id=s.register_id \
             WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) \
             ORDER BY s.opened_at DESC,s.id LIMIT $3",
        )
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .bind(MAX_SHIFTS as i64 + 1)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, Error>(PosShiftRow {
                    id: row.try_get("id")?,
                    register_id: row.try_get("register_id")?,
                    register_name: row.try_get("register_name")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    business_date: row.try_get("business_date")?,
                    opened_by: row.try_get("opened_by")?,
                    opened_at: row.try_get("opened_at")?,
                    opening_minor: row.try_get("opening_minor")?,
                    state: row.try_get("state")?,
                    counted_minor: row.try_get("counted_minor")?,
                    expected_minor: row.try_get("expected_minor")?,
                    variance_minor: row.try_get("variance_minor")?,
                    closed_by: row.try_get("closed_by")?,
                    closed_at: row.try_get("closed_at")?,
                    version: row.try_get("version")?,
                    cash_expected_minor: row.try_get("cash_expected_minor")?,
                    tender_totals: tender_totals_of(row.try_get("tender_totals_text")?)?,
                })
            })
            .collect()
    }

    async fn shift(
        &mut self,
        actor: &PosReadActor,
        shift_id: &str,
    ) -> Result<Option<PosShiftRow>, Error> {
        let rows = sqlx::query(
            "SELECT s.id,s.register_id,r.name register_name,s.company_id,s.branch_id,\
             s.business_date,s.opened_by,s.opened_at,s.opening_minor,s.state,s.counted_minor,\
             s.expected_minor,s.variance_minor,s.closed_by,s.closed_at,s.version,\
             (s.opening_minor \
             +COALESCE((SELECT SUM(p.amount_minor) FROM pos_payments p \
               JOIN pos_sales b ON b.id=p.sale_id \
               WHERE b.shift_id=s.id AND p.method='cash' AND p.state='succeeded'),0) \
             -COALESCE((SELECT SUM(rp.amount_minor) FROM pos_refund_payments rp \
               JOIN pos_refunds rf ON rf.id=rp.refund_id \
               JOIN pos_payments p ON p.id=rp.payment_id \
               WHERE rf.payout_shift_id=s.id AND p.method='cash' AND rp.state='succeeded'),0) \
             +COALESCE((SELECT SUM(m.amount_minor) FROM pos_cash_movements m \
               WHERE m.shift_id=s.id AND m.approved_by IS NOT NULL),0))::bigint cash_expected_minor,\
             COALESCE((SELECT jsonb_agg(to_jsonb(t) ORDER BY t.method) FROM (\
               SELECT p.method AS method,SUM(p.amount_minor)::bigint AS received_minor,\
               SUM(COALESCE((SELECT SUM(rp.amount_minor) FROM pos_refund_payments rp WHERE rp.payment_id=p.id AND rp.state='succeeded'),0))::bigint AS returned_minor \
               FROM pos_payments p JOIN pos_sales b ON b.id=p.sale_id \
               WHERE b.shift_id=s.id AND p.state='succeeded' GROUP BY p.method) t),'[]'::jsonb)::text AS tender_totals_text \
             FROM pos_shifts s JOIN pos_registers r ON r.id=s.register_id \
             WHERE s.id=$1 AND s.company_id=$2 AND ($3::text IS NULL OR s.branch_id=$3) LIMIT 2",
        )
        .bind(shift_id)
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .fetch_all(&mut *self.connection)
        .await?;
        if rows.len() > 1 {
            return Err(PersistenceError::new("POS_WORKSPACE_SHIFT_DUPLICATE").into());
        }
        rows.into_iter()
            .next()
            .map(|row| {
                Ok::<_, Error>(PosShiftRow {
                    id: row.try_get("id")?,
                    register_id: row.try_get("register_id")?,
                    register_name: row.try_get("register_name")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    business_date: row.try_get("business_date")?,
                    opened_by: row.try_get("opened_by")?,
                    opened_at: row.try_get("opened_at")?,
                    opening_minor: row.try_get("opening_minor")?,
                    state: row.try_get("state")?,
                    counted_minor: row.try_get("counted_minor")?,
                    expected_minor: row.try_get("expected_minor")?,
                    variance_minor: row.try_get("variance_minor")?,
                    closed_by: row.try_get("closed_by")?,
                    closed_at: row.try_get("closed_at")?,
                    version: row.try_get("version")?,
                    cash_expected_minor: row.try_get("cash_expected_minor")?,
                    tender_totals: tender_totals_of(row.try_get("tender_totals_text")?)?,
                })
            })
            .transpose()
    }

    async fn cash_movements(
        &mut self,
        actor: &PosReadActor,
    ) -> Result<Vec<PosCashMovementRow>, Error> {
        let rows = sqlx::query(
            "SELECT m.id,m.shift_id,s.register_id,m.amount_minor,m.reason,m.created_by,\
             m.approved_by,m.created_at \
             FROM pos_cash_movements m JOIN pos_shifts s ON s.id=m.shift_id \
             WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) \
             ORDER BY m.created_at DESC,m.id LIMIT $3",
        )
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .bind(MAX_CASH_MOVEMENTS as i64 + 1)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, Error>(PosCashMovementRow {
                    id: row.try_get("id")?,
                    shift_id: row.try_get("shift_id")?,
                    register_id: row.try_get("register_id")?,
                    amount_minor: row.try_get("amount_minor")?,
                    reason: row.try_get("reason")?,
                    created_by: row.try_get("created_by")?,
                    approved_by: row.try_get("approved_by")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    async fn cash_movements_for_shift(
        &mut self,
        actor: &PosReadActor,
        shift_id: &str,
    ) -> Result<Vec<PosCashMovementRow>, Error> {
        let rows = sqlx::query(
            "SELECT m.id,m.shift_id,s.register_id,m.amount_minor,m.reason,m.created_by,\
             m.approved_by,m.created_at \
             FROM pos_cash_movements m JOIN pos_shifts s ON s.id=m.shift_id \
             WHERE m.shift_id=$1 AND s.company_id=$2 AND ($3::text IS NULL OR s.branch_id=$3) \
             ORDER BY m.created_at DESC,m.id LIMIT $4",
        )
        .bind(shift_id)
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .bind(MAX_CASH_MOVEMENTS as i64 + 1)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, Error>(PosCashMovementRow {
                    id: row.try_get("id")?,
                    shift_id: row.try_get("shift_id")?,
                    register_id: row.try_get("register_id")?,
                    amount_minor: row.try_get("amount_minor")?,
                    reason: row.try_get("reason")?,
                    created_by: row.try_get("created_by")?,
                    approved_by: row.try_get("approved_by")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    async fn cash_summary(&mut self, actor: &PosReadActor) -> Result<PosCashSummary, Error> {
        let row = sqlx::query(
            "SELECT COUNT(*) FILTER (WHERE m.approved_by IS NULL)::bigint pending_count,\
             COALESCE(SUM(m.amount_minor) FILTER (WHERE m.approved_by IS NULL),0)::bigint \
             pending_minor,\
             COUNT(*) FILTER (WHERE m.approved_by IS NOT NULL)::bigint approved_count,\
             COALESCE(SUM(m.amount_minor) FILTER (WHERE m.approved_by IS NOT NULL),0)::bigint \
             approved_minor \
             FROM pos_cash_movements m JOIN pos_shifts s ON s.id=m.shift_id \
             WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2)",
        )
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .fetch_one(&mut *self.connection)
        .await?;
        Ok(PosCashSummary {
            pending_count: row.try_get("pending_count")?,
            pending_minor: row.try_get("pending_minor")?,
            approved_count: row.try_get("approved_count")?,
            approved_minor: row.try_get("approved_minor")?,
        })
    }

    async fn day_close(
        &mut self,
        actor: &PosReadActor,
        business_date: &str,
    ) -> Result<Option<PosDayCloseRow>, Error> {
        let Some(branch) = actor.branch_id() else {
            // A Company-wide work context has no single branch day close; the
            // retained report read also required a branch for day close state.
            return Ok(None);
        };
        let rows = sqlx::query(
            "SELECT id,state,prepared_by,prepared_at,confirmed_by,confirmed_at,version \
             FROM pos_day_closes \
             WHERE company_id=$1 AND branch_id=$2 AND business_date=$3 LIMIT 2",
        )
        .bind(actor.company_id().as_str())
        .bind(branch.as_str())
        .bind(business_date)
        .fetch_all(&mut *self.connection)
        .await?;
        if rows.len() > 1 {
            return Err(PersistenceError::new("POS_WORKSPACE_DAY_DUPLICATE").into());
        }
        rows.into_iter()
            .next()
            .map(|row| {
                Ok::<_, Error>(PosDayCloseRow {
                    id: row.try_get("id")?,
                    state: row.try_get("state")?,
                    prepared_by: row.try_get("prepared_by")?,
                    prepared_at: row.try_get("prepared_at")?,
                    confirmed_by: row.try_get("confirmed_by")?,
                    confirmed_at: row.try_get("confirmed_at")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
    }

    /// `LIMIT $5` is the requested bounded page; the retained read used a
    /// fixed `LIMIT 150`, so an explicit shorter page truncates instead of
    /// failing the workspace.
    async fn sales(
        &mut self,
        actor: &PosReadActor,
        query: &PosWorkspaceQuery,
    ) -> Result<Vec<PosSaleRow>, Error> {
        let rows = sqlx::query(
            "SELECT s.id,s.company_id,s.branch_id,s.register_id,s.shift_id,s.number,\
             s.business_date,s.state,s.currency,s.party_id,s.subtotal_minor,s.tax_minor,\
             s.discount_minor,s.total_minor,s.created_by,s.created_at,s.version \
             FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id \
             WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) \
               AND ($3='' OR s.number ILIKE $4) \
             ORDER BY s.created_at DESC,s.id DESC LIMIT $5",
        )
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .bind(&query.search)
        .bind(format!("%{}%", query.search))
        .bind(query.limit as i64)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, Error>(PosSaleRow {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    register_id: row.try_get("register_id")?,
                    shift_id: row.try_get("shift_id")?,
                    number: row.try_get("number")?,
                    business_date: row.try_get("business_date")?,
                    state: row.try_get("state")?,
                    currency: row.try_get("currency")?,
                    party_id: row.try_get("party_id")?,
                    subtotal_minor: row.try_get("subtotal_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                    discount_minor: row.try_get("discount_minor")?,
                    total_minor: row.try_get("total_minor")?,
                    created_by: row.try_get("created_by")?,
                    created_at: row.try_get("created_at")?,
                    version: row.try_get("version")?,
                })
            })
            .collect()
    }

    /// Retained history sales page: the owner fragment spliced into the
    /// fixed list-page wrapper (`pos_workspace_sales_page` plus the Work
    /// wrapper templates), fetching one overflow row in the effective
    /// direction. The search pattern is sliced to 100 chars exactly as the
    /// retained plan did; the cursor scope keeps the full query.
    async fn sales_page(
        &mut self,
        actor: &PosReadActor,
        query: &PosWorkspaceQuery,
    ) -> Result<Vec<(PosSaleRow, String)>, Error> {
        let scope = sales_page_scope(
            actor.company_id().as_str(),
            actor.branch_id().map(|branch| branch.as_str()),
            &query.search,
        );
        let cursor = match query.cursor.as_deref() {
            Some(raw) => Some(match decode_sales_cursor(raw, &scope) {
                Ok(cursor) => cursor,
                Err(error) => return Err(error.into()),
            }),
            None => None,
        };
        let history_query: String = query.search.chars().take(100).collect();
        let company = actor.company_id().as_str();
        let branch = actor.branch_id().map(|branch| branch.as_str());
        let pattern = format!("%{}%", history_query);
        let sql = sales_page_sql(cursor.as_ref());
        let limit = (SALES_PAGE_SIZE + 1) as i64;
        let rows = match &cursor {
            Some(cursor) => {
                sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                    .bind(company)
                    .bind(branch)
                    .bind(&history_query)
                    .bind(&pattern)
                    .bind(&cursor.key)
                    .bind(&cursor.id)
                    .bind(limit)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
            None => {
                sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                    .bind(company)
                    .bind(branch)
                    .bind(&history_query)
                    .bind(&pattern)
                    .bind(limit)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
        };
        rows.iter()
            .map(|row| {
                Ok::<_, Error>((
                    pos_sale_row(row)?,
                    row.try_get::<String, _>("page_key")?,
                ))
            })
            .collect()
    }

    async fn sale(
        &mut self,
        actor: &PosReadActor,
        sale_id: &str,
    ) -> Result<Option<PosSaleRow>, Error> {
        let row = sqlx::query(
            "SELECT id,company_id,branch_id,register_id,shift_id,number,business_date,state,\
             currency,party_id,subtotal_minor,tax_minor,discount_minor,total_minor,created_by,\
             created_at,version \
             FROM pos_sales \
             WHERE id=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$3) LIMIT 2",
        )
        .bind(sale_id)
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|value| value.as_str()))
        .fetch_all(&mut *self.connection)
        .await?;
        if row.len() > 1 {
            return Err(PersistenceError::new("POS_WORKSPACE_SALE_DUPLICATE").into());
        }
        row.into_iter()
            .next()
            .map(|row| {
                Ok::<_, Error>(PosSaleRow {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    register_id: row.try_get("register_id")?,
                    shift_id: row.try_get("shift_id")?,
                    number: row.try_get("number")?,
                    business_date: row.try_get("business_date")?,
                    state: row.try_get("state")?,
                    currency: row.try_get("currency")?,
                    party_id: row.try_get("party_id")?,
                    subtotal_minor: row.try_get("subtotal_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                    discount_minor: row.try_get("discount_minor")?,
                    total_minor: row.try_get("total_minor")?,
                    created_by: row.try_get("created_by")?,
                    created_at: row.try_get("created_at")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
    }

    async fn lines(&mut self, sale_id: &str) -> Result<Vec<PosLineRow>, Error> {
        let rows = sqlx::query(
            "SELECT l.id,l.sale_id,l.fulfillment_id,f.state fulfillment_state,l.product_id,\
             l.name,l.quantity_milli,l.price_minor,l.discount_minor,l.subtotal_minor,\
             l.tax_minor,l.returned_milli,l.refunded_minor \
             FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id \
             WHERE l.sale_id=$1 ORDER BY l.id LIMIT $2",
        )
        .bind(sale_id)
        .bind(MAX_LINES as i64 + 1)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, Error>(PosLineRow {
                    id: row.try_get("id")?,
                    sale_id: row.try_get("sale_id")?,
                    fulfillment_id: row.try_get("fulfillment_id")?,
                    fulfillment_state: row.try_get("fulfillment_state")?,
                    product_id: row.try_get("product_id")?,
                    name: row.try_get("name")?,
                    quantity_milli: row.try_get("quantity_milli")?,
                    price_minor: row.try_get("price_minor")?,
                    discount_minor: row.try_get("discount_minor")?,
                    subtotal_minor: row.try_get("subtotal_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                    returned_milli: row.try_get("returned_milli")?,
                    refunded_minor: row.try_get("refunded_minor")?,
                })
            })
            .collect()
    }

    async fn payments(&mut self, sale_id: &str) -> Result<Vec<PosPaymentRow>, Error> {
        let rows = sqlx::query(
            "SELECT id,sale_id,method,state,amount_minor,tendered_minor,refunded_minor,reference,payer_email,checkout_url,qr_data,created_by,\
             created_at,version,(provider_received_at IS NOT NULL) provider_confirmed \
             FROM pos_payments WHERE sale_id=$1 ORDER BY created_at,id LIMIT $2",
        )
        .bind(sale_id)
        .bind(MAX_PAYMENTS as i64 + 1)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, Error>(PosPaymentRow {
                    id: row.try_get("id")?,
                    sale_id: row.try_get("sale_id")?,
                    method: row.try_get("method")?,
                    state: row.try_get("state")?,
                    amount_minor: row.try_get("amount_minor")?,
                    tendered_minor: row.try_get("tendered_minor")?,
                    refunded_minor: row.try_get("refunded_minor")?,
                    reference: row.try_get("reference")?,
                    payer_email: row.try_get("payer_email")?,
                    checkout_url: row.try_get("checkout_url")?,
                    qr_data: row.try_get("qr_data")?,
                    created_by: row.try_get("created_by")?,
                    created_at: row.try_get("created_at")?,
                    version: row.try_get("version")?,
                    provider_confirmed: row.try_get("provider_confirmed")?,
                })
            })
            .collect()
    }
}

/// Retained sales-page fragment (`pos_workspace_sales_page`), with the
/// closed register join and the `created_at::text` page key, in the
/// retained bind order (company, branch, query, pattern).
const SALES_PAGE_FRAGMENT: &str = "SELECT s.id,s.company_id,s.branch_id,s.register_id,\
 s.shift_id,s.number,s.business_date,s.state,s.currency,s.party_id,s.subtotal_minor,\
 s.tax_minor,s.discount_minor,s.total_minor,s.created_by,s.created_at,s.version,\
 r.name register_name,s.created_at::text page_key \
 FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id \
 WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) AND ($3='' OR s.number ILIKE $4)";

/// Fixed list-page wrapper templates (Work native plan), token-identical
/// to the retained spliced statements for the descending POS history page.
fn sales_page_sql(cursor: Option<&PosSalesCursor>) -> String {
    match cursor {
        None => format!(
            "WITH list AS ({SALES_PAGE_FRAGMENT}) SELECT * FROM list ORDER BY page_key DESC,id DESC LIMIT $5"
        ),
        Some(cursor) if cursor.reverse => format!(
            "WITH list AS ({SALES_PAGE_FRAGMENT}) SELECT * FROM list WHERE (page_key,id) > ($5,$6) ORDER BY page_key ASC,id ASC LIMIT $7"
        ),
        Some(_) => format!(
            "WITH list AS ({SALES_PAGE_FRAGMENT}) SELECT * FROM list WHERE (page_key,id) < ($5,$6) ORDER BY page_key DESC,id DESC LIMIT $7"
        ),
    }
}

fn pos_sale_row(row: &sqlx::postgres::PgRow) -> Result<PosSaleRow, Error> {
    Ok(PosSaleRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        register_id: row.try_get("register_id")?,
        shift_id: row.try_get("shift_id")?,
        number: row.try_get("number")?,
        business_date: row.try_get("business_date")?,
        state: row.try_get("state")?,
        currency: row.try_get("currency")?,
        party_id: row.try_get("party_id")?,
        subtotal_minor: row.try_get("subtotal_minor")?,
        tax_minor: row.try_get("tax_minor")?,
        discount_minor: row.try_get("discount_minor")?,
        total_minor: row.try_get("total_minor")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
        version: row.try_get("version")?,
    })
}

const SALE_FOR_UPDATE_SQL: &str = "SELECT id,company_id,branch_id,register_id,shift_id,number,business_date,state,currency,party_id,subtotal_minor,tax_minor,discount_minor,total_minor,created_by,created_at,version FROM pos_sales WHERE id=$1 AND company_id=$2 AND branch_id=$3 FOR UPDATE";

fn require_sale_scope(company_id: &str, branch_id: &str, sale_id: &str) -> Result<(), BusinessError> {
    if company_id.trim().is_empty() || branch_id.trim().is_empty() || sale_id.trim().is_empty() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "POS_SETTLED_SALE_INCOMPLETE",
            "settled sale scope is required",
        ));
    }
    Ok(())
}

pub async fn lock_sale_for_effect(
    connection: &mut PgConnection,
    company_id: &CompanyId,
    branch_id: &str,
    sale_id: &str,
) -> Result<PosSaleRow, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("POS_SALE_TRANSACTION_REQUIRED").into());
    }
    require_sale_scope(company_id.as_str(), branch_id, sale_id)?;
    let row = sqlx::query(SALE_FOR_UPDATE_SQL)
        .bind(sale_id)
        .bind(company_id.as_str())
        .bind(branch_id)
        .fetch_one(&mut *connection)
        .await?;
    pos_sale_row(&row)
}

impl PosWorkspaceRepository for PgPosWorkspaceRead<'_> {
    type Error = Error;

    fn business_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> PosReadFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            company_business_date(self.connection, company, now).await
        })
    }

    fn workspace<'a>(
        &'a mut self,
        actor: &'a PosReadActor,
        query: &'a PosWorkspaceQuery,
        business_date: &'a str,
    ) -> PosReadFuture<'a, PosWorkspaceSource, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let registers = self.registers(actor).await?;
            let settings = self.settings(actor).await?;
            let shifts = match query.shift_id.as_deref() {
                Some(shift_id) => self.shift(actor, shift_id).await?.into_iter().collect(),
                None if query.reads_shifts() => self.shifts(actor).await?,
                None => Vec::new(),
            };
            let (cash_movements, cash_summary) = if query.reads_cash() {
                let movements = match query.shift_id.as_deref() {
                    Some(shift_id) => self.cash_movements_for_shift(actor, shift_id).await?,
                    None => self.cash_movements(actor).await?,
                };
                (movements, self.cash_summary(actor).await?)
            } else {
                // The retained `wants('shifts')` gate skipped both the list and
                // its aggregate; the payload stays internally consistent.
                (Vec::new(), PosCashSummary::default())
            };
            let day_close = self.day_close(actor, business_date).await?;
            let (sales, sales_page_keys) = if query.sales_page_active() {
                let page = self.sales_page(actor, query).await?;
                let keys = page.iter().map(|(_sale, key)| key.clone()).collect();
                let sales = page.into_iter().map(|(sale, _key)| sale).collect();
                (sales, keys)
            } else if query.reads_sales() {
                (self.sales(actor, query).await?, Vec::new())
            } else {
                (Vec::new(), Vec::new())
            };
            let (sale, lines, payments) = match query.sale_id.as_deref() {
                Some(sale_id) => {
                    let sale = self.sale(actor, sale_id).await?;
                    if sale.is_some() {
                        (
                            sale,
                            self.lines(sale_id).await?,
                            self.payments(sale_id).await?,
                        )
                    } else {
                        (None, Vec::new(), Vec::new())
                    }
                }
                None => (None, Vec::new(), Vec::new()),
            };
            Ok(PosWorkspaceSource {
                registers,
                settings,
                shifts,
                cash_movements,
                cash_summary,
                day_close,
                sales,
                sale,
                lines,
                payments,
                sales_page_keys,
            })
        })
    }
}

pub struct PosRegisterHotelFact {
    pub property_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub hotel_name: Option<String>,
    pub hotel_state: Option<String>,
    pub business_date: Option<String>,
    pub finance_approved: bool,
}

fn merge_register_hotels(
    registers: &[(String, String, String, Option<String>)],
    facts: &[PosRegisterHotelFact],
) -> Result<Vec<serde_json::Value>, Error> {
    let mut by_property: std::collections::BTreeMap<&str, &PosRegisterHotelFact> =
        std::collections::BTreeMap::new();
    for fact in facts {
        if fact.property_id.is_empty()
            || by_property.insert(fact.property_id.as_str(), fact).is_some()
        {
            return Err(crate::domain::read::source_invalid().into());
        }
    }
    registers
        .iter()
        .map(|(register_id, company_id, branch_id, property_id)| {
            let fact = match property_id {
                Some(property_id) => match by_property.get(property_id.as_str()) {
                    Some(fact) => {
                        if fact.company_id != *company_id
                            || fact.branch_id.as_deref() != Some(branch_id.as_str())
                        {
                            return Err(crate::domain::read::source_invalid().into());
                        }
                        Some(*fact)
                    }
                    None => None,
                },
                None => None,
            };
            Ok(serde_json::json!({
                "register_id": register_id,
                "hotel_name": fact.and_then(|fact| fact.hotel_name.clone()),
                "hotel_state": fact.and_then(|fact| fact.hotel_state.clone()),
                "business_date": fact.and_then(|fact| fact.business_date.clone()),
                "finance_approved": fact.map_or(false, |fact| fact.finance_approved),
            }))
        })
        .collect()
}

impl PgPosWorkspaceRead<'_> {
    pub async fn catalogue_settings(
        &mut self,
        actor: &PosReadActor,
    ) -> Result<crate::domain::read::PosCatalogueSettingsOwned, Error> {
        serializable(self.connection).await?;
        let settings = self.settings(actor).await?;
        let registers = self.registers(actor).await?;
        let catalogue=sqlx::query_scalar::<_,serde_json::Value>("SELECT jsonb_build_object('product_id',c.product_id,'barcode',c.barcode,'category',c.category,'kind',c.kind,'station',c.station,'recipe_json',c.recipe_json,'modifiers_json',c.modifiers_json,'tax_inclusive',c.tax_inclusive,'version',c.version,'enabled',c.enabled,'image_id',c.image_id,'schedule_json',c.schedule_json,'register_ids_json',COALESCE((SELECT jsonb_agg(rc.register_id ORDER BY rc.register_id) FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=c.product_id AND r.company_id=$1),'[]'::jsonb)::text) FROM pos_catalog c WHERE c.company_id=$1 ORDER BY c.product_id LIMIT 1001")
            .bind(actor.company_id().as_str()).fetch_all(&mut *self.connection).await?;
        Ok(crate::domain::read::PosCatalogueSettingsOwned {
            settings,
            registers,
            catalogue,
        })
    }
    pub async fn front_owned(
        &mut self,
        actor: &PosReadActor,
        query: &PosWorkspaceQuery,
        allow_provider: bool,
        allow_live_provider: bool,
        now: TimestampMillis,
    ) -> Result<crate::domain::read::PosFrontOwnedSource, Error> {
        self.front_owned_inner(actor, query, allow_provider, allow_live_provider, now, None)
            .await
    }

    pub async fn front_owned_with_register_hotels(
        &mut self,
        actor: &PosReadActor,
        query: &PosWorkspaceQuery,
        allow_provider: bool,
        allow_live_provider: bool,
        now: TimestampMillis,
        register_hotels: &[PosRegisterHotelFact],
    ) -> Result<crate::domain::read::PosFrontOwnedSource, Error> {
        self.front_owned_inner(
            actor,
            query,
            allow_provider,
            allow_live_provider,
            now,
            Some(register_hotels),
        )
        .await
    }

    async fn front_owned_inner(
        &mut self,
        actor: &PosReadActor,
        query: &PosWorkspaceQuery,
        allow_provider: bool,
        allow_live_provider: bool,
        now: TimestampMillis,
        register_hotels: Option<&[PosRegisterHotelFact]>,
    ) -> Result<crate::domain::read::PosFrontOwnedSource, Error> {
        use crate::domain::read::{PosFrontCatalogRow, PosFrontOwnedSource, PosWorkspaceTab};
        use serde_json::Value;
        serializable(self.connection).await?;
        let company = actor.company_id().as_str();
        let branch = actor.branch_id().map(|b| b.as_str());
        let mut source = PosFrontOwnedSource::default();
        if sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM pos_settings WHERE company_id=$1)",
        )
        .bind(company)
        .fetch_one(&mut *self.connection)
        .await?
        {
            use crate::application::commands::PosCommandRepository;
            source.local_time = Some(
                crate::adapters::commands::PgPosCommandRepository::new(self.connection)
                    .business_local_time(actor.company_id(), now)
                    .await?,
            );
        }
        source.register_hotels = match register_hotels {
            Some(facts) => self.register_hotel_facts(actor, facts).await?,
            None => sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT r.id register_id,p.name hotel_name,p.state hotel_state,p.business_date,(p.config_json::jsonb->>'approvedBy' IS NOT NULL) finance_approved FROM pos_registers r LEFT JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\" FROM pms_properties) p ON p.id=r.property_id AND p.company_id=r.company_id AND p.branch_id=r.branch_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2) AND r.active=true ORDER BY r.id LIMIT 1001) row")
            .bind(company).bind(branch).fetch_all(&mut *self.connection).await?,
        };
        let raw: Option<String> =
            sqlx::query_scalar("SELECT service_policy_json FROM pos_settings WHERE company_id=$1")
                .bind(company)
                .fetch_optional(&mut *self.connection)
                .await?;
        source.service_policy = raw
            .map(|raw| crate::domain::service_policy::PosServicePolicy::parse(&raw))
            .transpose()?
            .map(|p| p.public_value())
            .transpose()?;
        source.accounting_ready=sqlx::query_scalar("SELECT COALESCE((SELECT accounting_approved_by IS NOT NULL AND accounting_approved_by<>'' FROM pos_settings WHERE company_id=$1),false)")
            .bind(company).fetch_one(&mut *self.connection).await?;
        let catalog=sqlx::query("SELECT c.product_id,c.barcode,c.category,c.kind,c.station,c.recipe_json,c.modifiers_json,c.tax_inclusive,c.version,c.image_id,c.schedule_json,
            ARRAY(SELECT rc.register_id FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=c.product_id AND rc.enabled=true AND r.active=true AND r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2) ORDER BY rc.register_id) register_ids
            FROM pos_catalog c WHERE c.company_id=$1 AND c.enabled=true AND EXISTS(SELECT 1 FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=c.product_id AND rc.enabled=true AND r.active=true AND r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2)) ORDER BY c.product_id LIMIT 1001")
            .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
        source.catalog = catalog
            .into_iter()
            .map(|r| {
                Ok::<_, Error>(PosFrontCatalogRow {
                    schedule_json: r.try_get("schedule_json")?,
                    product_id: r.try_get("product_id")?,
                    barcode: r.try_get("barcode")?,
                    category: r.try_get("category")?,
                    kind: r.try_get("kind")?,
                    station: r.try_get("station")?,
                    recipe_json: r.try_get("recipe_json")?,
                    modifiers_json: r.try_get("modifiers_json")?,
                    tax_inclusive: r.try_get("tax_inclusive")?,
                    version: r.try_get("version")?,
                    image_id: r.try_get("image_id")?,
                    register_ids: r.try_get("register_ids")?,
                })
            })
            .collect::<Result<_, _>>()?;
        let tab = query.tab.unwrap_or(PosWorkspaceTab::Sale);
        if matches!(tab, PosWorkspaceTab::Sale) {
            source.tables=sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT t.id,t.register_id,t.name,t.seats FROM pos_tables t JOIN pos_registers r ON r.id=t.register_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2) ORDER BY r.name,t.name,t.id LIMIT 1001) row")
                .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
        }
        if matches!(tab, PosWorkspaceTab::Sale | PosWorkspaceTab::History) {
            source.sales=sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT s.id,s.company_id,s.branch_id,s.register_id,s.shift_id,s.number,s.currency,s.business_date,s.party_id,s.table_id,s.guests,s.service_mode,s.state,s.subtotal_minor,s.tax_minor,s.discount_minor,s.total_minor,s.created_by,s.created_at,s.updated_at,s.version,s.discount_approved_by,s.discount_requested_by,s.discount_reason,r.name register_name FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) AND ($3='' OR s.number ILIKE $4) AND ($5=false OR s.state IN('open','held','payment_pending')) ORDER BY s.created_at DESC,s.id LIMIT $6) row")
                .bind(company).bind(branch).bind(&query.search).bind(format!("%{}%",query.search)).bind(tab==PosWorkspaceTab::Sale).bind(query.limit as i64)
                .fetch_all(&mut *self.connection).await?;
        }
        if let Some(sale) = &query.sale_id {
            source.sale=sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT id,company_id,branch_id,register_id,shift_id,number,currency,business_date,party_id,table_id,guests,service_mode,state,subtotal_minor,tax_minor,discount_minor,total_minor,invoice_id,created_by,created_at,updated_at,version,discount_approved_by,discount_requested_by,discount_reason,issuer_json,accounts_json FROM pos_sales WHERE id=$3 AND company_id=$1 AND ($2::text IS NULL OR branch_id=$2)) row")
                .bind(company).bind(branch).bind(sale).fetch_optional(&mut *self.connection).await?;
            if let Some(row) = source.sale.as_mut() {
                use crate::application::commands::PosCommandRepository;
                if let Some(charge) =
                    crate::adapters::commands::PgPosCommandRepository::new(self.connection)
                        .sale_charge(sale)
                        .await?
                {
                    row.as_object_mut().ok_or_else(crate::domain::read::source_invalid)?.insert("service_charge_json".into(),Value::String(serde_json::json!({"label":charge.label,"guestCount":charge.guest_count,"baseMinor":charge.amounts.base_minor,"subtotalMinor":charge.amounts.subtotal_minor,"taxMinor":charge.amounts.tax_minor,"totalMinor":charge.amounts.total_minor,"policy":charge.policy.public_value()?}).to_string()));
                }
            }
            source.lines=sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT l.id,l.sale_id,l.fulfillment_id,l.product_id,l.name,l.quantity_milli,l.price_minor,l.tax_bps,l.tax_inclusive,l.discount_minor,l.bill_discount_minor,l.subtotal_minor,l.tax_minor,l.modifiers_json,l.note,l.returned_milli,l.refunded_minor,l.refunded_tax_minor,f.state fulfillment_state,f.version fulfillment_version,f.kind FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id JOIN pos_sales s ON s.id=l.sale_id WHERE s.id=$3 AND s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) ORDER BY l.id LIMIT 201) row")
                .bind(company).bind(branch).bind(sale).fetch_all(&mut *self.connection).await?;
            source.payments=sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT p.id,p.sale_id,p.company_id,p.method,p.amount_minor,p.tendered_minor,p.reference,p.state,p.livemode,p.checkout_url,p.qr_data,p.expires_at,p.payer_email,p.refunded_minor,p.created_by,p.created_at,p.updated_at,p.version,(p.provider_received_at IS NOT NULL) provider_payment_confirmed FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE s.id=$3 AND s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) ORDER BY p.created_at,p.id LIMIT 101) row")
                .bind(company).bind(branch).bind(sale).fetch_all(&mut *self.connection).await?;
            source.receipt=sqlx::query_scalar::<_,Value>("SELECT d.snapshot_json FROM pos_sale_documents d JOIN pos_sales s ON s.id=d.sale_id WHERE s.id=$3 AND s.company_id=$1 AND d.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2)")
                .bind(company).bind(branch).bind(sale).fetch_optional(&mut *self.connection).await?;
        }
        if matches!(tab, PosWorkspaceTab::History) || query.sale_id.is_some() {
            source.refunds=sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT f.id,f.sale_id,f.company_id,f.branch_id,f.payout_shift_id,f.kind,f.reason,f.lines_json,f.amount_minor,f.state,f.requested_by,f.approved_by,f.created_at,f.version,f.accounting_date,f.tax_minor,s.number sale_number,s.currency FROM pos_refunds f JOIN pos_sales s ON s.id=f.sale_id WHERE f.company_id=$1 AND ($2::text IS NULL OR f.branch_id=$2) AND ($3::text IS NULL OR f.sale_id=$3) ORDER BY f.created_at DESC,f.id LIMIT 100) row")
                .bind(company).bind(branch).bind(if tab==PosWorkspaceTab::History {None}else{query.sale_id.as_deref()}).fetch_all(&mut *self.connection).await?;
        }
        if tab == PosWorkspaceTab::Kitchen
            && (actor.permissions().get("pos.kitchen") == Some(&true)
                || actor.permissions().get("pos.sell") == Some(&true))
        {
            source.kitchen=sqlx::query_scalar::<_,Value>("SELECT to_jsonb(row) FROM(SELECT f.id,f.company_id,f.branch_id,f.warehouse_id,f.product_id,f.quantity_milli,f.kind,f.station,f.note,f.state,f.currency,f.business_date,f.reserved,f.version,f.created_at,(SELECT l.name FROM pos_lines l WHERE l.fulfillment_id=f.id ORDER BY l.id LIMIT 1) product_name,(SELECT l.modifiers_json FROM pos_lines l WHERE l.fulfillment_id=f.id ORDER BY l.id LIMIT 1) modifiers_json,(SELECT string_agg(DISTINCT s.number,', ') FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id WHERE l.fulfillment_id=f.id) sale_numbers FROM pos_fulfillments f WHERE f.company_id=$1 AND ($2::text IS NULL OR f.branch_id=$2) AND f.kind='recipe' AND f.state NOT IN('delivered','cancelled') ORDER BY f.created_at,f.id LIMIT 1001) row")
                .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
        }
        source.available_tender_methods = vec!["cash".into(), "transfer".into()];
        if allow_provider {
            source.available_tender_methods.push("edc".into());
        }
        if allow_provider {
            let connection:Option<(Option<String>,bool,String,String)>=sqlx::query_as("SELECT c.account_id,c.livemode,c.native_profile_json,s.currency FROM pos_connections c JOIN pos_settings s ON s.company_id=c.company_id WHERE c.company_id=$1 AND c.state='ready' AND c.native_profile_json IS NOT NULL AND c.native_profile_verified_at IS NOT NULL")
                .bind(company).fetch_optional(&mut *self.connection).await?;
            if let Some((account, live, bytes, company_currency)) = connection {
                let profile: crate::domain::stripe::StripeAccountProfile =
                    serde_json::from_str(&bytes)
                        .map_err(|_| crate::domain::stripe::provider_mismatch())?;
                let currency = source
                    .sale
                    .as_ref()
                    .and_then(|sale| sale.get("currency"))
                    .and_then(Value::as_str)
                    .unwrap_or(&company_currency);
                // The mounted native provider is sandbox. Offer only tenders
                // the verified profile supports for this currency; PromptPay
                // additionally requires TH/THB/active capability (domain).
                if !live
                    && account.as_deref() == Some(profile.account_id.as_str())
                    && profile.require_tender(currency, "stripe_card").is_ok()
                {
                    source.available_tender_methods.push("stripe_card".into());
                }
                if !live
                    && account.as_deref() == Some(profile.account_id.as_str())
                    && profile.require_tender(currency, "stripe_promptpay").is_ok()
                {
                    source.available_tender_methods.push("stripe_promptpay".into());
                }
                let _ = allow_live_provider;
            }
        }
        Ok(source)
    }

    async fn register_hotel_facts(
        &mut self,
        actor: &PosReadActor,
        facts: &[PosRegisterHotelFact],
    ) -> Result<Vec<serde_json::Value>, Error> {
        let rows = sqlx::query(
            "SELECT r.id,r.company_id,r.branch_id,r.property_id FROM pos_registers r \
             WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2) AND r.active=true \
             ORDER BY r.id LIMIT 1001",
        )
        .bind(actor.company_id().as_str())
        .bind(actor.branch_id().map(|b| b.as_str()))
        .fetch_all(&mut *self.connection)
        .await?;
        let registers = rows
            .iter()
            .map(|row| {
                Ok::<_, Error>((
                    row.try_get::<String, _>("id")?,
                    row.try_get::<String, _>("company_id")?,
                    row.try_get::<String, _>("branch_id")?,
                    row.try_get::<Option<String>, _>("property_id")?,
                ))
            })
            .collect::<Result<Vec<_>, _>>()?;
        merge_register_hotels(&registers, facts)
    }
}

impl PgPosWorkspaceRead<'_> {
    /// Execute only POS-owned facts for the selected backoffice tab. Foreign
    /// owner facts arrive separately from same-transaction public ports.
    pub async fn backoffice_owned(
        &mut self,
        actor: &PosReadActor,
        tab: crate::domain::read::PosWorkspaceTab,
        room_charge_sales: &[String],
    ) -> Result<crate::domain::read::PosBackofficeOwnedSource, Error> {
        self.backoffice_owned_at(actor, tab, room_charge_sales, None)
            .await
    }
    pub async fn backoffice_owned_at(
        &mut self,
        actor: &PosReadActor,
        tab: crate::domain::read::PosWorkspaceTab,
        room_charge_sales: &[String],
        now: Option<TimestampMillis>,
    ) -> Result<crate::domain::read::PosBackofficeOwnedSource, Error> {
        use crate::domain::read::{PosBackofficeOwnedSource, PosWorkspaceTab};
        use serde_json::Value;
        serializable(self.connection).await?;
        let company = actor.company_id().as_str();
        let branch = actor.branch_id().map(|b| b.as_str());
        let settings=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps,catalogue_schedules_json,service_policy_json,accounting_prepared_by,accounting_approved_by,version FROM pos_settings WHERE company_id=$1) r")
            .bind(company).fetch_optional(&mut *self.connection).await?;
        let registers=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,company_id,branch_id,warehouse_id,name,mode,active,version,property_id FROM pos_registers WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$2) ORDER BY name,id LIMIT 201) r")
            .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
        if registers.len() > MAX_REGISTERS {
            return Err(crate::domain::read::limit_exceeded().into());
        }
        let mut s = PosBackofficeOwnedSource { settings, registers, ..Default::default() };
        if tab == PosWorkspaceTab::Settings {
            s.catalogue=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('product_id',c.product_id,'barcode',c.barcode,'category',c.category,'kind',c.kind,'station',c.station,'recipe_json',c.recipe_json,'modifiers_json',c.modifiers_json,'tax_inclusive',c.tax_inclusive,'version',c.version,'enabled',c.enabled,'image_id',c.image_id,'schedule_json',c.schedule_json,'register_ids_json',COALESCE((SELECT jsonb_agg(rc.register_id ORDER BY rc.register_id) FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=c.product_id AND rc.enabled=true AND r.active=true AND r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2)),'[]'::jsonb)::text) FROM pos_catalog c WHERE c.company_id=$1 ORDER BY c.product_id LIMIT 1001")
                .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
            s.tables=sqlx::query_scalar("SELECT to_jsonb(t) FROM pos_tables t JOIN pos_registers r ON r.id=t.register_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$2) ORDER BY t.name,t.id LIMIT 1001")
                .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
            if branch.is_none()
                && (actor.permissions().get("pos.payments.configure") == Some(&true)
                    || actor.permissions().get("finance.approve") == Some(&true))
            {
                s.connection=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,requirements_json,state,version,native_profile_json,(SELECT evidence_json->>'onboardingUrl' FROM pos_stripe_provider_results pr WHERE pr.company_id=c.company_id AND pr.account_id=c.account_id AND pr.livemode=c.livemode AND pr.kind='connection' AND (pr.evidence_json->>'expiresAt')::bigint>COALESCE($2::bigint,(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY pr.verified_at DESC,pr.job_id DESC LIMIT 1) onboarding_url FROM pos_connections c WHERE company_id=$1) r")
                    .bind(company).bind(now.map(|n|n.get())).fetch_optional(&mut *self.connection).await?;
            }
        }
        if branch.is_none()
            && (actor.permissions().get("pos.payments.configure") == Some(&true)
                || actor.permissions().get("pos.approve") == Some(&true)
                || actor.permissions().get("finance.approve") == Some(&true))
        {
            s.jobs=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,kind,record_id,state,last_error,created_at,(SELECT r.version FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id WHERE rp.id=pos_jobs.record_id AND r.company_id=pos_jobs.company_id AND pos_jobs.kind='refund') refund_version FROM pos_jobs WHERE company_id=$1 AND (state='exception' OR kind IN ('connect','connect_refresh','stripe_native_connect','stripe_native_refresh')) ORDER BY created_at DESC,id LIMIT 50) r")
                .bind(company).fetch_all(&mut *self.connection).await?;
        }
        if tab == PosWorkspaceTab::Reports {
            s.reports=sqlx::query_scalar("WITH allocated AS (SELECT l.*,f.state fulfillment_state,ROUND(f.cost_minor::numeric*SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)/f.quantity_milli)-ROUND(f.cost_minor::numeric*(SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)-l.quantity_milli)/f.quantity_milli) cost_share FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE f.company_id=$1), totals AS (SELECT sale_id,SUM(refunded_minor) refunds_minor,SUM(refunded_tax_minor) refunded_tax_minor,SUM(CASE WHEN fulfillment_state='delivered' THEN cost_share ELSE 0 END-returned_cost_minor) cost_minor FROM allocated GROUP BY sale_id) SELECT to_jsonb(r) FROM (SELECT s.business_date,s.branch_id,s.register_id,s.shift_id,s.currency,COUNT(*) bills,SUM(s.subtotal_minor) subtotal_minor,SUM(s.tax_minor) tax_minor,SUM(s.discount_minor) discount_minor,SUM(s.total_minor) total_minor,SUM(t.refunds_minor+COALESCE(charges.total_minor,0)) refunds_minor,SUM(t.cost_minor) cost_minor,SUM(s.subtotal_minor-t.refunds_minor+t.refunded_tax_minor-t.cost_minor-COALESCE(charges.subtotal_minor,0)) gross_profit_minor FROM pos_sales s JOIN totals t ON t.sale_id=s.id LEFT JOIN LATERAL (SELECT SUM(c.subtotal_minor+c.tax_minor)::bigint total_minor,SUM(c.subtotal_minor)::bigint subtotal_minor FROM pos_refund_charges c JOIN pos_refunds r ON r.id=c.refund_id AND r.sale_id=c.sale_id AND r.company_id=c.company_id WHERE c.sale_id=s.id AND c.company_id=s.company_id AND r.state IN ('approved','processing','completed','exception')) charges ON true WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) AND s.state='completed' AND NOT(('pos:'||s.id||':'||s.id)=ANY($3::text[])) GROUP BY s.business_date,s.branch_id,s.register_id,s.shift_id,s.currency ORDER BY s.business_date DESC,s.branch_id,s.register_id,s.shift_id,s.currency LIMIT 90) r")
                .bind(company).bind(branch).bind(room_charge_sales).fetch_all(&mut *self.connection).await?;
            s.payment_mix=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT s.business_date,s.register_id,s.shift_id,s.currency,p.method,SUM(p.amount_minor) received_minor,SUM(COALESCE((SELECT SUM(rp.amount_minor) FROM pos_refund_payments rp WHERE rp.payment_id=p.id AND rp.state='succeeded'),0)) refunded_minor FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.company_id=$1 AND s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) AND p.state='succeeded' GROUP BY s.business_date,s.register_id,s.shift_id,s.currency,p.method ORDER BY s.business_date DESC,s.register_id,s.shift_id,s.currency,p.method LIMIT 300) r")
                .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
            s.day_closes=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,company_id,branch_id,business_date,currency,state,prepared_by,confirmed_by,version,snapshot_json::text FROM pos_day_closes WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$2) ORDER BY business_date DESC,id LIMIT 90) r")
                .bind(company).bind(branch).fetch_all(&mut *self.connection).await?;
            if branch.is_none() {
                s.settlement_connection=sqlx::query_scalar("SELECT jsonb_build_object('account_id',account_id,'livemode',livemode,'version',version) FROM pos_connections WHERE company_id=$1 AND state='ready'")
                    .bind(company).fetch_optional(&mut *self.connection).await?;
                s.settlements=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,company_id,account_id,livemode,kind,provider_id,amount_minor,fee_minor,currency,state,journal_id,bank_transaction_id,created_at,version FROM pos_settlements WHERE company_id=$1 ORDER BY created_at DESC,id LIMIT 100) r")
                    .bind(company).fetch_all(&mut *self.connection).await?;
            }
        }
        Ok(s)
    }
}

impl PgPosWorkspaceRead<'_> {
    pub async fn day_report_accounts(
        &mut self,
        company: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, Error> {
        serializable(self.connection).await?;
        let raw: Option<String> =
            sqlx::query_scalar("SELECT accounts_json FROM pos_settings WHERE company_id=$1")
                .bind(company)
                .fetch_optional(&mut *self.connection)
                .await?;
        let Some(raw) = raw else {
            return Err(BusinessError::invalid(
                "POS_SETUP_REQUIRED",
                "Configure Company POS settings.",
            )
            .into());
        };
        let value: serde_json::Value =
            serde_json::from_str(&raw).map_err(|_| crate::domain::read::source_invalid())?;
        let map = value
            .as_object()
            .ok_or_else(crate::domain::read::source_invalid)?;
        let mut result = std::collections::BTreeMap::new();
        for key in ["cogs", "waste", "stripe"] {
            if let Some(value) = map.get(key) {
                let value = value
                    .as_str()
                    .filter(|s| !s.is_empty() && s.chars().count() <= 200)
                    .ok_or_else(crate::domain::read::source_invalid)?;
                result.insert(key.into(), value.into());
            }
        }
        Ok(result)
    }
}

impl PgPosWorkspaceRead<'_> {
    pub async fn movement_sale(
        &mut self,
        actor: &PosReadActor,
        movement: &str,
    ) -> Result<Option<String>, Error> {
        serializable(self.connection).await?;
        Ok(sqlx::query_scalar("SELECT l.sale_id FROM pos_stock_moves m JOIN pos_lines l ON l.fulfillment_id=m.fulfillment_id JOIN pos_sales s ON s.id=l.sale_id WHERE m.id=$1 AND m.company_id=$2 AND s.company_id=$2 AND ($3::text IS NULL OR s.branch_id=$3) ORDER BY s.created_at,s.id LIMIT 1").bind(movement).bind(actor.company_id().as_str()).bind(actor.branch_id().map(|b|b.as_str())).fetch_optional(&mut *self.connection).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor(reverse: bool) -> PosSalesCursor {
        PosSalesCursor {
            key: "1700000200000".into(),
            id: "sale".into(),
            reverse,
        }
    }

    #[test]
    fn sales_page_sql_matches_retained_wrapper_templates() {
        let fragment = "WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$2) AND ($3='' OR s.number ILIKE $4)";
        let first = sales_page_sql(None);
        assert!(first.starts_with("WITH list AS (SELECT s.id,"), "{first}");
        assert!(first.contains(fragment), "{first}");
        assert!(first.contains("s.created_at::text page_key"), "{first}");
        assert!(
            first.ends_with("SELECT * FROM list ORDER BY page_key DESC,id DESC LIMIT $5"),
            "{first}"
        );
        let forward = sales_page_sql(Some(&cursor(false)));
        assert!(
            forward.ends_with(
                "SELECT * FROM list WHERE (page_key,id) < ($5,$6) ORDER BY page_key DESC,id DESC LIMIT $7"
            ),
            "{forward}"
        );
        let backward = sales_page_sql(Some(&cursor(true)));
        assert!(
            backward.ends_with(
                "SELECT * FROM list WHERE (page_key,id) > ($5,$6) ORDER BY page_key ASC,id ASC LIMIT $7"
            ),
            "{backward}"
        );
        for sql in [&first, &forward, &backward] {
            assert!(!sql.contains(';'), "{sql}");
        }
    }

    fn hotel_fact(property_id: &str, approved: bool) -> PosRegisterHotelFact {
        PosRegisterHotelFact {
            property_id: property_id.into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            hotel_name: Some("Grand".into()),
            hotel_state: Some("open".into()),
            business_date: Some("2026-12-21".into()),
            finance_approved: approved,
        }
    }

    fn hotel_registers() -> Vec<(String, String, String, Option<String>)> {
        vec![
            (
                "reg".to_string(),
                "company".to_string(),
                "branch".to_string(),
                Some("prop".to_string()),
            ),
            (
                "plain".to_string(),
                "company".to_string(),
                "branch".to_string(),
                None,
            ),
        ]
    }

    #[test]
    fn register_hotel_merge_matches_scoped_fact() {
        let rows = match merge_register_hotels(&hotel_registers(), &[hotel_fact("prop", true)]) {
            Ok(rows) => rows,
            Err(_) => panic!("merge failed"),
        };
        assert_eq!(rows[0]["hotel_name"], "Grand");
        assert_eq!(rows[0]["hotel_state"], "open");
        assert_eq!(rows[0]["finance_approved"], true);
        assert!(rows[1]["hotel_name"].is_null());
        assert_eq!(rows[1]["finance_approved"], false);
    }

    #[test]
    fn register_hotel_merge_unmatched_defaults_finance_approved_false() {
        let rows = match merge_register_hotels(&hotel_registers(), &[]) {
            Ok(rows) => rows,
            Err(_) => panic!("merge failed"),
        };
        assert!(rows[0]["hotel_name"].is_null());
        assert!(rows[0]["hotel_state"].is_null());
        assert!(rows[0]["business_date"].is_null());
        assert_eq!(rows[0]["finance_approved"], false);
        assert!(rows[1]["hotel_name"].is_null());
        assert_eq!(rows[1]["finance_approved"], false);
        let rows = match merge_register_hotels(&hotel_registers(), &[hotel_fact("prop", false)]) {
            Ok(rows) => rows,
            Err(_) => panic!("merge failed"),
        };
        assert_eq!(rows[0]["hotel_name"], "Grand");
        assert_eq!(rows[0]["finance_approved"], false);
        assert!(rows[1]["hotel_name"].is_null());
        assert_eq!(rows[1]["finance_approved"], false);
    }

    #[test]
    fn register_hotel_merge_rejects_foreign_or_duplicate_fact() {
        let mut foreign = hotel_fact("prop", false);
        foreign.company_id = "other".into();
        assert!(merge_register_hotels(&hotel_registers(), &[foreign]).is_err());
        assert!(
            merge_register_hotels(
                &hotel_registers(),
                &[hotel_fact("prop", false), hotel_fact("prop", false)],
            )
            .is_err()
        );
    }

    #[test]
    fn sale_scope_rejects_blank_company_branch_or_sale() {
        for (company, branch, sale) in [
            ("", "b1", "sale-1"),
            ("c1", "", "sale-1"),
            ("c1", "b1", ""),
            ("c1", " ", "sale-1"),
            ("c1", "b1", "  "),
        ] {
            assert_eq!(
                require_sale_scope(company, branch, sale).unwrap_err().code,
                "POS_SETTLED_SALE_INCOMPLETE",
                "{company}/{branch}/{sale}"
            );
        }
        assert!(require_sale_scope("c1", "b1", "sale-1").is_ok());
    }

    #[test]
    fn sale_lock_sql_is_exactly_scoped_for_update() {
        assert!(SALE_FOR_UPDATE_SQL
            .contains("FROM pos_sales WHERE id=$1 AND company_id=$2 AND branch_id=$3 FOR UPDATE"));
        assert!(!SALE_FOR_UPDATE_SQL.contains(';'));
    }
}
