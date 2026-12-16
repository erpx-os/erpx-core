//! Pure R3 domain contract for `GET /hospitality/setup` (lane r15w30).
//!
//! Exact parity with the retained TS application
//! (`application/hospitality-setup.ts`): the `createHospitalitySetup`
//! permission gate, branch/property selection, Finance/Hotel access
//! flags, role-need coverage, step definitions, room-charge
//! requirements and activation restrictions. Core value types, account
//! mapping, readiness and legacy config canonicalization stay in
//! `domain::hospitality_setup` and are re-exported here so the R3
//! surface is one import. SQL execution stays in the existing
//! `hospitality_setup_postgres` / `hospitality_setup_facts_postgres`
//! adapters; this file owns no I/O.
#[cfg(test)]
use crate::domain::hospitality_setup::{
    branch_not_found, hotel_not_found_in_branch, permission_required, str_field,
};
#[cfg(test)]
use erpx_platform_shared_server::public::BusinessError;
#[cfg(test)]
use serde_json::{Map, Value};

#[allow(unused_imports)]
pub use crate::domain::hospitality_setup::{
    ACCOUNT_KEYS, HotelProperty, HotelSnapshot, Row, SetupActor, SetupProperty, SetupRecord,
    account_category, account_code, branch_not_found as branch_not_found_error, canonical_config,
    configuration_unavailable, hotel_missing, hotel_not_found_in_branch as hotel_not_found_error,
    hotel_outside_workspace, permission_required as permission_required_error, readiness,
    readiness_from_facts, setup_facts_unavailable, ts_number, ts_truthy,
};

/// Exact native route (TS handler path with the axum slug spelling).
pub const ROUTE_PATH: &str = "/api/v1/holdings/{holding_slug}/hospitality/setup";

/// TS gate permissions, in source order (application line 76).
#[cfg(test)]
pub const SETUP_GATE_PERMISSIONS: [&str; 4] = [
    "pms.configure",
    "pos.configure",
    "pms.accounting.prepare",
    "pms.accounting.approve",
];

/// TS line 76-77: beta, a department-scoped actor, or none of the four
/// gate permissions fails closed. TS truthiness: an empty-string
/// department id does not block (JS `""` is falsy).
#[cfg(test)]
pub fn gate_setup_access(actor: &SetupActor) -> Result<(), BusinessError> {
    let department = actor
        .department_id
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    if actor.beta
        || department
        || !SETUP_GATE_PERMISSIONS
            .iter()
            .any(|permission| actor.has_permission(permission))
    {
        return Err(permission_required());
    }
    Ok(())
}

/// TS line 87: `finance = prepare || approve`.
#[cfg(test)]
pub fn finance_access(actor: &SetupActor) -> bool {
    actor.has_permission("pms.accounting.prepare") || actor.has_permission("pms.accounting.approve")
}

/// TS line 88: `pms = can('pms.configure') || finance`.
#[cfg(test)]
pub fn hotel_access(actor: &SetupActor) -> bool {
    actor.has_permission("pms.configure") || finance_access(actor)
}

/// TS lines 80-82: actor branch wins (`??` keeps `Some("")`), then the
/// `?branch=` query, then the first branch row id. A non-empty branch
/// outside the accessible list is 404 `BRANCH_NOT_FOUND`.
#[cfg(test)]
pub fn resolve_branch(
    actor_branch: Option<&str>,
    query_branch: Option<&str>,
    branches: &[Row],
) -> Result<String, BusinessError> {
    let branch = match actor_branch.or(query_branch) {
        Some(selected) => selected.to_owned(),
        None => branches
            .first()
            .map(|row| str_field(row, "id"))
            .unwrap_or_default(),
    };
    if !branch.is_empty()
        && !branches
            .iter()
            .any(|row| row.get("id") == Some(&Value::String(branch.clone())))
    {
        return Err(branch_not_found());
    }
    Ok(branch)
}

