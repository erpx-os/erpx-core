//! Composition for the native Commercial owner-read route.
//! Standalone module; the lead mounts the router and injects this backend.
use erpx_commercial_server::public::owner_read::{invalid, statement};
use erpx_commercial_server::public::owner_read_http::{
    OwnerReadBackend, OwnerReadFuture, OwnerReadResponse, OwnerReadTarget,
    commercial_owner_read_router,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// Pure owner backend: a closed read kind resolves to one exact static SELECT.
/// No database access, no caller SQL and no TypeScript fallback. The caller
/// executes the returned SELECT on its own unit with its own locks.
pub struct CommercialOwnerReadBackend;

impl OwnerReadBackend for CommercialOwnerReadBackend {
    fn read<'a>(&'a self, kind: &'a str) -> OwnerReadFuture<'a, OwnerReadResponse> {
        Box::pin(async move {
            let sql = statement(kind).ok_or_else(invalid)?;
            Ok(OwnerReadResponse {
                data: serde_json::json!({"sql": sql}),
            })
        })
    }

    fn plan_dynamic<'a>(
        &'a self,
        kind: &'a str,
        values: &'a [serde_json::Value],
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Option<OwnerReadResponse>, BusinessError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            if let Some((sql, binds)) =
                erpx_commerce_server::public::native_commerce_read_sql::plan_commerce_dynamic(
                    kind, values,
                )
            {
                return Ok(Some(OwnerReadResponse {
                    data: serde_json::json!({"sql": sql, "values": binds}),
                }));
            }
            if let Some((sql, binds)) =
                erpx_commercial_server::public::owner_read::plan_dynamic(kind, values)
            {
                return Ok(Some(OwnerReadResponse {
                    data: serde_json::json!({"sql": sql, "values": binds}),
                }));
            }
            if let Some((sql, binds)) = scoped(kind, values) {
                return Ok(Some(OwnerReadResponse {
                    data: serde_json::json!({"sql": sql, "values": binds}),
                }));
            }
            Ok(None)
        })
    }
}

fn id(value: &serde_json::Value) -> bool {
    value
        .as_str()
        .is_some_and(|v| !v.is_empty() && v.chars().count() <= 200)
}

fn scoped(kind: &str, values: &[serde_json::Value]) -> Option<(String, Vec<serde_json::Value>)> {
    use erpx_commercial_server::public::native_read::BindField;
    if let Some(plan) = erpx_commercial_server::public::native_read::plan(kind) {
        if plan.binds.is_empty() || values.len() != plan.binds.len() {
            return None;
        }
        for (value, field) in values.iter().zip(plan.binds) {
            let valid = if *field == BindField::End {
                value
                    .as_i64()
                    .is_some_and(|v| (0..=9007199254740991).contains(&v))
            } else {
                id(value)
            };
            if !valid {
                return None;
            }
        }
        if matches!(plan.binds, [BindField::CompanyId, BindField::CompanyId])
            && values[0] != values[1]
        {
            return None;
        }
        return Some((plan.sql.to_owned(), values.to_vec()));
    }
    let pair = kind == erpx_commercial_server::public::owner_read::PURCHASE_FACTS;
    let single = kind == erpx_commercial_server::public::owner_read::PACKAGE_KEY
        || kind == erpx_commercial_server::public::owner_read::COMPANY_FENCE;
    if pair && values.len() == 2 && id(&values[0]) && values[0] == values[1] {
        return Some((
            statement(kind)?.to_owned(),
            values.to_vec(),
        ));
    }
    if single && values.len() == 1 && id(&values[0]) {
        return Some((statement(kind)?.to_owned(), values.to_vec()));
    }
    None
}

pub fn commercial_owner_read_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
) -> Result<Router, BusinessError> {
    commercial_owner_read_router(vec![OwnerReadTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(CommercialOwnerReadBackend),
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> serde_json::Value {
        serde_json::json!(s)
    }

    #[test]
    fn scoped_detail_and_collection_plan_with_typed_ids() {
        let (sql, binds) = scoped(
            "package-grants.current-grant",
            &[v("company-1"), v("support.tickets")],
        )
        .expect("current grant");
        assert!(sql.contains("company_id=?"), "{sql}");
        assert_eq!(binds, vec![v("company-1"), v("support.tickets")]);
        assert!(scoped("package-grants.company-grants", &[v("company-1")]).is_some());
        assert!(scoped("projection.snapshot-header-lock", &[v("holding-1"), v("2026-12")]).is_some());
        assert!(scoped("projection.seat-role-events", &[serde_json::json!(1760000000000i64)]).is_some());
        assert!(scoped("purchase.facts", &[v("company-1"), v("company-1")]).is_some());
        assert!(scoped("package-grants.package-key", &[v("commercial.package:x")]).is_some());
    }

    #[test]
    fn scoped_declines_mismatch_arity_and_bad_types() {
        assert!(scoped("purchase.facts", &[v("company-1"), v("company-2")]).is_none());
        assert!(scoped("package-grants.purchase-facts", &[v("a"), v("b")]).is_none());
        assert!(scoped("package-grants.current-grant", &[v("company-1")]).is_none());
        assert!(scoped("package-grants.current-grant", &[v(""), v("x")]).is_none());
        assert!(scoped("package-grants.current-grant", &[serde_json::json!(7), v("x")]).is_none());
        assert!(scoped("projection.seat-role-events", &[v("1760000000000")]).is_none());
        assert!(scoped("projection.seat-role-events", &[serde_json::json!(-1)]).is_none());
        assert!(scoped("bogus", &[v("company-1")]).is_none());
        assert!(scoped("usage.snapshot", &[]).is_none());
        assert!(scoped("projection.principal-coverage", &[]).is_none());
    }
}
