//! Native-owned Projects canonical read-head contract (read-tail r19 follow-up).
//!
//! The canonical projection heads (`read-tail-r23/r32/r37-r40/r45`), the
//! evaluation visibility predicates and the record-purchase identity/relevance
//! fragments were the remaining non-lock fixed read fragments in the
//! TypeScript adapters. Their exact templates now live in this owner's JSON
//! contract, bound into Rust with `include_str!` and imported by the
//! TypeScript adapters. Callers supply only closed alias, relation, gap and
//! bind slots; every fragment stays read-only inside the caller's
//! already-open unit. The lock-bearing remainder (10 fragments) is not part
//! of this contract and stays at its owners; verified fragment-by-fragment
//! to be purely lock semantics, so no lock relaxation is made here:
//! - package-obligations (3): settlement sources. Row-source prefix,
//!   receipt-event proof and fact-union arm carry no lock clause; consumers
//!   must first run `lockProjectPackageObligationSources`, which takes the
//!   native `PROJECTS_LOCK_PACKAGE_OBLIGATIONS` LOCK TABLE ... IN SHARE MODE
//!   lock (14 tables incl. command_receipts) plus the Operations task
//!   settlement locks, records the database/company pair, and reads assert
//!   that gate (`PROJECT_PACKAGE_OBLIGATION_SOURCE_REQUIRED`) before running.
//! - social-purchase-sources (5): members-share sources. Members image,
//!   project/task purchase sources, viewer policy and attachment source
//!   carry no lock clause; consumers must first take
//!   `projectSocialSourceReadLocks` / `projectSocialAttachmentSourceReadLocks`,
//!   emitting native LOCK TABLE staff_projects,staff_project_members in
//!   SHARE MODE / SHARE ROW EXCLUSIVE MODE respectively.
//! - scheduled-tasks (2): alert-scope predicates (pending-approval
//!   recipient witness, assignment-viewer witness). Only evaluated inside
//!   `withProjectTaskAlert`'s owned transaction, after the native
//!   `PROJECTS_LOCK_ALERT_SOURCE` FOR UPDATE OF t row pin on the queued task
//!   plus project/assignment FOR SHARE locks, purchase boundaries and
//!   deferred effects, with image/authority rechecked before commit
//!   (409 source-changed / 403 authority-changed). Moving any of the 10
//!   into this lock-free contract, or relaxing a prerequisite lock, needs
//!   an explicit instruction and a snapshot-isolation re-proof.

/// Native-owned canonical read-head contract bytes.
pub const CANONICAL_READ_HEADS_JSON: &str = include_str!("canonical-read-heads.json");

#[derive(serde::Deserialize)]
struct CanonicalReadHeads {
    #[serde(rename = "assignmentAuthorityRead")]
    assignment_authority_read: String,
    #[serde(rename = "purchaseSourceHead")]
    purchase_source_head: String,
    #[serde(rename = "notExistsRow")]
    not_exists_row: String,
    #[serde(rename = "factUnionMilestoneTail")]
    fact_union_milestone_tail: String,
    #[serde(rename = "factUnionTaskTail")]
    fact_union_task_tail: String,
    #[serde(rename = "factUnionArm")]
    fact_union_arm: String,
    #[serde(rename = "memberExists")]
    member_exists: String,
    #[serde(rename = "evidenceHead")]
    evidence_head: String,
    #[serde(rename = "scopeBind")]
    scope_bind: String,
    #[serde(rename = "pointRead")]
    point_read: String,
    #[serde(rename = "selectProjectionFrom")]
    select_projection_from: String,
    #[serde(rename = "selectBody")]
    select_body: String,
    #[serde(rename = "evaluationCurrent")]
    evaluation_current: String,
    #[serde(rename = "evaluationVisibleHead")]
    evaluation_visible_head: String,
    #[serde(rename = "recordNativeIdentity")]
    record_native_identity: String,
    #[serde(rename = "recordRelevantExists")]
    record_relevant_exists: String,
}

static HEADS: std::sync::OnceLock<CanonicalReadHeads> = std::sync::OnceLock::new();