/// TS lines 84-86: a truthy `?property=` must match a property in the
/// branch (else 404 `PMS_NOT_FOUND`); otherwise the first property.
#[cfg(test)]
pub fn resolve_property<'a>(
    properties: &'a [SetupProperty],
    query_property: Option<&str>,
) -> Result<Option<&'a SetupProperty>, BusinessError> {
    let wanted = query_property.filter(|value| !value.is_empty());
    let property = match wanted {
        Some(id) => properties.iter().find(|row| row.id == id),
        None => properties.first(),
    };
    if wanted.is_some() && property.is_none() {
        return Err(hotel_not_found_in_branch());
    }
    Ok(property)
}

/// TS line 104 role needs, verbatim (label, accepted roles).
#[cfg(test)]
pub const ROLE_NEEDS: [(&str, &[&str]); 9] = [
    ("Hotel administrator", &["pms_manager", "holding_owner"]),
    (
        "Front desk",
        &["pms_frontdesk", "pms_manager", "holding_owner"],
    ),
    ("Hotel cashier", &["pms_cashier", "holding_owner"]),
    (
        "Restaurant cashier",
        &["pos_cashier", "pos_manager", "holding_owner"],
    ),
    ("Kitchen", &["pos_kitchen", "holding_owner"]),
    ("Housekeeping", &["pms_housekeeping", "holding_owner"]),
    ("Room inspector", &["pms_supervisor", "holding_owner"]),
    ("Finance preparer", &["finance_preparer", "holding_owner"]),
    ("Finance approver", &["finance_approver", "holding_owner"]),
];

/// TS line 105: labels with no holder of any accepted role.
#[cfg(test)]
pub fn missing_roles(roles: &[Row]) -> Vec<String> {
    ROLE_NEEDS
        .iter()
        .filter(|(_, valid)| {
            !roles
                .iter()
                .any(|row| valid.contains(&str_field(row, "role").as_str()))
        })
        .map(|(label, _)| (*label).to_owned())
        .collect()
}

/// TS lines 106-107: an approver distinct from every preparer exists.
#[cfg(test)]
pub fn finance_independent(roles: &[Row]) -> bool {
    let preparers: Vec<&Row> = roles
        .iter()
        .filter(|row| {
            ["finance_preparer", "holding_owner"].contains(&str_field(row, "role").as_str())
        })
        .collect();
    roles.iter().any(|row| {
        ["finance_approver", "holding_owner"].contains(&str_field(row, "role").as_str())
            && preparers
                .iter()
                .any(|preparer| preparer.get("user_id") != row.get("user_id"))
    })
}

/// TS lines 111-116 step identity fields: (id, title, owner, href).
#[cfg(test)]
pub const STEP_DEFS: [(&str, &str, &str, &str); 6] = [
    (
        "location",
        "Choose location",
        "Hotel administrator",
        "/people/organization",
    ),
    (
        "finance",
        "Prepare Finance and stock",
        "Finance preparer",
        "/finance/setup",
    ),
    (
        "hotel",
        "Configure the hotel",
        "Hotel administrator",
        "/pms/settings",
    ),
    (
        "restaurant",
        "Configure the restaurant",
        "Restaurant manager",
        "/pos?tab=settings",
    ),
    (
        "team",
        "Prepare the team",
        "Access administrator",
        "/people/settings",
    ),
    (
        "open",
        "Review and open",
        "Finance approver / Hotel administrator",
        "/pms/settings",
    ),
];

/// TS line 123, verbatim.
#[cfg(test)]
pub const ROOM_CHARGE_REQUIREMENTS: [&str; 5] = [
    "Same company and branch",
    "Matching THB currency and business date",
    "Checked-in stay with an open, uninvoiced guest account",
    "All kitchen items delivered",
    "Entire bill unpaid",
];

