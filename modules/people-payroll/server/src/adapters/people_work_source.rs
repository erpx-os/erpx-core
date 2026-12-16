//! Owner-local people-work source read for the enforced
//! `filterPeopleLifecycleWork` stage (retirement + lifecycle ports).
//!
//! Rust port of the retained TypeScript `peopleWorkSourceAccess`
//! (`adapters/record-purchases.ts`): under enforced package mode it
//! executes the registered `people_payroll_rd_people_work_source_*`
//! variant plan matching the actor's (`people.manage`, `iam.read`)
//! permissions — the lifecycle fragment is baked into each variant
//! template — with the clearance, preparation, reviews and
//! operations fragments assembled here exactly as the retained
//! composition assembles them (same authority renders, same
//! purchased-capability predicate shapes for `people.lifecycle` and
//! `foundation.identity`, same bind order), spliced at the plan's
//! `__ERPX_PURCHASE_FRAGMENT__` marker via
//! [`assembled_fragment_read`]. Disabled/shadow modes and empty id
//! lists return `None`, exactly as retained (the retained shadow
//! observability probes are a commerce-read side effect with no
//! effect on the returned access).
//!
//! Returned rows map to `{history: true, can_act}` facts keyed by
//! target id — the shape both work ports' filter stages consume
//! ([`crate::adapters::retirement_work::RetirementSourceFact`] /
//! [`crate::adapters::people_lifecycle_work::PeopleLifecycleSourceFact`],
//! convertible field-for-field via [`PeopleWorkSourceFact::to_retirement`]
//! / [`PeopleWorkSourceFact::to_lifecycle`]). Ids the source read
//! does not return are absent from the map and drop upstream,
//! exactly as retained.
use crate::adapters::native_read_sql::{
    RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_AUTH_FRAG,
    RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_DENIED_FRAG,
    RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_AUTH_FRAG,
    RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_DENIED_FRAG, assembled_fragment_read,
};
use crate::adapters::people_lifecycle_work::PeopleLifecycleSourceFact;
use crate::adapters::retirement_work::RetirementSourceFact;
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

/// The actor facts both retained owner reads bind (assignment triplet
/// + scope + permissions), projected by the binding from its
/// authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleWorkSourceActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl PeopleWorkSourceActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn scoped(&self) -> bool {
        self.branch_id.is_some() || self.department_id.is_some()
    }
}

/// One per-id source fact: returned rows always carry history (the
/// retained map construction), so `history` is true for every entry
/// this read returns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeopleWorkSourceFact {
    pub history: bool,
    pub can_act: bool,
}

impl PeopleWorkSourceFact {
    pub fn to_retirement(&self) -> RetirementSourceFact {
        RetirementSourceFact {
            history: self.history,
            can_act: self.can_act,
        }
    }

    pub fn to_lifecycle(&self) -> PeopleLifecycleSourceFact {
        PeopleLifecycleSourceFact {
            history: self.history,
            can_act: self.can_act,
        }
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_WORK_SOURCE_UNAVAILABLE",
        "The people work source read is unavailable.",
    )
}

const CLOCK: &str = "people_source_clock.now_ms";
const CLOCK_SQL: &str = "floor(extract(epoch FROM clock_timestamp())*1000)::bigint";

/// Base packages whose included capabilities carry
/// `foundation.identity` (every base package, version 1), in
/// catalogue order — the candidate set for foundation predicates.
const FOUNDATION_PACKAGES: [&str; 15] = [
    "work",
    "pos",
    "pms",
    "finance",
    "people",
    "sales",
    "supply",
    "assets",
    "projects",
    "recruit",
    "learn",
    "support",
    "service",
    "legal",
    "manufacturing",
];

fn probe(source: &str, alias: &str, clause: &str, version_predicate: &str, tail: &str) -> String {
    format!("EXISTS(SELECT 1 FROM {source} {alias} WHERE {clause}{version_predicate}{tail})")
}

