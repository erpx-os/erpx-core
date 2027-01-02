pub use crate::workspace::workspace_generation_postgres::{
    PgWorkspaceGeneration, WorkspaceGenerationError,
};
pub use crate::workspace::application_workspace_generation::{
    WORKSPACE_GENERATION_FEATURE, WorkspaceDraftProvenance, WorkspaceDraftRecord,
    WorkspaceGenerationInput, WorkspaceGenerationRecord, WorkspaceGenerationStore,
    generate_workspace_draft, validate_workspace_draft, workspace_generation_messages_with_key,
    workspace_generation_request_with_key,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::schema_projection::ProjectedSchema;
    use crate::supplementary_menu::synthetic_rows::SyntheticRow;
    use crate::transport::domain_transport::AiMessage;

    #[test]
    fn with_key_builders_are_exported_from_public_module() {
        let _: fn(
            &WorkspaceGenerationInput,
            &ProjectedSchema,
            &[SyntheticRow],
            Option<&str>,
        ) -> serde_json::Value = workspace_generation_request_with_key;
        let _: fn(
            &WorkspaceGenerationInput,
            &ProjectedSchema,
            &[SyntheticRow],
            Option<&str>,
        ) -> Vec<AiMessage> = workspace_generation_messages_with_key;
    }
}
