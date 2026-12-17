//! Dynamic PMS read plans whose closed branches depend on typed flags, a
//! runtime module list or the compiled release artifact. The owner plans the
//! exact statement; the caller executes it on its already-open unit. No SQL is
//! accepted from the wire and no TypeScript SQL remains for these kinds.

use serde_json::Value;
use std::sync::OnceLock;

use crate::adapters::native_read_dynamic_sql as sql;

/// New allow-listed dynamic read kinds. Kept here because their SQL is planned
/// from typed values rather than a single static literal.
pub const PMS_RD_ROLLOUT_ENABLED: &str = "pms_rd_rollout_enabled";
pub const PMS_RD_ROLLOUT_ENABLED_MODULES: &str = "pms_rd_rollout_enabled_modules";
pub const PMS_RD_ROLLOUT_ACTIVE: &str = "pms_rd_rollout_active";
pub const PMS_RD_HOME_TASKS: &str = "pms_rd_home_tasks";
pub const PMS_RD_HOME_TASK_COUNTS: &str = "pms_rd_home_task_counts";
pub const PMS_RD_SOCIAL_SOURCE_RELEASE_NEW: &str = "pms_rd_social_source_release_new";
pub const PMS_RD_SOCIAL_SOURCE_RELEASE_SETTLE: &str = "pms_rd_social_source_release_settle";
pub const PMS_RD_SOCIAL_SOURCE_RELEASE_HISTORY: &str = "pms_rd_social_source_release_history";
pub const PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_NEW: &str = "pms_rd_social_source_release_prod_new";
pub const PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_SETTLE: &str =
    "pms_rd_social_source_release_prod_settle";
pub const PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_HISTORY: &str =
    "pms_rd_social_source_release_prod_history";
pub const PMS_RD_EXEC_METRIC_HOTEL_ROOMS: &str = "pms_rd_exec_metric_hotel_rooms";
pub const PMS_RD_EXEC_METRIC_HOTEL_OCCUPANCY: &str = "pms_rd_exec_metric_hotel_occupancy";
pub const PMS_RD_EXEC_METRIC_HOTEL_ADR: &str = "pms_rd_exec_metric_hotel_adr";
pub const PMS_RD_EXEC_METRIC_HOTEL_REVPAR: &str = "pms_rd_exec_metric_hotel_revpar";
pub const PMS_RD_EXEC_METRIC_HOTEL_GUEST_ACCOUNT_BALANCE: &str =
    "pms_rd_exec_metric_hotel_guest_account_balance";
pub const PMS_RD_EXEC_METRIC_HOTEL_NIGHT_AUDIT_BLOCKERS: &str =
    "pms_rd_exec_metric_hotel_night_audit_blockers";

/// Dynamic production feature-guard kinds for `productionFeatureGuard`
/// (feature-availability.ts). The planner receives
/// `[key, step, ...conditionBinds, fragment?]` and returns the plain
/// assertion INSERT; the built kind substitutes the release literal from
/// the same compiled artifact and fails closed while unbuilt, and the eng
/// kinds accept only the identity-reconstructed attestation predicate.
pub const PMS_GUARD_FEATURE_ROLLOUT_BUILT: &str = "pms_guard_feature_rollout_built";
pub const PMS_GUARD_FEATURE_ROLLOUT_ENG: &str = "pms_guard_feature_rollout_eng";
pub const PMS_GUARD_FEATURE_ISOLATED_ENG: &str = "pms_guard_feature_isolated_eng";

pub struct PlannedRead {
    pub sql: String,
    pub values: Vec<Value>,
}

const HOME_FLAGS: [&str; 8] = [
    "__PERM_FINANCE_APPROVE__",
    "__PERM_PMS_CASHIER__",
    "__PERM_PMS_APPROVE__",
    "__PERM_PMS_AUDIT__",
    "__PERM_PMS_FRONTDESK__",
    "__PERM_PMS_HOUSEKEEPING__",
    "__PERM_PMS_INSPECT__",
    "__PERM_PMS_MAINTENANCE__",
];

pub(crate) fn release_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn with_release(template: &str, unbuilt: &str) -> String {
    if release_version() == "unbuilt" {
        unbuilt.to_owned()
    } else {
        template.replace("__PMS_RELEASE__", release_version())
    }
}

fn string(value: &Value) -> Option<&str> {
    value.as_str()
}