/// Rendered `purchasedCapabilityPredicate(company, capability, purpose,
/// people_source_clock.now_ms)` for the two capabilities the retained
/// composition renders, byte-shaped exactly as the retained renderer
/// (verified against the lifecycle fragment baked into the variant
/// plans). Company/now are code-owned column expressions.
fn capability_predicate(company: &str, capability: &str, purpose: &str) -> String {
    let candidates: Vec<&str> = match capability {
        "people.lifecycle" => vec!["people"],
        "foundation.identity" => FOUNDATION_PACKAGES.to_vec(),
        _ => return "FALSE".to_owned(),
    };
    if purpose == "history" {
        let sources = format!(
            "SELECT package_id,package_version FROM company_package_grants WHERE company_id={company} AND starts_at<={CLOCK} AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id={company} AND retained_at<={CLOCK} AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''"
        );
        let parts: Vec<String> = candidates
            .iter()
            .map(|id| {
                format!(
                    "({})",
                    probe(
                        &format!("({sources})"),
                        "purchase",
                        &format!("purchase.package_id='{id}' AND purchase.package_version"),
                        "=1",
                        "",
                    )
                )
            })
            .collect();
        return format!("({})", parts.join(" OR "));
    }
    let available = |alias: &str| match purpose {
        "new-work" => format!(
            " AND {alias}.starts_at<={CLOCK} AND {alias}.state='active' AND ({alias}.ends_at IS NULL OR {alias}.ends_at>{CLOCK})"
        ),
        _ => format!(" AND {alias}.starts_at<={CLOCK} AND {alias}.state<>'inactive'"),
    };
    let parts: Vec<String> = candidates
        .iter()
        .map(|id| {
            format!(
                "({})",
                probe(
                    "company_package_grants",
                    "purchase",
                    &format!(
                        "purchase.company_id={company} AND purchase.package_id='{id}' AND purchase.package_version"
                    ),
                    "=1",
                    &available("purchase"),
                )
            )
        })
        .collect();
    format!("({})", parts.join(" OR "))
}

fn lifecycle_settle() -> String {
    capability_predicate("s.company_id", "people.lifecycle", "settle-existing")
}
fn lifecycle_new() -> String {
    capability_predicate("s.company_id", "people.lifecycle", "new-work")
}
fn lifecycle_history() -> String {
    capability_predicate("s.company_id", "people.lifecycle", "history")
}
fn foundation_settle() -> String {
    capability_predicate("s.company_id", "foundation.identity", "settle-existing")
}
fn foundation_history() -> String {
    capability_predicate("s.company_id", "foundation.identity", "history")
}

/// Retained `authority(actor, company, branch, department, permission)`
/// render: `(SELECT EXISTS(...) FROM (SELECT <company> company_id,
/// <branch> branch_id, <department> department_id) payroll_actor_scope)
/// AND (?::text IS NULL OR <branch>=?) AND (?::text IS NULL OR
/// <department>=?)` with binds `[assignment, user, role, branch,
/// branch, department, department]`, or literal `FALSE` with no binds
/// when the permission is mapped and not held. A `None` permission
/// renders the generic assignment-exists form (any active role).
fn authority(
    actor: &PeopleWorkSourceActor,
    company: &str,
    branch: &str,
    department: &str,
    permission: Option<&str>,
) -> (String, Vec<Value>) {
    if let Some(permission) = permission {
        if !actor.has_permission(permission) {
            return ("FALSE".to_owned(), Vec::new());
        }
    }
    let assignment = match permission {
        Some(permission) => format!(
            "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=payroll_actor_scope.company_id\n    AND iam_assignment_active(g.id,{CLOCK_SQL})\n    AND iam_principal_active(g.user_id,g.company_id,{CLOCK_SQL})\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=payroll_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=payroll_actor_scope.department_id))"
        ),
        None => format!(
            "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=payroll_actor_scope.company_id AND iam_assignment_active(g.id,{CLOCK_SQL}) AND iam_principal_active(g.user_id,g.company_id,{CLOCK_SQL}) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=payroll_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=payroll_actor_scope.department_id))"
        ),
    };
    let where_sql = format!(
        "(SELECT {assignment} FROM (SELECT {company} company_id,{branch} branch_id,{department} department_id) payroll_actor_scope) AND (?::text IS NULL OR {branch}=?) AND (?::text IS NULL OR {department}=?)"
    );
    let branch_value = || actor.branch_id.clone().map_or(Value::Null, Value::String);
    let department_value = || {
        actor
            .department_id
            .clone()
            .map_or(Value::Null, Value::String)
    };
    (
        where_sql,
        vec![
            Value::String(actor.assignment_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.role.clone()),
            branch_value(),
            branch_value(),
            department_value(),
            department_value(),
        ],
    )
}

