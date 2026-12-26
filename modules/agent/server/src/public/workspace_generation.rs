pub use crate::adapters::workspace_generation_postgres::{
    PgWorkspaceGeneration, WorkspaceGenerationError,
};
pub use crate::application::workspace_generation::{
    WORKSPACE_GENERATION_FEATURE, WorkspaceDraftProvenance, WorkspaceDraftRecord,
    WorkspaceGenerationInput, WorkspaceGenerationRecord, WorkspaceGenerationStore,
    generate_workspace_draft, validate_workspace_draft, workspace_generation_messages_with_key,
    workspace_generation_request_with_key,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::schema_projection::ProjectedSchema;
    use crate::domain::synthetic_rows::SyntheticRow;
    use crate::domain::transport::AiMessage;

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