fn rollout_enabled(values: &[Value], with_modules: bool) -> Option<PlannedRead> {
    let company = string(values.first()?)?;
    let modules = if with_modules {
        values[1..].iter().map(string).collect::<Option<Vec<_>>>()?
    } else {
        if values.len() != 1 {
            return None;
        }
        Vec::new()
    };
    if modules.len() > 64 {
        return None;
    }
    let mut statement =
        "SELECT module_id FROM company_feature_rollouts f WHERE company_id=?".to_owned();
    if with_modules {
        statement.push_str(" AND module_id IN (");
        statement.push_str(&vec!["?"; modules.len()].join(","));
        statement.push(')');
    }
    statement.push_str(" AND ");
    statement.push_str(&with_release(
        sql::ROLLOUT_ACTIVE,
        sql::ROLLOUT_ACTIVE_UNBUILT,
    ));
    let mut binds = vec![Value::String(company.to_owned())];
    binds.extend(
        modules
            .into_iter()
            .map(|module| Value::String(module.to_owned())),
    );
    Some(PlannedRead {
        sql: statement,
        values: binds,
    })
}

fn rollout_active(values: &[Value]) -> Option<PlannedRead> {
    if values.len() != 2 {
        return None;
    }
    let company = string(&values[0])?;
    let module = string(&values[1])?;
    Some(PlannedRead {
        sql: format!(
            "SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND {}",
            with_release(sql::ROLLOUT_ACTIVE, sql::ROLLOUT_ACTIVE_UNBUILT)
        ),
        values: vec![
            Value::String(company.to_owned()),
            Value::String(module.to_owned()),
        ],
    })
}

fn home(values: &[Value], counts: bool) -> Option<PlannedRead> {
    if values.len() != 19 {
        return None;
    }
    let flags = values[..8]
        .iter()
        .map(|value| value.as_bool())
        .collect::<Option<Vec<_>>>()?;
    let mine = values[8].as_bool()?;
    let mut statement = if mine {
        sql::HOME_TASKS_MINE
    } else {
        sql::HOME_TASKS
    }
    .to_owned();
    for (placeholder, enabled) in HOME_FLAGS.iter().zip(flags) {
        statement = statement.replace(placeholder, if enabled { "TRUE" } else { "FALSE" });
    }
    if counts {
        statement = format!(
            "SELECT label,count(*) count,count(*) FILTER (WHERE urgent) urgent FROM ({statement}) tasks GROUP BY label ORDER BY urgent DESC,count DESC,label"
        );
    }
    Some(PlannedRead {
        sql: statement,
        values: values[9..].to_vec(),
    })
}

fn social(
    values: &[Value],
    template: &str,
    unbuilt: &str,
    production: bool,
) -> Option<PlannedRead> {
    if values.len() != 3 || values.iter().any(|value| string(value).is_none()) {
        return None;
    }
    Some(PlannedRead {
        sql: if production {
            with_release(template, unbuilt)
        } else {
            template.to_owned()
        },
        values: values.to_vec(),
    })
}

