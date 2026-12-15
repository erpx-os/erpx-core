//! PostgreSQL adapter for the native Commerce quotation/sales-order slice.
//!
//! SQL is Commerce-owned (`commerce_orders`, `commerce_order_lines`,
//! `commerce_products`, `commerce_fulfillments`) plus the shared
//! `command_receipts`, `audit_events` and `outbox_events` records written by
//! the retained workflow command boundary. Current IAM authority is read
//! through the existing assignments/IAM functions used by the retained owner.
//! No Inventory, Finance, Quality, Sales or Files row is mutated. The caller's
//! serializable Holding transaction is required and no commit is performed
//! here.
use crate::application::fulfillment::CommerceFulfillmentRepository;
use crate::application::order::{
    AuditEntry, CommerceOrderCommandRepository, CommerceOrderFuture, CommerceOrderReadRepository,
    CommerceOrderSaveRepository, OutboxEntry, ReceiptEntry,
};
use crate::domain::fulfillment::{
    ServiceCompletionLinePlan, ServiceCompletionPlan, ServiceLineFact,
};
use crate::domain::order::{
    CommerceOrderActor, ConvertedReadback, OrderCommandReceipt, OrderKind, SalesOrderLineRow,
    SalesOrderRow, SaveHandoffPreparation, SaveOrderCommand, SaveOrderLinePlan, SaveOrderPlan,
    SaveOrderPriceItem, SaveOrderPriceList, SaveOrderProduct, SaveOrderWarehouse,
    SaveRequestFact, TransitionPlan, parse_decimal_units,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const AUTHORITY: &str = "SELECT EXISTS(SELECT 1 FROM assignments a \
 WHERE a.id=$1 AND a.user_id=$2 AND a.company_id=$3 AND a.revoked_at IS NULL \
 AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4) \
 AND (($5::boolean AND iam_role_allows(a.role,a.company_id,'commerce.sales')) \
   OR (NOT $5::boolean AND iam_role_allows(a.role,a.company_id,'commerce.read'))) \
 AND (NOT $6::boolean OR iam_role_allows(a.role,a.company_id,'commerce.approve')) \
 AND ($7::text IS NULL OR a.role=$7::text) \
 AND (a.scope_kind='holding' \
   OR (a.scope_kind='branch' AND a.scope_node_id=$8::text) \
   OR (a.scope_kind='department' AND a.scope_node_id=$9::text)))";

/// Kind-exact variant: $5 is the actual write permission for the order kind
/// (`commerce.sales` or `commerce.purchase`), never an input label.
const AUTHORITY_FOR_PERMISSION: &str = "SELECT EXISTS(SELECT 1 FROM assignments a \
 WHERE a.id=$1 AND a.user_id=$2 AND a.company_id=$3 AND a.revoked_at IS NULL \
 AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4) \
 AND iam_role_allows(a.role,a.company_id,$5::text) \
 AND (NOT $6::boolean OR iam_role_allows(a.role,a.company_id,'commerce.approve')) \
 AND ($7::text IS NULL OR a.role=$7::text) \
 AND (a.scope_kind='holding' \
   OR (a.scope_kind='branch' AND a.scope_node_id=$8::text) \
   OR (a.scope_kind='department' AND a.scope_node_id=$9::text)))";

fn scope(actor: &CommerceOrderActor) -> (Option<&str>, Option<&str>) {
    (
        actor.branch_id.as_ref().map(|value| value.as_str()),
        actor.department_id.as_ref().map(|value| value.as_str()),
    )
}

fn map_order(row: &sqlx::postgres::PgRow) -> Result<SalesOrderRow, sqlx::Error> {
    Ok(SalesOrderRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        kind: row.try_get("kind")?,
        number: row.try_get("number")?,
        party_id: row.try_get("party_id")?,
        warehouse_id: row.try_get("warehouse_id")?,
        currency: row.try_get("currency")?,
        order_date: row.try_get("order_date")?,
        due_date: row.try_get("due_date")?,
        note: row.try_get("note")?,
        state: row.try_get("state")?,
        subtotal_minor: row.try_get("subtotal_minor")?,
        tax_minor: row.try_get("tax_minor")?,
        source_id: row.try_get("source_id")?,
        version: row.try_get("version")?,
        created_by: row.try_get("created_by")?,
        approved_by: row.try_get("approved_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        price_list_id: row.try_get("price_list_id")?,
        price_list_version: row.try_get("price_list_version")?,
        discount_reason: row.try_get("discount_reason")?,
        discount_approval_required: row.try_get("discount_approval_required")?,
        discount_approved_by: row.try_get("discount_approved_by")?,
        discount_approved_at: row.try_get("discount_approved_at")?,
    })
}

fn map_line(row: &sqlx::postgres::PgRow) -> Result<SalesOrderLineRow, sqlx::Error> {
    Ok(SalesOrderLineRow {
        id: row.try_get("id")?,
        order_id: row.try_get("order_id")?,
        product_id: row.try_get("product_id")?,
        description: row.try_get("description")?,
        quantity_milli: row.try_get("quantity_milli")?,
        fulfilled_milli: row.try_get("fulfilled_milli")?,
        price_minor: row.try_get("price_minor")?,
        tax_bps: row.try_get("tax_bps")?,
        subtotal_minor: row.try_get("subtotal_minor")?,
        tax_minor: row.try_get("tax_minor")?,
        ordinal: row.try_get("ordinal")?,
        list_price_minor: row.try_get("list_price_minor")?,
        discount_bps: row.try_get("discount_bps")?,
        item_type: row.try_get("item_type")?,
        sku: row.try_get::<Option<String>, _>("sku")?.unwrap_or_default(),
        unit: row
            .try_get::<Option<String>, _>("unit")?
            .unwrap_or_default(),
        tracking_mode: row
            .try_get::<Option<String>, _>("tracking_mode")?
            .unwrap_or_default(),
    })
}

pub struct PgCommerceOrders<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgCommerceOrders<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// Shared caller-owned transaction for composition-level owner handoffs.
    /// The connection remains serializable and no commit happens here.
    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("COMMERCE_ORDER_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("COMMERCE_ORDER_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    pub async fn pending_quotation_count(
        &mut self,
        actor: &CommerceOrderActor,
        now: TimestampMillis,
    ) -> Result<i64, Error> {
        actor.require_read(now)?;
        actor.require_write(now)?;
        actor.require_approve()?;
        if !self.authority(actor, true, true, now).await? {
            return Err(crate::domain::order::approval_required().into());
        }
        let (branch, department) = scope(actor);
        Ok(sqlx::query_scalar(
            "SELECT count(*) FROM commerce_orders o
             WHERE o.company_id=$1 AND o.kind='quote' AND o.state='submitted'
             AND ($2::text IS NULL OR o.branch_id=$2)
             AND ($3::text IS NULL OR o.department_id=$3)
             AND EXISTS (SELECT 1 FROM finance_parties p WHERE p.id=o.party_id AND p.company_id=o.company_id)",
        )
        .bind(actor.company_id.as_str())
        .bind(branch)
        .bind(department)
        .fetch_one(&mut *self.connection)
        .await?)
    }

    async fn select_order(
        &mut self,
        actor: &CommerceOrderActor,
        id: &str,
        lock: bool,
    ) -> Result<Option<SalesOrderRow>, Error> {
        self.ready().await?;
        let (branch, department) = scope(actor);
        let sql = if lock {
            "SELECT id,company_id,branch_id,department_id,kind,number,party_id,\
             warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,\
             source_id,version,created_by,approved_by,created_at,updated_at,price_list_id,\
             price_list_version,discount_reason,discount_approval_required,\
             discount_approved_by,discount_approved_at FROM commerce_orders \
             WHERE id=$1 AND company_id=$2 AND kind IN ('quote','sales','purchase') \
             AND ($3::text IS NULL OR branch_id=$3) \
             AND ($4::text IS NULL OR department_id=$4) FOR UPDATE"
        } else {
            "SELECT id,company_id,branch_id,department_id,kind,number,party_id,\
             warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,\
             source_id,version,created_by,approved_by,created_at,updated_at,price_list_id,\
             price_list_version,discount_reason,discount_approval_required,\
             discount_approved_by,discount_approved_at FROM commerce_orders \
             WHERE id=$1 AND company_id=$2 AND kind IN ('quote','sales','purchase') \
             AND ($3::text IS NULL OR branch_id=$3) \
             AND ($4::text IS NULL OR department_id=$4)"
        };
        let row = sqlx::query(sql)
            .bind(id)
            .bind(actor.company_id.as_str())
            .bind(branch)
            .bind(department)
            .fetch_optional(&mut *self.connection)
            .await?;
        row.as_ref().map(map_order).transpose().map_err(Into::into)
    }

    async fn select_lines(
        &mut self,
        company: &CompanyId,
        order_id: &str,
    ) -> Result<Vec<SalesOrderLineRow>, Error> {
        self.ready().await?;
        let rows = sqlx::query(
            "SELECT l.id,l.order_id,l.product_id,l.description,l.quantity_milli,\
             l.fulfilled_milli,l.price_minor,l.tax_bps,l.subtotal_minor,l.tax_minor,\
             l.ordinal,l.list_price_minor,l.discount_bps,l.item_type,p.sku,p.unit,\
             p.tracking_mode FROM commerce_order_lines l \
             JOIN commerce_orders o ON o.id=l.order_id AND o.company_id=$2 \
             LEFT JOIN commerce_products p ON p.id=l.product_id AND p.company_id=$2 \
             WHERE l.order_id=$1 ORDER BY l.ordinal,l.id",
        )
        .bind(order_id)
        .bind(company.as_str())
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(map_line)
            .collect::<Result<_, _>>()
            .map_err(Into::into)
    }

    async fn authority(
        &mut self,
        actor: &CommerceOrderActor,
        write: bool,
        approve: bool,
        now: TimestampMillis,
    ) -> Result<bool, Error> {
        self.ready().await?;
        let (branch, department) = scope(actor);
        Ok(sqlx::query_scalar(AUTHORITY)
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.company_id.as_str())
            .bind(now.get())
            .bind(write)
            .bind(approve)
            .bind(actor.role.as_deref())
            .bind(branch)
            .bind(department)
            .fetch_one(&mut *self.connection)
            .await?)
    }

    async fn authority_for_permission(
        &mut self,
        actor: &CommerceOrderActor,
        permission: &str,
        approve: bool,
        now: TimestampMillis,
    ) -> Result<bool, Error> {
        self.ready().await?;
        let (branch, department) = scope(actor);
        Ok(sqlx::query_scalar(AUTHORITY_FOR_PERMISSION)
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.company_id.as_str())
            .bind(now.get())
            .bind(permission)
            .bind(approve)
            .bind(actor.role.as_deref())
            .bind(branch)
            .bind(department)
            .fetch_one(&mut *self.connection)
            .await?)
    }
}