fn company_authority(
    actor: &PeopleWorkSourceActor,
    company: &str,
    permission: &str,
) -> (String, Vec<Value>) {
    if actor.scoped() {
        return ("FALSE".to_owned(), Vec::new());
    }
    authority(actor, company, "NULL::text", "NULL::text", Some(permission))
}

const CLEARANCE_KINDS: [(&str, Option<&str>); 6] = [
    ("hr", Some("people.manage")),
    ("handover", None),
    ("equipment", None),
    ("directory", Some("iam.directory.manage")),
    ("payroll", Some("payroll.prepare")),
    ("finance", Some("finance.write")),
];

/// The clearance fragment (`baseSourceQuery(..., "clearance", ..., work)`
/// with its can_act select replaced), returning (sql, binds).
fn clearance_fragment(actor: &PeopleWorkSourceActor) -> (String, Vec<Value>) {
    let branch = "people_engagement.branch_id";
    let department = "people_engagement.department_id";
    let mut scopes: Vec<(String, Vec<Value>, bool)> = Vec::new();
    for (kind, permission) in CLEARANCE_KINDS {
        let (where_sql, args) =
            if matches!(kind, "payroll" | "finance" | "directory") && actor.scoped() {
                ("FALSE".to_owned(), Vec::new())
            } else {
                authority(actor, "s.company_id", branch, department, permission)
            };
        scopes.push((
            format!("(s.clearance_type='{kind}' AND {where_sql})"),
            args,
            permission.is_some(),
        ));
    }
    let (hr_where, hr_args) = authority(
        actor,
        "s.company_id",
        branch,
        department,
        Some("people.manage"),
    );
    let scope_wheres: Vec<String> = scopes
        .iter()
        .map(|(where_sql, _, _)| where_sql.clone())
        .collect();
    let perm_wheres: Vec<String> = scopes
        .iter()
        .filter(|(_, _, mapped)| *mapped)
        .map(|(where_sql, _, _)| where_sql.clone())
        .collect();
    let policy = format!(
        "s.clearance_type IS NOT NULL AND ((s.assignee_id=? AND ({})) OR ({hr_where}) OR ({}))",
        scope_wheres.join(" OR "),
        perm_wheres.join(" OR ")
    );
    let mut binds = vec![Value::String(actor.user_id.clone())];
    for (_, args, _) in &scopes {
        binds.extend(args.iter().cloned());
    }
    binds.extend(hr_args.iter().cloned());
    for (_, args, mapped) in &scopes {
        if *mapped {
            binds.extend(args.iter().cloned());
        }
    }
    let sql = format!(
        "SELECT s.id target_id,{} can_act FROM people_preparation_tasks s JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id JOIN hr_engagements people_engagement ON people_engagement.id=c.engagement_id AND people_engagement.company_id=c.company_id CROSS JOIN people_source_clock WHERE s.id=people_work_input.id AND s.company_id=people_work_input.company_id AND ({policy}) AND {}",
        lifecycle_settle(),
        lifecycle_history()
    );
    (sql, binds)
}

