ALTER TABLE customer_portal_actions DROP CONSTRAINT customer_portal_actions_action_check;
ALTER TABLE customer_portal_actions ADD CONSTRAINT customer_portal_actions_action_check CHECK(action IN ('acknowledge_delivery','request_support','request_cancellation'));
