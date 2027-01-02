use crate::inventory_initial_physical_commands::{
    InitialCommandSources, InventoryInitialPhysicalCommandBackend,
};
use crate::inventory_initial_physical_reads::{
    InitialOp, InitialPurchasedAccess, InventoryInitialPhysicalReadBackend, initial_actor,
    today_utc,
};
use erpx_commerce_server::public::commerce_masters::{
    ProductInput, WarehouseInput, parse_product_master, parse_warehouse_master,
    product_master_probe, save_product_master, save_warehouse_master, warehouse_master_probe,
};
use erpx_commerce_server::public::native_commerce_lock_sql::lock_plan;
use erpx_commerce_server::public::native_commerce_read_sql::read_statement as commerce_read_statement;
use erpx_commercial_server::public::purchase_command_boundary::{
    lock_company_purchase_advisory_sources, lock_portal_purchase_writer_fence,
};
use erpx_finance_server::public::money_snapshot::{
    MoneySnapshotEvidence, MoneySnapshotInput, prepare_money_snapshot,
};
use erpx_finance_server::public::native_finance_lock_sql::lock_statement;
use erpx_finance_server::public::native_finance_read::read_statement as finance_read_statement;
use erpx_identity_access_server::public::{
    account_inbound_http::unique_request_header,
    control_read_plan::{
        QueuedPermissionAuthority, QueuedWorkAuthority, queued_assignment_version,
        require_queued_permission_authority_pre_version,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    queued_command_lock::lock_queued_command_authority,
    queued_iam_authority::{
        CapturedIamAuthority, CurrentIamAuthority, QueuedIamAuthority, require_queued_iam_authority,
    },
};
use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
use erpx_inventory_server::public::marked_count_authority::{
    MarkedCountAuthorityPort, MarkedCountKind, PgMarkedCountAuthorityPort,
};
use erpx_inventory_server::public::native_initial_physical_commands::{
    parse_count_action_input, parse_flow_assign_input,
};
use erpx_inventory_server::public::native_initial_physical_reads::{
    InitialPhysicalActor, InitialPhysicalSourcePort, InitialSelection, PgInitialPhysicalSourcePort,
    parse_seed_input, unavailable as initial_unavailable,
};
use erpx_manufacturing_server::public::production_subtrees::{
    CountAction as MfgAction, InitialStockBackend, InitialStockFuture, InitialStockHttpRequest,
    MasterKind, Selection,
};
use erpx_platform_administration_server::public::{
    scheduled_engineering_sources::lock_scheduled_engineering_sources,
    scheduled_release_sources::lock_scheduled_release_sources,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use erpx_pms_server::public::scheduled_inventory_rollouts::lock_scheduled_inventory_rollouts;
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => initial_unavailable(),
    }
}

fn count_action(
    action: MfgAction,
) -> erpx_inventory_server::public::service_initial_physical_count::CountAction {
    use erpx_inventory_server::public::service_initial_physical_count::CountAction as C;
    match action {
        MfgAction::Submit => C::Submit,
        MfgAction::Approve => C::Approve,
        MfgAction::Post => C::Post,
        MfgAction::Reject => C::Reject,
        MfgAction::Cancel => C::Cancel,
    }
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
        "The original Manufacturing mapping, master or price source changed before completion.",
    )
}

fn setup_required(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
        message,
    )
}

fn package_required_m() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Stock counts require the Supply purchase or retained history.",
    )
}

fn pg_placeholders(template: &str) -> String {
    let mut out = String::with_capacity(template.len() + 8);
    let mut n = 0usize;
    for ch in template.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

async fn planned_text(
    connection: &mut PgConnection,
    template: &'static str,
    column: &str,
    binds: &[Option<String>],
) -> Result<Option<String>, Error> {
    let sql = pg_placeholders(template);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = query.bind(bind.as_deref());
    }
    let row = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    match row {
        None => Ok(None),
        Some(row) => row
            .try_get::<String, _>(column)
            .map(Some)
            .map_err(|_| PgTransactionError::Business(initial_unavailable())),
    }
}

