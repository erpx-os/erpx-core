//! Native owner SQL for Commerce purchase controls (successor of TS
//! `purchase-controls.ts` reads `commerce_rd_purchase_control_*`).
//! Same owner statements as the pinned native read literals, executed
//! directly on the caller's serializable unit. Enforcement mode and
//! purchased-access facts stay composition supplies (commercial owner);
//! this adapter owns target resolution, scope fencing and projection.
use crate::domain::purchase_controls::{
    project, resolve_kind, return_controls, ActorScope, Controls, Target, TargetRow,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(
            PersistenceError::new("COMMERCE_PURCHASE_CONTROLS_TRANSACTION_REQUIRED").into(),
        );
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(
            PersistenceError::new("COMMERCE_PURCHASE_CONTROLS_SERIALIZABLE_REQUIRED").into(),
        );
    }
    Ok(())
}

fn rows_of(raw: Vec<sqlx::postgres::PgRow>) -> Result<Vec<TargetRow>, Error> {
    raw.iter()
        .map(|r| {
            Ok(TargetRow {
                kind: r.try_get("kind")?,
                company_id: r.try_get("company_id")?,
                branch_id: r.try_get("branch_id")?,
                department_id: r.try_get("department_id")?,
            })
        })
        .collect()
}

/// Order-target read (`commerce_rd_purchase_control_order` literal).
async fn order_rows(c: &mut PgConnection, id: &str) -> Result<Vec<TargetRow>, Error> {
    let raw = sqlx::query(
        "SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id \
         FROM commerce_orders o WHERE o.id=$1",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    rows_of(raw)
}

/// Invoice-target read (`commerce_rd_purchase_control_invoice` literal).
async fn invoice_rows(c: &mut PgConnection, id: &str) -> Result<Vec<TargetRow>, Error> {
    let raw = sqlx::query(
        "SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id \
         FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id \
         WHERE f.invoice_id=$1",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    rows_of(raw)
}

/// TS `commercePurchaseControls`. `disabled` is the commercial enforcement
/// mode: when disabled the result is `None` and no SQL runs. `accesses`
/// carries the composition-supplied purchased accesses keyed by capability.
pub async fn commerce_purchase_controls(
    c: &mut PgConnection,
    scope: &ActorScope,
    target: &Target,
    disabled: bool,
    accesses: &BTreeMap<String, crate::domain::purchase_controls::Access>,
) -> Result<Option<Controls>, Error> {
    if disabled {
        return Ok(None);
    }
    serializable(c).await?;
    let rows = match target {
        Target::Kind(_) => Vec::new(),
        Target::Order(id) => order_rows(c, id).await?,
        Target::Invoice(id) => invoice_rows(c, id).await?,
    };
    let kind = resolve_kind(target, &rows, scope).map_err(Error::from)?;
    Ok(kind.map(|k| project(&k, accesses)))
}

/// TS `commerceReturnPurchaseControls`: one scoped read (`…_return_lines`
/// literal, binds `[order, company, branch, branch, department, department]`)
/// serves every return on the page. No base controls means no SQL.
pub async fn commerce_return_purchase_controls(
    c: &mut PgConnection,
    scope: &ActorScope,
    order_id: &str,
    base: Option<&Controls>,
) -> Result<BTreeMap<String, Controls>, Error> {
    let Some(base) = base else {
        return Ok(BTreeMap::new());
    };
    serializable(c).await?;
    let raw = sqlx::query(
        "SELECT r.id,EXISTS(SELECT 1 FROM commerce_return_lines rl \
         JOIN commerce_fulfillment_lines fl ON fl.id=rl.fulfillment_line_id \
         JOIN commerce_order_lines ol ON ol.id=fl.order_line_id \
         WHERE rl.return_id=r.id AND ol.item_type!='service') has_stock \
         FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id \
         WHERE o.id=$1 AND o.company_id=$2 AND ($3 IS NULL OR o.branch_id=$4) \
         AND ($5 IS NULL OR o.department_id=$6)",
    )
    .bind(order_id)
    .bind(&scope.company_id)
    .bind(scope.branch_id.as_deref())
    .bind(scope.branch_id.as_deref())
    .bind(scope.department_id.as_deref())
    .bind(scope.department_id.as_deref())
    .fetch_all(&mut *c)
    .await?;
    let mut out = BTreeMap::new();
    for r in &raw {
        let id: String = r.try_get("id")?;
        let has_stock: bool = r.try_get("has_stock")?;
        out.insert(id, return_controls(base, has_stock));
    }
    Ok(out)
}
