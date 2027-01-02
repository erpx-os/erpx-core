//! Native-owned Projects read-projection contract (read-tail r19).
//!
//! The allocation-sum subquery, the task-member witness, the owner-or-member
//! scope and the milestone-dependency probe head were the remaining fixed
//! read fragments in `project-read-projections.ts` and `read-tail-r43.ts`.
//! Their exact templates now live in this owner's JSON contract, bound into
//! Rust with `include_str!` and imported by the TypeScript adapters.
//! Callers supply only closed alias/user slots; the two `?` binds in the
//! owner-or-member scope stay positional and in order. Every fragment stays
//! read-only inside the caller's already-open unit; lock-bearing fragments
//! (package-obligations settlement sources, scheduled social purchase
//! sources) are not part of this contract and stay at their owners.

/// Native-owned read-projection contract bytes.
pub const PROJECT_READ_PROJECTIONS_JSON: &str =
    include_str!("project-read-projections.json");

#[derive(serde::Deserialize)]
struct ProjectReadProjections {
    #[serde(rename = "allocationSum")]
    allocation_sum: String,
    #[serde(rename = "taskMember")]
    task_member: String,
    #[serde(rename = "ownerOrMember")]
    owner_or_member: String,
    #[serde(rename = "dependencyRowsHead")]
    dependency_rows_head: String,
}

static PROJECTIONS: std::sync::OnceLock<ProjectReadProjections> = std::sync::OnceLock::new();

fn projections() -> &'static ProjectReadProjections {
    PROJECTIONS.get_or_init(|| {
        serde_json::from_str(PROJECT_READ_PROJECTIONS_JSON)
            .expect("projects read-projection SQL contract must be valid JSON")
    })
}

/// Frozen allocation-sum subquery head (`allocated`/`other` suffixes stay
/// at the caller, exactly as before).
pub fn allocation_sum() -> &'static str {
    &projections().allocation_sum
}

/// Render the task-member witness for one closed task alias and user slot.
pub fn task_member(task: &str, user: &str) -> String {
    projections()
        .task_member
        .replace("{task}", task)
        .replace("{user}", user)
}

/// Render the owner-or-member scope for one closed project alias.
pub fn owner_or_member(alias: &str) -> String {
    projections().owner_or_member.replace("{alias}", alias)
}

/// Render the task-owner witness for one closed task alias and user slot.
#[cfg(test)]
pub fn task_owner(task: &str, user: &str) -> String {
    format!(
        "EXISTS({} AND iam_same_person(hp.owner_user_id,{user},{task}.company_id))",
        crate::read::adapters_canonical_read_heads::staff_project_by_ref_head(
            "1",
            "hp",
            &format!("{task}.project_id"),
            &format!("{task}.company_id"),
            " ",
            "\n      ",
        )
    )
}

/// Render the owner-or-member column scope for one closed alias tuple.
#[cfg(test)]
pub fn owner_or_member_column(
    project: &str,
    user: &str,
    member: &str,
    id: &str,
    gap: &str,
) -> String {
    format!(
        "({project}.owner_user_id={user} OR {})",
        crate::read::adapters_canonical_read_heads::member_exists(gap, member, project, id, user)
    )
}

/// Render the handover source probe for one closed post alias and user slot.
#[cfg(test)]
pub fn handover_source(post: &str, user: &str) -> String {
    format!(
        "{}\n          AND (iam_same_person(hp.owner_user_id,{user},hp.company_id)\n            OR {})",
        crate::read::adapters_canonical_read_heads::staff_project_by_ref_head(
            "1",
            "hp",
            "hs.source_id",
            &format!("{post}.company_id"),
            " ",
            " ",
        ),
        crate::read::adapters_canonical_read_heads::member_exists("", "hm", "hp", "id", user)
    )
}

/// Render the social audience probe for one closed source alias.
#[cfg(test)]
pub fn social_audience(alias: &str) -> String {
    format!(
        "{}\n      AND {}",
        crate::read::adapters_canonical_read_heads::staff_project_by_ref_head(
            "1",
            "pr",
            &format!("{alias}.audience_id"),
            &format!("{alias}.company_id"),
            " ",
            " ",
        ),
        owner_or_member_column("pr", "a.user_id", "pm", "id", "\n        ")
    )
}