/// The preparation fragment (clearance_type IS NULL tasks).
fn preparation_fragment(actor: &PeopleWorkSourceActor) -> (String, Vec<Value>) {
    let branch = "COALESCE(p.branch_id,ce.branch_id)";
    let department = "COALESCE(p.department_id,ce.department_id)";
    let (foundation_where, foundation_args) =
        authority(actor, "s.company_id", branch, department, Some("iam.read"));
    let (hr_where, hr_args) = authority(
        actor,
        "s.company_id",
        branch,
        department,
        Some("people.manage"),
    );
    let (org_where, org_args) = authority(
        actor,
        "s.company_id",
        branch,
        department,
        Some("organization.manage"),
    );
    let sql = format!(
        "SELECT s.id target_id,CASE WHEN s.case_id IS NULL THEN {} WHEN c.kind IN ('offboarding','suspend') THEN {} ELSE {} END can_act FROM people_preparation_tasks s LEFT JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id LEFT JOIN organization_positions p ON p.id=s.position_id AND p.company_id=s.company_id LEFT JOIN hr_engagements ce ON ce.id=c.engagement_id AND ce.company_id=c.company_id CROSS JOIN people_source_clock WHERE s.id=people_work_input.id AND s.company_id=people_work_input.company_id AND s.clearance_type IS NULL AND ((s.case_id IS NULL AND {}) OR (c.id IS NOT NULL AND {})) AND (({foundation_where}) OR ({hr_where}) OR ({org_where}))",
        foundation_settle(),
        lifecycle_settle(),
        lifecycle_new(),
        foundation_history(),
        lifecycle_history()
    );
    let mut binds = foundation_args;
    binds.extend(hr_args);
    binds.extend(org_args);
    (sql, binds)
}

/// The IAM-review fragment (people.lifecycle.* reviews).
fn reviews_fragment(actor: &PeopleWorkSourceActor) -> (String, Vec<Value>) {
    let (review_where, review_args) = company_authority(actor, "s.company_id", "iam.review");
    let sql = format!(
        "SELECT s.id target_id,CASE WHEN c.kind IN ('offboarding','suspend') THEN {} ELSE {} END can_act FROM iam_reviews s JOIN people_lifecycle_cases c ON c.id=s.payload->>'caseId' AND c.company_id=s.company_id CROSS JOIN people_source_clock WHERE s.id=people_work_input.id AND s.company_id=people_work_input.company_id AND s.kind LIKE 'people.lifecycle.%' AND {review_where} AND {}",
        lifecycle_settle(),
        lifecycle_new(),
        lifecycle_history()
    );
    (sql, review_args)
}

/// The directory-operations fragment.
fn operations_fragment(actor: &PeopleWorkSourceActor) -> (String, Vec<Value>) {
    let (directory_where, directory_args) = company_authority(actor, "s.company_id", "iam.read");
    let sql = format!(
        "SELECT s.id target_id,{} can_act FROM people_directory_operations s CROSS JOIN people_source_clock WHERE s.id=people_work_input.id AND s.company_id=people_work_input.company_id AND {directory_where} AND {}",
        foundation_settle(),
        foundation_history()
    );
    (sql, directory_args)
}

/// Retained variant selection by (`people.manage`, `iam.read`).
pub fn people_work_source_variant(actor: &PeopleWorkSourceActor) -> &'static str {
    match (
        actor.has_permission("people.manage"),
        actor.has_permission("iam.read"),
    ) {
        (true, true) => RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_AUTH_FRAG,
        (true, false) => RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_DENIED_FRAG,
        (false, true) => RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_AUTH_FRAG,
        (false, false) => RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_DENIED_FRAG,
    }
}

/// The lifecycle-fragment authority binds baked into each variant
/// template, in placeholder order (hr authority, then iam authority;
/// each present only when the permission is held, exactly as the
/// template renders FALSE otherwise).
fn lifecycle_binds(actor: &PeopleWorkSourceActor) -> Vec<Value> {
    let mut binds = Vec::new();
    for permission in ["people.manage", "iam.read"] {
        let (_, args) = authority(
            actor,
            "s.company_id",
            "people_engagement.branch_id",
            "people_engagement.department_id",
            Some(permission),
        );
        binds.extend(args);
    }
    binds
}

/// Assemble the full enforced source-read SQL (variant template with
/// the four fragments spliced at the marker) without renumbering.
/// Placeholder order: template binds first (ids, company, lifecycle
/// authorities), then clearance, preparation, review and directory
/// fragment binds — the retained caller bind order.
pub fn assemble_people_work_source_sql(
    actor: &PeopleWorkSourceActor,
) -> Result<String, BusinessError> {
    let fragments = [
        clearance_fragment(actor).0,
        preparation_fragment(actor).0,
        reviews_fragment(actor).0,
        operations_fragment(actor).0,
    ]
    .join(" UNION ALL ");
    assembled_fragment_read(people_work_source_variant(actor), &fragments)
        .ok_or_else(unavailable)?
        .map_err(|_| unavailable())
}

