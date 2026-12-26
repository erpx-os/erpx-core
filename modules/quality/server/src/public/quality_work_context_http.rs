//! Native Quality work-context HTTP ingress.
pub use crate::adapters::quality_work_context_http::{
    QUALITY_WORK_CONTEXT_ROUTES, QualityWorkContextBackend, QualityWorkContextFuture,
    QualityWorkContextRequest, QualityWorkContextTarget, quality_work_context_router,
};
pub use crate::adapters::quality_work_context_backend::{
    FailClosedQualityWorkContextPurchasePort, FailClosedQualityWorkContextSessionPort,
    PgQualityWorkContextBackend, QualityHistoryWitness, QualityWorkContextPurchaseFuture,
    QualityWorkContextPurchasePort, QualityWorkContextSession, QualityWorkContextSessionPort,
};