fn heads() -> &'static CanonicalReadHeads {
    HEADS.get_or_init(|| {
        serde_json::from_str(CANONICAL_READ_HEADS_JSON)
            .expect("projects canonical read-head SQL contract must be valid JSON")
    })
}

fn fill(template: &str, slot: &str, value: &str) -> String {
    template.replace(slot, value)
}

/// Render the assignment-authority read for one closed alias/permission pair.
pub fn assignment_authority_read(assignment: &str, gap: &str, scope: &str) -> String {
    fill(
        &fill(
            &fill(&heads().assignment_authority_read, "{assignment}", assignment),
            "{gap}",
            gap,
        ),
        "{scope}",
        scope,
    )
}

/// Render the purchase-source head for one closed clock/alias/projection.
pub fn purchase_source_head(clock_cte: &str, projection: &str, alias: &str, clock: &str) -> String {
    fill(
        &fill(
            &fill(
                &fill(&heads().purchase_source_head, "{clockCte}", clock_cte),
                "{projection}",
                projection,
            ),
            "{alias}",
            alias,
        ),
        "{clock}",
        clock,
    )
}

/// Render the NOT EXISTS row witness for one closed relation/alias/predicate.
pub fn not_exists_row(relation: &str, alias: &str, predicate: &str) -> String {
    fill(
        &fill(
            &fill(&heads().not_exists_row, "{relation}", relation),
            "{alias}",
            alias,
        ),
        "{predicate}",
        predicate,
    )
}

/// Frozen milestone fact-union tail.
pub fn fact_union_milestone_tail() -> &'static str {
    &heads().fact_union_milestone_tail
}

/// Render the task fact-union tail for one closed task source.
pub fn fact_union_task_tail(tasks: &str) -> String {
    fill(&heads().fact_union_task_tail, "{tasks}", tasks)
}

/// Render one fact-union arm from its closed kind/head/tail.
pub fn fact_union_arm(kind: &str, head: &str, tail: &str) -> String {
    fill(
        &fill(
            &fill(&heads().fact_union_arm, "{kind}", kind),
            "{head}",
            head,
        ),
        "{tail}",
        tail,
    )
}

/// Render the member-exists witness for one closed gap/aliases/id/user.
pub fn member_exists(gap: &str, member: &str, project: &str, id: &str, user: &str) -> String {
    fill(
        &fill(
            &fill(
                &fill(&fill(&heads().member_exists, "{gap}", gap), "{member}", member),
                "{project}",
                project,
            ),
            "{id}",
            id,
        ),
        "{user}",
        user,
    )
}

/// Render one executive evidence projection head.
pub fn evidence_head(alias: &str, columns: &str) -> String {
    fill(
        &fill(&heads().evidence_head, "{alias}", alias),
        "{columns}",
        columns,
    )
}

/// Render the scope-bind projection for one closed column list and suffix.
pub fn scope_bind(columns: &str, suffix: &str) -> String {
    fill(
        &fill(&heads().scope_bind, "{columns}", columns),
        "{suffix}",
        suffix,
    )
}

/// Render the aliased staff_projects point read for one closed shape/scope.
#[allow(clippy::too_many_arguments)]
pub fn point_read(
    prefix: &str,
    head: &str,
    head_gap: &str,
    where_gap: &str,
    before_and: &str,
    after_and: &str,
    scope: &str,
    suffix: &str,
) -> String {
    fill(
        &fill(
            &fill(
                &fill(
                    &fill(
                        &fill(
                            &fill(
                                &fill(&heads().point_read, "{prefix}", prefix),
                                "{head}",
                                head,
                            ),
                            "{headGap}",
                            head_gap,
                        ),
                        "{whereGap}",
                        where_gap,
                    ),
                    "{beforeAnd}",
                    before_and,
                ),
                "{afterAnd}",
                after_and,
            ),
            "{scope}",
            scope,
        ),
        "{suffix}",
        suffix,
    )
}

/// Render the universal projection-from head.
pub fn select_projection_from(columns: &str, from: &str) -> String {
    fill(
        &fill(&heads().select_projection_from, "{columns}", columns),
        "{from}",
        from,
    )
}