impl CommerceOrderReadRepository for PgCommerceOrders<'_> {
    type Error = Error;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        write: bool,
        approve: bool,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move { PgCommerceOrders::authority(self, actor, write, approve, now).await })
    }

    fn order<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SalesOrderRow>, Self::Error> {
        Box::pin(async move { PgCommerceOrders::select_order(self, actor, id, false).await })
    }

    fn lines<'a>(
        &'a mut self,
        company: &'a CompanyId,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, Vec<SalesOrderLineRow>, Self::Error> {
        Box::pin(async move { PgCommerceOrders::select_lines(self, company, order_id).await })
    }
}

impl CommerceOrderCommandRepository for PgCommerceOrders<'_> {
    type Error = Error;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        write: bool,
        approve: bool,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move { PgCommerceOrders::authority(self, actor, write, approve, now).await })
    }

    fn current_kind_authority<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        kind: OrderKind,
        approve: bool,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            PgCommerceOrders::authority_for_permission(
                self,
                actor,
                kind.write_permission(),
                approve,
                now,
            )
            .await
        })
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("commerce-order-command:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn digest<'a>(&'a mut self, value: &'a str) -> CommerceOrderFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> CommerceOrderFuture<'a, Option<OrderCommandReceipt>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json \
                 FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(OrderCommandReceipt {
                    request_hash: row.try_get("request_hash")?,
                    result_json: row.try_get("result_json")?,
                    operation: row.try_get("operation")?,
                    actor_id: row.try_get("actor_id")?,
                    record_id: row.try_get("record_id")?,
                    authority_json: row.try_get("authority_json")?,
                })
            })
            .transpose()
        })
    }

    fn lock_order<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SalesOrderRow>, Self::Error> {
        Box::pin(async move { PgCommerceOrders::select_order(self, actor, id, true).await })
    }

    fn count_fulfillments<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, i64, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT count(*) FROM commerce_fulfillments WHERE order_id=$1")
                    .bind(order_id)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn transition<'a>(
        &'a mut self,
        plan: &'a TransitionPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE commerce_orders SET state=$3,\
                 approved_by=COALESCE($4,approved_by),\
                 discount_approved_by=CASE WHEN $6 THEN NULL WHEN $5 THEN $7 \
                   ELSE discount_approved_by END,\
                 discount_approved_at=CASE WHEN $6 THEN NULL WHEN $5 THEN $8 \
                   ELSE discount_approved_at END,\
                 version=version+1,updated_at=$9 \
                 WHERE id=$1 AND company_id=$2 AND version=$10 AND state=$11 \
                 AND kind IN ('quote','sales','purchase') \
                 AND ($12::text IS NULL OR branch_id=$12) \
                 AND ($13::text IS NULL OR department_id=$13)",
            )
            .bind(&plan.order_id)
            .bind(&plan.company_id)
            .bind(&plan.next_state)
            .bind(plan.approved_by.as_deref())
            .bind(plan.set_discount_approval)
            .bind(plan.clear_discount_approval)
            .bind(&plan.actor_id)
            .bind(plan.now)
            .bind(plan.now)
            .bind(plan.expected_version)
            .bind(&plan.expected_state)
            .bind(plan.branch_id.as_deref())
            .bind(plan.department_id.as_deref())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn insert_converted_order<'a>(
        &'a mut self,
        plan: &'a TransitionPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let sales_id = plan
                .sales_id
                .as_deref()
                .ok_or_else(|| PersistenceError::new("COMMERCE_ORDER_CONVERSION_ID_REQUIRED"))?;
            let number = plan.sales_number.as_deref().ok_or_else(|| {
                PersistenceError::new("COMMERCE_ORDER_CONVERSION_NUMBER_REQUIRED")
            })?;
            let changed = sqlx::query(
                "INSERT INTO commerce_orders\
                 (id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,\
                 currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,\
                 price_list_id,price_list_version,discount_reason,discount_approval_required,\
                 discount_approved_by,discount_approved_at,created_by,created_at,updated_at) \
                 SELECT $1,company_id,branch_id,department_id,'sales',$2,party_id,warehouse_id,\
                 currency,order_date,due_date,note,'draft',subtotal_minor,tax_minor,id,\
                 price_list_id,price_list_version,discount_reason,discount_approval_required,\
                 discount_approved_by,discount_approved_at,$3,$4,$4 \
                 FROM commerce_orders WHERE id=$5 AND company_id=$6 AND version=$7 \
                 AND state='converted'",
            )
            .bind(sales_id)
            .bind(number)
            .bind(&plan.actor_id)
            .bind(plan.now)
            .bind(&plan.order_id)
            .bind(&plan.company_id)
            .bind(plan.expected_version + 1)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn copy_converted_lines<'a>(
        &'a mut self,
        quote_id: &'a str,
        sales_id: &'a str,
    ) -> CommerceOrderFuture<'a, u64, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "INSERT INTO commerce_order_lines\
                 (id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,\
                 tax_bps,subtotal_minor,tax_minor,ordinal,list_price_minor,discount_bps,item_type) \
                 SELECT $1||'-'||ordinal,$1,product_id,description,quantity_milli,0,price_minor,\
                 tax_bps,subtotal_minor,tax_minor,ordinal,list_price_minor,discount_bps,item_type \
                 FROM commerce_order_lines WHERE order_id=$2 ORDER BY ordinal",
            )
            .bind(sales_id)
            .bind(quote_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed)
        })
    }

    fn converted_readback<'a>(
        &'a mut self,
        sales_id: &'a str,
        company: &'a CompanyId,
    ) -> CommerceOrderFuture<'a, Option<ConvertedReadback>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,\
                 currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,\
                 version,created_by,approved_by,created_at,updated_at,price_list_id,\
                 price_list_version,discount_reason,discount_approval_required,\
                 discount_approved_by,discount_approved_at,\
                 (SELECT count(*) FROM commerce_order_lines l WHERE l.order_id=o.id) line_count,\
                 (SELECT COALESCE(sum(l.subtotal_minor),0)::bigint \
                   FROM commerce_order_lines l WHERE l.order_id=o.id) line_subtotal_minor,\
                 (SELECT COALESCE(sum(l.tax_minor),0)::bigint \
                   FROM commerce_order_lines l WHERE l.order_id=o.id) line_tax_minor \
                 FROM commerce_orders o WHERE o.id=$1 AND o.company_id=$2",
            )
            .bind(sales_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(ConvertedReadback {
                    order: map_order(&row)?,
                    line_count: row.try_get("line_count")?,
                    line_subtotal_minor: row.try_get("line_subtotal_minor")?,
                    line_tax_minor: row.try_get("line_tax_minor")?,
                })
            })
            .transpose()
        })
    }

    fn readback_order<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SalesOrderRow>, Self::Error> {
        Box::pin(async move { PgCommerceOrders::select_order(self, actor, id, false).await })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        entry: &'a ReceiptEntry<'a>,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let authority = entry.actor.authority_json();
            let changed = sqlx::query(
                "INSERT INTO command_receipts\
                 (command_id,operation,actor_id,request_hash,record_id,result_json,created_at,\
                 authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
                 ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(entry.key)
            .bind(entry.operation)
            .bind(entry.actor.user_id.as_str())
            .bind(entry.request_hash)
            .bind(entry.record_id)
            .bind(entry.result_json)
            .bind(now.get())
            .bind(authority)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn audit<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        entry: &'a AuditEntry<'a>,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO audit_events\
                 (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
                 record_version,purpose,created_at,authority_json) \
                 VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$4,$8,$9)",
            )
            .bind(entry.key)
            .bind(actor.user_id.as_str())
            .bind(actor.assignment_id.as_str())
            .bind(entry.operation)
            .bind(entry.record_type)
            .bind(entry.record_id)
            .bind(entry.version)
            .bind(now.get())
            .bind(entry.authority_json)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn outbox<'a>(
        &'a mut self,
        entry: &'a OutboxEntry<'a>,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let authority: Value =
                serde_json::from_str(entry.authority_json).unwrap_or(Value::Null);
            let company = authority.get("companyId").cloned().unwrap_or(Value::Null);
            let branch = authority.get("branchId").cloned().unwrap_or(Value::Null);
            let department = authority
                .get("departmentId")
                .cloned()
                .unwrap_or(Value::Null);
            let payload = json!({
                "authority": authority,
                "id": entry.record_id,
                "state": entry.state,
                "companyId": company,
                "branchId": branch,
                "departmentId": department,
                "version": entry.version,
                "salesId": entry.sales_id,
            })
            .to_string();
            sqlx::query(
                "INSERT INTO outbox_events\
                 (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
                 payload_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(entry.key)
            .bind(entry.operation)
            .bind(entry.record_type)
            .bind(entry.record_id)
            .bind(entry.version)
            .bind(payload)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
}