fn exec_metric(kind: &str, values: &[Value]) -> Option<PlannedRead> {
    if kind == PMS_RD_EXEC_METRIC_HOTEL_ROOMS {
        return (values.len() == 3).then(|| PlannedRead {
            sql: sql::EXEC_METRIC_HOTEL_ROOMS.to_owned(),
            values: values.to_vec(),
        });
    }
    let breakdown = string(values.first()?)?;
    let binds = values[1..].to_vec();
    let (template, expected) = match kind {
        PMS_RD_EXEC_METRIC_HOTEL_OCCUPANCY => (
            match breakdown {
                "month" => sql::EXEC_METRIC_OCCUPANCY_MONTH,
                "branch" => sql::EXEC_METRIC_OCCUPANCY_BRANCH,
                "property" => sql::EXEC_METRIC_OCCUPANCY_PROPERTY,
                _ => sql::EXEC_METRIC_OCCUPANCY_DEFAULT,
            },
            5,
        ),
        PMS_RD_EXEC_METRIC_HOTEL_ADR => (
            match breakdown {
                "month" => sql::EXEC_METRIC_ADR_MONTH,
                "branch" => sql::EXEC_METRIC_ADR_BRANCH,
                "property" => sql::EXEC_METRIC_ADR_PROPERTY,
                _ => sql::EXEC_METRIC_ADR_DEFAULT,
            },
            8,
        ),
        PMS_RD_EXEC_METRIC_HOTEL_REVPAR => (
            match breakdown {
                "month" => sql::EXEC_METRIC_REVPAR_MONTH,
                "branch" => sql::EXEC_METRIC_REVPAR_BRANCH,
                "property" => sql::EXEC_METRIC_REVPAR_PROPERTY,
                _ => sql::EXEC_METRIC_REVPAR_DEFAULT,
            },
            8,
        ),
        PMS_RD_EXEC_METRIC_HOTEL_GUEST_ACCOUNT_BALANCE => (
            match breakdown {
                "branch" => sql::EXEC_METRIC_GUEST_ACCOUNT_BALANCE_BRANCH,
                "property" => sql::EXEC_METRIC_GUEST_ACCOUNT_BALANCE_PROPERTY,
                _ => sql::EXEC_METRIC_GUEST_ACCOUNT_BALANCE_DEFAULT,
            },
            4,
        ),
        PMS_RD_EXEC_METRIC_HOTEL_NIGHT_AUDIT_BLOCKERS => (
            match breakdown {
                "month" => sql::EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_MONTH,
                "status" => sql::EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_STATUS,
                "property" => sql::EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_PROPERTY,
                _ => sql::EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_DEFAULT,
            },
            5,
        ),
        _ => return None,
    };
    (binds.len() == expected).then(|| PlannedRead {
        sql: template.to_owned(),
        values: binds,
    })
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.chars().count() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn extract_literal<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let stop = rest.find('\'')?;
    Some(&rest[..stop])
}

fn validate_roster_identity(identity: &str) -> bool {
    let Some(rest) = identity.strip_prefix(
        "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=",
    ) else {
        return false;
    };
    const MS_END: &str = " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
    let Some(ms_end) = rest.find(MS_END) else {
        return false;
    };
    let ms_str = &rest[..ms_end];
    let Ok(ms) = ms_str.parse::<u64>() else {
        return false;
    };
    if ms == 0 || ms > 9007199254740991 || ms.to_string() != ms_str {
        return false;
    }
    let Some(entries_str) = rest[ms_end + MS_END.len()..].strip_suffix(")))") else {
        return false;
    };
    let mut rest_entries = entries_str;
    let mut count = 0;
    let mut tokens: Vec<&str> = Vec::new();
    let mut oids: Vec<u64> = Vec::new();
    loop {
        let Some(r1) = rest_entries.strip_prefix("(d.datname='erpx_dev_rust_") else {
            return false;
        };
        let Some(tok_end) = r1.find("' AND d.oid=") else {
            return false;
        };
        let token = &r1[..tok_end];
        if !is_lower_hex(token, 32) || tokens.contains(&token) {
            return false;
        }
        let r2 = &r1[tok_end + "' AND d.oid=".len()..];
        const OID_END: &str = "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:";
        let Some(oid_end) = r2.find(OID_END) else {
            return false;
        };
        let oid_str = &r2[..oid_end];
        let Ok(oid) = oid_str.parse::<u64>() else {
            return false;
        };
        if oid == 0 || oid > 4294967295 || oid.to_string() != oid_str || oids.contains(&oid) {
            return false;
        }
        let r3 = &r2[oid_end + OID_END.len()..];
        let Some(tok2_end) = r3.find("')") else {
            return false;
        };
        if &r3[..tok2_end] != token {
            return false;
        }
        tokens.push(token);
        oids.push(oid);
        count += 1;
        let after = &r3[tok2_end + 2..];
        if after.is_empty() {
            break;
        }
        let Some(next) = after.strip_prefix(" OR ") else {
            return false;
        };
        rest_entries = next;
    }
    count == 3
}

