//! Native Manage ERPX company-onboarding read API.
//!
//! This is the bounded company-lifecycle read slice. No onboarding command,
//! beta team mutation, public-origin policy or Platform operations are migrated
//! by this module.
pub use crate::onboarding::postgres::{read_onboarding_view, PgOnboardingViewRead};
pub use crate::onboarding::application::{onboarding_view, OnboardingViewReadPort};
pub use crate::onboarding::domain::{
    CompanySlot, CompanySlotState, OnboardingActor, OnboardingView,
};
