//! Portable native Learning eligibility handoff facts and benefit consumption.
pub use crate::eligibility::sources::lock_learning_benefit_sources;
pub use crate::eligibility::application::{
    BenefitCommandEnvelope, BenefitConsumptionRepository, EligibilityFuture,
    EligibilityReadRepository, consume_benefit, finalize_benefit_consumption,
    learning_eligibility_consumer_facts, learning_eligibility_facts,
    prepare_benefit_consumption, validate_benefit_consumption,
};
pub use crate::eligibility::domain::{
    BENEFIT_CONSUMPTION_PURPOSE, BENEFIT_CONSUME_OPERATION, BenefitConsumptionActor,
    BenefitConsumptionCommand, BenefitConsumptionPlan, BenefitConsumptionReceipt,
    BenefitConsumptionRequest, BenefitContinuation, EligibilityCertificateRow,
    EligibilityConsumptionRow,
    EligibilityQuery, EligibilityScope, MAX_ELIGIBILITY_CERTIFICATES, MAX_ELIGIBILITY_CONSUMPTIONS,
    PreparedBenefitConsumption, benefit_consume_identity, benefit_consumption_plan,
    benefit_certificate_expired, benefit_eligibility_required, certificate_source_json,
    eligibility_facts_json, learning_benefit_continuation, require_certificate_current,
    select_benefit_certificate,
};
