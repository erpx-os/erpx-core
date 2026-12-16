/**
 * TEST ORACLE — lane 334 retired the billing `public/billing` barrel.
 * `billingCommand`/`advanceBilling` remain in the retained adapter; the
 * actor/input types remain in the retained domain module. Integration and
 * provider suites keep exercising the retained implementations through here.
 */
export { billingCommand, advanceBilling } from "../../modules/billing/server/src/adapters/billing";
export type { BillingActor, BillingInput } from "../../modules/billing/server/src/domain/billing";