async fn exec_commerce_lock(connection: &mut PgConnection, kind: &str) -> Result<(), Error> {
    let sql = lock_plan(kind).ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(sql);
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    Ok(())
}

async fn exec_finance_lock(connection: &mut PgConnection, kind: &str) -> Result<(), Error> {
    let statement =
        lock_statement(kind).ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(statement.sql);
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    Ok(())
}

fn flow_actor(actor: &InitialPhysicalActor) -> InventoryFlowActor {
    InventoryFlowActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: actor.has_inventory_read,
    }
}

fn field_text(value: &serde_json::Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(serde_json::Value::String(text)) => Some(text.clone()),
        Some(serde_json::Value::Number(number)) => Some(number.to_string()),
        Some(serde_json::Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    }
}

async fn master_source(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    kind: MasterKind,
    id: &str,
) -> Result<Option<String>, Error> {
    let statement = commerce_read_statement(match kind {
        MasterKind::Products => "commerce_rd_master_product_source",
        MasterKind::Warehouses => "commerce_rd_master_warehouse_source",
    })
    .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let binds: Vec<Option<String>> = match kind {
        MasterKind::Products => vec![Some(id.to_owned()), Some(actor.company_id.clone())],
        MasterKind::Warehouses => vec![
            Some(id.to_owned()),
            Some(actor.company_id.clone()),
            actor.branch_id.clone(),
            actor.branch_id.clone(),
        ],
    };
    planned_text(connection, statement.sql, "source", &binds).await
}

async fn own_receipt_image(
    connection: &mut PgConnection,
    operation: &str,
    key: &str,
    actor_id: &str,
    id: &str,
    company: &str,
) -> Result<Option<String>, Error> {
    let statement = commerce_read_statement("commerce_rd_expense_receipt_image")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    planned_text(
        connection,
        statement.sql,
        "image",
        &[
            Some(key.to_owned()),
            Some(operation.to_owned()),
            Some(actor_id.to_owned()),
            Some(id.to_owned()),
            Some(company.to_owned()),
        ],
    )
    .await
}

