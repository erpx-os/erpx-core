//! Bind a registered caller-unit read plan on the caller's own transaction.
//!
//! A plan carries exact owner SQL and an ordered bind list. This adapter only
//! maps caller scope facts onto those positions; it never opens a connection,
//! commits, locks, or emits a status marker. A missing required scope is a
//! planning error, not a runtime 503, and a `None` branch scope binds SQL NULL
//! so the caller's existing unscoped predicate keeps working. Live TypeScript
//! reads stay authoritative until the per-caller cutover in
//! `tests/unit/manufacturing/native-read-plan.spec.md`.
use crate::public::native_command::{self, BindField, ReadPlan};
use erpx_platform_shared_server::public::BusinessError;
use std::borrow::Cow;
use std::sync::OnceLock;

/// Scope facts the live caller already resolved from its WorkContext.
#[derive(Clone, Debug, Default)]
pub struct ReadScope<'a> {
    pub id: Option<&'a str>,
    pub company_id: Option<&'a str>,
    /// `None` binds SQL NULL and preserves `(?::text IS NULL OR branch_id=?)`.
    pub branch_id: Option<&'a str>,
    pub specification_id: Option<&'a str>,
    pub order_id: Option<&'a str>,
    pub version: Option<i64>,
    pub product_id: Option<&'a str>,
    pub status: Option<&'a str>,
    pub user_id: Option<&'a str>,
    pub now: Option<i64>,
    pub ordinal: Option<i64>,
    pub assignment_id: Option<&'a str>,
    pub module: Option<&'a str>,
    pub command_id: Option<&'a str>,
    pub operation: Option<&'a str>,
    pub record_id: Option<&'a str>,
    pub actor_id: Option<&'a str>,
    pub currency: Option<&'a str>,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub query: Option<&'a str>,
    pub cursor_posted_at: Option<i64>,
    pub cursor_id: Option<&'a str>,
    /// `None` binds SQL NULL and preserves the unscoped department predicate.
    pub department_id: Option<&'a str>,
    pub role: Option<&'a str>,
    pub limit: Option<i64>,
    pub kind: Option<&'a str>,
    pub witness: Option<&'a str>,
    pub modules_json: Option<&'a str>,
    /// Typed boolean scope fact (`?::boolean full` package-obligation bind).
    pub full: Option<bool>,
    /// Nullable current-assignment version (`(?::integer IS NULL OR g.version=?)`).
    pub assignment_version: Option<i64>,
    /// Nullable published-role revision (`(?::integer IS NULL OR role.published_revision=?)`).
    pub role_revision: Option<i64>,
    /// Nullable current session id (revoked-session probe bind).
    pub session_id: Option<&'a str>,
    /// Nullable IAM identity version (member-version probe binds).
    pub identity_version: Option<i64>,
    /// Nullable emergency-access expiry (`(?::bigint IS NULL OR ?::bigint>?now)` binds).
    pub emergency_until: Option<i64>,
    /// Current work-context revision (authority-shape bind, required when present).
    pub revision: Option<i64>,
    /// Nullable HR appointment version (hr-seat probe bind).
    pub hr_appointment_version: Option<i64>,
    /// Validated engineering scheduled segment for `__ENG_SCHEDULED__` plans.
    pub eng_scheduled: Option<&'a str>,
}

/// A plan ready for the caller to run on its existing SQL snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundPlan {
    pub kind: &'static str,
    pub caller: &'static str,
    pub sql: Cow<'static, str>,
    /// Ordered bind values; `None` is a SQL NULL branch scope.
    pub binds: Vec<Option<String>>,
}

