//! Native sandbox email delivery command port for composition.
pub use crate::email_delivery::postgres::{EmailDeliveryError, PgEmailDelivery};
pub use crate::email_delivery::application::{reserve_email_delivery, EmailDeliveryRepository};
pub use crate::email_delivery::domain::EmailDeliveryInput;