impl CommerceOrderSaveRepository for PgCommerceOrders<'_> {
    fn setup_currency<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> CommerceOrderFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT s.currency FROM commerce_settings s \
                 JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id \
                 AND c.status='active' WHERE s.company_id=$1",
            )
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?)
        })
    }

    fn next_quote_number<'a>(
        &'a mut self,
        company: &'a CompanyId,
        date: &'a str,
    ) -> CommerceOrderFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT erpx_sales_document_number($1,'QT',$2)")
                    .bind(company.as_str())
                    .bind(date)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn save_warehouse<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SaveOrderWarehouse>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,branch_id FROM commerce_warehouses \
                 WHERE id=$1 AND company_id=$2 AND status='active' \
                 AND ($3::text IS NULL OR branch_id=$3) FOR SHARE",
            )
            .bind(id)
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(SaveOrderWarehouse {
                    id: row.try_get("id")?,
                    branch_id: row.try_get("branch_id")?,
                })
            })
            .transpose()
        })
    }

    fn save_product<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SaveOrderProduct>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,name,item_type,version FROM commerce_products \
                 WHERE id=$1 AND company_id=$2 AND status='active' FOR SHARE",
            )
            .bind(id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(SaveOrderProduct {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    item_type: row.try_get("item_type")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }

    fn save_party_valid<'a>(
        &'a mut self,
        company: &'a CompanyId,
        party_id: &'a str,
        kind: crate::domain::order::OrderKind,
        currency: &'a str,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let party_kind = match kind {
                crate::domain::order::OrderKind::Purchase => "supplier",
                _ => "customer",
            };
            Ok(sqlx::query(
                "SELECT id FROM finance_parties WHERE id=$1 AND company_id=$2 \
                 AND kind=$3 AND status='active' AND currency=$4 \
                 AND person_id IS NULL FOR SHARE",
            )
            .bind(party_id)
            .bind(company.as_str())
            .bind(party_kind)
            .bind(currency)
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
        })
    }

    fn save_price_list<'a>(
        &'a mut self,
        company: &'a CompanyId,
        party_id: &'a str,
        date: &'a str,
        selected: Option<&'a str>,
    ) -> CommerceOrderFuture<'a, Option<SaveOrderPriceList>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = if let Some(id) = selected {
                sqlx::query(
                    "SELECT id,version,max_auto_discount_bps FROM sales_price_lists \
                     WHERE id=$1 AND company_id=$2 AND status='active' \
                     AND currency=(SELECT currency FROM commerce_settings WHERE company_id=$2) \
                     AND valid_from<=$3 AND valid_until>=$3 \
                     AND (customer_id IS NULL OR customer_id=$4) FOR SHARE",
                )
                .bind(id)
                .bind(company.as_str())
                .bind(date)
                .bind(party_id)
                .fetch_optional(&mut *self.connection)
                .await?
            } else {
                sqlx::query(
                    "SELECT id,version,max_auto_discount_bps FROM sales_price_lists \
                     WHERE company_id=$1 AND status='active' \
                     AND currency=(SELECT currency FROM commerce_settings WHERE company_id=$1) \
                     AND valid_from<=$2 AND valid_until>=$2 \
                     AND (customer_id=$3 OR customer_id IS NULL) \
                     ORDER BY CASE WHEN customer_id=$3 THEN 0 ELSE 1 END,\
                     valid_from DESC,activated_at DESC LIMIT 1 FOR SHARE",
                )
                .bind(company.as_str())
                .bind(date)
                .bind(party_id)
                .fetch_optional(&mut *self.connection)
                .await?
            };
            let Some(row) = row else {
                return Ok(None);
            };
            let id: String = row.try_get("id")?;
            let version: i64 = row.try_get("version")?;
            let max_auto_discount_bps: i64 = row.try_get("max_auto_discount_bps")?;
            let items = sqlx::query(
                "SELECT product_id,price_minor,tax_bps FROM sales_price_list_items \
                 WHERE price_list_id=$1 ORDER BY ordinal,id",
            )
            .bind(&id)
            .fetch_all(&mut *self.connection)
            .await?;
            let items = items
                .iter()
                .map(|item| {
                    Ok::<_, Error>(SaveOrderPriceItem {
                        product_id: item.try_get("product_id")?,
                        price_minor: item.try_get("price_minor")?,
                        tax_bps: item.try_get("tax_bps")?,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Some(SaveOrderPriceList {
                id,
                version,
                max_auto_discount_bps,
                items,
            }))
        })
    }

    fn insert_order<'a>(
        &'a mut self,
        plan: &'a SaveOrderPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "INSERT INTO commerce_orders\
                 (id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,\
                 currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,\
                 version,created_by,approved_by,created_at,updated_at,price_list_id,\
                 price_list_version,discount_reason,discount_approval_required,\
                 discount_approved_by,discount_approved_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,'draft',$13,$14,NULL,1,$15,\
                 NULL,$16,$16,$17,$18,$19,$20,NULL,NULL)",
            )
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(&plan.branch_id)
            .bind(&plan.department_id)
            .bind(&plan.kind)
            .bind(&plan.number)
            .bind(&plan.party_id)
            .bind(&plan.warehouse_id)
            .bind(&plan.currency)
            .bind(&plan.order_date)
            .bind(&plan.due_date)
            .bind(&plan.note)
            .bind(plan.subtotal_minor)
            .bind(plan.tax_minor)
            .bind(&plan.created_by)
            .bind(plan.updated_at)
            .bind(&plan.price_list_id)
            .bind(plan.price_list_version)
            .bind(&plan.discount_reason)
            .bind(plan.discount_approval_required)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn update_order<'a>(
        &'a mut self,
        plan: &'a SaveOrderPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            if plan.version < 2 {
                return Err(PersistenceError::new("COMMERCE_ORDER_SAVE_VERSION_INVALID").into());
            }
            let changed = sqlx::query(
                "UPDATE commerce_orders SET party_id=$3,warehouse_id=$4,branch_id=$5,\
                 order_date=$6,due_date=$7,note=$8,subtotal_minor=$9,tax_minor=$10,\
                 price_list_id=$11,price_list_version=$12,discount_reason=$13,\
                 discount_approval_required=$14,discount_approved_by=NULL,\
                 discount_approved_at=NULL,version=version+1,updated_at=$15 \
                 WHERE id=$1 AND company_id=$2 AND version=$16 AND state='draft' \
                 AND kind IN ('quote','sales','purchase')",
            )
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(&plan.party_id)
            .bind(&plan.warehouse_id)
            .bind(&plan.branch_id)
            .bind(&plan.order_date)
            .bind(&plan.due_date)
            .bind(&plan.note)
            .bind(plan.subtotal_minor)
            .bind(plan.tax_minor)
            .bind(&plan.price_list_id)
            .bind(plan.price_list_version)
            .bind(&plan.discount_reason)
            .bind(plan.discount_approval_required)
            .bind(plan.updated_at)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn delete_order_lines<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("DELETE FROM commerce_order_lines WHERE order_id=$1")
                .bind(order_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn insert_order_line<'a>(
        &'a mut self,
        line: &'a SaveOrderLinePlan,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO commerce_order_lines\
                 (id,order_id,product_id,description,quantity_milli,price_minor,tax_bps,\
                 subtotal_minor,tax_minor,ordinal,list_price_minor,discount_bps,item_type) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
            )
            .bind(&line.id)
            .bind(&line.order_id)
            .bind(&line.product_id)
            .bind(&line.description)
            .bind(line.quantity_milli)
            .bind(line.price_minor)
            .bind(line.tax_bps)
            .bind(line.subtotal_minor)
            .bind(line.tax_minor)
            .bind(line.ordinal)
            .bind(line.list_price_minor)
            .bind(line.discount_bps)
            .bind(&line.item_type)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn save_linked_request_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            // Mirrors commerce_rd_employee_request_order
            // (native_commerce_read_sql.rs SQL_RD_EMPLOYEE_REQUEST_ORDER,
            // fc347 :2172). TS binds [companyId, id, id2] with id==id2; the
            // PG form binds order_id once as $2.
            Ok(sqlx::query_scalar(
                "SELECT r.id FROM employee_requests r \
                 WHERE r.company_id=$1 AND (r.purchase_order_id=$2 \
                   OR EXISTS (SELECT 1 FROM procurement_request_orders l \
                               WHERE l.request_id=r.id AND l.order_id=$2)) \
                 LIMIT 1",
            )
            .bind(company.as_str())
            .bind(order_id)
            .fetch_optional(&mut *self.connection)
            .await?)
        })
    }

    fn save_request_fact<'a>(
        &'a mut self,
        company: &'a CompanyId,
        request_id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SaveRequestFact>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            // Plain Phase-A read (no lock). approval_json is deliberately NOT
            // selected: the fact does not carry it; prepare re-reads under lock.
            // Missing row -> Ok(None); application maps to request_not_found.
            let row = sqlx::query(
                "SELECT id,branch_id,department_id,kind,state,assignee_user_id,\
                 purchase_order_id,version,evidence_version,title,\
                 requester_user_id,created_by \
                 FROM employee_requests WHERE id=$1 AND company_id=$2",
            )
            .bind(request_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(SaveRequestFact {
                    id: row.try_get("id")?,
                    branch_id: row.try_get("branch_id")?,
                    department_id: row.try_get("department_id")?,
                    kind: row.try_get("kind")?,
                    state: row.try_get("state")?,
                    assignee_user_id: row.try_get("assignee_user_id")?,
                    version: row.try_get("version")?,
                    evidence_version: row.try_get("evidence_version")?,
                    purchase_order_id: row.try_get("purchase_order_id")?,
                    title: row.try_get("title")?,
                    requester_user_id: row.try_get("requester_user_id")?,
                    created_by: row.try_get("created_by")?,
                })
            })
            .transpose()
        })
    }

    fn prepare_save_handoffs<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        command: &'a SaveOrderCommand,
        order_id: &'a str,
        editing: bool,
        effective_request: Option<&'a SaveRequestFact>,
        currency: &'a str,
        _now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, SaveHandoffPreparation, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            // Resolve the RFQ id first (prose step 7) so the no-handoff
            // short-circuit needs no further reads. Editing resolves the
            // linked RFQ by order, falling back to the raw input id.
            let resolved_rfq_id: Option<String> = if editing {
                let linked: Option<String> = sqlx::query_scalar(
                    "SELECT id FROM procurement_rfqs \
                     WHERE order_id=$1 AND company_id=$2",
                )
                .bind(order_id)
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
                linked.or_else(|| command.input.rfq_id.clone())
            } else {
                command.input.rfq_id.clone()
            };
            if effective_request.is_none() && resolved_rfq_id.is_none() {
                // No-handoff short-circuit: every quote/sales/ecommerce save.
                return Ok(SaveHandoffPreparation {
                    request: None,
                    rfq_id: None,
                });
            }
            let mut request_fact: Option<SaveRequestFact> = None;
            if let Some(effective) = effective_request {
                // Step 1: re-read FOR UPDATE incl. approval_json.
                let row = sqlx::query(
                    "SELECT id,branch_id,department_id,kind,state,assignee_user_id,\
                     approval_json,purchase_order_id,version,evidence_version,title,\
                     requester_user_id,created_by \
                     FROM employee_requests WHERE id=$1 AND company_id=$2 FOR UPDATE",
                )
                .bind(&effective.id)
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await?
                .ok_or_else(crate::domain::order::request_not_found)?;
                let approval_text: String = row.try_get("approval_json")?;
                // Malformed JSON -> decision None -> treated as not approved.
                // [VERIFY at PG test: approval_json is TEXT at fc347 schemas.]
                let decision = serde_json::from_str::<Value>(&approval_text)
                    .ok()
                    .and_then(|value| {
                        value
                            .get("decision")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                let fact = SaveRequestFact {
                    id: row.try_get("id")?,
                    branch_id: row.try_get("branch_id")?,
                    department_id: row.try_get("department_id")?,
                    kind: row.try_get("kind")?,
                    state: row.try_get("state")?,
                    assignee_user_id: row.try_get("assignee_user_id")?,
                    version: row.try_get("version")?,
                    evidence_version: row.try_get("evidence_version")?,
                    purchase_order_id: row.try_get("purchase_order_id")?,
                    title: row.try_get("title")?,
                    requester_user_id: row.try_get("requester_user_id")?,
                    created_by: row.try_get("created_by")?,
                };
                // Step 2 (quotation) [C-2 VERBATIM SQL, procurement
                // native_read_sql.rs fc347: SQL_HANDOFF_APPROVED_QUOTATION
                // :268 binds [requestId, rfqId]; SQL_ACTIVE_QUOTATION_COUNT
                // :92 binds [requestId], status<>'cancelled' — an 'ordered'
                // RFQ still counts; do NOT exclude 'ordered'].
                if !editing {
                    let has_rfq = command.input.rfq_id.is_some();
                    let approved: Option<String> = if has_rfq {
                        sqlx::query_scalar(
                            "SELECT id FROM procurement_rfqs \
                             WHERE request_id=$1 AND id=$2 AND status='approved'",
                        )
                        .bind(&fact.id)
                        .bind(command.input.rfq_id.as_deref().unwrap_or_default())
                        .fetch_optional(&mut *self.connection)
                        .await?
                    } else {
                        None
                    };
                    let active_count: i64 = if has_rfq {
                        0
                    } else {
                        sqlx::query_scalar(
                            "SELECT count(*) n FROM procurement_rfqs \
                             WHERE request_id=$1 AND status<>'cancelled'",
                        )
                        .bind(&fact.id)
                        .fetch_one(&mut *self.connection)
                        .await?
                    };
                    if (has_rfq && approved.is_none()) || (!has_rfq && active_count > 0) {
                        return Err(crate::domain::order::request_rfq_required().into());
                    }
                }
                // Step 3 (eligibility) [C-2 RESOLVED]: link-order present iff
                // handler (member + samePerson(actor, assignee)) and
                // state=="in_progress" (employee-requests.ts:423-427).
                // CORRECTION to prose: CommerceOrderActor.person_user_ids
                // EXISTS (domain fc347 :35), so the samePerson alias check
                // IS implementable below (iam.ts:145-152 semantics).
                let eligible = fact.state == "in_progress"
                    && fact.assignee_user_id.as_deref().is_some_and(|assignee| {
                        actor.user_id.as_str() == assignee
                            || actor
                                .person_user_ids
                                .iter()
                                .any(|alias| alias.as_str() == assignee)
                    });
                if fact.kind != "purchase"
                    || decision.as_deref() != Some("approved")
                    || (!editing && !eligible)
                {
                    return Err(crate::domain::order::purchase_request_required().into());
                }
                // Step 4 (version, create only; None counts as mismatch).
                if !editing && command.input.request_version != Some(fact.version) {
                    return Err(crate::domain::order::version_conflict().into());
                }
                // Step 5 (editing link) — SQL_RD_REQUEST_ORDER_LINK verbatim
                // (native_read_sql.rs fc347 :121, binds [request_id, order_id]).
                if editing && fact.purchase_order_id.as_deref() != Some(order_id) {
                    let linked: Option<String> = sqlx::query_scalar(
                        "SELECT request_id FROM procurement_request_orders \
                         WHERE request_id=$1 AND order_id=$2",
                    )
                    .bind(&fact.id)
                    .bind(order_id)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                    if linked.is_none() {
                        return Err(crate::domain::order::order_link_conflict().into());
                    }
                }
                // Step 6 (scope): company bound by every query above; branch/
                // department enforced by plan scoping via C2 effective actor.
                request_fact = Some(fact);
            }
            if let Some(rfq_id) = &resolved_rfq_id {
                // Step 8: load RFQ row FOR UPDATE + selected offer + demand
                // lines + offer lines. Columns verified at fc347 migration
                // 0209 (procurement_rfq_lines/offers/offer_lines) + stmt_13
                // (request_id/request_evidence_version on procurement_rfqs).
                let row = sqlx::query(
                    "SELECT id,status,selected_offer_id,request_id,warehouse_id,\
                     needed_date,currency,version,order_id \
                     FROM procurement_rfqs WHERE id=$1 AND company_id=$2 FOR UPDATE",
                )
                .bind(rfq_id)
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
                let Some(row) = row else {
                    return Err(crate::domain::order::rfq_award_required().into());
                };
                let rfq_status: String = row.try_get("status")?;
                let rfq_selected: Option<String> = row.try_get("selected_offer_id")?;
                let rfq_request_id: Option<String> = row.try_get("request_id")?;
                let rfq_warehouse: String = row.try_get("warehouse_id")?;
                let rfq_needed_date: String = row.try_get("needed_date")?;
                let rfq_currency: String = row.try_get("currency")?;
                let rfq_version: i64 = row.try_get("version")?;
                let rfq_order_id: Option<String> = row.try_get("order_id")?;
                let offer = match &rfq_selected {
                    Some(selected_id) => {
                        sqlx::query(
                            "SELECT id,supplier_id,valid_until \
                             FROM procurement_rfq_offers WHERE id=$1",
                        )
                        .bind(selected_id)
                        .fetch_optional(&mut *self.connection)
                        .await?
                    }
                    None => None,
                };
                let Some(offer) = offer else {
                    return Err(crate::domain::order::rfq_award_required().into());
                };
                let offer_id: String = offer.try_get("id")?;
                let supplier_id: String = offer.try_get("supplier_id")?;
                let valid_until: String = offer.try_get("valid_until")?;
                // Step 9a (award required). Missing RFQ/offer above maps here.
                // [VERIFY: prose leaves missing-RFQ-row code implicit;
                // rfq_award_required is the assertRfqOrder-closest code.]
                if command.input.kind != OrderKind::Purchase
                    || (!editing && rfq_status != "approved")
                    || (editing && rfq_order_id.as_deref() != Some(order_id))
                {
                    return Err(crate::domain::order::rfq_award_required().into());
                }
                // Step 9b: raw input requestId (NOT the linked-effective id).
                if !editing
                    && rfq_request_id.is_some()
                    && command.input.request_id != rfq_request_id
                {
                    return Err(crate::domain::order::rfq_request_link_required().into());
                }
                let demand_rows = sqlx::query(
                    "SELECT id,product_id,quantity_milli FROM procurement_rfq_lines \
                     WHERE rfq_id=$1 ORDER BY ordinal",
                )
                .bind(rfq_id)
                .fetch_all(&mut *self.connection)
                .await?;
                let mut demand: Vec<(String, String, i64)> = Vec::with_capacity(demand_rows.len());
                for demand_row in &demand_rows {
                    demand.push((
                        demand_row.try_get("id")?,
                        demand_row.try_get("product_id")?,
                        demand_row.try_get("quantity_milli")?,
                    ));
                }
                let offer_rows = sqlx::query(
                    "SELECT rfq_line_id,price_minor,tax_bps \
                     FROM procurement_rfq_offer_lines WHERE offer_id=$1",
                )
                .bind(&offer_id)
                .fetch_all(&mut *self.connection)
                .await?;
                let mut offer_lines: Vec<(String, i64, i64)> =
                    Vec::with_capacity(offer_rows.len());
                for offer_row in &offer_rows {
                    offer_lines.push((
                        offer_row.try_get("rfq_line_id")?,
                        offer_row.try_get("price_minor")?,
                        offer_row.try_get("tax_bps")?,
                    ));
                }
                // Step 9c (lines match). Input lines pair with demand lines
                // by ordinal position; offer lines join by rfq_line_id.
                // [VERIFY assumption: product equality per position — prose
                // lists party/warehouse/date/count/quantity/price/tax;
                // product pairing is the only coherent ordinal reading.]
                let lines_match = command.input.party_id == supplier_id
                    && command.input.warehouse_id.as_deref().unwrap_or("") == rfq_warehouse
                    && command.input.due_date == rfq_needed_date
                    && command.input.lines.len() == demand.len()
                    && demand.len() == offer_lines.len()
                    && command
                        .input
                        .lines
                        .iter()
                        .zip(&demand)
                        .all(|(line, (demand_id, demand_product, demand_qty))| {
                            line.product_id == *demand_product
                                && parse_decimal_units(&line.quantity, 3).ok().flatten()
                                    == Some(*demand_qty)
                                && offer_lines
                                    .iter()
                                    .find(|(line_id, _, _)| line_id == demand_id)
                                    .is_some_and(|(_, price, tax)| {
                                        parse_decimal_units(&line.price, 2).ok().flatten()
                                            == Some(*price)
                                            && line.tax_bps == *tax
                                    })
                        });
                if !lines_match {
                    return Err(crate::domain::order::rfq_award_mismatch().into());
                }
                // Step 9d (expiry, create only; ISO dates compare lexically).
                if !editing {
                    let today: String = sqlx::query_scalar("SELECT CURRENT_DATE::text")
                        .fetch_one(&mut *self.connection)
                        .await?;
                    if valid_until < today || command.input.order_date > valid_until {
                        return Err(crate::domain::order::rfq_quote_expired().into());
                    }
                }
                // Step 9e (currency vs the save's configured currency).
                if rfq_currency != currency {
                    return Err(crate::domain::order::rfq_currency_changed().into());
                }
                // Step 10 (guard, row locked): create expects the raw input
                // rfq_version (None -> 0, TS guard(...,??0)); editing expects
                // the locked row version.
                let expected_version = if editing {
                    rfq_version
                } else {
                    command.input.rfq_version.unwrap_or(0)
                };
                if rfq_version != expected_version {
                    return Err(crate::domain::order::version_conflict().into());
                }
            }
            Ok(SaveHandoffPreparation {
                request: request_fact,
                rfq_id: resolved_rfq_id,
            })
        })
    }

    fn apply_save_handoffs<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        command: &'a SaveOrderCommand,
        order_id: &'a str,
        preparation: &'a SaveHandoffPreparation,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            if command.order_id.is_some() {
                // Editing: TS handoff steps are guards only, already checked
                // under locks in prepare. No writes.
                return Ok(());
            }
            if preparation.request.is_none() && preparation.rfq_id.is_none() {
                return Ok(());
            }
            if let Some(fact) = &preparation.request {
                // records_stmt_17 (records native_command_sql.rs fc347,
                // binds [order_id, now, request_id, company]).
                sqlx::query(
                    "UPDATE employee_requests \
                     SET purchase_order_id=COALESCE(purchase_order_id,$1),\
                     version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4",
                )
                .bind(order_id)
                .bind(now.get())
                .bind(&fact.id)
                .bind(actor.company_id.as_str())
                .execute(&mut *self.connection)
                .await?;
                // procurement_stmt_21 (procurement native_command_sql.rs
                // fc347, binds [request_id, order_id, rfq_id, request_version,
                // request_evidence_version, linked_by, created_at]).
                sqlx::query(
                    "INSERT INTO procurement_request_orders(request_id,order_id,rfq_id,\
                     request_version,request_evidence_version,linked_by,created_at) \
                     VALUES($1,$2,$3,$4,$5,$6,$7)",
                )
                .bind(&fact.id)
                .bind(order_id)
                .bind(&preparation.rfq_id)
                .bind(fact.version)
                .bind(fact.evidence_version)
                .bind(actor.user_id.as_str())
                .bind(now.get())
                .execute(&mut *self.connection)
                .await?;
                // records_stmt_12 (binds [id, company, request_id,
                // fact.version+1, action, actor, note, evidence, now]).
                // [VERIFY id scheme: TS event() uses ports.identifiers.next()
                // (employee-requests.ts fc347 :141-143), with no Rust
                // equivalent here. Draft uses deterministic
                // "employee-request-event-{command_key}": same-tx atomicity
                // makes retries safe, but lead must confirm no collision
                // with records-owned event inserts before bind (H8).]
                sqlx::query(
                    "INSERT INTO employee_request_events(id,company_id,request_id,\
                     request_version,action,actor_id,note,evidence_json,created_at) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
                )
                .bind(format!("employee-request-event-{}", command.key.as_str()))
                .bind(actor.company_id.as_str())
                .bind(&fact.id)
                .bind(fact.version + 1)
                .bind("purchase-order-created")
                .bind(actor.user_id.as_str())
                .bind("Purchase order prepared from the approved request.")
                .bind(
                    json!({"orderId": order_id, "reviewedVersion": fact.version})
                        .to_string(),
                )
                .bind(now.get())
                .execute(&mut *self.connection)
                .await?;
            }
            if let Some(rfq_id) = &preparation.rfq_id {
                // Read version + selected offer BEFORE procurement_stmt_12
                // bumps the version (stmt_11 binds pre-update version + 1;
                // TS rfqs.ts:59). Row lock from prepare still held (same tx).
                // [VERIFY: prose §A2 preparation carries no selected_offer_id
                // field; re-read avoids a struct delta. Alternative: add the
                // field in 01-A2 and bind it directly.]
                let (rfq_version, selected_offer_id): (i64, Option<String>) =
                    sqlx::query_as(
                        "SELECT version,selected_offer_id FROM procurement_rfqs WHERE id=$1",
                    )
                    .bind(rfq_id)
                    .fetch_one(&mut *self.connection)
                    .await?;
                // procurement_stmt_12 (binds [order_id, now, rfq_id]).
                sqlx::query(
                    "UPDATE procurement_rfqs \
                     SET status='ordered',order_id=$1,version=version+1,updated_at=$2 \
                     WHERE id=$3",
                )
                .bind(order_id)
                .bind(now.get())
                .bind(rfq_id)
                .execute(&mut *self.connection)
                .await?;
                // procurement_stmt_11 (column order: evidence BEFORE
                // selected_offer_id, verified fc347). Event id scheme
                // "rfq-event-{key}" verified (rfqs.ts event() :26; save
                // command key is the handoff key).
                sqlx::query(
                    "INSERT INTO procurement_rfq_events(id,rfq_id,version,action,actor_id,\
                     evidence,selected_offer_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
                )
                .bind(format!("rfq-event-{}", command.key.as_str()))
                .bind(rfq_id)
                .bind(rfq_version + 1)
                .bind("order-created")
                .bind(actor.user_id.as_str())
                .bind(format!(
                    "Draft purchase order {order_id} created; normal PO approval still required."
                ))
                .bind(&selected_offer_id)
                .bind(now.get())
                .execute(&mut *self.connection)
                .await?;
            }
            Ok(())
        })
    }

    fn readback_lines<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, Vec<SalesOrderLineRow>, Self::Error> {
        Box::pin(async move { self.select_lines(&actor.company_id, order_id).await })
    }
}