fn scope_required(_kind: &str, field: BindField) -> BusinessError {
    let message = match field {
        BindField::Id => "The Manufacturing read needs a record id.",
        BindField::CompanyId => "The Manufacturing read needs the current Company.",
        BindField::BranchId => "The Manufacturing read needs a branch scope.",
        BindField::SpecificationId => "The Manufacturing read needs a specification id.",
        BindField::OrderId => "The Manufacturing read needs an order id.",
        BindField::Version => "The Manufacturing read needs a specification version.",
        BindField::ProductId => "The Manufacturing read needs a product id.",
        BindField::Status => "The Manufacturing read needs a record status.",
        BindField::UserId => "The Manufacturing read needs the current user.",
        BindField::Now => "The Manufacturing read needs the current time.",
        BindField::Ordinal => "The Manufacturing read needs an operation ordinal.",
        BindField::AssignmentId => "The Manufacturing read needs the current assignment.",
        BindField::Module => "The Manufacturing read needs a selected module.",
        BindField::CommandId => "The Manufacturing read needs a command id.",
        BindField::Operation => "The Manufacturing read needs a command operation.",
        BindField::RecordId => "The Manufacturing read needs a record id.",
        BindField::ActorId => "The Manufacturing read needs the current actor.",
        BindField::Currency => "The Manufacturing read needs a currency.",
        BindField::FromMs => "The Manufacturing read needs a start time.",
        BindField::ToMs => "The Manufacturing read needs an end time.",
        BindField::Query => "The Manufacturing read needs a search query.",
        BindField::CursorPostedAt => "The Manufacturing read needs a cursor time.",
        BindField::CursorId => "The Manufacturing read needs a cursor id.",
        BindField::DepartmentId => "The Manufacturing read needs a department scope.",
        BindField::Role => "The Manufacturing read needs a role.",
        BindField::Limit => "The Manufacturing read needs a limit.",
        BindField::Kind => "The Manufacturing read needs a record kind.",
        BindField::Witness => "The Manufacturing read needs a source witness.",
        BindField::ModulesJson => "The Manufacturing read needs selected modules.",
        BindField::Full => "The Manufacturing read needs the package scope fact.",
        BindField::AssignmentVersion => "The Manufacturing read needs an assignment version.",
        BindField::RoleRevision => "The Manufacturing read needs a role revision.",
        BindField::SessionId => "The Manufacturing read needs a session id.",
        BindField::IdentityVersion => "The Manufacturing read needs an identity version.",
        BindField::EmergencyUntil => "The Manufacturing read needs an emergency expiry.",
        BindField::Revision => "The Manufacturing read needs a work-context revision.",
        BindField::HrAppointmentVersion => {
            "The Manufacturing read needs an HR appointment version."
        }
    };
    BusinessError::invalid("MANUFACTURING_READ_SCOPE_REQUIRED", message)
}

const ENG_SLOT: &str = "__ENG_SCHEDULED__";
const ENG_FENCE: &str = "/*erpx-native-engineering-fence*/";

fn eng_artifact_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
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
    let mut count = 0usize;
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
    (1..=3).contains(&count)
}

/// Split the three module fragments at depth-zero `) AND (SELECT (` joins.
fn split_eng_fragments(segment: &str) -> Option<Vec<String>> {
    let bytes = segment.as_bytes();
    let mut starts = vec![0usize];
    let mut depth: i32 = 0;
    let mut quoted = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if quoted {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                quoted = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => quoted = true,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 && segment[i..].starts_with(") AND (SELECT (") {
                    starts.push(i + ") AND ".len());
                }
            }
            _ => {}
        }
        i += 1;
    }
    if starts.len() != 3 {
        return None;
    }
    let mut frags = Vec::new();
    for w in starts.windows(2) {
        frags.push(segment[w[0]..w[1] - 5].to_string());
    }
    frags.push(segment[*starts.last().unwrap()..].to_string());
    Some(frags)
}