/// TS line 124: production gates the room-charge pilot; anything else
/// is rehearsal-only. `None` mirrors TS `undefined` (not `"true"`).
#[cfg(test)]
pub fn activation_restrictions(
    environment: Option<&str>,
    room_charge_pilot: Option<&str>,
) -> Vec<String> {
    if environment == Some("production") {
        let mut restrictions = vec!["Production release gates apply".to_owned()];
        if room_charge_pilot != Some("true") {
            restrictions.push("Restaurant room charging requires pilot activation".to_owned());
        }
        restrictions
    } else {
        vec!["Rehearsal readiness does not approve production activation".to_owned()]
    }
}

/// TS line 120 non-Finance redaction: every account key blanked and
/// `chartId` cleared, other config keys preserved.
#[cfg(test)]
pub fn redact_finance_config(config: &Value) -> Value {
    let mut out = match config {
        Value::Object(obj) => obj.clone(),
        _ => Map::new(),
    };
    let mut blank = Map::with_capacity(ACCOUNT_KEYS.len());
    for key in ACCOUNT_KEYS {
        blank.insert(key.to_owned(), Value::String(String::new()));
    }
    out.insert("accounts".to_owned(), Value::Object(blank));
    out.insert("chartId".to_owned(), Value::String(String::new()));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    fn actor(permissions: &[&str]) -> SetupActor {
        SetupActor {
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            beta: false,
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    fn row(pairs: &[(&str, Value)]) -> Row {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    fn branches() -> Vec<Row> {
        vec![
            row(&[("id", Value::String("branch-1".into()))]),
            row(&[("id", Value::String("branch-2".into()))]),
        ]
    }

    #[test]
    fn gate_accepts_each_gate_permission() {
        for permission in SETUP_GATE_PERMISSIONS {
            assert!(
                gate_setup_access(&actor(&[permission])).is_ok(),
                "{permission}"
            );
        }
    }

    #[test]
    fn gate_rejects_beta_department_and_no_permission() {
        let denied = |a: &SetupActor| {
            let err = gate_setup_access(a).unwrap_err();
            assert_eq!(err.code, "PERMISSION_REQUIRED");
            assert_eq!(err.kind, FailureKind::Forbidden);
            assert_eq!(
                err.message,
                "Hotel, restaurant or Finance setup access is required."
            );
        };
        denied(&actor(&[]));
        denied(&actor(&["pos.read"]));
        denied(&SetupActor {
            beta: true,
            ..actor(&["pms.configure"])
        });
        denied(&SetupActor {
            department_id: Some("dept-1".into()),
            ..actor(&["pms.configure"])
        });
        // Empty-string department is falsy in TS and does not block.
        assert!(
            gate_setup_access(&SetupActor {
                department_id: Some(String::new()),
                ..actor(&["pms.configure"])
            })
            .is_ok()
        );
    }

    #[test]
    fn access_flags_match_typescript() {
        assert!(finance_access(&actor(&["pms.accounting.prepare"])));
        assert!(finance_access(&actor(&["pms.accounting.approve"])));
        assert!(!finance_access(&actor(&["pms.configure"])));
        assert!(hotel_access(&actor(&["pms.configure"])));
        assert!(hotel_access(&actor(&["pms.accounting.approve"])));
        assert!(!hotel_access(&actor(&["pos.configure"])));
    }

    #[test]
    fn branch_resolution_actor_then_query_then_first_row() {
        let list = branches();
        assert_eq!(
            resolve_branch(Some("branch-2"), Some("branch-1"), &list).unwrap(),
            "branch-2"
        );
        assert_eq!(
            resolve_branch(None, Some("branch-2"), &list).unwrap(),
            "branch-2"
        );
        assert_eq!(resolve_branch(None, None, &list).unwrap(), "branch-1");
        // `Some("")` passes through `??` and skips the 404 check.
        assert_eq!(
            resolve_branch(Some(""), Some("branch-1"), &list).unwrap(),
            ""
        );
        assert_eq!(resolve_branch(None, Some(""), &list).unwrap(), "");
        let err = resolve_branch(None, Some("foreign"), &list).unwrap_err();
        assert_eq!(err.code, "BRANCH_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        assert_eq!(resolve_branch(None, None, &[]).unwrap(), "");
    }

    fn properties() -> Vec<SetupProperty> {
        vec![
            SetupProperty {
                id: "hotel-1".into(),
                name: "Grand".into(),
                state: "open".into(),
                business_date: "2026-11-28".into(),
            },
            SetupProperty {
                id: "hotel-2".into(),
                name: "Annex".into(),
                state: "setup".into(),
                business_date: "2026-11-28".into(),
            },
        ]
    }

    #[test]
    fn property_resolution_wanted_first_and_empty() {
        let list = properties();
        assert_eq!(
            resolve_property(&list, Some("hotel-2"))
                .unwrap()
                .unwrap()
                .id,
            "hotel-2"
        );
        assert_eq!(
            resolve_property(&list, None).unwrap().unwrap().id,
            "hotel-1"
        );
        assert_eq!(
            resolve_property(&list, Some("")).unwrap().unwrap().id,
            "hotel-1"
        );
        let err = resolve_property(&list, Some("hotel-x")).unwrap_err();
        assert_eq!(err.code, "PMS_NOT_FOUND");
        assert_eq!(err.message, "Hotel not found in this branch.");
        assert!(resolve_property(&[], None).unwrap().is_none());
    }

    #[test]
    fn role_coverage_and_independence() {
        let holder = row(&[
            ("role", Value::String("holding_owner".into())),
            ("user_id", Value::String("user-1".into())),
        ]);
        assert!(missing_roles(&[holder.clone()]).is_empty());
        assert_eq!(missing_roles(&[]).len(), 9);
        // Same person as preparer and approver is not independent.
        assert!(!finance_independent(&[holder]));
        let preparer = row(&[
            ("role", Value::String("finance_preparer".into())),
            ("user_id", Value::String("user-1".into())),
        ]);
        let approver = row(&[
            ("role", Value::String("finance_approver".into())),
            ("user_id", Value::String("user-2".into())),
        ]);
        assert!(finance_independent(&[preparer, approver]));
    }

    #[test]
    fn step_defs_and_room_charge_requirements_are_verbatim() {
        assert_eq!(
            STEP_DEFS[0],
            (
                "location",
                "Choose location",
                "Hotel administrator",
                "/people/organization"
            )
        );
        assert_eq!(STEP_DEFS[5].0, "open");
        assert_eq!(STEP_DEFS.len(), 6);
        assert_eq!(
            ROOM_CHARGE_REQUIREMENTS[2],
            "Checked-in stay with an open, uninvoiced guest account"
        );
        assert_eq!(
            ROUTE_PATH,
            "/api/v1/holdings/{holding_slug}/hospitality/setup"
        );
    }

    #[test]
    fn activation_restrictions_match_environment_arms() {
        assert_eq!(
            activation_restrictions(Some("production"), Some("true")),
            vec!["Production release gates apply"]
        );
        assert_eq!(
            activation_restrictions(Some("production"), None),
            vec![
                "Production release gates apply",
                "Restaurant room charging requires pilot activation"
            ]
        );
        assert_eq!(
            activation_restrictions(None, Some("true")),
            vec!["Rehearsal readiness does not approve production activation"]
        );
    }

    #[test]
    fn redact_blanks_accounts_and_chart_only() {
        let out = redact_finance_config(&serde_json::json!({
            "chartId": "chart-1", "currency": "THB",
            "accounts": {"cash": "acct-1"},
        }));
        assert_eq!(out["chartId"], "");
        assert_eq!(out["currency"], "THB");
        assert_eq!(
            out["accounts"].as_object().unwrap().len(),
            ACCOUNT_KEYS.len()
        );
        assert_eq!(out["accounts"]["prepaidTax"], "");
    }
}
