//! Native-owned SQL contract for the runtime read-tail builders and report
//! guards.
//!
//! The six closed projection shapes, the two report guards, the fourteen
//! report suffix segments, the three
//! Projects milestone-cohort fragments, the three Executive connection
//! token-resolution reads and the three runtime-jobs holding-binding reads
//! previously lived as inline TypeScript literals.
//! Their exact bytes now live in `read-tail-sources.json`, bound here with
//! `include_str!` and read by the TypeScript adapters through the same
//! contract. A caller substitutes only its closed column list, verbatim
//! suffix or closed aliases; no relation or predicate is accepted from an
//! untrusted caller. Lock and write statements stay out of this contract.

/// Native-owned contract for the six read-tail builders, two guards and
/// fourteen report suffix segments.
pub const READ_TAIL_SOURCES_JSON: &str = include_str!("read-tail-sources.json");

#[derive(serde::Deserialize)]
struct Sources {
    #[serde(rename = "holdingBindings")]
    holding_bindings: String,
    #[serde(rename = "executiveGenerationJobs")]
    executive_generation_jobs: String,
    #[serde(rename = "runtimeHealth")]
    runtime_health: String,
    #[serde(rename = "executiveReportShares")]
    executive_report_shares: String,
    #[serde(rename = "executiveReportRevisions")]
    executive_report_revisions: String,
    #[serde(rename = "executiveReports")]
    executive_reports: String,
    #[serde(rename = "reportLock")]
    report_lock: String,
    #[serde(rename = "reportVersionGuard")]
    report_version_guard: String,
    #[serde(rename = "reportByIdCompany")]
    report_by_id_company: String,
    #[serde(rename = "reportShareByRecipient")]
    report_share_by_recipient: String,
    #[serde(rename = "reportSharesByReport")]
    report_shares_by_report: String,
    #[serde(rename = "reportRevisionsRecent")]
    report_revisions_recent: String,
    #[serde(rename = "reportLibraryJoin")]
    report_library_join: String,
    #[serde(rename = "reportByIdVersion")]
    report_by_id_version: String,
    #[serde(rename = "reportShareByIdVersion")]
    report_share_by_id_version: String,
    #[serde(rename = "reportRevisionByVersion")]
    report_revision_by_version: String,
    #[serde(rename = "reportSharesById")]
    report_shares_by_id: String,
    #[serde(rename = "reportSharesSet")]
    report_shares_set: String,
    #[serde(rename = "reportShareForUser")]
    report_share_for_user: String,
    #[serde(rename = "reportShareForReportAlias")]
    report_share_for_report_alias: String,
    #[serde(rename = "mcpDashboardHead")]
    mcp_dashboard_head: String,
    #[serde(rename = "mcpDashboardTail")]
    mcp_dashboard_tail: String,
    #[serde(rename = "projectDependencyRowsHead")]
    project_dependency_rows_head: String,
    #[serde(rename = "projectOwnerOrMember")]
    project_owner_or_member: String,
    #[serde(rename = "projectOwnerOrMemberColumn")]
    project_owner_or_member_column: String,
    #[serde(rename = "executiveTokenByHash")]
    executive_token_by_hash: String,
    #[serde(rename = "executiveTokenActive")]
    executive_token_active: String,
    #[serde(rename = "executiveConnectionHoldingBinding")]
    executive_connection_holding_binding: String,
    #[serde(rename = "jobsActiveHoldingBindings")]
    jobs_active_holding_bindings: String,
    #[serde(rename = "jobsUsageHoldingBindings")]
    jobs_usage_holding_bindings: String,
    #[serde(rename = "jobsHoldingBindingById")]
    jobs_holding_binding_by_id: String,
}

static SOURCES: std::sync::OnceLock<Sources> = std::sync::OnceLock::new();

fn sources() -> &'static Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(READ_TAIL_SOURCES_JSON)
            .expect("runtime read-tail SQL contract must be valid JSON")
    })
}

/// Closed `holding_bindings` projection template.
pub fn holding_bindings() -> &'static str {
    &sources().holding_bindings
}

/// Closed `executive_generation_jobs` projection template.
pub fn executive_generation_jobs() -> &'static str {
    &sources().executive_generation_jobs
}

/// Closed `runtime_health` projection template.
pub fn runtime_health() -> &'static str {
    &sources().runtime_health
}

/// Closed `executive_report_shares` projection template.
pub fn executive_report_shares() -> &'static str {
    &sources().executive_report_shares
}

/// Closed `executive_report_revisions` projection template.
pub fn executive_report_revisions() -> &'static str {
    &sources().executive_report_revisions
}

