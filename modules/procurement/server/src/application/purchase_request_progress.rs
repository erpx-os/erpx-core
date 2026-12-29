use crate::domain::purchase_request_progress::{
    ProgressActor, ProgressFacts, ProgressRequest, PurchaseRequestProgress, project_purchase_progress,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use std::{future::Future, pin::Pin};

pub type ProgressFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait PurchaseProgressRepository: Send {
    fn access<'a>(
        &'a mut self,
        actor: &'a ProgressActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> ProgressFuture<'a, ()>;

    fn request<'a>(
        &'a mut self,
        company_id: &'a CompanyId,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        id: &'a str,
    ) -> ProgressFuture<'a, Option<ProgressRequest>>;

    fn facts<'a>(
        &'a mut self,
        company_id: &'a CompanyId,
        request: &'a ProgressRequest,
    ) -> ProgressFuture<'a, ProgressFacts>;
}

pub async fn purchase_request_progress(
    actor: &ProgressActor,
    repository: &mut dyn PurchaseProgressRepository,
    id: &str,
    now: TimestampMillis,
) -> Result<PurchaseRequestProgress, BusinessError> {
    actor.require_active(now)?;
    if id.trim().is_empty() {
        return Err(BusinessError::invalid(
            "PURCHASE_REQUEST_REQUIRED",
            "Purchase progress needs a purchase request.",
        ));
    }
    repository.access(actor, id, now).await?;
    let request = repository
        .request(
            &actor.company_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
            id,
        )
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "PURCHASE_REQUEST_NOT_FOUND",
                "The purchase request was not found.",
            )
        })?;
    if request.kind != "purchase" {
        return Err(BusinessError::invalid(
            "PURCHASE_REQUEST_REQUIRED",
            "Purchase progress is available only for purchase requests.",
        ));
    }
    let facts = repository.facts(&actor.company_id, &request).await?;
    project_purchase_progress(
        &request,
        &facts,
        actor.can_purchase(),
        actor.can_finance(),
    )
}