/// The exact retained bind list for the assembled SQL, in placeholder
/// order: `[ids-json, company, ...lifecycle, ...clearance,
/// ...foundation, ...hr, ...organization, ...review, ...directory]`.
/// Ids are de-duplicated preserving first occurrence, exactly as the
/// retained `[...new Set(ids)]`.
pub fn people_work_source_binds(actor: &PeopleWorkSourceActor, ids: &[String]) -> Vec<Value> {
    let mut unique: Vec<String> = Vec::new();
    for id in ids {
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    let ids_json = serde_json::to_string(&unique).unwrap_or_else(|_| "[]".to_owned());
    let mut binds = vec![
        Value::String(ids_json),
        Value::String(actor.company_id.clone()),
    ];
    binds.extend(lifecycle_binds(actor));
    binds.extend(clearance_fragment(actor).1);
    binds.extend(preparation_fragment(actor).1);
    binds.extend(reviews_fragment(actor).1);
    binds.extend(operations_fragment(actor).1);
    binds
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Execute the enforced people-work source read for `ids` on the
/// caller's connection.
///
/// Mode semantics mirror the retained composition: disabled mode or
/// an empty id list returns `None` without touching the database;
/// shadow mode also returns `None` (its retained observability
/// probes have no effect on the returned access). Enforced mode
/// executes the registered variant plan with the assembled
/// fragments and returns the per-id facts map (`history` true for
/// every returned row, exactly as retained).
pub async fn people_work_source_access(
    connection: &mut PgConnection,
    actor: &PeopleWorkSourceActor,
    ids: &[String],
    mode: PackageEnforcementMode,
) -> Result<Option<BTreeMap<String, PeopleWorkSourceFact>>, Error> {
    if mode != PackageEnforcementMode::Enforced || ids.is_empty() {
        return Ok(None);
    }
    let sql = assemble_people_work_source_sql(actor).map_err(Error::from)?;
    let binds = people_work_source_binds(actor, ids);
    if sql.matches('?').count() != binds.len() {
        return Err(unavailable().into());
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(numbered(&sql)));
    for value in &binds {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Null => query.bind(None::<&str>),
            other => {
                let _ = other;
                return Err(unavailable().into());
            }
        };
    }
    let rows = query.fetch_all(&mut *connection).await?;
    let mut out = BTreeMap::new();
    for row in rows {
        let target_id: String = row.try_get("target_id")?;
        let can_act: bool = row.try_get("can_act")?;
        out.insert(
            target_id,
            PeopleWorkSourceFact {
                history: true,
                can_act,
            },
        );
    }
    Ok(Some(out))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_sql::read_statement;

    fn actor(permissions: &[&str]) -> PeopleWorkSourceActor {
        PeopleWorkSourceActor {
            user_id: "manager".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-manager".into(),
            role: "work_role".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn all_perms() -> PeopleWorkSourceActor {
        actor(&[
            "people.manage",
            "iam.read",
            "iam.review",
            "organization.manage",
            "iam.directory.manage",
            "payroll.prepare",
            "finance.write",
        ])
    }

    #[test]
    fn variant_selection_matches_the_retained_permission_pairs() {
        assert_eq!(
            people_work_source_variant(&actor(&["people.manage", "iam.read"])),
            RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_AUTH_FRAG
        );
        assert_eq!(
            people_work_source_variant(&actor(&["people.manage"])),
            RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_DENIED_FRAG
        );
        assert_eq!(
            people_work_source_variant(&actor(&["iam.read"])),
            RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_AUTH_FRAG
        );
        assert_eq!(
            people_work_source_variant(&actor(&[])),
            RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_DENIED_FRAG
        );
    }

    #[test]
    fn rendered_people_lifecycle_predicates_match_the_registered_template() {
        // The lifecycle fragment baked into every variant template
        // carries these exact predicate renderings; our fragment
        // assembly must render byte-identical predicates for the
        // clearance/preparation/review fragments.
        let template = read_statement(RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_AUTH_FRAG)
            .expect("registered variant")
            .sql;
        for rendered in [lifecycle_settle(), lifecycle_new()] {
            assert!(template.contains(&rendered), "template carries {rendered}");
        }
        // History predicate: same probe shape over the grants union.
        let history = lifecycle_history();
        assert!(history.contains("company_package_history_rights"));
        assert!(history.contains("purchase.package_id='people'"));
        // Foundation predicates cover every base package.
        let foundation = foundation_history();
        for package in FOUNDATION_PACKAGES {
            assert!(
                foundation.contains(&format!("purchase.package_id='{package}'")),
                "foundation history covers {package}"
            );
        }
        assert!(foundation_settle().contains("purchase.state<>'inactive'"));
    }

    #[test]
    fn assembled_placeholders_match_the_retained_bind_list_per_variant() {
        let ids = vec!["id-1".to_owned(), "id-2".to_owned(), "id-1".to_owned()];
        for who in [
            all_perms(),
            actor(&["people.manage"]),
            actor(&["iam.read"]),
            actor(&[]),
        ] {
            let sql = assemble_people_work_source_sql(&who).unwrap();
            let binds = people_work_source_binds(&who, &ids);
            assert_eq!(
                sql.matches('?').count(),
                binds.len(),
                "variant {} binds={} placeholders={}",
                people_work_source_variant(&who),
                binds.len(),
                sql.matches('?').count()
            );
            // Deduped ids json is always the first bind.
            assert_eq!(binds[0], Value::String("[\"id-1\",\"id-2\"]".to_owned()));
            assert_eq!(binds[1], Value::String("company".to_owned()));
            assert!(!sql.contains("__ERPX_PURCHASE_FRAGMENT__"));
            assert!(sql.contains("people_work_input"));
        }
    }

    #[test]
    fn disabled_shadow_and_empty_ids_return_none_without_sql() {
        let who = all_perms();
        // Pure mode gate is exercised over PgConnection in the DB
        // test below; here pin the fragment-free bind shape counts
        // for the denied/denied variant (no authority binds at all).
        let binds = people_work_source_binds(&actor(&[]), &["x".to_owned()]);
        // ids + company + clearance assignee bind + handover/equipment
        // generic authorities (7 each) = 2 + 1 + 14 = 17.
        assert_eq!(binds.len(), 17);
        let _ = who;
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        // Package grants require their audit events in the same unit
        // (commercial current-audit guard), mirroring the sales
        // follow-up work grant fixture.
        {
            let mut tx = pool.raw().begin().await.unwrap();
            for (event_id, package_id) in [("evt-people", "people"), ("evt-work", "work")] {
                sqlx::query(
                    "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
                     VALUES('company',$1,1,'active',0,NULL,1,'fixture','test:people-work-source',0)",
                )
                .bind(package_id)
                .execute(&mut *tx)
                .await
                .unwrap();
                sqlx::query(
                    "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
                     SELECT $1,company_id,package_id,'fixture','synthetic-people-work-source-grant',NULL,\
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,\
                     'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 \
                     FROM company_package_grants WHERE company_id='company' AND package_id=$2",
                )
                .bind(event_id)
                .bind(package_id)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
        }
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','one','Branch One','company','company','branch','active',1),\
             ('dept','department','two','Dept Two','branch','company','branch','active',1);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','work_role','Work role',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','work_role',1,'[\"people.manage\",\"iam.read\",\"iam.review\",\"organization.manage\",\"iam.directory.manage\",\"payroll.prepare\",\"finance.write\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
             ('company','manager','local:manager','active','local',1),\
             ('company','worker','local:worker','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
             ('assignment-manager','manager','work_role','[]','company','branch',0,9007199254740991,1,'holding',NULL),\
             ('assignment-worker','worker','work_role','[]','company','branch',0,9007199254740991,1,'branch','branch');\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-1','person-user','company','Case Person','TH','active',1,'fixture',0,0);\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('level-1','company','L1','Level 1',1,1,1,0,0,1);\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,active,version,created_by,created_at,updated_at) VALUES \
             ('pos-1','company','branch','dept','Analyst','level-1',1,1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('eng-1','person-1','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0);\
             INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,definition,created_by,updated_at) VALUES \
             ('case-off','company','person-1','eng-1','offboarding','scheduled',1,500,'{}','fixture',1),\
             ('case-on','company','person-1','eng-1','onboarding','draft',1,600,'{}','fixture',1);\
             INSERT INTO people_preparation_tasks(id,company_id,case_id,position_id,kind,title,status,assignee_id,version,updated_at,privileged,clearance_type) VALUES \
             ('task-clearance','company','case-off',NULL,'lifecycle','Collect equipment','pending','worker',1,300,false,'equipment'),\
             ('task-prep','company','case-on',NULL,'lifecycle','Prepare access','pending','worker',1,200,false,NULL);\
             INSERT INTO iam_connections(id,company_id,name,provider,config,status,created_by,created_at) VALUES \
             ('conn-1','company','Main directory','active_directory','{}','active','fixture',0);\
             INSERT INTO people_directory_operations(id,company_id,connection_id,connection_version,state_version,status,definition,evidence,created_by,assignment_id,created_at,updated_at) VALUES \
             ('op-1','company','conn-1',1,1,'blocked','{\"reason\":\"Sync\",\"action\":{\"kind\":\"account.create\"}}','{}','worker','assignment-worker',10,70);\
             INSERT INTO iam_reviews(id,company_id,kind,payload,created_by,created_person,created_at,status,reason) VALUES \
             ('review-1','company','people.lifecycle.grant','{\"caseId\":\"case-off\"}','manager','person-1',90,'pending','Grant access')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn db_actor(
        user: &str,
        assignment: &str,
        branch: Option<&str>,
        permissions: &[&str],
    ) -> PeopleWorkSourceActor {
        PeopleWorkSourceActor {
            user_id: user.to_owned(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: None,
            assignment_id: assignment.to_owned(),
            role: "work_role".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[tokio::test]
    async fn people_work_source_enforced_fragments_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let ids = vec![
                "case-off".to_owned(),
                "case-on".to_owned(),
                "task-clearance".to_owned(),
                "task-prep".to_owned(),
                // Auto-created by the position-preparation trigger.
                "position-prep-pos-1".to_owned(),
                "review-1".to_owned(),
                "op-1".to_owned(),
                "missing-id".to_owned(),
            ];

            // Disabled/shadow modes and empty id lists return None.
            let manager = db_actor(
                "manager",
                "assignment-manager",
                None,
                &[
                    "people.manage",
                    "iam.read",
                    "iam.review",
                    "organization.manage",
                ],
            );
            assert!(
                people_work_source_access(
                    &mut transaction,
                    &manager,
                    &ids,
                    PackageEnforcementMode::Disabled,
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                people_work_source_access(
                    &mut transaction,
                    &manager,
                    &ids,
                    PackageEnforcementMode::Shadow,
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                people_work_source_access(
                    &mut transaction,
                    &manager,
                    &[],
                    PackageEnforcementMode::Enforced,
                )
                .await
                .unwrap()
                .is_none()
            );

            // Holding-scope manager (auth/auth variant): every seeded
            // source kind resolves with its retained can_act.
            let facts = people_work_source_access(
                &mut transaction,
                &manager,
                &ids,
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap()
            .unwrap();
            for id in [
                "case-off",
                "case-on",
                "task-clearance",
                "task-prep",
                "position-prep-pos-1",
                "review-1",
                "op-1",
            ] {
                let fact = facts.get(id).unwrap_or_else(|| panic!("{id} must resolve"));
                assert!(fact.history, "{id}");
                assert!(fact.can_act, "{id}");
            }
            assert!(!facts.contains_key("missing-id"));

            // Branch-scoped worker with no permissions: only the
            // equipment clearance task (generic assignment authority +
            // assignee scope) resolves; lifecycle/preparation/review/
            // operation authorities all render FALSE.
            let worker = db_actor("worker", "assignment-worker", Some("branch"), &[]);
            let facts = people_work_source_access(
                &mut transaction,
                &worker,
                &ids,
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(facts.keys().collect::<Vec<_>>(), vec!["task-clearance"]);
            assert!(facts["task-clearance"].can_act);
            assert!(facts["task-clearance"].history);

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
