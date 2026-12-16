//! Collaboration mutation port; no commit or source authority is supplied here.
pub const CONTRACT_VERSION: &str = "collaboration.work.v1";
pub use crate::adapters::collaboration_work::apply_plan;
pub use crate::adapters::collaboration_work::{CurrentCollaborationEffects, retain_effects};
pub use crate::adapters::collaboration_work::{
    CurrentCollaborationRow, StoredCard, action_cards_statement, card_history_statement,
    eligible_people_statement, lock_collaboration_work_sources, read_card, read_card_history,
    read_relation, record_relations_statement,
};
pub use crate::adapters::collaboration_work_pg::{
    CollaborationScope, CollaborationWorkspace, PgCollaborationUnit, ResolvedSource, VisibleSource,
    WORKSPACE_CARD_LIMIT, WORKSPACE_PEOPLE_LIMIT, WORKSPACE_RELATION_LIMIT, execute_scope,
    export_scope_workspace, hidden_source, read_scope_card, read_scope_card_history,
    read_scope_relation, read_scope_workspace, resolve_source,
};
pub use crate::application::collaboration_work::{
    CollaborationSourcePort, CollaborationUnit, SourcePresentation, execute,
};
pub use crate::domain::collaboration_work::{
    ActionWork, ActionWorkInput, AuthorizedActor, CardAction, Change, CollaborationExportData,
    CurrentCard, CurrentRelation, EXPORT_HEADER, ExportCardRow, ExportRelationRow, OwnerPlan,
    Receipt, RelationKind, WORKSPACE_SOURCE_TYPES, WriterPartition, action_work,
    authorize_card_change, card_partition, csv_cell, js_value_string, js_value_string_or_empty,
    plan_receipt, relation_partition, relation_sources, render_collaboration_export, sha256_hex,
};

pub use crate::adapters::collaboration_work::{FieldWorkRows, read_field_work_rows};
pub use crate::adapters::collaboration_work_wire::{DecodedWorkCommand, decode_work_command};