async fn master_receipt_exists(
    connection: &mut PgConnection,
    operation: &str,
    key: &str,
    actor_id: &str,
    company: &str,
) -> Result<bool, Error> {
    let statement = commerce_read_statement("commerce_rd_posting_receipt")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(statement.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(key)
        .bind(operation)
        .bind(actor_id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    Ok(exists.is_some())
}

async fn money_rows(
    connection: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Vec<serde_json::Value>, Error> {
    let statement = finance_read_statement("finance_rd_money_txn_snapshot_source")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(statement.sql);
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(company)
        .bind(format!("{id}:1"))
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(serde_json::json!({
            "company_id": row.try_get::<String, _>("company_id").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "source_type": row.try_get::<String, _>("source_type").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "source_id": row.try_get::<String, _>("source_id").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "amount_kind": row.try_get::<String, _>("amount_kind").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "transaction_date": row.try_get::<String, _>("transaction_date").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "currency": row.try_get::<String, _>("currency").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "currency_scale": row.try_get::<i64, _>("currency_scale").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "amount_units": row.try_get::<String, _>("amount_units").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "usd_units": row.try_get::<String, _>("usd_units").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "fx_rate_id": row.try_get::<Option<String>, _>("fx_rate_id").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "used_latest_fallback": row.try_get::<bool, _>("used_latest_fallback").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "captured_at": row.try_get::<i64, _>("captured_at").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "source": row.try_get::<String, _>("source").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
        }));
    }
    Ok(out)
}

fn money_matches(rows: &[serde_json::Value], evidence: &MoneySnapshotEvidence) -> bool {
    if rows.len() != 1 {
        return false;
    }
    let row = &rows[0];
    let Ok(source) = row
        .get("source")
        .and_then(serde_json::Value::as_str)
        .map(serde_json::from_str::<serde_json::Value>)
        .transpose()
        .map(|value| value.unwrap_or(serde_json::Value::Null))
    else {
        return false;
    };
    let native_quote = [
        "original_source_type",
        "original_source_id",
        "original_amount_kind",
        "carried_source_type",
        "carried_source_id",
        "carried_amount_kind",
        "carried_allocation_offset_units",
    ]
    .iter()
    .all(|field| source.get(*field).is_some_and(serde_json::Value::is_null));
    let captured_ok = row
        .get("captured_at")
        .and_then(serde_json::Value::as_i64)
        .is_some_and(|value| value.unsigned_abs() <= 9_007_199_254_740_991);
    native_quote
        && captured_ok
        && field_text(row, "source_type").as_deref() == Some(evidence.source_type.as_str())
        && field_text(row, "source_id").as_deref() == Some(evidence.source_id.as_str())
        && field_text(row, "amount_kind").as_deref() == Some(evidence.amount_kind.as_str())
        && field_text(row, "transaction_date").as_deref()
            == Some(evidence.transaction_date.as_str())
        && field_text(row, "currency").as_deref() == Some(evidence.currency.as_str())
        && row
            .get("currency_scale")
            .and_then(serde_json::Value::as_i64)
            == Some(i64::from(evidence.currency_scale))
        && field_text(row, "amount_units").as_deref() == Some(evidence.amount_units.as_str())
        && field_text(row, "usd_units").as_deref() == Some(evidence.usd_units.as_str())
        && row
            .get("fx_rate_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            == evidence.rate_id
        && row
            .get("used_latest_fallback")
            .and_then(serde_json::Value::as_bool)
            == Some(evidence.used_latest_fallback)
}

fn master_head(row: &serde_json::Value, company: &str, id: &str, status: &str) -> bool {
    row.get("id").and_then(serde_json::Value::as_str) == Some(id)
        && row.get("company_id").and_then(serde_json::Value::as_str) == Some(company)
        && row.get("version").and_then(serde_json::Value::as_i64) == Some(1)
        && row.get("status").and_then(serde_json::Value::as_str) == Some(status)
}

fn matches_product(source: &str, company: &str, id: &str, input: &ProductInput) -> bool {
    let Ok(row) = serde_json::from_str::<serde_json::Value>(source) else {
        return false;
    };
    master_head(&row, company, id, &input.status)
        && row.get("item_type").and_then(serde_json::Value::as_str) == Some("stock")
        && row.get("sku").and_then(serde_json::Value::as_str) == Some(input.sku.as_str())
        && row.get("name").and_then(serde_json::Value::as_str) == Some(input.name.as_str())
        && row.get("unit").and_then(serde_json::Value::as_str) == Some(input.unit.as_str())
        && row.get("tracking_mode").and_then(serde_json::Value::as_str)
            == Some(input.tracking_mode.as_str())
        && row.get("price_minor").and_then(serde_json::Value::as_i64) == Some(input.price_minor)
        && row.get("tax_bps").and_then(serde_json::Value::as_i64) == Some(input.tax_bps)
}

fn matches_warehouse(source: &str, company: &str, id: &str, input: &WarehouseInput) -> bool {
    let Ok(row) = serde_json::from_str::<serde_json::Value>(source) else {
        return false;
    };
    master_head(&row, company, id, &input.status)
        && row.get("branch_id").and_then(serde_json::Value::as_str)
            == Some(input.branch_id.as_str())
        && row.get("code").and_then(serde_json::Value::as_str) == Some(input.code.as_str())
        && row.get("name").and_then(serde_json::Value::as_str) == Some(input.name.as_str())
}

async fn settings_currency(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<String, Error> {
    let row = sqlx::query("SELECT currency FROM commerce_settings WHERE company_id=$1")
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(row.try_get::<String, _>("currency")?),
        None => Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "COMMERCE_SETUP_REQUIRED",
            "Configure the company posting accounts before processing orders.",
        ))),
    }
}

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