/// Validate the posting-setup engineering scheduled segment (three fixed
/// module fragments). The accepted rollout body is spliced back from the
/// supplied segment (its rendering depends on the compiled release
/// artifact); every other byte is reconstructed from extracted constants.
fn validate_eng_segment(segment: &str) -> bool {
    if segment.is_empty() || segment.chars().count() > 32768 || segment.contains('?') {
        return false;
    }
    let fence_count = segment.matches(ENG_FENCE).count();
    if fence_count != 0 && fence_count != 3 {
        return false;
    }
    let ban_checked = segment.replace(ENG_FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return false;
    }
    let Some(frags) = split_eng_fragments(segment) else {
        return false;
    };
    const MODULES: [&str; 3] = ["manufacturing", "inventory", "finance"];
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    const FRAG_SUFFIX: &str =
        " FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)";
    let artifact = eng_artifact_version();
    let mut identity_seen: Option<&str> = None;
    let mut constants: Option<(&str, &str, &str, &str)> = None;
    let mut roster_form: Option<bool> = None;
    for (idx, frag) in frags.iter().enumerate() {
        let Some(body) = frag
            .strip_prefix("(SELECT (")
            .and_then(|b| b.strip_suffix(FRAG_SUFFIX))
        else {
            return false;
        };
        let Some(eng_idx) = body.find(ENG_MARKER) else {
            return false;
        };
        let db_marker = " OR (current_database() IN (";
        let fence_marker = " OR (/*erpx-native-engineering-fence*/ (";
        let (identity, or_idx, is_roster) = match (body.find(db_marker), body.find(fence_marker)) {
            (Some(d), None) if d < eng_idx => (&body[d + " OR (".len()..eng_idx], d, false),
            (None, Some(f)) if f < eng_idx => (&body[f + " OR (".len()..eng_idx], f, true),
            _ => return false,
        };
        match roster_form {
            None => roster_form = Some(is_roster),
            Some(prev) if prev == is_roster => {}
            _ => return false,
        }
        match identity_seen {
            None => identity_seen = Some(identity),
            Some(prev) if prev == identity => {}
            _ => return false,
        }
        let accepted = &body[..or_idx];
        if idx == 0 {
            if accepted != "FALSE" {
                return false;
            }
        } else {
            let prefix = format!(
                "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='{}' AND ",
                MODULES[idx]
            );
            if !accepted.starts_with(&prefix)
                || !accepted.ends_with("END))")
                || accepted.contains("engineering_verification_contexts")
            {
                return false;
            }
        }
        let (Some(run), Some(fp), Some(ver), Some(manifest)) = (
            extract_literal(body, "engineering.run_id='"),
            extract_literal(body, "engineering.source_fingerprint='"),
            extract_literal(body, "engineering.software_version='"),
            extract_literal(body, "engineering.release_manifest_sha256='"),
        ) else {
            return false;
        };
        if !is_lower_hex(run, 12) || !is_lower_hex(fp, 64) || !is_lower_hex(manifest, 64) {
            return false;
        }
        if ver != format!("release-{fp}") || (artifact != "unbuilt" && ver != artifact) {
            return false;
        }
        match constants {
            None => constants = Some((run, fp, ver, manifest)),
            Some(prev) if prev == (run, fp, ver, manifest) => {}
            _ => return false,
        }
        if is_roster {
            if !validate_roster_identity(identity) {
                return false;
            }
        } else if identity
            != format!(
                "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
            )
        {
            return false;
        }
        let expected = format!(
            "(SELECT ({} OR ({} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{}' AND engineering.source_fingerprint='{}' AND engineering.software_version='{}' AND engineering.release_manifest_sha256='{}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)",
            accepted, identity, run, fp, ver, manifest
        );
        if expected != *frag {
            return false;
        }
    }
    match roster_form {
        Some(true) => fence_count == 3,
        Some(false) => fence_count == 0,
        None => false,
    }
}