/// Render the staff_projects by-reference head for one closed shape.
#[cfg(test)]
pub fn staff_project_by_ref_head(
    columns: &str,
    alias: &str,
    ref_id: &str,
    ref_company: &str,
    where_gap: &str,
    and_gap: &str,
) -> String {
    format!(
        "{}{}WHERE {}.id={}{}AND {}.company_id={}",
        select_projection_from(columns, &format!("staff_projects {alias}")),
        where_gap,
        alias,
        ref_id,
        and_gap,
        alias,
        ref_company
    )
}

/// Render the bare projection head for one closed body.
pub fn select_body(body: &str) -> String {
    fill(&heads().select_body, "{body}", body)
}

/// Render the evaluation current-assignment predicate for one viewer alias.
pub fn evaluation_current(viewer: &str) -> String {
    fill(&heads().evaluation_current, "{viewer}", viewer)
}

/// Render the evaluation visible-source head for one source/viewer pair.
pub fn evaluation_visible_head(sources: &str, viewer: &str) -> String {
    fill(
        &fill(&heads().evaluation_visible_head, "{sources}", sources),
        "{viewer}",
        viewer,
    )
}

/// Render the record native-source identity probe.
pub fn record_native_identity(sources: &str, alias: &str, predicate: &str) -> String {
    fill(
        &fill(
            &fill(&heads().record_native_identity, "{sources}", sources),
            "{alias}",
            alias,
        ),
        "{predicate}",
        predicate,
    )
}

