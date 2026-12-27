//! Public owner-local contract for the native document-page derivative command.
//!
//! Composition owns the current actor, the owning expense authority, the byte
//! store, the registered Holding targets and the serializable unit. This module
//! exports only stable Files types, ports and router constructors.
pub use crate::adapters::document_derivative_actor::{
    DerivativeIdentityFacts, DerivativeIdentityPort, DerivativeIdentityRequest,
    HoldingDerivativeIdentityPort, SessionDocumentDerivativeActorResolver,
    command_actor_from_facts,
};
pub use crate::adapters::document_derivative_authority::PgExpenseDerivativeAuthority;
pub use crate::adapters::document_derivative_backend::{
    DocumentDerivativeActorContext, DocumentDerivativeActorResolver, PgDocumentDerivativeBackend,
};
pub use crate::adapters::document_derivative_byte_store::{
    InMemoryDocumentDerivativeByteStore, MinioDerivativeByteStore, MinioDerivativeConfig,
    UnavailableDocumentDerivativeByteStore,
};
pub use crate::adapters::document_derivative_http::{
    DocumentDerivativeBackend, DocumentDerivativeReply, DocumentDerivativeSaveRequest,
    DocumentDerivativeTarget, document_derivative_router,
};
pub use crate::adapters::document_derivative_postgres::{
    ExpenseDerivativeAuthority, PgDocumentDerivativePorts,
};
pub use crate::application::document_derivative::{
    CommitDerivative, DocumentDerivativeByteStore, DocumentDerivativePorts,
    DocumentPageCommitOutcome, PreparedDocumentPage, PreparedDocumentPageOutcome, SaveDocumentPage,
    StoreFuture, commit_document_page, prepare_document_page, save_document_page,
    stage_document_page,
};
pub use crate::domain::document_derivative::{
    AiActorFacts, AiAllowedInputs, AiClaimFacts, DERIVATIVE_OPERATION, DerivativeAuthority,
    DerivativeByteStat, DocumentDerivativeResult, DocumentPageInput, DocumentPageSource,
    EvidenceVariant, MAX_PAGE_BYTES, MAX_PAGES, accounting_prepared_by, expense_ai_allowed,
    is_derivative_checksum, same_person, stat_matches, valid_derivative_object_key,
    validate_derivative_put, validate_page, validate_type,
};
