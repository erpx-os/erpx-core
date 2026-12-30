ALTER TABLE pos_stripe_provider_results DROP CONSTRAINT pos_stripe_provider_results_kind_check;
ALTER TABLE pos_stripe_provider_results ADD CONSTRAINT pos_stripe_provider_results_kind_check CHECK(kind IN ('connection','checkout','promptpay','payment','cancel','refund'));
ALTER TABLE pos_stripe_provider_requests DROP CONSTRAINT pos_stripe_provider_requests_step_check;
ALTER TABLE pos_stripe_provider_requests ADD CONSTRAINT pos_stripe_provider_requests_step_check CHECK(step IN ('create_account','onboarding_link','create_checkout','expire_checkout','create_refund','create_promptpay','cancel_promptpay') OR step ~ '^create_refund_instructions_[0-9]+$');