async fn master_finance(
    connection: &mut PgConnection,
    company: &str,
    chart_id: &str,
    currency: &str,
) -> Result<(Option<String>, Option<String>, String), Error> {
    let mut effective = None;
    for kind in [
        "finance_rd_commerce_settings_image",
        "finance_rd_commerce_sales_defaults",
    ] {
        let statement = finance_read_statement(kind).ok_or_else(initial_unavailable)?;
        let sql = format!(
            "SELECT to_jsonb(settings)::text FROM ({}) AS settings",
            pg_placeholders(statement.sql)
        );
        let image = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(company)
            .fetch_optional(&mut *connection)
            .await?;
        if let Some(image) = image {
            effective = Some(
                serde_json::from_str::<serde_json::Value>(&image)
                    .map_err(|_| initial_unavailable())?,
            );
            break;
        }
    }
    let (eff_chart, eff_currency) = match &effective {
        Some(value) => (field_text(value, "chart_id"), field_text(value, "currency")),
        None => (None, None),
    };
    let statement = finance_read_statement("finance_rd_money_settings_image")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let reference = planned_text(
        connection,
        statement.sql,
        "image",
        &[
            Some(chart_id.to_owned()),
            Some(company.to_owned()),
            Some(company.to_owned()),
            Some(company.to_owned()),
            Some(currency.to_owned()),
            Some(company.to_owned()),
            Some(currency.to_owned()),
        ],
    )
    .await?
    .unwrap_or_default();
    let image = serde_json::json!([effective, reference]).to_string();
    Ok((eff_chart, eff_currency, image))
}

async fn branch_selected(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    sources: &dyn InitialPhysicalSourcePort,
    company: &str,
    branch_id: &str,
    final_read: bool,
) -> Result<Option<serde_json::Value>, Error> {
    if actor
        .branch_id
        .as_deref()
        .is_some_and(|assigned| assigned != branch_id)
    {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "SCOPE_FORBIDDEN",
            "Choose your assigned branch.",
        )));
    }
    let choices = sources.choices(connection, company, None).await?;
    let selected = choices
        .nodes
        .iter()
        .find(|node| {
            node.get("kind").and_then(serde_json::Value::as_str) == Some("branch")
                && node.get("id").and_then(serde_json::Value::as_str) == Some(branch_id)
        })
        .cloned();
    if selected.is_none() && !final_read {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "CONFLICT",
            "Choose an active Branch in this Company.",
        )));
    }
    Ok(selected)
}

async fn master_purchase_ok(
    connection: &mut PgConnection,
    company: &str,
    replayed: bool,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> Result<bool, Error> {
    let accesses = facts
        .purchased_accesses(
            connection,
            company,
            MarkedCountKind::Manufacturing.capabilities(),
            InventoryEnforcementMode::Enforced,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    Ok(MarkedCountKind::Manufacturing
        .capabilities()
        .iter()
        .all(|capability| {
            let access = accesses.get(*capability).copied().unwrap_or(denied);
            if replayed {
                access.history
            } else {
                access.new_work
            }
        }))
}

#[derive(Clone)]
struct MasterSources(CompanyId);

impl HoldingWorkSourcePreparation for MasterSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_portal_purchase_writer_fence(connection).await?;
            exec_commerce_lock(connection, "commerce_lock_receipts_writer").await?;
            exec_commerce_lock(connection, "commerce_lock_product_warehouse_writer").await?;
            exec_commerce_lock(connection, "commerce_lock_settings_share").await?;
            exec_finance_lock(connection, "finance_lock_product_sales_defaults_share").await?;
            exec_finance_lock(connection, "finance_lock_product_money_snapshots_sre").await?;
            lock_queued_command_authority(connection).await?;
            if std::env::var("NODE_ENV").as_deref() == Ok("production") {
                lock_scheduled_inventory_rollouts(connection).await?;
                lock_scheduled_release_sources(connection).await?;
                lock_scheduled_engineering_sources(connection).await?;
            }
            InitialCommandSources.prepare(connection).await?;
            lock_company_purchase_advisory_sources(connection, &self.0).await
        })
    }
}

fn authority_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUEUED_AUTHORITY_CHANGED",
        "The original Stock assignment changed before completion.",
    )
}