/// Validate the renderer-computed engineering predicate for the `?` company
/// expression (the only form `productionFeatureGuard` computes). The
/// fragment is produced by the renderer's own
/// `engineeringVerificationPredicate('?')` in the caller, never by caller
/// SQL; this planner re-validates its fixed segments and literal formats
/// and reconstructs it identity-exact before substitution (fail-closed on
/// any mismatch). Mirrors the Legal eng-kind validation.
pub(crate) fn validate_eng_predicate(fragment: &str, artifact: &str) -> bool {
    if fragment.is_empty() || fragment.chars().count() > 32768 {
        return false;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if fragment.matches(FENCE).count() > 1 {
        return false;
    }
    let ban_checked = fragment.replace(FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return false;
    }
    let (Some(run), Some(fingerprint), Some(version), Some(manifest)) = (
        extract_literal(fragment, "engineering.run_id='"),
        extract_literal(fragment, "engineering.source_fingerprint='"),
        extract_literal(fragment, "engineering.software_version='"),
        extract_literal(fragment, "engineering.release_manifest_sha256='"),
    ) else {
        return false;
    };
    if !is_lower_hex(run, 12) || !is_lower_hex(fingerprint, 64) || !is_lower_hex(manifest, 64) {
        return false;
    }
    if version != format!("release-{fingerprint}") || version != artifact {
        return false;
    }
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    let Some(eng_idx) = fragment.find(ENG_MARKER) else {
        return false;
    };
    let Some(identity) = fragment.strip_prefix('(') else {
        return false;
    };
    let identity = &identity[..identity.len().min(eng_idx - 1)];
    if identity.starts_with("current_database() IN (") {
        let expected_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        if identity != expected_identity {
            return false;
        }
    } else if !validate_roster_identity(identity) {
        return false;
    }
    let expected = format!(
        "({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=? AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))"
    );
    expected == fragment
}

fn bounded_string(value: &Value, max: usize) -> Option<String> {
    let s = string(value)?;
    if s.is_empty() || s.chars().count() > max {
        return None;
    }
    Some(s.to_owned())
}

fn assertion_insert(condition: &str, head: Vec<Value>, binds: Vec<Value>) -> PlannedRead {
    let mut values = head;
    values.extend(binds);
    PlannedRead {
        sql: format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
        ),
        values,
    }
}

/// Plan one dynamic feature guard. Values are
/// `[key, step, ...conditionBinds, fragment?]`; the returned statement is
/// the plain assertion INSERT with `[key, step, ...conditionBinds]`.
fn feature_guard(kind: &str, values: &[Value]) -> Option<PlannedRead> {
    let key = bounded_string(values.first()?, 200)?;
    let step = bounded_string(values.get(1)?, 120)?;
    let head = vec![Value::String(key), Value::String(step)];
    let built_active = |values: &[Value]| -> Option<String> {
        let _ = values;
        if release_version() == "unbuilt" {
            None
        } else {
            Some(sql::ROLLOUT_ACTIVE.replace("__PMS_RELEASE__", release_version()))
        }
    };
    match kind {
        PMS_GUARD_FEATURE_ROLLOUT_BUILT => {
            if values.len() != 4 {
                return None;
            }
            let company = bounded_string(&values[2], 200)?;
            let module = bounded_string(&values[3], 200)?;
            let condition = format!(
                "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND {}) OR FALSE)",
                built_active(values)?
            );
            Some(assertion_insert(
                &condition,
                head,
                vec![Value::String(company), Value::String(module)],
            ))
        }
        PMS_GUARD_FEATURE_ROLLOUT_ENG => {
            if values.len() != 6 {
                return None;
            }
            let company = bounded_string(&values[2], 200)?;
            let module = bounded_string(&values[3], 200)?;
            let company_again = bounded_string(&values[4], 200)?;
            let fragment = string(&values[5])?;
            if !validate_eng_predicate(fragment, release_version()) {
                return None;
            }
            let condition = format!(
                "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND {}) OR {fragment})",
                built_active(values)?
            );
            Some(assertion_insert(
                &condition,
                head,
                vec![
                    Value::String(company),
                    Value::String(module),
                    Value::String(company_again),
                ],
            ))
        }
        PMS_GUARD_FEATURE_ISOLATED_ENG => {
            if values.len() != 4 {
                return None;
            }
            let company = bounded_string(&values[2], 200)?;
            let fragment = string(&values[3])?;
            if !validate_eng_predicate(fragment, release_version()) {
                return None;
            }
            Some(assertion_insert(
                fragment,
                head,
                vec![Value::String(company)],
            ))
        }
        _ => None,
    }
}

