//! Native Legal operations POST actions (`view.save`, `import.preview`,
//! `import.commit`, `template.apply`, `request.convert`, `revision.create`)
//! on the retained public catch-all path.
//!
//! Composition mounts `legal_operations_router` in the exact registered
//! Holding target, resolves the Account session to `LegalAuxiliaryActor`,
//! and calls `execute_operations` (or `execute_operations_write` with the
//! real Holding slug for the write-composing four). The retained TypeScript
//! branches for these actions retire at integration; every other POST
//! family stays listed in `UNPORTED_OPERATIONS`.
pub use crate::adapters::legal_http_operations::{
    LegalOperationsActorFuture, LegalOperationsCommandReply, LegalOperationsHttpBackend,
    LegalOperationsHttpCommandRequest, LegalOperationsHttpFuture, LegalOperationsHttpService,
    LegalOperationsHttpSessionRequest, LegalOperationsHttpTarget, OPERATIONS_BODY_LIMIT,
    UNPORTED_OPERATIONS, legal_operations_router,
};
pub use crate::adapters::postgres_operations::{
    PgLegalOperations, execute_operations, execute_saved_view, legal_operations,
    legal_operations_business_error,
};
pub use crate::adapters::postgres_operations_write::{
    PgLegalOperationsWrite, execute_operations_write, legal_operations_write,
};
pub use crate::application::operations::{
    LegalOperationsAction, LegalOperationsPorts, OperationsError, OperationsFuture,
    execute_view_save_command, preview_import_command,
};
pub use crate::application::operations_write::{
    CommitRevision, LegalWriteAction, LegalWriteOperationsPorts, execute_import_commit_command,
    execute_request_convert_command, execute_revision_create_command,
    execute_template_apply_command,
};
pub use crate::domain::operations::{
    IMPORT_PERMISSION, IMPORT_ROWS_MAX, SavedViewInput, VIEW_SAVE_OPERATION, parse_item_input,
    parse_saved_view, preview_import,
};
pub use crate::domain::operations_write::{
    CREATE_OPERATION, EDIT_PERMISSION, ImportCommitInput, REVISION_OPERATION, RequestConvertInput,
    RevisionCreateInput, TEMPLATE_VALUE_MAX, TemplateApplyInput, js_string, parse_import_commit,
    parse_request_convert, parse_revision_create, parse_template_apply, render_template,
    revision_item,
};