/// Render the record relevance staff-task exists predicate for one id slot.
pub fn record_relevant_exists(id: &str) -> String {
    fill(&heads().record_relevant_exists, "{id}", id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASSIGNMENT_AUTHORITY_READ: &str = "SELECT {assignment} allowed FROM{gap}{scope}";
    const PURCHASE_SOURCE_HEAD: &str = "{clockCte} SELECT {projection} FROM staff_projects {alias} CROSS JOIN {clock} WHERE ";
    const NOT_EXISTS_ROW: &str = "NOT EXISTS(SELECT 1 FROM {relation} {alias} WHERE {predicate})";
    const FACT_UNION_ARM: &str = "UNION ALL SELECT '{kind}',{head}\n {tail}";
    const MEMBER_EXISTS: &str = "EXISTS({gap}SELECT 1 FROM staff_project_members {member} WHERE {member}.project_id={project}.{id} AND {member}.user_id={user})";
    const EVIDENCE_HEAD: &str = "SELECT {alias}.id,{alias}.project_id,p.title project_title,{columns}";
    const SCOPE_BIND: &str = "(SELECT {columns}){suffix}";
    const POINT_READ: &str = "{prefix}SELECT {head}{headGap}FROM staff_projects p{whereGap}WHERE p.id=? AND p.company_id=?{beforeAnd}AND{afterAnd}{scope}{suffix}";
    const SELECT_PROJECTION_FROM: &str = "SELECT {columns} FROM {from}";
    const SELECT_BODY: &str = "SELECT {body}";
    const EVALUATION_VISIBLE_HEAD: &str = "SELECT 1 FROM ({sources}) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN {viewer}";
    const RECORD_NATIVE_IDENTITY: &str = "SELECT 1 FROM ({sources}) {alias} WHERE {predicate}";
    const RECORD_RELEVANT_EXISTS: &str = "EXISTS(SELECT 1 FROM staff_tasks owned_task WHERE owned_task.id={id} AND owned_task.project_id IS NOT NULL)";

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_fragments() {
        assert_eq!(heads().assignment_authority_read, ASSIGNMENT_AUTHORITY_READ);
        assert_eq!(heads().purchase_source_head, PURCHASE_SOURCE_HEAD);
        assert_eq!(heads().not_exists_row, NOT_EXISTS_ROW);
        assert_eq!(heads().fact_union_arm, FACT_UNION_ARM);
        assert_eq!(heads().member_exists, MEMBER_EXISTS);
        assert_eq!(heads().evidence_head, EVIDENCE_HEAD);
        assert_eq!(heads().scope_bind, SCOPE_BIND);
        assert_eq!(heads().point_read, POINT_READ);
        assert_eq!(heads().select_projection_from, SELECT_PROJECTION_FROM);
        assert_eq!(heads().select_body, SELECT_BODY);
        assert_eq!(heads().evaluation_visible_head, EVALUATION_VISIBLE_HEAD);
        assert_eq!(heads().record_native_identity, RECORD_NATIVE_IDENTITY);
        assert_eq!(heads().record_relevant_exists, RECORD_RELEVANT_EXISTS);
        assert_eq!(
            fact_union_milestone_tail().matches("SELECT ").count(),
            1
        );
        assert_eq!(fact_union_task_tail("T").matches("SELECT ").count(), 1);
        assert_eq!(fact_union_task_tail("T"), "OR (t.state='completed' AND NOT EXISTS(SELECT 1 FROM staff_project_task_packages binding JOIN staff_project_milestones m ON m.id=binding.milestone_id\n WHERE binding.task_id=t.id AND binding.company_id=t.company_id AND binding.project_id=t.project_id AND m.project_id=t.project_id AND m.company_id=t.company_id))\n FROM (T) t CROSS JOIN scope LEFT JOIN projects p ON p.id=t.project_id WHERE scope.is_base AND t.company_id=scope.company_id AND t.project_id IS NOT NULL");
        assert_eq!(
            assignment_authority_read("A", " ", "S"),
            "SELECT A allowed FROM S"
        );
        assert_eq!(
            purchase_source_head("CTE", "1", "p", "clock"),
            "CTE SELECT 1 FROM staff_projects p CROSS JOIN clock WHERE "
        );
        assert_eq!(
            not_exists_row("r", "b", "b.id=t.id"),
            "NOT EXISTS(SELECT 1 FROM r b WHERE b.id=t.id)"
        );
        assert_eq!(
            member_exists("", "pm", "t", "project_id", "?"),
            "EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=t.project_id AND pm.user_id=?)"
        );
        assert_eq!(
            evidence_head("m", "m.title"),
            "SELECT m.id,m.project_id,p.title project_title,m.title"
        );
        assert_eq!(
            scope_bind("?::text company_id", " record"),
            "(SELECT ?::text company_id) record"
        );
        assert_eq!(
            point_read("EXISTS(", "1", " ", " ", " ", " ", "__SCOPE__", ")"),
            "EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=? AND p.company_id=? AND __SCOPE__)"
        );
        assert_eq!(
            select_projection_from("1", "staff_projects"),
            "SELECT 1 FROM staff_projects"
        );
        assert_eq!(select_body("1"), "SELECT 1");
        assert_eq!(
            staff_project_by_ref_head("1", "hp", "hs.source_id", "p.company_id", " ", " "),
            "SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id"
        );
        assert_eq!(
            staff_project_by_ref_head("1", "audience_project", "p.audience_id", "p.company_id", "\n      ", " "),
            "SELECT 1 FROM staff_projects audience_project\n      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id"
        );
        assert_eq!(
            evaluation_visible_head("SRC", "v"),
            "SELECT 1 FROM (SRC) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN v"
        );
        assert_eq!(
            record_native_identity("SRC", "a", "a.id=?"),
            "SELECT 1 FROM (SRC) a WHERE a.id=?"
        );
        assert_eq!(
            record_relevant_exists("t.id"),
            "EXISTS(SELECT 1 FROM staff_tasks owned_task WHERE owned_task.id=t.id AND owned_task.project_id IS NOT NULL)"
        );
        assert!(evaluation_current("v").starts_with("EXISTS(SELECT 1 FROM assignments g WHERE g.id=v.assignment_id"));
        assert!(!evaluation_current("v").contains('{'));
    }

    #[test]
    fn every_contract_fragment_is_read_only() {
        for fragment in [
            heads().assignment_authority_read.as_str(),
            heads().purchase_source_head.as_str(),
            heads().not_exists_row.as_str(),
            heads().fact_union_milestone_tail.as_str(),
            heads().fact_union_task_tail.as_str(),
            heads().fact_union_arm.as_str(),
            heads().member_exists.as_str(),
            heads().evidence_head.as_str(),
            heads().scope_bind.as_str(),
            heads().point_read.as_str(),
            heads().select_projection_from.as_str(),
            heads().select_body.as_str(),
            heads().evaluation_current.as_str(),
            heads().evaluation_visible_head.as_str(),
            heads().record_native_identity.as_str(),
            heads().record_relevant_exists.as_str(),
        ] {
            let upper = fragment.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{fragment}");
            assert!(!upper.contains("DELETE FROM"), "{fragment}");
            assert!(!upper.contains("UPDATE "), "{fragment}");
            assert!(!upper.contains("FOR UPDATE"), "{fragment}");
            assert!(!upper.contains("FOR SHARE"), "{fragment}");
            assert!(!upper.contains("LOCK TABLE"), "{fragment}");
            assert!(!upper.contains("PG_ADVISORY"), "{fragment}");
            assert_eq!(fragment.matches("SELECT ").count(), 1, "{fragment}");
        }
    }

    #[test]
    fn typescript_adapters_carry_no_retired_fragment_tokens() {
        let r23_port = include_str!("adapters_canonical_read_heads.rs");
        assert!(r23_port.contains("CANONICAL_READ_HEADS_JSON"));
        assert!(r23_port.contains("assignment_authority_read"));
        // Fam3: the r32/r41/r45/clock-cte TS fill renderers retired; the
        // purchaseSourceHead template stays Rust renderer data and every
        // production instantiation is a registered fragment kind.
        assert!(include_str!("canonical-read-heads.json").contains("\"evidenceHead\""));
        let task = include_str!("../adapters/task-purchases.ts");
        assert!(!task.contains("SELECT "));
        assert!(!task.contains("purchaseSourceHead"));
        assert!(!task.contains("read-tail-r32"));
        assert!(task.contains("projects_rd_fragment_task_purchase_head"));
        // The r39 point-read filler retired with its last (dead) member-guard
        // caller; the member-scope guard is the native Rust guard kind and
        // the pointRead head stays a Rust-owned contract witness only.
        let projections = include_str!("../adapters/project-read-projections.ts");
        assert!(!projections.contains("read-tail-r39"));
        assert!(!projections.contains("projectPointReadSql"));
        assert!(!projections.contains("projectMemberScopeGuard"));
        assert!(!projections.contains("projectMemberScopeSql"));
        let policy = include_str!("../adapters/evaluation-source-policy.ts");
        assert!(!policy.contains("SELECT "));
        assert!(!policy.contains("contract.nativeSources"));
        assert!(!policy.contains("evaluation-read-sources.json"));
        assert!(policy.contains("operations_rd_evaluation_visible_source_project_records_finance"));
        let record = include_str!("../adapters/record-purchases.ts");
        assert!(!record.contains("SELECT "));
        assert!(!record.contains("recordNativeIdentity"));
        assert!(!record.contains("recordRelevantExists"));
        assert!(!record.contains("nativeSources"));
        assert!(record.contains("projects_rd_fragment_record_identity_records"));
        assert!(record.contains("projects_rd_fragment_record_identity_staff"));
        assert!(record.contains("projects_rd_fragment_record_identity_inbox"));
        assert!(record.contains("projects_rd_fragment_record_relevant_staff"));
        assert!(record.contains("projects_rd_fragment_record_relevant_inbox"));

        // Lock-bearing remainder stays at its owners, untouched by r19.
        let obligations = include_str!("../adapters/package-obligations.ts");
        assert!(obligations.contains("projects_lock_package_obligations"));
        // Lane 902 retired the dead TS row-source prefix: zero TS SELECT here.
        assert_eq!(obligations.matches("SELECT ").count(), 0);
        let social = include_str!("../adapters/social-purchase-sources.ts");
        assert_eq!(social.matches("SELECT ").count(), 0);
        let scheduled_locks = include_str!("adapters_native_lock_sql.rs");
        assert!(scheduled_locks.contains("PROJECTS_LOCK_ALERT_SOURCE"));
        assert!(scheduled_locks.contains("PROJECTS_LOCK_PROJECT_SHARE"));
        assert!(scheduled_locks.contains("PROJECTS_LOCK_ASSIGNMENT_SHARE"));
    }

    #[test]
    fn lock_bearing_remainder_is_purely_lock_semantics() {
        let locks = include_str!("adapters_native_lock_sql.rs");
        // The 10 retained fragments carry no lock clause themselves; every
        // lock lives in a prerequisite native statement at the owner.
        let obligations = include_str!("../adapters/package-obligations.ts");
        assert_eq!(obligations.matches("SELECT ").count(), 0);
        assert!(!obligations.contains("FOR UPDATE"), "obligations");
        assert!(!obligations.contains("FOR SHARE"), "obligations");
        assert!(!obligations.contains("LOCK TABLE"), "obligations");
        assert!(!obligations.contains("canonical-read-heads.json"), "obligations");
        assert!(obligations.contains("r19 retained lock-bearing remainder"));
        assert!(obligations.contains("projects_lock_package_obligations"));
        assert!(obligations.contains("lockProjectTaskSettlementSources"));
        assert!(obligations.contains("PROJECT_PACKAGE_OBLIGATION_SOURCE_REQUIRED"));
        let lock_fn = obligations
            .find("export async function lockProjectPackageObligationSources")
            .expect("settlement lock entry");
        let native_lock = obligations
            .find("nativeProjectLock('projects_lock_package_obligations'")
            .expect("settlement table lock");
        assert!(lock_fn < native_lock, "lock precedes source registration");
        let assert_fn = obligations
            .find("export function assertProjectPackageObligationSources")
            .expect("settlement gate");
        let read_fn = obligations
            .find("export async function projectPackageObligations")
            .expect("settlement read");
        assert!(assert_fn < read_fn, "gate defined before the read it guards");
        assert!(
            locks.contains("LOCK TABLE staff_projects,staff_project_members,staff_project_milestones"),
            "settlement lock SQL"
        );
        assert!(locks.contains("staff_project_handoffs,command_receipts IN SHARE MODE"));

        let social = include_str!("../adapters/social-purchase-sources.ts");
        assert_eq!(social.matches("SELECT ").count(), 0);
        assert!(!social.contains("FOR UPDATE"), "social");
        assert!(!social.contains("FOR SHARE"), "social");
        assert!(!social.contains("LOCK TABLE"), "social");
        assert!(!social.contains("canonical-read-heads.json"), "social");
        assert!(social.contains("r19 retained lock-bearing remainder"));
        assert!(social.contains("projectSocialSourceReadLocks"));
        assert!(social.contains("projectSocialAttachmentSourceReadLocks"));
        assert!(social.contains("nativeProjectLock('projects_lock_project_members_share',[],database)"));
        assert!(social.contains("nativeProjectLock('projects_lock_project_members_share_exclusive',[],database)"));
        assert!(locks.contains("\"LOCK TABLE staff_projects,staff_project_members IN SHARE MODE\""));
        assert!(locks.contains("\"LOCK TABLE staff_projects,staff_project_members IN SHARE ROW EXCLUSIVE MODE\""));

        for kind in [
            "PROJECTS_LOCK_ALERT_SOURCE",
            "PROJECTS_LOCK_PROJECT_SHARE",
            "PROJECTS_LOCK_ASSIGNMENT_SHARE",
        ] {
            assert!(locks.contains(kind), "{kind}");
        }
        assert!(locks.contains("FOR UPDATE OF t"));
        assert!(locks.contains("SELECT id FROM staff_projects WHERE id=? AND company_id=? FOR SHARE"));
        assert!(locks.contains("SELECT id FROM assignments WHERE id=? FOR SHARE"));
    }

    #[test]
    fn public_port_reexports_the_contract() {
        let port = include_str!("public_canonical_read_heads.rs");
        assert!(port.contains("pub use crate::read::adapters_canonical_read_heads::"));
        for symbol in [
            "assignment_authority_read",
            "purchase_source_head",
            "not_exists_row",
            "fact_union_milestone_tail",
            "fact_union_task_tail",
            "fact_union_arm",
            "member_exists",
            "evidence_head",
            "scope_bind",
            "point_read",
            "select_projection_from",
            "select_body",
            "evaluation_current",
            "evaluation_visible_head",
            "record_native_identity",
            "record_relevant_exists",
            "CANONICAL_READ_HEADS_JSON",
        ] {
            assert!(port.contains(symbol), "{symbol}");
        }
    }
}
