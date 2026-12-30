use serde_json::Value;

use super::model::{CatalogError, CatalogPlan, CatalogWorkspace, PLAN_IDS};

pub(crate) fn malformed() -> CatalogError {
    CatalogError::Unavailable("malformed billing workspace".into())
}

fn text_of(row: &Value, field: &str, max: usize) -> Option<String> {
    let value = row.get(field)?.as_str()?;
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn int_of(row: &Value, field: &str) -> Option<i64> {
    row.get(field)?.as_i64()
}

fn month_ok(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.len() == 7
        && chars[4] == '-'
        && (chars[0] != '0'
            && chars
                .iter()
                .enumerate()
                .all(|(index, ch)| index == 4 || ch.is_ascii_digit()))
        && (1..=12).contains(&{
            let month = (chars[5] as i64 - '0' as i64) * 10 + (chars[6] as i64 - '0' as i64);
            month
        })
}

fn plan_of(row: &Value) -> Option<CatalogPlan> {
    let id = text_of(row, "id", 32)?;
    if !PLAN_IDS.contains(&id.as_str()) {
        return None;
    }
    let support_satang = int_of(row, "support_satang")?;
    if !(0..=100_000_000).contains(&support_satang) {
        return None;
    }
    let effective_month = text_of(row, "effective_month", 7)?;
    if !month_ok(&effective_month) {
        return None;
    }
    let revision = int_of(row, "revision")?;
    if revision < 1 {
        return None;
    }
    Some(CatalogPlan {
        id,
        revision,
        name: text_of(row, "name", 160)?,
        support_satang,
        effective_month,
    })
}

pub fn parse_workspace(body: &str) -> Result<CatalogWorkspace, CatalogError> {
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let data = root.get("data").ok_or_else(malformed)?;
    if data.get("sandbox").and_then(Value::as_bool) != Some(true) {
        return Err(malformed());
    }
    let context = root.get("context");
    let can_manage = context
        .and_then(|row| row.get("platform"))
        .and_then(Value::as_bool)
        == Some(true)
        && context
            .and_then(|row| row.get("role"))
            .and_then(Value::as_str)
            == Some("platform_admin");
    let account_version = match data.get("account") {
        Some(Value::Null) | None => None,
        Some(row) => {
            let version = int_of(row, "version").filter(|value| *value >= 0);
            Some(version.ok_or_else(malformed)?)
        }
    };
    let raw_plans = data
        .get("plans")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_plans.len() > 500 {
        return Err(malformed());
    }
    let mut plans = Vec::with_capacity(raw_plans.len());
    for row in raw_plans {
        plans.push(plan_of(row).ok_or_else(malformed)?);
    }
    Ok(CatalogWorkspace {
        plans,
        account_version,
        can_manage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plans::revise::latest_revision;

    fn workspace_body() -> String {
        serde_json::json!({
                "data": {
                    "sandbox": true,
                    "account": {"version": 3},
                    "plans": [
                        {"id": "priority", "revision": 1, "name": "Priority", "support_satang": 150000, "effective_month": "2026-01"},
                        {"id": "priority", "revision": 2, "name": "Priority", "support_satang": 180000, "effective_month": "2026-02"},
                        {"id": "infrastructure", "revision": 1, "name": "Infrastructure Only", "support_satang": 0, "effective_month": "2026-01"}
                    ]
                },
                "context": {"platform": true, "role": "platform_admin", "holdingId": "h1"}
            })
            .to_string()
    }

    #[test]
    fn parse_workspace_reads_plans_version_and_manage_flag() {
        let workspace = parse_workspace(&workspace_body()).unwrap();
        assert!(workspace.can_manage);
        assert_eq!(workspace.account_version, Some(3));
        assert_eq!(workspace.plans.len(), 3);
        assert_eq!(latest_revision(&workspace.plans, "priority"), Some(2));
    }

    #[test]
    fn parse_workspace_account_null_is_readable_without_version() {
        let body = workspace_body().replace("{\"version\":3}", "null");
        let workspace = parse_workspace(&body).unwrap();
        assert!(workspace.can_manage);
        assert_eq!(workspace.account_version, None);
        assert_eq!(workspace.plans.len(), 3);
        let missing_version = workspace_body().replace("{\"version\":3}", "{}");
        assert!(matches!(
            parse_workspace(&missing_version),
            Err(CatalogError::Unavailable(_))
        ));
    }
}