async fn master_authority(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    actor: &InitialPhysicalActor,
    now: TimestampMillis,
) -> Result<(serde_json::Value, i64, CurrentIamAuthority), Error> {
    let selection = current.selection();
    let assignment = selection.assignment();
    let session_id = current.session_id().as_str();
    require_queued_permission_authority_pre_version(
        connection,
        &QueuedPermissionAuthority {
            assignment_id: &actor.assignment_id,
            user_id: &actor.user_id,
            role: &actor.role,
            permission: "inventory.prepare",
            queued_assignment_version: Some(assignment.version),
            company_id: &actor.company_id,
            branch_id: actor.branch_id.as_deref(),
            department_id: actor.department_id.as_deref(),
            authority: Some(QueuedWorkAuthority {
                session_id,
                revision: selection.revision(),
                assignment_version: assignment.version,
            }),
        },
        now.get(),
    )
    .await?;
    let iam = require_queued_iam_authority(
        connection,
        &QueuedIamAuthority {
            company_id: &actor.company_id,
            user_id: &actor.user_id,
            role: &actor.role,
            session_id: Some(session_id),
            captured: CapturedIamAuthority {
                identity_version: Some(current.identity_version()),
                role_revision: Some(selection.role_revision()),
                hr_appointment_version: current.hr_appointment_version(),
                emergency_until: Some(current.emergency_until()),
            },
            permission: Some("inventory.prepare"),
            scope: Some(assignment.scope_kind.as_str()),
        },
        now.get(),
    )
    .await?;
    let version = queued_assignment_version(
        connection,
        &actor.assignment_id,
        &actor.company_id,
        &actor.user_id,
        &actor.role,
    )
    .await?;
    if version != assignment.version
        || !iam
            .permissions
            .iter()
            .any(|grant| grant == "inventory.read")
    {
        return Err(authority_changed().into());
    }
    PgMarkedCountAuthorityPort::new()
        .require_marked_authority(
            connection,
            &flow_actor(actor),
            MarkedCountKind::Manufacturing,
            now,
        )
        .await?;
    Ok((actor.authority_image(), version, iam))
}

