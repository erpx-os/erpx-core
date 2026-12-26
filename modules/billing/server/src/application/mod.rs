pub mod access_event;
pub mod approve_target;
pub mod admin_command;
pub mod billing_owner_write;
pub mod cost;
pub mod enroll;
pub mod enrollment_command;
pub mod evidence_scan;
pub mod evidence_transfer;
pub mod invoice;
pub(crate) mod jobs;
pub mod payment_command;
pub mod workspace;

pub type BillingFuture<'a, T, E> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, E>> + Send + 'a>>;
pub mod forecast_read;
pub mod target;
pub mod target_assignment;
pub mod target_command;
pub mod target_evidence_command;
pub mod target_provider_command;
pub mod target_rate_command;
pub mod target_rollout;
