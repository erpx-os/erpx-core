//! Native Records-side fragment and point probe for the Field Service
//! source partition. The former Field TypeScript
//! `serviceSourceReadScope` / `requireServiceWorkspaceRecordRead` in
//! `modules/field-service/server/src/adapters/record-purchases.ts` are
//! deleted; Records list, search and page reads now resolve the
//! `records_frag_field_service_source_records` kind below and splice the
//! returned fragment, and the Records point-read guard executes the
//! `records_rd_field_workspace_record_probe` kind on the caller's unit.
//! Both statements are byte-identical to the owner-fixed probes in the
//! Field crate's `record-probe-sources.json`
//! (`field_record_probe("sourceReadScopeProbe")` /
//! `field_record_probe("workspaceRecordProbe")`, bound there by
//! `include_str!`); the wrapper is the Field domain port's
//! `partition_where` logic. The Records crate carries no Field Service
//! dependency, so — exactly as the Talent and Manufacturing scopes —
//! the fixed probe bytes live here and execute through the Records
//! command-plan route.
//!
//! The fragment binds nothing and correlates on `workspace_records.id`
//! at the splice site; the database, actor and surface never widened
//! the retired TypeScript answer, and the company reaches the plan
//! route only through the caller's holding resolution, as with the
//! sibling fragment kinds.

/// Command-plan fragment-producing kind for the Records surface.
pub const FRAG_FIELD_SERVICE_SOURCE_RECORDS: &str = "records_frag_field_service_source_records";
/// Records point-read successor of the Field `workspaceRecordProbe`:
/// the cross-module guard behind `requireFieldServiceWorkspaceRecordRead`.
/// Binds `[id]`.
pub const RD_FIELD_WORKSPACE_RECORD_PROBE: &str = "records_rd_field_workspace_record_probe";
/// Bind count of the fragment kind: the partition predicate carries no
/// binds (`args: []` in the retired TypeScript).
pub const FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT: usize = 0;
/// Bind count of the point probe: `[id]`.
pub const FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT: usize = 1;

/// Owner-fixed identity probe of the Field crate
/// (`sourceReadScopeProbe` in `record-probe-sources.json`), byte-identical.
const SOURCE_READ_SCOPE_PROBE_SQL: &str = "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE native_field_record.id=workspace_records.id";

/// Owner-fixed single-record probe (`workspaceRecordProbe` in the Field
/// crate's `record-probe-sources.json`), byte-identical. Binds `[id]`.
pub const FIELD_WORKSPACE_RECORD_PROBE_SQL: &str = "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE id=?";

/// The rendered partition fragment (`partition_where` around
/// [`SOURCE_READ_SCOPE_PROBE_SQL`]), as registered in the Records read
/// allow-list. Pinned byte-identical to the rendered fragment by the
/// module tests.
pub const FIELD_SERVICE_SOURCE_FRAGMENT_SQL: &str = "(workspace_records.module_id<>'field_service' AND NOT EXISTS(SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE native_field_record.id=workspace_records.id))";

/// Resolve the fragment-producing kind. `Some(())` only for
/// [`FRAG_FIELD_SERVICE_SOURCE_RECORDS`]; fragment kinds are never
/// reported as point reads.
pub fn field_service_source_scope_fragment_kind(kind: &str) -> Option<()> {
    match kind {
        FRAG_FIELD_SERVICE_SOURCE_RECORDS => Some(()),
        _ => None,
    }
}

/// Whether a kind is the Field workspace-record point probe.
pub fn is_field_workspace_record_probe_kind(kind: &str) -> bool {
    kind == RD_FIELD_WORKSPACE_RECORD_PROBE
}

/// Render the fragment selected by the fragment-producing kind. `None`
/// for unregistered kinds.
pub fn field_service_source_scope_fragment(kind: &str) -> Option<FieldServiceSourceReadScope> {
    field_service_source_scope_fragment_kind(kind)?;
    Some(field_service_source_read_scope())
}

/// Render the point-probe statement: the owner-fixed
/// `workspaceRecordProbe`, binds `[id]`. Byte-identical to the Field
/// crate's `field_record_probe("workspaceRecordProbe")`.
pub fn field_workspace_record_probe_sql() -> &'static str {
    FIELD_WORKSPACE_RECORD_PROBE_SQL
}