async fn masters_unit(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    actor: &InitialPhysicalActor,
    kind: MasterKind,
    raw: &serde_json::Value,
    key: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> Result<serde_json::Value, Error> {
    if actor.department_id.is_some() {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "INVENTORY_SCOPE_REQUIRED",
            "Use a current Company or Branch Stock assignment.",
        )));
    }
    let authority_image = master_authority(connection, current, actor, now).await?;
    let product: Option<ProductInput> = match kind {
        MasterKind::Products => {
            let input = parse_product_master(raw)?;
            if input.expected_version.is_some() || input.item_type != "stock" {
                return Err(PgTransactionError::Business(BusinessError::invalid(
                    "COMMERCE_PRODUCT_INVALID",
                    "Use a valid master record.",
                )));
            }
            Some(input)
        }
        MasterKind::Warehouses => None,
    };
    let warehouse: Option<WarehouseInput> = match kind {
        MasterKind::Warehouses => {
            let input = parse_warehouse_master(raw)?;
            if input.expected_version.is_some() {
                return Err(PgTransactionError::Business(BusinessError::invalid(
                    "COMMERCE_WAREHOUSE_INVALID",
                    "Use a valid master record.",
                )));
            }
            Some(input)
        }
        MasterKind::Products => None,
    };
    let operation = format!("commerce.{}.create", kind.as_str());
    let id = format!("{}-{}", kind.as_str(), key);
    let company = actor.company_id.as_str();
    let receipt =
        master_receipt_exists(connection, &operation, key, &actor.user_id, company).await?;
    if !master_purchase_ok(connection, company, receipt, now, facts).await? {
        return Err(PgTransactionError::Business(package_required_m()));
    }
    let sources = PgInitialPhysicalSourcePort::new();
    let goods = sources.mfg_goods(connection, company).await?;
    let Some(goods) = goods else {
        return Err(PgTransactionError::Business(setup_required(
            "Configure the original Manufacturing posting mapping first.",
        )));
    };
    let chart_id =
        field_text(&goods, "chart_id").ok_or_else(|| PgTransactionError::Business(changed()))?;
    let currency =
        field_text(&goods, "currency").ok_or_else(|| PgTransactionError::Business(changed()))?;
    let (eff_chart, eff_currency, finance_image) =
        master_finance(connection, company, &chart_id, &currency).await?;
    let before = master_source(connection, actor, kind, &id).await?;
    let before_money = match kind {
        MasterKind::Products => money_rows(connection, company, &id).await?,
        MasterKind::Warehouses => Vec::new(),
    };
    let selected_branch = match &warehouse {
        Some(input) if !receipt => Some(
            branch_selected(
                connection,
                actor,
                &sources,
                company,
                &input.branch_id,
                false,
            )
            .await?,
        ),
        _ => None,
    };
    let mut created_evidence: Option<MoneySnapshotEvidence> = None;
    let result: serde_json::Value = if receipt {
        let replay = match kind {
            MasterKind::Products => {
                product_master_probe(connection, company, &actor.user_id, None, raw, key)
                    .await?
                    .replay
            }
            MasterKind::Warehouses => {
                warehouse_master_probe(connection, company, &actor.user_id, None, raw, key)
                    .await?
                    .replay
            }
        };
        let (Some(replay), true) = (replay, before.is_some()) else {
            return Err(PgTransactionError::Business(changed()));
        };
        replay
    } else {
        if before.is_some() || !before_money.is_empty() {
            return Err(PgTransactionError::Business(changed()));
        }
        if eff_chart.as_deref() != Some(chart_id.as_str())
            || eff_currency.as_deref() != Some(currency.as_str())
        {
            return Err(PgTransactionError::Business(setup_required(
                "Use the active original Manufacturing posting chart and document currency.",
            )));
        }
        match kind {
            MasterKind::Products => {
                let input = product.as_ref().expect("products branch");
                let money_currency = settings_currency(connection, company).await?;
                let probe =
                    product_master_probe(connection, company, &actor.user_id, None, raw, key)
                        .await?;
                if probe.replay.is_some() {
                    return Err(PgTransactionError::Business(changed()));
                }
                let prepared = prepare_money_snapshot(
                    connection,
                    &CompanyId::new(company)?,
                    MoneySnapshotInput {
                        source_type: "commerce_product_revision".to_owned(),
                        source_id: format!("{id}:1"),
                        amount_kind: "unit_price".to_owned(),
                        transaction_date: today_utc(now),
                        currency: money_currency,
                        currency_scale: Some(2),
                        amount_units: probe.amount_minor,
                    },
                    &FixedClock(now),
                )
                .await?;
                created_evidence = Some(prepared.evidence().clone());
                prepared.persist(connection).await?;
                let saved = save_product_master(
                    connection,
                    company,
                    &actor.user_id,
                    None,
                    raw,
                    key,
                    now.get(),
                )
                .await?;
                let after = master_source(connection, actor, kind, &id).await?;
                if !after
                    .as_deref()
                    .is_some_and(|source| matches_product(source, company, &id, input))
                {
                    return Err(PgTransactionError::Business(changed()));
                }
                if !money_matches(
                    &money_rows(connection, company, &id).await?,
                    created_evidence.as_ref().expect("evidence set"),
                ) {
                    return Err(PgTransactionError::Business(changed()));
                }
                saved
            }
            MasterKind::Warehouses => {
                let input = warehouse.as_ref().expect("warehouses branch");
                let saved = save_warehouse_master(
                    connection,
                    company,
                    &actor.user_id,
                    None,
                    raw,
                    key,
                    now.get(),
                )
                .await?;
                let after = master_source(connection, actor, kind, &id).await?;
                if !after
                    .as_deref()
                    .is_some_and(|source| matches_warehouse(source, company, &id, input))
                {
                    return Err(PgTransactionError::Business(changed()));
                }
                saved
            }
        }
    };
    if result.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str())
        || result.get("version").and_then(serde_json::Value::as_i64) != Some(1)
    {
        return Err(PgTransactionError::Business(changed()));
    }
    let expected_master = master_source(connection, actor, kind, &id).await?;
    let expected_money = match kind {
        MasterKind::Products => money_rows(connection, company, &id).await?,
        MasterKind::Warehouses => Vec::new(),
    };
    let expected_receipt =
        own_receipt_image(connection, &operation, key, &actor.user_id, &id, company).await?;
    let Some(expected_receipt) = expected_receipt else {
        return Err(PgTransactionError::Business(changed()));
    };
    let saved: serde_json::Value = serde_json::from_str(&expected_receipt)
        .map_err(|_| PgTransactionError::Business(changed()))?;
    let saved_result: serde_json::Value = saved
        .get("result_json")
        .and_then(serde_json::Value::as_str)
        .map(serde_json::from_str::<serde_json::Value>)
        .transpose()
        .map_err(|_| PgTransactionError::Business(changed()))?
        .unwrap_or(serde_json::Value::Null);
    if saved
        .get("request_hash")
        .and_then(serde_json::Value::as_str)
        .is_none_or(|hash| hash.is_empty())
        || saved_result.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str())
        || saved_result
            .get("version")
            .and_then(serde_json::Value::as_i64)
            != Some(1)
    {
        return Err(PgTransactionError::Business(changed()));
    }
    if expected_receipt
        != own_receipt_image(connection, &operation, key, &actor.user_id, &id, company)
            .await?
            .unwrap_or_default()
    {
        return Err(PgTransactionError::Business(changed()));
    }
    let goods_after = sources.mfg_goods(connection, company).await?;
    if goods_after.as_ref() != Some(&goods) {
        return Err(PgTransactionError::Business(changed()));
    }
    let (_, _, finance_after) = master_finance(connection, company, &chart_id, &currency).await?;
    if finance_after != finance_image {
        return Err(PgTransactionError::Business(changed()));
    }
    if expected_master != master_source(connection, actor, kind, &id).await? {
        return Err(PgTransactionError::Business(changed()));
    }
    let money_after = match kind {
        MasterKind::Products => money_rows(connection, company, &id).await?,
        MasterKind::Warehouses => Vec::new(),
    };
    if money_after != expected_money {
        return Err(PgTransactionError::Business(changed()));
    }
    if receipt && (before != expected_master || before_money != expected_money) {
        return Err(PgTransactionError::Business(changed()));
    }
    if !receipt {
        let matched = match kind {
            MasterKind::Products => expected_master.as_deref().is_some_and(|source| {
                matches_product(
                    source,
                    company,
                    &id,
                    product.as_ref().expect("products branch"),
                )
            }),
            MasterKind::Warehouses => expected_master.as_deref().is_some_and(|source| {
                matches_warehouse(
                    source,
                    company,
                    &id,
                    warehouse.as_ref().expect("warehouses branch"),
                )
            }),
        };
        if !matched {
            return Err(PgTransactionError::Business(changed()));
        }
        if let Some(input) = &warehouse {
            let final_branch =
                branch_selected(connection, actor, &sources, company, &input.branch_id, true)
                    .await?;
            if selected_branch.flatten() != final_branch {
                return Err(PgTransactionError::Business(changed()));
            }
        }
        if let Some(evidence) = &created_evidence {
            if !money_matches(&expected_money, evidence) {
                return Err(PgTransactionError::Business(changed()));
            }
        }
    }
    let final_authority = master_authority(connection, current, actor, now).await?;
    if authority_image != final_authority {
        return Err(authority_changed().into());
    }
    if !master_purchase_ok(connection, company, receipt, now, facts).await? {
        return Err(PgTransactionError::Business(package_required_m()));
    }
    Ok(serde_json::json!({"id": id, "version": 1}))
}

