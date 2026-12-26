//! Pure domain for native Commerce purchase controls.
//! Strict successor of TS `purchase-controls.ts` projection and scope rules.
//! Purchased-access reads stay with the composition-supplied commercial
//! owner; this module only maps kind to capabilities and projects access.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub fn source_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COMMERCE_SOURCE_UNAVAILABLE",
        "This Commerce source is unavailable in the current workspace.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_PURCHASE_CONTROLS_INVALID",
        "Use a valid purchase-control target.",
    )
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ActorScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// One persisted order/invoice target row (owner SQL projection).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetRow {
    pub kind: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Kind(String),
    Order(String),
    Invoice(String),
}

fn bounded_id(raw: &Value, field: &str) -> Result<String, BusinessError> {
    let v = raw.get(field).and_then(Value::as_str).ok_or_else(invalid)?;
    let t = v.trim();
    if t.is_empty() || t.chars().count() > 128 || t.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(t.to_owned())
}

/// Strict parse of `{type:"kind"|"order"|"invoice", kind|id}` targets.
pub fn parse_target(raw: &Value) -> Result<Target, BusinessError> {
    let obj = raw.as_object().ok_or_else(invalid)?;
    let ty = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    match ty {
        "kind" => {
            if obj.len() != 2 {
                return Err(invalid());
            }
            Ok(Target::Kind(bounded_id(raw, "kind")?))
        }
        "order" => {
            if obj.len() != 2 {
                return Err(invalid());
            }
            Ok(Target::Order(bounded_id(raw, "id")?))
        }
        "invoice" => {
            if obj.len() != 2 {
                return Err(invalid());
            }
            Ok(Target::Invoice(bounded_id(raw, "id")?))
        }
        _ => Err(invalid()),
    }
}

/// `(base, stock, finance)` purchased capabilities for a kind; TS exact map.
pub fn capabilities(kind: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match kind {
        "quote" => Some((
            "sales.quotes",
            "inventory.stock-core",
            "finance.sales-posting",
        )),
        "sales" => Some((
            "sales.orders",
            "inventory.stock-core",
            "finance.sales-posting",
        )),
        "purchase" => Some((
            "supply.purchasing",
            "supply.stock",
            "finance.inventory-valuation",
        )),
        _ => None,
    }
}

/// Resolve the order kind for a target. Invoice targets with no owner row
/// yield `None` (TS `undefined`); every other miss or scope drift fails
/// closed with the TS 404. Record rows are never trusted beyond scope.
pub fn resolve_kind(
    target: &Target,
    rows: &[TargetRow],
    scope: &ActorScope,
) -> Result<Option<String>, BusinessError> {
    match target {
        Target::Kind(kind) => {
            if capabilities(kind).is_none() {
                return Err(source_unavailable());
            }
            Ok(Some(kind.clone()))
        }
        Target::Order(_) => {
            let row = scoped_row(rows, scope)?;
            Ok(Some(valid_kind(&row.kind)?))
        }
        Target::Invoice(_) => {
            if rows.is_empty() {
                return Ok(None);
            }
            let row = scoped_row(rows, scope)?;
            Ok(Some(valid_kind(&row.kind)?))
        }
    }
}

fn valid_kind(kind: &str) -> Result<String, BusinessError> {
    if capabilities(kind).is_none() {
        return Err(source_unavailable());
    }
    Ok(kind.to_owned())
}

fn scoped_row<'a>(
    rows: &'a [TargetRow],
    scope: &ActorScope,
) -> Result<&'a TargetRow, BusinessError> {
    if rows.len() != 1 {
        return Err(source_unavailable());
    }
    let row = &rows[0];
    let branch_ok = scope.branch_id.is_none() || row.branch_id == scope.branch_id;
    let dept_ok = scope.department_id.is_none() || row.department_id == scope.department_id;
    if row.company_id != scope.company_id || !branch_ok || !dept_ok {
        return Err(source_unavailable());
    }
    Ok(row)
}

/// Purchased access for one capability (commercial-owner supplied fact).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Access {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

/// TS `CommercePurchaseControls` projection, exact field math.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Controls {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
    pub convert_new_work: bool,
    pub stock_new_work: bool,
    pub stock_settle_existing: bool,
    pub finance_settle_existing: bool,
    pub receiving_settle_existing: bool,
}

fn access<'a>(map: &'a BTreeMap<String, Access>, key: &str) -> &'a Access {
    static NONE: Access = Access {
        new_work: false,
        settle_existing: false,
        history: false,
        revision: String::new(),
    };
    map.get(key).unwrap_or(&NONE)
}

