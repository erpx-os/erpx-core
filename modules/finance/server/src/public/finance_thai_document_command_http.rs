//! Owner-local Finance Thai document command HTTP ingress.
pub use crate::adapters::finance_thai_document_command_http::{
    FinanceThaiDocumentChangeRequest, FinanceThaiDocumentCommandHttpBackend,
    FinanceThaiDocumentCommandHttpFuture, FinanceThaiDocumentCommandHttpState,
    FinanceThaiDocumentCommandHttpTarget, FinanceThaiDocumentCommandOriginPolicy,
    FinanceThaiDocumentCommandResponse, FinanceThaiDocumentDecideRequest,
    FinanceThaiDocumentIssueRequest, finance_thai_document_command_http_router,
    finance_thai_document_command_http_router_with_origin_policy,
};