/// Closed `executive_reports` projection template.
pub fn executive_reports() -> &'static str {
    &sources().executive_reports
}

/// Single-row report lock guard.
pub fn report_lock() -> &'static str {
    &sources().report_lock
}

/// Report ownership/version guard.
pub fn report_version_guard() -> &'static str {
    &sources().report_version_guard
}

/// Closed report access suffix segment (two binds).
pub fn report_by_id_company() -> &'static str {
    &sources().report_by_id_company
}

/// Closed share access suffix segment (four binds).
pub fn report_share_by_recipient() -> &'static str {
    &sources().report_share_by_recipient
}

/// Closed share list suffix segment (one bind).
pub fn report_shares_by_report() -> &'static str {
    &sources().report_shares_by_report
}

/// Closed revision list suffix segment (no binds).
pub fn report_revisions_recent() -> &'static str {
    &sources().report_revisions_recent
}

/// Closed library list suffix segment (five binds).
pub fn report_library_join() -> &'static str {
    &sources().report_library_join
}

/// Closed report version-check suffix segment (two binds).
pub fn report_by_id_version() -> &'static str {
    &sources().report_by_id_version
}

/// Closed share version-check suffix segment (three binds).
pub fn report_share_by_id_version() -> &'static str {
    &sources().report_share_by_id_version
}

/// Closed revision lookup suffix segment (one bind).
pub fn report_revision_by_version() -> &'static str {
    &sources().report_revision_by_version
}

/// Closed active share ids suffix segment (one bind).
pub fn report_shares_by_id() -> &'static str {
    &sources().report_shares_by_id
}

/// Closed active share set suffix segment (one bind).
pub fn report_shares_set() -> &'static str {
    &sources().report_shares_set
}

/// Closed shared-report probe suffix segment (three binds).
pub fn report_share_for_user() -> &'static str {
    &sources().report_share_for_user
}

/// Closed aliased share probe suffix segment (two binds).
pub fn report_share_for_report_alias() -> &'static str {
    &sources().report_share_for_report_alias
}

/// Closed dashboard list suffix head segment (three binds).
pub fn mcp_dashboard_head() -> &'static str {
    &sources().mcp_dashboard_head
}

/// Closed dashboard list suffix tail segment (one bind).
pub fn mcp_dashboard_tail() -> &'static str {
    &sources().mcp_dashboard_tail
}

/// Closed Projects milestone-dependency rows head.
pub fn project_dependency_rows_head() -> &'static str {
    &sources().project_dependency_rows_head
}

/// Closed owner-or-member predicate template, keyed by `{alias}`.
pub fn project_owner_or_member() -> &'static str {
    &sources().project_owner_or_member
}

/// Closed owner-or-member column predicate template, keyed by `{project}`,
/// `{user}`, `{member}` and `{id}`.
pub fn project_owner_or_member_column() -> &'static str {
    &sources().project_owner_or_member_column
}

/// Closed Executive token read by secret hash (one bind).
pub fn executive_token_by_hash() -> &'static str {
    &sources().executive_token_by_hash
}

/// Closed Executive active-token read (id and expiry binds).
pub fn executive_token_active() -> &'static str {
    &sources().executive_token_active
}

/// Closed Executive connection holding-binding slug read (one bind).
pub fn executive_connection_holding_binding() -> &'static str {
    &sources().executive_connection_holding_binding
}

/// Closed runtime-jobs active holding-bindings read (id, slug; no binds).
pub fn jobs_active_holding_bindings() -> &'static str {
    &sources().jobs_active_holding_bindings
}

/// Closed runtime-jobs active holding-bindings read for usage projection
/// (id, slug, displayName; no binds).
pub fn jobs_usage_holding_bindings() -> &'static str {
    &sources().jobs_usage_holding_bindings
}