/// Scope fragment: `?`-dialect predicate text plus its binds, ready to
/// splice at the Records fragment marker. The Field fragment binds
/// nothing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldServiceSourceReadScope {
    pub where_clause: String,
    pub args: Vec<Option<String>>,
}

/// Assemble the partition predicate around the owner-fixed scope probe:
/// `(workspace_records.module_id<>'field_service' AND NOT EXISTS(<probe>))`,
/// byte-identical to the Field domain port's `partition_where`.
fn partition_where(source_read_scope_probe: &str) -> String {
    format!(
        "(workspace_records.module_id<>'field_service' AND NOT EXISTS({source_read_scope_probe}))"
    )
}

/// Render the Records-surface Field partition fragment: the fixed
/// wrapper around the scope probe, with no binds.
pub fn field_service_source_read_scope() -> FieldServiceSourceReadScope {
    FieldServiceSourceReadScope {
        where_clause: partition_where(SOURCE_READ_SCOPE_PROBE_SQL),
        args: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: &str =
        "SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders";

    #[test]
    fn fragment_is_the_partition_wrapper_around_the_owner_probe() {
        let scope = field_service_source_read_scope();
        assert_eq!(
            scope.where_clause,
            format!(
                "(workspace_records.module_id<>'field_service' AND NOT EXISTS(SELECT 1 FROM ({IDS}) native_field_record WHERE native_field_record.id=workspace_records.id))"
            )
        );
        assert_eq!(scope.where_clause, FIELD_SERVICE_SOURCE_FRAGMENT_SQL);
        assert!(scope.args.is_empty());
        assert_eq!(scope.args.len(), FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT);
        assert_eq!(scope.where_clause.matches('?').count(), 0);
        assert!(!scope.where_clause.contains(';'));
    }

    #[test]
    fn point_probe_keeps_the_owner_bytes_and_single_bind() {
        let sql = field_workspace_record_probe_sql();
        assert_eq!(
            sql,
            format!("SELECT 1 FROM ({IDS}) native_field_record WHERE id=?")
        );
        assert_eq!(sql, FIELD_WORKSPACE_RECORD_PROBE_SQL);
        assert_eq!(
            sql.matches('?').count(),
            FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT
        );
        assert!(sql.starts_with("SELECT 1 FROM ("));
        assert!(!sql.contains(';'));
        assert!(!sql.to_ascii_uppercase().contains("FOR UPDATE"));
        assert!(!sql.to_ascii_uppercase().contains("FOR SHARE"));
    }

    #[test]
    fn kinds_resolve_closed_and_never_cross_report() {
        assert_eq!(
            field_service_source_scope_fragment_kind(FRAG_FIELD_SERVICE_SOURCE_RECORDS),
            Some(())
        );
        assert_eq!(
            field_service_source_scope_fragment(FRAG_FIELD_SERVICE_SOURCE_RECORDS),
            Some(field_service_source_read_scope())
        );
        assert!(is_field_workspace_record_probe_kind(
            RD_FIELD_WORKSPACE_RECORD_PROBE
        ));
        assert!(!is_field_workspace_record_probe_kind(
            FRAG_FIELD_SERVICE_SOURCE_RECORDS
        ));
        assert_eq!(
            field_service_source_scope_fragment_kind(RD_FIELD_WORKSPACE_RECORD_PROBE),
            None
        );
        assert_eq!(
            field_service_source_scope_fragment("records_frag_unknown"),
            None
        );
        assert_eq!(
            field_service_source_scope_fragment("records_rd_unknown"),
            None
        );
    }

    #[test]
    fn fragment_passes_the_records_fragment_planner_guards() {
        let scope = field_service_source_read_scope();
        assert!(!scope.where_clause.is_empty());
        assert!(!scope.where_clause.contains(';'));
        assert!(!scope.where_clause.contains("--"));
        assert!(!scope.where_clause.contains("/*"));
        assert!(!scope.where_clause.contains("*/"));
        assert!(scope.where_clause.chars().count() <= 512 * 1024);
    }
}
