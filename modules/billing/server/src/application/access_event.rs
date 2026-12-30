use super::BillingFuture;
use crate::domain::access_event::{AccessEvent, ValidatedAccessEvent};
use crate::domain::actor::BillingActor;
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

pub trait AccessEventRepository: Send {
    type Error: From<BusinessError> + Send;

    fn append<'a>(
        &'a mut self,
        target: &'a HoldingId,
        actor: &'a BillingActor,
        event: &'a ValidatedAccessEvent,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error>;
}

pub async fn record_access_event<R: AccessEventRepository>(
    repository: &mut R,
    actor: &BillingActor,
    target: &HoldingId,
    command: &AccessEvent,
    now: TimestampMillis,
) -> Result<(), R::Error> {
    actor.require_cost_command(target, now).map_err(R::Error::from)?;
    let validated = command.validate().map_err(R::Error::from)?;
    repository.append(target, actor, &validated, now).await
}