/// Closed runtime-jobs active holding-binding read by id (one bind).
pub fn jobs_holding_binding_by_id() -> &'static str {
    &sources().jobs_holding_binding_by_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn templates_are_byte_exact_to_the_retired_typescript_builders() {
        for (sql, hash, len, table) in [
            (
                holding_bindings(),
                "d4da402d52732e8f9cd8e3543f184d434af504e4d6c77f701d80f6426a2212f6",
                46,
                "FROM holding_bindings{suffix}",
            ),
            (
                executive_generation_jobs(),
                "e020849b356c816f1a8d7491299686617ac3ec1fa8d9174ef9ac4ac421d079f2",
                55,
                "FROM executive_generation_jobs{suffix}",
            ),
            (
                runtime_health(),
                "eb435fb5a73703cdb575e7fe29099ce6c481b9911e5e1b3cac9531d798599dcd",
                44,
                "FROM runtime_health{suffix}",
            ),
            (
                executive_report_shares(),
                "9f35b62c461ad16a8d831e8206fa10bb13c45904c8af698794810f9044ace1be",
                53,
                "FROM executive_report_shares{suffix}",
            ),
            (
                executive_report_revisions(),
                "63498e31e451b1227efcba1aeb279b75b5cde85d2412c999fb0bdfccf23bc0db",
                74,
                "FROM executive_report_revisions WHERE report_id=?{suffix}",
            ),
            (
                executive_reports(),
                "bb2c4aaff57372836aba4c59297562bdec016709447ba16349b0f1df7b95ab45",
                47,
                "FROM executive_reports{suffix}",
            ),
        ] {
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("{columns}").count(), 1);
            assert_eq!(sql.matches("{suffix}").count(), 1);
            assert!(sql.starts_with("SELECT {columns} "), "{sql}");
            assert!(sql.ends_with(table), "{sql}");
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("UPDATE "));
        }
    }

    #[test]
    fn report_guards_are_byte_exact_and_bind_closed() {
        let lock = report_lock();
        assert_eq!(
            lock,
            "SELECT id FROM executive_reports WHERE id=? FOR UPDATE"
        );
        assert_eq!(
            sha(lock),
            "6bc60d98469950d7d7c62501f49dd1636875a600dbfd77e56d229ede29e35df7"
        );
        assert_eq!(lock.len(), 54);
        assert_eq!(lock.matches('?').count(), 1);

        let guard = report_version_guard();
        assert_eq!(
            guard,
            "EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND owner_id=? AND version=?)"
        );
        assert_eq!(
            sha(guard),
            "4c7f66216d0c97be6848e31c1b5a4cfd921e6886f00557346c346e076257a6d3"
        );
        assert_eq!(guard.len(), 79);
        assert_eq!(guard.matches('?').count(), 3);
        assert!(guard.starts_with("EXISTS(SELECT 1 "), "{guard}");
    }

    #[test]
    fn report_suffix_segments_are_byte_exact_and_bind_closed() {
        for (segment, hash, len, binds) in [
            (
                report_by_id_company(),
                "8f5bd53eccebb204793e2b7c506f04253b5825b7697f2a1d2fa05c01ebe5acca",
                28,
                2,
            ),
            (
                report_share_by_recipient(),
                "3685875ef7ba677d8bb96dee27359fe339300b25f028c565207416fbe9cdecfe",
                118,
                4,
            ),
            (
                report_shares_by_report(),
                "305d120eafe063417cc883a5d293c8d9870b15357f6b94ffb3d8a724d039d8ad",
                61,
                1,
            ),
            (
                report_revisions_recent(),
                "47634c2f00f2ce031a326eb66cd58bd118121fdeb35fca42799d7cd5d964216c",
                31,
                0,
            ),
            (
                report_library_join(),
                "b103d7ae4208693733055251ce665a922771966fa1cdc0d7652a28239bfdbeba",
                256,
                5,
            ),
            (
                report_by_id_version(),
                "048688e8f92fb839ab1b0377cc64f0819e516d98f7182905dcfddb6e33756fef",
                25,
                2,
            ),
            (
                report_share_by_id_version(),
                "ade03a31a3b7fc4e9ed463b9c3540bb2273eef95be58e438dd830d4f84a18527",
                89,
                3,
            ),
            (
                report_revision_by_version(),
                "ac375a6b29539e61d82d0267df2d4cccaab964ead479d4fd89c91e181e9908b6",
                14,
                1,
            ),
            (
                report_shares_by_id(),
                "85de867180ff2035a569df5b3d79abb9109a6e6c74be9544c88889bd2bf04c80",
                53,
                1,
            ),
            (
                report_shares_set(),
                "a7d8d9a56e50d915879d4fe4af73cefd5efdffe2c82cf9a836d669bed1d04c98",
                41,
                1,
            ),
            (
                report_share_for_user(),
                "50e6c9bce0864262420f95c6c9a56674df7fb662240877b6c4531197db3eaa47",
                110,
                3,
            ),
            (
                report_share_for_report_alias(),
                "c8a8d18680e69b3b438584d2a93bf5f2754311b80a55c609b4ff28abe5d3e1e8",
                146,
                2,
            ),
            (
                mcp_dashboard_head(),
                "0bb5cf524f4bdd45012e3b042d531741c11a38c45b429246936e553276b6f87a",
                62,
                3,
            ),
            (
                mcp_dashboard_tail(),
                "a682d2bbf29e0c1b856810767366b982a0ad942472078f862c2924a1649a00c1",
                29,
                1,
            ),
        ] {
            assert_eq!(sha(segment), hash, "{segment}");
            assert_eq!(segment.len(), len, "{segment}");
            assert_eq!(segment.matches('?').count(), binds, "{segment}");
            let upper = segment.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{segment}");
            assert!(!upper.contains("DELETE FROM"), "{segment}");
            assert!(!upper.contains("UPDATE "), "{segment}");
        }
        assert_eq!(report_by_id_company(), " WHERE id=? AND company_id=?");
        assert_eq!(report_revision_by_version(), " AND version=?");
        assert_eq!(
            mcp_dashboard_head(),
            " r WHERE r.company_id=? AND r.id>?\n      AND (r.owner_id=? OR "
        );
        assert_eq!(mcp_dashboard_tail(), ")\n      ORDER BY r.id LIMIT ?");
    }

    #[test]
    fn project_cohort_fragments_are_byte_exact_and_read_only() {
        let head = project_dependency_rows_head();
        assert_eq!(head, "SELECT 1 FROM staff_project_milestone_dependencies ");
        assert_eq!(
            sha(head),
            "c3348fbe2111f6961de3efcceb6e4df9d03d537496a6ebc13a5edca0e40a6b54"
        );
        assert_eq!(head.len(), 51);
        assert_eq!(head.matches('?').count(), 0);

        let owner = project_owner_or_member();
        assert_eq!(
            sha(owner),
            "e47a405d4f07af5c0d57176f38ce1dd51479dcd3f67efaf1766c4a89f2cddde4"
        );
        assert_eq!(owner.len(), 207);
        assert_eq!(owner.matches("{alias}").count(), 4);
        assert_eq!(owner.matches('?').count(), 2);
        assert_eq!(
            owner.replace("{alias}", "p"),
            "(iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))"
        );

        let column = project_owner_or_member_column();
        assert_eq!(
            sha(column),
            "17ef54d7037649e764b2297f55beb2170c0e4f878a9b1504ecaa1a92c7c340fc"
        );
        assert_eq!(column.len(), 157);
        assert_eq!(column.matches("{project}").count(), 2);
        assert_eq!(column.matches("{user}").count(), 2);
        assert_eq!(column.matches("{member}").count(), 3);
        assert_eq!(column.matches("{id}").count(), 1);
        let rendered = column
            .replace("{project}", "p")
            .replace("{user}", "?")
            .replace("{member}", "member")
            .replace("{id}", "id");
        assert_eq!(
            rendered,
            "(p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))"
        );

        for fragment in [head, owner, column] {
            let upper = fragment.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{fragment}");
            assert!(!upper.contains("DELETE FROM"), "{fragment}");
            assert!(!upper.contains("UPDATE "), "{fragment}");
            assert!(!upper.contains("FOR UPDATE"), "{fragment}");
        }
    }

    #[test]
    fn executive_connection_reads_are_byte_exact_and_read_only() {
        let by_hash = executive_token_by_hash();
        assert_eq!(
            by_hash,
            "SELECT id,name,user_id,holding_id,company_id,assignment_id,assignment_version,role,assignment_scope_kind,assignment_scope_node_id,branch_id,department_id,scope_label,created_at,expires_at,revoked_at,last_used_at FROM executive_external_tokens WHERE secret_hash=?"
        );
        assert_eq!(
            sha(by_hash),
            "017c4913e5db97f2e940c0cb13bd758dbf4e7e79674bd5c0f5529d374a0fda06"
        );
        assert_eq!(by_hash.len(), 262);
        assert_eq!(by_hash.matches('?').count(), 1);

        let active = executive_token_active();
        assert_eq!(
            active,
            "SELECT id,name,user_id,holding_id,company_id,assignment_id,assignment_version,role,assignment_scope_kind,assignment_scope_node_id,branch_id,department_id,scope_label,created_at,expires_at,revoked_at,last_used_at FROM executive_external_tokens WHERE id=? AND revoked_at IS NULL AND expires_at>?"
        );
        assert_eq!(
            sha(active),
            "86a96016438863a7a58ae6105694994c75073e685d21a073ab4b8f3e956ea7c2"
        );
        assert_eq!(active.len(), 293);
        assert_eq!(active.matches('?').count(), 2);
        // The active read shares the by-hash projection, bind order aside.
        assert!(active.starts_with(&by_hash[..by_hash.rfind(" WHERE").unwrap()]));

        let binding = executive_connection_holding_binding();
        assert_eq!(
            binding,
            "SELECT slug FROM holding_bindings WHERE holding_id=? AND status='active'"
        );
        assert_eq!(
            sha(binding),
            "2cd2f1702f296d977908d7d70d6d37fef8c4cd25747fae968b65059bef2e2fb1"
        );
        assert_eq!(binding.len(), 72);
        assert_eq!(binding.matches('?').count(), 1);

        for statement in [by_hash, active, binding] {
            let upper = statement.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT "), "{statement}");
            assert!(!upper.contains("INSERT INTO"), "{statement}");
            assert!(!upper.contains("DELETE FROM"), "{statement}");
            assert!(!upper.contains("UPDATE "), "{statement}");
            assert!(!upper.contains("FOR UPDATE"), "{statement}");
            assert!(!upper.contains("FOR SHARE"), "{statement}");
        }
    }

    #[test]
    fn jobs_holding_binding_reads_are_byte_exact_and_read_only() {
        let active = jobs_active_holding_bindings();
        assert_eq!(
            active,
            "SELECT holding_id id,slug FROM holding_bindings WHERE status='active' ORDER BY holding_id"
        );
        assert_eq!(
            sha(active),
            "4a12045fe3c6bf79a1a4bf8c5f9d5336354fc47e886fe7b4648248bb5331a44f"
        );
        assert_eq!(active.len(), 89);
        assert_eq!(active.matches('?').count(), 0);

        let usage = jobs_usage_holding_bindings();
        assert_eq!(
            usage,
            "SELECT holding_id id,slug,display_name \"displayName\" FROM holding_bindings WHERE status='active' ORDER BY holding_id"
        );
        assert_eq!(
            sha(usage),
            "9d2894e90c1c1eb303999aed52087e0e3204f6a08b9b418b0e92c0c88291a10d"
        );
        assert_eq!(usage.len(), 116);
        assert_eq!(usage.matches('?').count(), 0);
        // The usage read extends the active projection with displayName.
        assert!(usage.starts_with("SELECT holding_id id,slug"));

        let by_id = jobs_holding_binding_by_id();
        assert_eq!(
            by_id,
            "SELECT holding_id, slug, display_name FROM holding_bindings WHERE holding_id=? AND status='active'"
        );
        assert_eq!(
            sha(by_id),
            "92fec4bf9457cc3c1975b5d2808f8c67fbf99359455fde4be6b7074b642f450b"
        );
        assert_eq!(by_id.len(), 98);
        assert_eq!(by_id.matches('?').count(), 1);

        for statement in [active, usage, by_id] {
            let upper = statement.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT "), "{statement}");
            assert!(!upper.contains("INSERT INTO"), "{statement}");
            assert!(!upper.contains("DELETE FROM"), "{statement}");
            assert!(!upper.contains("UPDATE "), "{statement}");
            assert!(!upper.contains("FOR UPDATE"), "{statement}");
            assert!(!upper.contains("FOR SHARE"), "{statement}");
        }
    }

    #[test]
    fn typescript_helper_carries_no_statement_token() {
        let helper = include_str!("read-tail-sql.ts");
        for token in ["SELECT", "INSERT", "DELETE", "UPDATE"] {
            assert!(!helper.contains(token), "helper carries {token}");
        }
        assert!(helper.contains("read-tail-sources.json"));
        assert!(helper.contains("{columns}"));
        assert!(helper.contains("{suffix}"));
        assert!(!helper.contains("prepare("));
        assert!(!helper.contains(".bind("));
    }

    #[test]
    fn public_port_reexports_every_frozen_shape() {
        let port = include_str!("../public/read_tail.rs");
        assert!(port.contains("pub use crate::adapters::read_tail::"));
        for symbol in [
            "holding_bindings",
            "executive_generation_jobs",
            "runtime_health",
            "executive_report_shares",
            "executive_report_revisions",
            "executive_reports",
            "report_lock",
            "report_version_guard",
            "report_by_id_company",
            "report_share_by_recipient",
            "report_shares_by_report",
            "report_revisions_recent",
            "report_library_join",
            "report_by_id_version",
            "report_share_by_id_version",
            "report_revision_by_version",
            "report_shares_by_id",
            "report_shares_set",
            "report_share_for_user",
            "report_share_for_report_alias",
            "mcp_dashboard_head",
            "mcp_dashboard_tail",
            "project_dependency_rows_head",
            "project_owner_or_member",
            "project_owner_or_member_column",
            "executive_token_by_hash",
            "executive_token_active",
            "executive_connection_holding_binding",
            "jobs_active_holding_bindings",
            "jobs_usage_holding_bindings",
            "jobs_holding_binding_by_id",
            "READ_TAIL_SOURCES_JSON",
        ] {
            assert!(port.contains(symbol), "port misses {symbol}");
        }
    }
}