/// Project controls for `kind` from capability accesses. `kind` must be one
/// of quote/sales/purchase; callers resolve it through `resolve_kind`.
pub fn project(kind: &str, accesses: &BTreeMap<String, Access>) -> Controls {
    let (base_key, stock_key, finance_key) = capabilities(kind).unwrap_or(("", "", ""));
    let owner = access(accesses, base_key);
    let stock = access(accesses, stock_key);
    let finance = access(accesses, finance_key);
    let receiving = access(accesses, "supply.receiving");
    let sales_orders = access(accesses, "sales.orders");
    Controls {
        new_work: owner.new_work,
        settle_existing: owner.settle_existing,
        history: owner.history,
        revision: owner.revision.clone(),
        convert_new_work: owner.new_work && sales_orders.new_work,
        stock_new_work: owner.new_work && stock.new_work,
        stock_settle_existing: owner.settle_existing && stock.settle_existing,
        finance_settle_existing: owner.settle_existing && finance.settle_existing,
        receiving_settle_existing: owner.settle_existing
            && (kind != "purchase" || receiving.settle_existing),
    }
}

/// Per-return override (`commerceReturnPurchaseControls`): a service-only
/// return keeps stock settlement available through the order controls.
pub fn return_controls(base: &Controls, has_stock: bool) -> Controls {
    Controls {
        stock_settle_existing: base.settle_existing && (!has_stock || base.stock_settle_existing),
        ..base.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope() -> ActorScope {
        ActorScope {
            company_id: "co-1".into(),
            branch_id: Some("br-1".into()),
            department_id: Some("de-1".into()),
        }
    }
    fn row(kind: &str) -> TargetRow {
        TargetRow {
            kind: kind.into(),
            company_id: "co-1".into(),
            branch_id: Some("br-1".into()),
            department_id: Some("de-1".into()),
        }
    }
    fn acc(new_work: bool, settle: bool) -> Access {
        Access {
            new_work,
            settle_existing: settle,
            history: true,
            revision: "r7".into(),
        }
    }

    #[test]
    fn kind_targets_skip_sql_but_reject_unknown_kinds() {
        let t = Target::Kind("quote".into());
        assert_eq!(
            resolve_kind(&t, &[], &scope()).unwrap().as_deref(),
            Some("quote")
        );
        let bad = Target::Kind("invoice".into());
        assert_eq!(
            resolve_kind(&bad, &[], &scope()).unwrap_err().code,
            "COMMERCE_SOURCE_UNAVAILABLE"
        );
    }

    #[test]
    fn order_and_invoice_scope_is_fail_closed() {
        let order = Target::Order("o-1".into());
        assert_eq!(
            resolve_kind(&order, &[row("sales")], &scope())
                .unwrap()
                .as_deref(),
            Some("sales")
        );
        assert!(resolve_kind(&order, &[], &scope()).is_err());
        let mut drift = row("sales");
        drift.branch_id = Some("br-2".into());
        assert!(resolve_kind(&order, &[drift], &scope()).is_err());
        let invoice = Target::Invoice("i-1".into());
        assert_eq!(resolve_kind(&invoice, &[], &scope()).unwrap(), None);
        assert!(resolve_kind(&invoice, &[row("sales"), row("sales")], &scope()).is_err());
    }

    #[test]
    fn projection_uses_exact_capability_math() {
        let mut map = BTreeMap::new();
        map.insert("sales.orders".into(), acc(true, true));
        map.insert("inventory.stock-core".into(), acc(true, false));
        map.insert("finance.sales-posting".into(), acc(false, true));
        map.insert("supply.receiving".into(), acc(false, false));
        let c = project("sales", &map);
        assert!(c.new_work && c.settle_existing && c.history && c.revision == "r7");
        assert!(c.convert_new_work && c.stock_new_work && !c.stock_settle_existing);
        assert!(c.finance_settle_existing && c.receiving_settle_existing);
        let p = project("purchase", &map);
        assert!(!p.settle_existing && !p.receiving_settle_existing);
    }

    #[test]
    fn service_only_return_restores_stock_settlement() {
        let base = Controls {
            settle_existing: true,
            stock_settle_existing: false,
            ..Controls::default()
        };
        assert!(return_controls(&base, false).stock_settle_existing);
        assert!(!return_controls(&base, true).stock_settle_existing);
    }

    #[test]
    fn target_parse_is_strict() {
        assert_eq!(
            parse_target(&json!({"type":"order","id":"o-1"})).unwrap(),
            Target::Order("o-1".into())
        );
        assert!(parse_target(&json!({"type":"order","id":"o-1","x":1})).is_err());
        assert!(parse_target(&json!({"type":"bogus","id":"o-1"})).is_err());
    }
}