pub(crate) struct ManufacturingInitialStockBackend<C> {
    pub reads: Arc<InventoryInitialPhysicalReadBackend<C>>,
    pub commands: Arc<InventoryInitialPhysicalCommandBackend<C>>,
}

impl<C: Clock + Send + Sync + 'static> ManufacturingInitialStockBackend<C> {
    async fn execute_master(
        &self,
        host: &str,
        headers: &HeaderMap,
        kind: MasterKind,
        input: serde_json::Value,
        key: String,
    ) -> Result<serde_json::Value, BusinessError> {
        let (proof, captured, company) = self.commands.proof_and_workspace(headers)?;
        let company_text = company.as_str().to_owned();
        let operation = format!("commerce.{}.create", kind.as_str());
        let holding = self.commands.holding.clone();
        let catalogue = self.commands.catalogue.clone();
        let clock = self.commands.clock.clone();
        self.commands
            .authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || captured.resolve(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec!["inventory.prepare".into()]),
                    module: Some("inventory".into()),
                    destination: operation,
                    api: true,
                },
                MasterSources(company),
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let company_text = company_text.clone();
                    Box::pin(async move {
                        let actor = initial_actor(current, &holding);
                        if actor.company_id != company_text {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_SCOPE_REQUIRED",
                                "Use a current Company or Branch Stock assignment.",
                            )
                            .into());
                        }
                        current.require_permission("inventory.read")?;
                        current.require_permission("inventory.prepare")?;
                        let now: TimestampMillis = clock.now();
                        let facts = InitialPurchasedAccess {
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        masters_unit(connection, current, &actor, kind, &input, &key, now, &facts)
                            .await
                    })
                },
            )
            .await
            .map_err(business)
    }
}