/// Whether a kind is an allow-listed dynamic owner read.
#[cfg(test)]
pub fn is_dynamic_read(kind: &str) -> bool {
    matches!(
        kind,
        PMS_RD_ROLLOUT_ENABLED
            | PMS_RD_ROLLOUT_ENABLED_MODULES
            | PMS_RD_ROLLOUT_ACTIVE
            | PMS_RD_HOME_TASKS
            | PMS_RD_HOME_TASK_COUNTS
            | PMS_RD_SOCIAL_SOURCE_RELEASE_NEW
            | PMS_RD_SOCIAL_SOURCE_RELEASE_SETTLE
            | PMS_RD_SOCIAL_SOURCE_RELEASE_HISTORY
            | PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_NEW
            | PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_SETTLE
            | PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_HISTORY
            | PMS_RD_EXEC_METRIC_HOTEL_ROOMS
            | PMS_RD_EXEC_METRIC_HOTEL_OCCUPANCY
            | PMS_RD_EXEC_METRIC_HOTEL_ADR
            | PMS_RD_EXEC_METRIC_HOTEL_REVPAR
            | PMS_RD_EXEC_METRIC_HOTEL_GUEST_ACCOUNT_BALANCE
            | PMS_RD_EXEC_METRIC_HOTEL_NIGHT_AUDIT_BLOCKERS
            | PMS_GUARD_FEATURE_ROLLOUT_BUILT
            | PMS_GUARD_FEATURE_ROLLOUT_ENG
            | PMS_GUARD_FEATURE_ISOLATED_ENG
    )
}