fn bind_fields(plan: &'static ReadPlan, scope: &ReadScope<'_>) -> Result<BoundPlan, BusinessError> {
    let mut binds = Vec::with_capacity(plan.binds.len());
    for &field in plan.binds {
        let value = match field {
            BindField::Version => scope.version.map(|value| value.to_string()),
            BindField::BranchId => scope.branch_id.map(str::to_owned),
            BindField::Id => scope.id.map(str::to_owned),
            BindField::CompanyId => scope.company_id.map(str::to_owned),
            BindField::SpecificationId => scope.specification_id.map(str::to_owned),
            BindField::OrderId => scope.order_id.map(str::to_owned),
            BindField::ProductId => scope.product_id.map(str::to_owned),
            BindField::Status => scope.status.map(str::to_owned),
            BindField::UserId => scope.user_id.map(str::to_owned),
            BindField::Now => scope.now.map(|value| value.to_string()),
            BindField::Ordinal => scope.ordinal.map(|value| value.to_string()),
            BindField::AssignmentId => scope.assignment_id.map(str::to_owned),
            BindField::Module => scope.module.map(str::to_owned),
            BindField::CommandId => scope.command_id.map(str::to_owned),
            BindField::Operation => scope.operation.map(str::to_owned),
            BindField::RecordId => scope.record_id.map(str::to_owned),
            BindField::ActorId => scope.actor_id.map(str::to_owned),
            BindField::Currency => scope.currency.map(str::to_owned),
            BindField::FromMs => scope.from_ms.map(|value| value.to_string()),
            BindField::ToMs => scope.to_ms.map(|value| value.to_string()),
            BindField::Query => scope.query.map(str::to_owned),
            BindField::CursorPostedAt => scope.cursor_posted_at.map(|value| value.to_string()),
            BindField::CursorId => scope.cursor_id.map(str::to_owned),
            BindField::DepartmentId => scope.department_id.map(str::to_owned),
            BindField::Role => scope.role.map(str::to_owned),
            BindField::Limit => scope.limit.map(|value| value.to_string()),
            BindField::Kind => scope.kind.map(str::to_owned),
            BindField::Witness => scope.witness.map(str::to_owned),
            BindField::ModulesJson => scope.modules_json.map(str::to_owned),
            BindField::Full => scope.full.map(|value| value.to_string()),
            BindField::AssignmentVersion => scope.assignment_version.map(|value| value.to_string()),
            BindField::RoleRevision => scope.role_revision.map(|value| value.to_string()),
            BindField::SessionId => scope.session_id.map(str::to_owned),
            BindField::IdentityVersion => scope.identity_version.map(|value| value.to_string()),
            BindField::EmergencyUntil => scope.emergency_until.map(|value| value.to_string()),
            BindField::Revision => scope.revision.map(|value| value.to_string()),
            BindField::HrAppointmentVersion => {
                scope.hr_appointment_version.map(|value| value.to_string())
            }
        };
        match value {
            Some(value) => binds.push(Some(value)),
            None if matches!(
                field,
                BindField::BranchId
                    | BindField::ProductId
                    | BindField::Status
                    | BindField::DepartmentId
                    | BindField::AssignmentVersion
                    | BindField::RoleRevision
                    | BindField::SessionId
                    | BindField::IdentityVersion
                    | BindField::EmergencyUntil
                    | BindField::HrAppointmentVersion
            ) =>
            {
                binds.push(None)
            }
            None => return Err(scope_required(plan.kind, field)),
        }
    }
    let slot_count = plan.sql.matches(ENG_SLOT).count();
    if slot_count > 1 {
        return Err(native_command::invalid());
    }
    let sql: Cow<'static, str> = if slot_count == 1 {
        let Some(segment) = scope.eng_scheduled else {
            return Err(BusinessError::invalid(
                "MANUFACTURING_READ_SCOPE_REQUIRED",
                "The Manufacturing read needs the engineering scheduled segment.",
            ));
        };
        if segment.contains('?') || !validate_eng_segment(segment) {
            return Err(native_command::invalid());
        }
        let assembled = plan.sql.replace(ENG_SLOT, segment);
        if assembled.matches('?').count() != binds.len() {
            return Err(native_command::invalid());
        }
        Cow::Owned(assembled)
    } else {
        Cow::Borrowed(plan.sql)
    };
    Ok(BoundPlan {
        kind: plan.kind,
        caller: plan.caller,
        sql,
        binds,
    })
}