/// Frozen milestone-dependency probe head, trailing space included.
pub fn dependency_rows_head() -> &'static str {
    &projections().dependency_rows_head
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALLOCATION_SUM: &str = "COALESCE((SELECT SUM(a.amount_minor) FROM staff_project_cost_allocations a WHERE a.journal_line_id=l.id AND a.state IN ('draft','approved')";
    const TASK_MEMBER: &str = "EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id={task}.project_id AND hpm.company_id={task}.company_id AND hm.user_id={user})";
    const OWNER_OR_MEMBER: &str = "(iam_same_person({alias}.owner_user_id,?,{alias}.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id={alias}.id AND iam_same_person(member.user_id,?,{alias}.company_id)))";
    const DEPENDENCY_ROWS_HEAD: &str = "SELECT 1 FROM staff_project_milestone_dependencies ";

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_fragments() {
        assert_eq!(allocation_sum(), ALLOCATION_SUM);
        assert_eq!(projections().task_member, TASK_MEMBER);
        assert_eq!(projections().owner_or_member, OWNER_OR_MEMBER);
        assert_eq!(dependency_rows_head(), DEPENDENCY_ROWS_HEAD);
        assert_eq!(dependency_rows_head().len(), 51);
        assert_eq!(
            task_member("t", "?"),
            "EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=t.project_id AND hpm.company_id=t.company_id AND hm.user_id=?)"
        );
        assert_eq!(
            task_owner("ht", "a.user_id"),
            "EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))"
        );
        assert_eq!(
            owner_or_member_column("audience_project", "social_purchase_actor.user_id", "m", "id", ""),
            "(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))"
        );
        assert_eq!(
            owner_or_member_column("pr", "a.user_id", "pm", "id", "\n        "),
            "(pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))"
        );
        assert_eq!(
            handover_source("p", "a.user_id"),
            "SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))"
        );
        assert_eq!(
            social_audience("p"),
            "SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))"
        );
        assert_eq!(
            owner_or_member("p"),
            "(iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))"
        );
    }

    #[test]
    fn every_contract_fragment_is_read_only() {
        for fragment in [
            allocation_sum(),
            &projections().task_member,
            &projections().owner_or_member,
            dependency_rows_head(),
        ] {
            let upper = fragment.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{fragment}");
            assert!(!upper.contains("DELETE FROM"), "{fragment}");
            assert!(!upper.contains("UPDATE "), "{fragment}");
            assert!(!upper.contains("FOR UPDATE"), "{fragment}");
            assert!(!upper.contains("FOR SHARE"), "{fragment}");
            assert!(!upper.contains("LOCK TABLE"), "{fragment}");
            assert!(!upper.contains("PG_ADVISORY"), "{fragment}");
        }
        assert_eq!(allocation_sum().matches("SELECT ").count(), 1);
        assert_eq!(projections().task_member.matches("SELECT ").count(), 1);
        assert_eq!(projections().owner_or_member.matches("SELECT ").count(), 1);
        assert_eq!(dependency_rows_head().matches("SELECT ").count(), 1);
        // Slot counts: task twice + user once; alias three times; binds stay.
        assert_eq!(projections().task_member.matches("{task}").count(), 2);
        assert_eq!(projections().task_member.matches("{user}").count(), 1);
        assert_eq!(projections().owner_or_member.matches("{alias}").count(), 4);
        assert_eq!(owner_or_member("p").matches('?').count(), 2);
        assert!(!task_member("t", "?").contains('{'));
        assert!(!owner_or_member("p").contains('{'));
    }

    #[test]
    fn typescript_adapters_carry_no_retired_fragment_tokens() {
        let projections_ts = include_str!("../adapters/project-read-projections.ts");
        assert!(!projections_ts.contains("SELECT "));
        assert!(!projections_ts.contains("project-read-projections.json"));
        assert!(!projections_ts.contains("contract.taskMember"));
        assert!(projections_ts.contains("projectOwnerOrMemberColumnSql"));
        assert!(projections_ts.contains("projects_rd_fragment_task_member_ht"));

        let head_port = include_str!("adapters_project_read_projections.rs");
        assert!(head_port.contains("PROJECT_READ_PROJECTIONS_JSON"));
        assert!(head_port.contains("dependency_rows_head"));

        // Lock-bearing remainder stays at its owner, untouched by r19.
        let obligations = include_str!("../adapters/package-obligations.ts");
        assert!(obligations.contains("projects_lock_package_obligations"));
        assert_eq!(obligations.matches("SELECT ").count(), 0);
    }

    #[test]
    fn public_port_reexports_the_contract() {
        let port = include_str!("public_project_read_projections.rs");
        assert!(port.contains("pub use crate::read::adapters_project_read_projections::"));
        for symbol in [
            "allocation_sum",
            "task_member",
            "owner_or_member",
            "dependency_rows_head",
            "PROJECT_READ_PROJECTIONS_JSON",
        ] {
            assert!(port.contains(symbol));
        }
    }
}