/// Resolve a dynamic kind to its exact statement and SQL binds. The returned
/// values exclude any planning flags that only selected closed SQL branches.
pub fn plan_dynamic_read(kind: &str, values: &[Value]) -> Option<PlannedRead> {
    match kind {
        PMS_RD_ROLLOUT_ENABLED => rollout_enabled(values, false),
        PMS_RD_ROLLOUT_ENABLED_MODULES => rollout_enabled(values, true),
        PMS_RD_ROLLOUT_ACTIVE => rollout_active(values),
        PMS_RD_HOME_TASKS => home(values, false),
        PMS_RD_HOME_TASK_COUNTS => home(values, true),
        PMS_RD_SOCIAL_SOURCE_RELEASE_NEW => social(values, sql::SOCIAL_RELEASE_NEW, "", false),
        PMS_RD_SOCIAL_SOURCE_RELEASE_SETTLE => {
            social(values, sql::SOCIAL_RELEASE_SETTLE, "", false)
        }
        PMS_RD_SOCIAL_SOURCE_RELEASE_HISTORY => {
            social(values, sql::SOCIAL_RELEASE_HISTORY, "", false)
        }
        PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_NEW => social(
            values,
            sql::SOCIAL_RELEASE_PROD_NEW,
            sql::SOCIAL_RELEASE_PROD_NEW_UNBUILT,
            true,
        ),
        PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_SETTLE => social(
            values,
            sql::SOCIAL_RELEASE_PROD_SETTLE,
            sql::SOCIAL_RELEASE_PROD_SETTLE_UNBUILT,
            true,
        ),
        PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_HISTORY => social(
            values,
            sql::SOCIAL_RELEASE_PROD_HISTORY,
            sql::SOCIAL_RELEASE_PROD_HISTORY_UNBUILT,
            true,
        ),
        PMS_RD_EXEC_METRIC_HOTEL_ROOMS
        | PMS_RD_EXEC_METRIC_HOTEL_OCCUPANCY
        | PMS_RD_EXEC_METRIC_HOTEL_ADR
        | PMS_RD_EXEC_METRIC_HOTEL_REVPAR
        | PMS_RD_EXEC_METRIC_HOTEL_GUEST_ACCOUNT_BALANCE
        | PMS_RD_EXEC_METRIC_HOTEL_NIGHT_AUDIT_BLOCKERS => exec_metric(kind, values),
        PMS_GUARD_FEATURE_ROLLOUT_BUILT
        | PMS_GUARD_FEATURE_ROLLOUT_ENG
        | PMS_GUARD_FEATURE_ISOLATED_ENG => feature_guard(kind, values),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rollout_kinds_plan_closed_module_lists() {
        let enabled =
            plan_dynamic_read(PMS_RD_ROLLOUT_ENABLED, &[json!("company")]).expect("enabled");
        assert_eq!(enabled.values, vec![json!("company")]);
        assert!(enabled.sql.starts_with(
            "SELECT module_id FROM company_feature_rollouts f WHERE company_id=? AND (CASE"
        ));
        assert!(!enabled.sql.contains("module_id IN"));
        let modules = plan_dynamic_read(
            PMS_RD_ROLLOUT_ENABLED_MODULES,
            &[json!("company"), json!("pms"), json!("finance")],
        )
        .expect("enabled modules");
        assert_eq!(
            modules.values,
            vec![json!("company"), json!("pms"), json!("finance")]
        );
        assert!(modules.sql.contains("module_id IN (?,?)"));
        let active = plan_dynamic_read(PMS_RD_ROLLOUT_ACTIVE, &[json!("company"), json!("pms")])
            .expect("active");
        assert_eq!(active.values, vec![json!("company"), json!("pms")]);
        assert!(active.sql.starts_with(
            "SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND (CASE"
        ));
        assert!(!is_dynamic_read("pms_rd_rollout_unknown"));
    }

    #[test]
    fn home_kinds_replace_closed_permission_flags() {
        let mut values = vec![
            json!(true),
            json!(false),
            json!(true),
            json!(false),
            json!(true),
            json!(false),
            json!(true),
            json!(false),
            json!(true),
        ];
        values.extend((0..10).map(|index| json!(format!("value-{index}"))));
        let tasks = plan_dynamic_read(PMS_RD_HOME_TASKS, &values).expect("tasks");
        assert_eq!(tasks.values.len(), 10);
        assert!(tasks.sql.contains("TRUE AND NOT"));
        assert!(!tasks.sql.contains("__PERM_"));
        let counts = plan_dynamic_read(PMS_RD_HOME_TASK_COUNTS, &values).expect("counts");
        assert!(counts.sql.starts_with("SELECT label,count(*) count"));
        assert!(
            counts
                .sql
                .contains("FROM (WITH operational AS MATERIALIZED")
        );
        assert!(!counts.sql.contains("__PERM_"));
        assert!(plan_dynamic_read(PMS_RD_HOME_TASKS, &values[..18]).is_none());
    }

    #[test]
    fn social_release_kinds_keep_three_binds() {
        let values = [json!("role"), json!("company"), json!("[\"source\"]")];
        for kind in [
            PMS_RD_SOCIAL_SOURCE_RELEASE_NEW,
            PMS_RD_SOCIAL_SOURCE_RELEASE_SETTLE,
            PMS_RD_SOCIAL_SOURCE_RELEASE_HISTORY,
            PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_NEW,
            PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_SETTLE,
            PMS_RD_SOCIAL_SOURCE_RELEASE_PROD_HISTORY,
        ] {
            let plan = plan_dynamic_read(kind, &values).expect("social release");
            assert_eq!(plan.values, values, "{kind}");
            assert!(
                plan.sql.contains(
                    "social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb))"
                ),
                "{kind}"
            );
            assert!(
                plan.sql
                    .starts_with("WITH social_purchase_actor AS(SELECT ?::text role"),
                "{kind}"
            );
            assert!(!plan.sql.contains("__PMS_RELEASE__"), "{kind}");
        }
    }

    #[test]
    fn exec_metric_kinds_select_closed_breakdown_sql() {
        let rooms = plan_dynamic_read(
            PMS_RD_EXEC_METRIC_HOTEL_ROOMS,
            &[json!("company"), json!("branch"), json!("branch")],
        )
        .expect("rooms");
        assert_eq!(rooms.values.len(), 3);
        assert!(rooms.sql.contains("GROUP BY p.id,p.name"));
        let occupancy = plan_dynamic_read(
            PMS_RD_EXEC_METRIC_HOTEL_OCCUPANCY,
            &[
                json!("month"),
                json!("company"),
                json!("branch"),
                json!("branch"),
                json!("from"),
                json!("to"),
            ],
        )
        .expect("occupancy");
        assert_eq!(occupancy.values.len(), 5);
        assert!(
            occupancy
                .sql
                .contains("substring(r.data_json::jsonb->>'date',1,7)")
        );
        let blockers = plan_dynamic_read(
            PMS_RD_EXEC_METRIC_HOTEL_NIGHT_AUDIT_BLOCKERS,
            &[
                json!("status"),
                json!("company"),
                json!("branch"),
                json!("branch"),
                json!("from"),
                json!("to"),
            ],
        )
        .expect("blockers");
        assert!(
            blockers
                .sql
                .contains("COALESCE(j.error_code,'PMS_JOB_FAILED')")
        );
        assert!(
            plan_dynamic_read(
                PMS_RD_EXEC_METRIC_HOTEL_ADR,
                &[
                    json!("month"),
                    json!("company"),
                    json!("branch"),
                    json!("branch"),
                    json!("THB"),
                    json!("from"),
                    json!("to"),
                    json!("from")
                ],
            )
            .is_none()
        );
    }

    fn eng_fragment(identity: &str, run: &str, fp: &str, version: &str, manifest: &str) -> String {
        format!(
            "({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=? AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))"
        )
    }

    fn roster_identity() -> String {
        let allowed = [
            ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 16384u64),
            ("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 16385u64),
            ("cccccccccccccccccccccccccccccccc", 16386u64),
        ]
        .iter()
        .map(|(token, oid)| {
            format!("(d.datname='erpx_dev_rust_{token}' AND d.oid={oid}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{token}')")
        })
        .collect::<Vec<_>>()
        .join(" OR ");
        format!(
            "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ({allowed})))"
        )
    }

    #[test]
    fn feature_guard_eng_fragments_validate_identity_exact() {
        let run = "0123456789ab";
        let fp = "f".repeat(64);
        let manifest = "e".repeat(64);
        let artifact = format!("release-{fp}");
        let noroster = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        assert!(validate_eng_predicate(
            &eng_fragment(&noroster, run, &fp, &artifact, &manifest),
            &artifact
        ));
        assert!(validate_eng_predicate(
            &eng_fragment(&roster_identity(), run, &fp, &artifact, &manifest),
            &artifact
        ));
        // Artifact mismatch, malformed run, wrong database identity and an
        // appended statement all fail closed.
        assert!(!validate_eng_predicate(
            &eng_fragment(&noroster, run, &fp, &artifact, &manifest),
            "unbuilt"
        ));
        assert!(!validate_eng_predicate(
            &eng_fragment(&noroster, "0123456789", &fp, &artifact, &manifest),
            &artifact
        ));
        let wrong_db = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h004_db')"
        );
        assert!(!validate_eng_predicate(
            &eng_fragment(&wrong_db, run, &fp, &artifact, &manifest),
            &artifact
        ));
        assert!(!validate_eng_predicate(
            &format!(
                "{}; DROP TABLE x",
                eng_fragment(&noroster, run, &fp, &artifact, &manifest)
            ),
            &artifact
        ));
        let dup_roster = roster_identity().replace(
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        assert!(!validate_eng_predicate(
            &eng_fragment(&dup_roster, run, &fp, &artifact, &manifest),
            &artifact
        ));
    }

    #[test]
    fn feature_guard_kinds_are_allow_listed_and_fail_closed_unbuilt() {
        for kind in [
            PMS_GUARD_FEATURE_ROLLOUT_BUILT,
            PMS_GUARD_FEATURE_ROLLOUT_ENG,
            PMS_GUARD_FEATURE_ISOLATED_ENG,
        ] {
            assert!(is_dynamic_read(kind), "{kind}");
        }
        assert!(!is_dynamic_read("pms_guard_feature_rollout_unknown"));
        // The repository artifact is unbuilt: the built planner and the eng
        // identity check (version must equal the compiled artifact) fail
        // closed instead of substituting the unbuilt rollout condition.
        assert_eq!(release_version(), "unbuilt");
        assert!(
            plan_dynamic_read(
                PMS_GUARD_FEATURE_ROLLOUT_BUILT,
                &[
                    json!("key"),
                    json!("feature-rollout"),
                    json!("company"),
                    json!("pms")
                ],
            )
            .is_none()
        );
        let fp = "f".repeat(64);
        let fragment = eng_fragment(
            "current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db')",
            "0123456789ab",
            &fp,
            &format!("release-{fp}"),
            &"e".repeat(64),
        );
        assert!(
            plan_dynamic_read(
                PMS_GUARD_FEATURE_ROLLOUT_ENG,
                &[
                    json!("key"),
                    json!("feature-rollout"),
                    json!("company"),
                    json!("pms"),
                    json!("company"),
                    json!(fragment),
                ],
            )
            .is_none()
        );
        assert!(
            plan_dynamic_read(
                PMS_GUARD_FEATURE_ISOLATED_ENG,
                &[
                    json!("key"),
                    json!("isolated-engineering"),
                    json!("company"),
                    json!(fragment),
                ],
            )
            .is_none()
        );
        assert!(
            plan_dynamic_read(
                PMS_GUARD_FEATURE_ROLLOUT_BUILT,
                &[json!("key"), json!("feature-rollout"), json!("company")],
            )
            .is_none()
        );
    }
}