impl<C: Clock + Send + Sync + 'static> InitialStockBackend for ManufacturingInitialStockBackend<C> {
    fn workspace<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        selection: &'a Selection,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.reads
                .execute(
                    request.host,
                    request.headers,
                    InitialOp::ManufacturingWorkspace(InitialSelection {
                        count_id: None,
                        warehouse_id: selection.warehouse_id.clone(),
                        product_id: selection.product_id.clone(),
                        count_date: selection.count_date.clone(),
                    }),
                )
                .await
        })
    }

    fn record<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.reads
                .execute(
                    request.host,
                    request.headers,
                    InitialOp::ManufacturingWorkspace(InitialSelection {
                        count_id: Some(count_id.to_owned()),
                        ..InitialSelection::default()
                    }),
                )
                .await
        })
    }

    fn flow<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.reads
                .execute(
                    request.host,
                    request.headers,
                    InitialOp::ManufacturingFlow(count_id.to_owned()),
                )
                .await
        })
    }

    fn create_master<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        kind: MasterKind,
        input: serde_json::Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.execute_master(request.host, request.headers, kind, input, key.to_owned())
                .await
        })
    }

    fn create_count<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        input: serde_json::Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Option<serde_json::Value>> {
        Box::pin(async move {
            let input = parse_seed_input(&input)?;
            let company = self.reads.resolve_company(request.headers)?;
            if !self
                .reads
                .commands
                .iter()
                .any(|(bound, _)| bound == &company)
            {
                return Ok(None);
            }
            self.reads
                .save_seed(
                    request.host,
                    request.headers,
                    key,
                    InitialOp::ManufacturingSeed(input, key.to_owned()),
                )
                .await
                .map(Some)
        })
    }

    fn assign_flow<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        input: serde_json::Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let input = parse_flow_assign_input(&input)?;
            self.commands
                .execute_assign(
                    MarkedCountKind::Manufacturing,
                    request.host,
                    request.headers,
                    count_id.to_owned(),
                    input,
                    key.to_owned(),
                )
                .await
        })
    }

    fn count_action<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        action: MfgAction,
        input: serde_json::Value,
    ) -> InitialStockFuture<'a, Option<serde_json::Value>> {
        Box::pin(async move {
            let key = unique_request_header(request.headers, "idempotency-key")?
                .map(str::to_owned)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
                })?;
            let input = parse_count_action_input(&input)?;
            let value = self
                .commands
                .execute_transition(
                    MarkedCountKind::Manufacturing,
                    request.host,
                    request.headers,
                    count_id.to_owned(),
                    count_action(action),
                    input,
                    key,
                )
                .await?;
            Ok(Some(value))
        })
    }
}
