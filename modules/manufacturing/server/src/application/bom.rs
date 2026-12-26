//! Native Manufacturing BOM register use case.
//!
//! Repository SQL stays on the caller's retained serializable Holding
//! transaction. The application enforces the current actor policy and
//! validates every bounded owner row before presentation.
use crate::domain::bom::{
    BomActor, BomRegister, BomSpecification, identifier, specification_id_invalid,
    specification_not_found, validate_register,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use std::future::Future;

pub type BomReadFuture<'a, T, E> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait BomReadRepository: Send {
    type Error: From<BusinessError> + Send;

    fn specifications<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> BomReadFuture<'a, Vec<BomSpecification>, Self::Error>;

    fn specification<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> BomReadFuture<'a, Option<BomSpecification>, Self::Error> {
        Box::pin(async move {
            let specifications = self.specifications(company).await?;
            Ok(specifications
                .into_iter()
                .find(|specification| specification.id == id))
        })
    }
}

pub async fn bom_register<R: BomReadRepository>(
    actor: &BomActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<BomRegister, R::Error> {
    actor.require_read(now)?;
    let specifications = repository.specifications(&actor.company_id).await?;
    validate_register(actor, specifications).map_err(Into::into)
}

pub async fn bom_specification<R: BomReadRepository>(
    actor: &BomActor,
    repository: &mut R,
    specification_id: &str,
    now: TimestampMillis,
) -> Result<BomSpecification, R::Error> {
    actor.require_read(now).map_err(Into::into)?;
    if !identifier(specification_id) {
        return Err(specification_id_invalid().into());
    }
    let specification = repository
        .specification(&actor.company_id, specification_id)
        .await?
        .ok_or_else(|| R::Error::from(specification_not_found()))?;
    validate_register(actor, vec![specification.clone()]).map_err(R::Error::from)?;
    Ok(specification)
}