/// Bind `kind` using `scope`, preserving the exact registered SQL and order.
pub fn bind(kind: &str, scope: &ReadScope<'_>) -> Result<BoundPlan, BusinessError> {
    let plan: &'static ReadPlan = native_command::plan(kind).ok_or_else(native_command::invalid)?;
    bind_fields(plan, scope)
}

/// Bind a registered caller-unit guard condition on the caller's own unit.
pub fn bind_guard(kind: &str, scope: &ReadScope<'_>) -> Result<BoundPlan, BusinessError> {
    let plan: &'static ReadPlan =
        native_command::guard_plan(kind).ok_or_else(native_command::invalid)?;
    bind_fields(plan, scope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::native_command as kinds;

    const ENG_DB_SEGMENT: &str = "(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)";
    const ENG_ROSTER_SEGMENT: &str = "(SELECT (FALSE OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_0aa11bb22cc33dd44ee55ff660011223' AND d.oid=16400::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:0aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_1aa11bb22cc33dd44ee55ff660011223' AND d.oid=16401::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:1aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_2aa11bb22cc33dd44ee55ff660011223' AND d.oid=16402::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:2aa11bb22cc33dd44ee55ff660011223')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_0aa11bb22cc33dd44ee55ff660011223' AND d.oid=16400::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:0aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_1aa11bb22cc33dd44ee55ff660011223' AND d.oid=16401::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:1aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_2aa11bb22cc33dd44ee55ff660011223' AND d.oid=16402::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:2aa11bb22cc33dd44ee55ff660011223')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_0aa11bb22cc33dd44ee55ff660011223' AND d.oid=16400::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:0aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_1aa11bb22cc33dd44ee55ff660011223' AND d.oid=16401::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:1aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_2aa11bb22cc33dd44ee55ff660011223' AND d.oid=16402::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:2aa11bb22cc33dd44ee55ff660011223')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)";
    const ENG_DB_SQL: &str = "WITH manufacturing_setup_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) manufacturing_setup_scope CROSS JOIN manufacturing_setup_clock\n WHERE a.id=? AND a.user_id=? AND a.company_id=manufacturing_setup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'\n AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.approve')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)))\n AND (SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)\n AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))";
    const ENG_ROSTER_SQL: &str = "WITH manufacturing_setup_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) manufacturing_setup_scope CROSS JOIN manufacturing_setup_clock
 WHERE a.id=? AND a.user_id=? AND a.company_id=manufacturing_setup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)))
 AND (SELECT (FALSE OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_0aa11bb22cc33dd44ee55ff660011223' AND d.oid=16400::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:0aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_1aa11bb22cc33dd44ee55ff660011223' AND d.oid=16401::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:1aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_2aa11bb22cc33dd44ee55ff660011223' AND d.oid=16402::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:2aa11bb22cc33dd44ee55ff660011223')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_0aa11bb22cc33dd44ee55ff660011223' AND d.oid=16400::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:0aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_1aa11bb22cc33dd44ee55ff660011223' AND d.oid=16401::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:1aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_2aa11bb22cc33dd44ee55ff660011223' AND d.oid=16402::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:2aa11bb22cc33dd44ee55ff660011223')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_0aa11bb22cc33dd44ee55ff660011223' AND d.oid=16400::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:0aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_1aa11bb22cc33dd44ee55ff660011223' AND d.oid=16401::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:1aa11bb22cc33dd44ee55ff660011223') OR (d.datname='erpx_dev_rust_2aa11bb22cc33dd44ee55ff660011223' AND d.oid=16402::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:2aa11bb22cc33dd44ee55ff660011223')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.software_version='release-a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90' AND engineering.release_manifest_sha256='0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))";
    const ENG_FP: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
    const ENG_RUN: &str = "0123456789ab";

    fn full_scope<'a>() -> ReadScope<'a> {
        ReadScope {
            id: Some("record-1"),
            company_id: Some("company-1"),
            branch_id: Some("branch-1"),
            specification_id: Some("spec-1"),
            order_id: Some("order-1"),
            version: Some(3),
            product_id: Some("product-1"),
            status: Some("released"),
            user_id: Some("user-1"),
            now: Some(1000),
            ordinal: Some(2),
            assignment_id: Some("assignment-1"),
            module: Some("manufacturing"),
            command_id: Some("command-1"),
            operation: Some("manufacturing.order.reserve"),
            record_id: Some("record-1"),
            actor_id: Some("user-1"),
            currency: Some("THB"),
            from_ms: Some(1767225600000),
            to_ms: Some(1798761600000),
            query: Some("abc"),
            cursor_posted_at: Some(1750000000000),
            cursor_id: Some("m-cursor-1"),
            department_id: Some("dept-1"),
            role: Some("role-1"),
            limit: Some(26),
            kind: Some("specification"),
            witness: Some("witness-1"),
            modules_json: Some("[\"manufacturing\"]"),
            full: Some(true),
            assignment_version: Some(7),
            role_revision: Some(11),
            session_id: Some("session-1"),
            identity_version: Some(13),
            emergency_until: Some(1798761600000),
            revision: Some(5),
            hr_appointment_version: Some(3),
            eng_scheduled: Some(ENG_DB_SEGMENT),
        }
    }

    #[test]
    fn every_registered_kind_binds_without_losing_its_plan() {
        for kind in kinds::kinds() {
            let bound = bind(kind, &full_scope()).expect("bindable plan");
            let plan = kinds::plan(kind).unwrap();
            assert_eq!(bound.kind, kind);
            if kind == kinds::RD_POSTING_SETUP_ENTRY_ENG {
                assert_eq!(&*bound.sql, ENG_DB_SQL);
            } else {
                assert_eq!(&*bound.sql, plan.sql);
            }
            assert_eq!(bound.caller, plan.caller);
            assert_eq!(bound.binds.len(), bound.sql.matches('?').count(), "{kind}");
            assert!(
                bound.binds.iter().all(Option::is_some),
                "{kind}: full scope"
            );
        }
        for kind in kinds::guard_kinds() {
            let bound = bind_guard(kind, &full_scope()).expect("bindable guard");
            let plan = kinds::guard_plan(kind).unwrap();
            assert_eq!(bound.kind, kind);
            assert_eq!(&*bound.sql, plan.sql);
            assert_eq!(bound.binds.len(), bound.sql.matches('?').count(), "{kind}");
            assert!(
                bound.binds.iter().all(Option::is_some),
                "{kind}: full guard scope"
            );
        }
    }

    #[test]
    fn optional_branch_binds_null_and_keeps_the_unscoped_predicate() {
        let scope = ReadScope {
            company_id: Some("company-1"),
            branch_id: None,
            ..ReadScope::default()
        };
        let bound = bind(kinds::RD_ORDERS, &scope).unwrap();
        assert_eq!(bound.binds, vec![Some("company-1".to_owned()), None, None,]);
        assert!(bound.sql.contains("(?::text IS NULL OR o.branch_id=?)"));
        let detail = bind(
            kinds::RD_ORDER_DETAIL,
            &ReadScope {
                id: Some("order-1"),
                branch_id: None,
                ..scope
            },
        )
        .unwrap();
        assert_eq!(detail.binds.len(), 4);
        assert!(detail.binds[2].is_none() && detail.binds[3].is_none());
        let version = bind_guard(
            kinds::GUARD_ORDER_VERSION,
            &ReadScope {
                id: Some("order-1"),
                version: Some(4),
                status: None,
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(
            version.binds,
            vec![Some("order-1".to_owned()), Some("4".to_owned()), None,]
        );
    }

    #[test]
    fn required_scope_and_unknown_kind_are_validation_errors() {
        assert_eq!(
            bind("bogus.read", &full_scope()).unwrap_err().code,
            "MANUFACTURING_READ_PLAN_INVALID"
        );
        assert_eq!(
            bind_guard("bogus.guard", &full_scope()).unwrap_err().code,
            "MANUFACTURING_READ_PLAN_INVALID"
        );
        assert_eq!(
            bind_guard(kinds::GUARD_APPROVED_SPECIFICATION, &ReadScope::default())
                .unwrap_err()
                .code,
            "MANUFACTURING_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            bind(kinds::RD_SPECIFICATION, &ReadScope::default())
                .unwrap_err()
                .code,
            "MANUFACTURING_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            bind(kinds::RD_ORDER_EVENTS, &ReadScope::default())
                .unwrap_err()
                .code,
            "MANUFACTURING_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            bind(
                kinds::RD_SPECIFICATION_VERSION,
                &ReadScope {
                    id: Some("spec-1"),
                    company_id: Some("company-1"),
                    ..ReadScope::default()
                }
            )
            .unwrap_err()
            .code,
            "MANUFACTURING_READ_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn bind_order_matches_live_caller_order() {
        let bound = bind(kinds::RD_ORDER_DETAIL, &full_scope()).unwrap();
        assert_eq!(
            bound.binds,
            vec![
                Some("record-1".to_owned()),
                Some("company-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
            ]
        );
        let operations = bind(kinds::RD_ORDER_OPERATIONS, &full_scope()).unwrap();
        assert_eq!(
            operations.binds,
            vec![Some("order-1".to_owned()), Some("spec-1".to_owned()),]
        );
        let versioned = bind(kinds::RD_SPECIFICATION_VERSION, &full_scope()).unwrap();
        assert_eq!(
            versioned.binds,
            vec![
                Some("record-1".to_owned()),
                Some("company-1".to_owned()),
                Some("3".to_owned()),
            ]
        );
        let sequence = bind_guard(kinds::GUARD_ROUTING_SEQUENCE, &full_scope()).unwrap();
        assert_eq!(
            sequence.binds,
            vec![
                Some("spec-1".to_owned()),
                Some("2".to_owned()),
                Some("order-1".to_owned()),
            ]
        );
        let scoped = bind(kinds::RD_SCOPED_ORDER, &full_scope()).unwrap();
        assert_eq!(
            scoped.binds,
            vec![
                Some("record-1".to_owned()),
                Some("company-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
            ]
        );
        let selected = bind(kinds::RD_PRODUCTION_MODULE_CURRENT, &full_scope()).unwrap();
        assert_eq!(
            selected.binds,
            vec![
                Some("manufacturing".to_owned()),
                Some("assignment-1".to_owned()),
            ]
        );
        let receipt = bind(kinds::RD_COMMAND_RECEIPT, &full_scope()).unwrap();
        assert_eq!(
            receipt.binds,
            vec![
                Some("command-1".to_owned()),
                Some("manufacturing.order.reserve".to_owned()),
                Some("record-1".to_owned()),
                Some("user-1".to_owned()),
                Some("company-1".to_owned()),
            ]
        );
        let order_guard = bind_guard(kinds::GUARD_ATTACHMENT_ORDER_VERSION, &full_scope()).unwrap();
        assert_eq!(
            order_guard.binds,
            vec![
                Some("record-1".to_owned()),
                Some("company-1".to_owned()),
                Some("3".to_owned()),
            ]
        );
    }

    #[test]
    fn executive_cost_binds_keep_the_caller_order() {
        let search = bind(
            kinds::RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR_ENFORCED,
            &full_scope(),
        )
        .unwrap();
        assert_eq!(
            search.binds,
            vec![
                Some("company-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("THB".to_owned()),
                Some("1767225600000".to_owned()),
                Some("1798761600000".to_owned()),
                Some("abc".to_owned()),
                Some("abc".to_owned()),
                Some("abc".to_owned()),
                Some("abc".to_owned()),
                Some("1750000000000".to_owned()),
                Some("m-cursor-1".to_owned()),
                Some("dept-1".to_owned()),
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("role-1".to_owned()),
                Some("26".to_owned()),
            ]
        );
        let read = bind(kinds::RD_EXECUTIVE_COST_READ, &full_scope()).unwrap();
        assert_eq!(read.binds.len(), 8);
        assert_eq!(read.binds[6], Some("record-1".to_owned()));
        assert_eq!(read.binds[7], Some("26".to_owned()));
        let unscoped_department = ReadScope {
            department_id: None,
            ..full_scope()
        };
        let enforced = bind(kinds::RD_EXECUTIVE_COST_READ_ENFORCED, &unscoped_department).unwrap();
        assert_eq!(enforced.binds.len(), 12);
        assert_eq!(enforced.binds[7], None);
    }
    #[test]
    fn posting_eng_segment_assemblies_and_rejections() {
        let with_segment = |segment: &str| {
            let mut scope = full_scope();
            scope.eng_scheduled = Some(segment);
            bind(kinds::RD_POSTING_SETUP_ENTRY_ENG, &scope)
        };
        let db = with_segment(ENG_DB_SEGMENT).expect("valid db segment");
        assert_eq!(&*db.sql, ENG_DB_SQL);
        assert_eq!(db.binds.len(), 14);
        assert_eq!(db.sql.matches('?').count(), 14);
        let roster = with_segment(ENG_ROSTER_SEGMENT).expect("valid roster segment");
        assert_eq!(&*roster.sql, ENG_ROSTER_SQL);
        // Missing segment is a scope-required error.
        let mut missing = full_scope();
        missing.eng_scheduled = None;
        assert_eq!(
            bind(kinds::RD_POSTING_SETUP_ENTRY_ENG, &missing)
                .unwrap_err()
                .code,
            "MANUFACTURING_READ_SCOPE_REQUIRED"
        );
        let invalid_code = "MANUFACTURING_READ_PLAN_INVALID";
        let fence = "/*erpx-native-engineering-fence*/";
        let mut last_fp = ENG_DB_SEGMENT.to_string();
        let pos = last_fp.rfind(ENG_FP).unwrap();
        last_fp.replace_range(pos..pos + ENG_FP.len(), &"b".repeat(64));
        let mut version_mismatch_segment = ENG_DB_SEGMENT.to_string();
        let vpos = version_mismatch_segment
            .find(&format!("release-{ENG_FP}"))
            .unwrap();
        version_mismatch_segment.replace_range(
            vpos..vpos + format!("release-{ENG_FP}").len(),
            &format!("release-{}", "b".repeat(64)),
        );
        let rejections: Vec<String> = vec![
            ENG_DB_SEGMENT.replace(ENG_RUN, "0123"),
            last_fp,
            version_mismatch_segment,
            format!("{ENG_DB_SEGMENT}; SELECT 1"),
            format!("{ENG_DB_SEGMENT} OR 1=1"),
            ENG_ROSTER_SEGMENT.replacen(fence, "", 1),
            ENG_ROSTER_SEGMENT.replacen(fence, &format!("{fence}{fence}"), 1),
            ENG_DB_SEGMENT.replace("f.module_id='inventory'", "f.module_id='inventor?'"),
            ENG_DB_SEGMENT.replace(
                &format!("erpx_browser_{ENG_RUN}_h002_db"),
                &format!("erpx_browser_{}c_h002_db", &ENG_RUN[..11]),
            ),
        ];
        for segment in &rejections {
            assert_eq!(
                with_segment(segment).unwrap_err().code,
                invalid_code,
                "{segment:.80}"
            );
        }
    }
}