impl CommerceFulfillmentRepository for PgCommerceOrders<'_> {
    fn service_line<'a>(
        &'a mut self,
        company: &'a str,
        order_id: &'a str,
        line_id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<ServiceLineFact>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT l.id,l.description,l.item_type,l.quantity_milli,l.fulfilled_milli,\
                 l.price_minor,l.tax_bps,l.subtotal_minor,l.tax_minor,\
                 COALESCE((SELECT SUM(subtotal_minor) FROM commerce_fulfillment_lines WHERE order_line_id=l.id),0)::bigint prior_subtotal,\
                 COALESCE((SELECT SUM(tax_minor) FROM commerce_fulfillment_lines WHERE order_line_id=l.id),0)::bigint prior_tax \
                 FROM commerce_order_lines l JOIN commerce_orders o ON o.id=l.order_id AND o.company_id=$3 \
                 WHERE l.order_id=$1 AND l.id=$2",
            )
            .bind(order_id)
            .bind(line_id)
            .bind(company)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(ServiceLineFact {
                    id: row.try_get("id")?,
                    description: row.try_get("description")?,
                    item_type: row.try_get("item_type")?,
                    quantity_milli: row.try_get("quantity_milli")?,
                    fulfilled_milli: row.try_get("fulfilled_milli")?,
                    price_minor: row.try_get("price_minor")?,
                    tax_bps: row.try_get("tax_bps")?,
                    subtotal_minor: row.try_get("subtotal_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                    prior_subtotal_minor: row.try_get("prior_subtotal")?,
                    prior_tax_minor: row.try_get("prior_tax")?,
                })
            })
            .transpose()
        })
    }

    fn insert_service_fulfillment<'a>(
        &'a mut self,
        plan: &'a ServiceCompletionPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "INSERT INTO commerce_fulfillments\
                 (id,order_id,number,fulfillment_date,created_by,created_at,evidence_note,\
                 completion_kind,completion_note,journal_id,invoice_id,version) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,'service',$7,NULL,NULL,1)",
            )
            .bind(&plan.id)
            .bind(&plan.order_id)
            .bind(&plan.number)
            .bind(&plan.date)
            .bind(&plan.actor_id)
            .bind(plan.now)
            .bind(&plan.note)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn insert_service_fulfillment_line<'a>(
        &'a mut self,
        plan: &'a ServiceCompletionPlan,
        line: &'a ServiceCompletionLinePlan,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO commerce_fulfillment_lines\
                 (id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,\
                 tax_minor,stock_currency) VALUES($1,$2,$3,$4,0,$5,$6,NULL)",
            )
            .bind(&line.id)
            .bind(&plan.id)
            .bind(&line.order_line_id)
            .bind(line.quantity_milli)
            .bind(line.subtotal_minor)
            .bind(line.tax_minor)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn increment_service_line<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE commerce_order_lines SET fulfilled_milli=fulfilled_milli+$1 \
                 WHERE id=$2 AND fulfilled_milli+$1<=quantity_milli",
            )
            .bind(quantity_milli)
            .bind(line_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn refresh_fulfillment_state<'a>(
        &'a mut self,
        plan: &'a ServiceCompletionPlan,
    ) -> CommerceOrderFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "UPDATE commerce_orders SET state=CASE WHEN EXISTS(\
                 SELECT 1 FROM commerce_order_lines WHERE order_id=$1 AND fulfilled_milli<quantity_milli\
                 ) THEN 'partially_fulfilled' ELSE 'fulfilled' END,version=version+1,updated_at=$2 \
                 WHERE id=$1 AND company_id=$3 AND version=$4 RETURNING state",
            )
            .bind(&plan.order_id)
            .bind(plan.now)
            .bind(&plan.company_id)
            .bind(plan.expected_version)
            .fetch_optional(&mut *self.connection)
            .await?)
        })
    }

    fn fulfillment_readback<'a>(
        &'a mut self,
        plan: &'a ServiceCompletionPlan,
    ) -> CommerceOrderFuture<'a, Option<(String, String, i64)>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT o.state,f.id,(SELECT count(*) FROM commerce_fulfillment_lines WHERE fulfillment_id=f.id) lines \
                 FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id \
                 WHERE o.id=$1 AND f.id=$2 AND o.company_id=$3",
            )
            .bind(&plan.order_id)
            .bind(&plan.id)
            .bind(&plan.company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>((
                    row.try_get("state")?,
                    row.try_get("id")?,
                    row.try_get("lines")?,
                ))
            })
            .transpose()
        })
    }
    fn fulfillment_money_lines<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> CommerceOrderFuture<'a, Vec<(String, i64, i64)>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT id,subtotal_minor,tax_minor FROM commerce_fulfillment_lines \
                 WHERE fulfillment_id=$1 ORDER BY id",
            )
            .bind(fulfillment_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter()
                .map(|row| {
                    Ok::<_, Error>((
                        row.try_get("id")?,
                        row.try_get("subtotal_minor")?,
                        row.try_get("tax_minor")?,
                    ))
                })
                .collect()
        })
    }

    fn order_currency<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT currency FROM commerce_orders WHERE id=$1")
                    .bind(order_id)
                    .fetch_optional(&mut *self.connection)
                    .await?,
            )
        })
    }
}
