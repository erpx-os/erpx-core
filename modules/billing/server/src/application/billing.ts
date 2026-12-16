import {z} from 'zod';
import {billingMonth,monthBounds,proratedSupport,type BillingView,type InvoiceLine} from "@erpx/billing-ui/lib/billing";
import {monthBounds as targetMonthBounds} from "@erpx/billing-ui/lib/billing";
import {stripeList,stripeUrl,testObject,type BillingStripe} from '@erpx/billing-server/domain/stripe';
import {billingInput,type BillingActor,type BillingInput} from '@erpx/billing-server/domain/billing';
import type {BillingReceipt,BillingAccount,BillingEnrollment,BillingPeriod,BillingPlan,BillingInvoiceRow,BillingViewFacts} from '@erpx/billing-server/domain/billing';
import type {TargetBillingPeriodView} from '@erpx/billing-server/domain/target';
export interface BillingRepository {recordRatingRun(value0:string,value1:string,value2:string,value3:string,value4:string,value5:string,value6:string,value7:string,value8:number|null,value9:string,value10:string,value11:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
retainRatedPeriod(value0:string,value1:string,value2:string,value3:string,value4:string,value5:string,value6:number,value7:number,value8:string,value9:string,value10:string,value11:number|null,value12:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
activeEnrollmentForAdvance(value0:string):Promise<{rows:BillingEnrollment[];rowCount:number|null}>;
latestEnrollmentPeriod(value0:string):Promise<{rows:BillingPeriod[];rowCount:number|null}>;
recordScheduledChange(value0:string,value1:string,value2:string,value3:string,value4:string,value5:string,value6:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
endEnrollment(value0:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
activatePendingPlan(value0:string,value1:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
effectivePlan(value0:string,value1:string):Promise<{rows:BillingPlan[];rowCount:number|null}>;
createBillingPeriod(value0:string,value1:string,value2:string,value3:string,value4:number,value5:number,value6:string,value7:number,value8:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
closeElapsedPeriods(value0:string,value1:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
begin():Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
lockHolding(value0:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
lockCommand(value0:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
receipt(value0:string):Promise<{rows:BillingReceipt[];rowCount:number|null}>;
commitReplay():Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
holdingExists(value0:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
ensureAccount(value0:string,value1:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
lockedAccount(value0:string):Promise<{rows:BillingAccount[];rowCount:number|null}>;
activeEnrollment(value0:string):Promise<{rows:BillingEnrollment[];rowCount:number|null}>;
retainCustomer(value0:string,value1:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
enroll(value0:string,value1:string,value2:string | undefined,value3:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
retainConsentedCard(value0:string,value1:string,value2:number,value3:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
automaticOpenInvoices(value0:string):Promise<{rows:BillingInvoiceRow[];rowCount:number|null}>;
queueManualInvoice(value0:string,value1:string,value2:string,value3:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
withdrawConsent(value0:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
setPaymentMode(value0:string,value1:"manual" | "auto" | undefined):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
lockTargetSnapshot(value0:string,value1:string | undefined):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
targetRolloutEligible(value0:string,value1:string | undefined):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
approvedTargetPeriod(value0:string,value1:string | undefined):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
legacyEnrollmentOverlap(value0:string,value1:number,value2:number):Promise<{rows:BillingEnrollment[];rowCount:number|null}>;
monthInvoiceExists(value0:string,value1:string | undefined):Promise<{rows:BillingInvoiceRow[];rowCount:number|null}>;
activeTargetEnrollment(value0:string):Promise<{rows:BillingEnrollment[];rowCount:number|null}>;
enrollTarget(value0:string,value1:string,value2:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
retainedTargetEnrollment(value0:string):Promise<{rows:BillingEnrollment[];rowCount:number|null}>;
targetPeriod(value0:string,value1:string | undefined):Promise<{rows:BillingPeriod[];rowCount:number|null}>;
insertTargetInvoice(value0:string,value1:string,value2:string,value3:number|null,value4:string,value5:"manual"|"auto",value6:number,value7:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
approveTargetRating(value0:string,value1:string | undefined,value2:string,value3:number,value4:unknown,value5:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
queueTargetIssue(value0:string,value1:string,value2:string,value3:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
incrementAccountVersion(value0:string):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
recordCommandAudit(value0:string,value1:string,value2:string,value3:unknown,value4:unknown,value5:string,value6:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
recordCommandReceipt(value0:string,value1:string,value2:string,value3:number):Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
commit():Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;
rollback():Promise<{rows:Record<string,unknown>[];rowCount:number|null}>;release():void;calculateTarget(holdingId:string,month:string,now:number):Promise<TargetBillingPeriodView>;}
interface BillingPorts {error(status:number,code:string,message:string):Error;hash(value:string):string;id():string;now():number;session():Promise<BillingRepository>;view(holdingId:string):Promise<BillingViewFacts>;}
export function createBillingService(ports:BillingPorts){function fail(code:string,message:string):never{throw ports.error(409,code,message)}
/**
 * Actions whose native owner command is the only authority.
 *
 * `cost`, `delete-cost`, `complete-costs`, `approve`, `void`, `revise-plan`
 * and `assign-target` all use the owner `require_cost_command` gate, which
 * requires exactly the platform
 * `platform_admin` actor the retained command required, so dispatching them
 * natively preserves the authorized actor set. The invoice commands keep the
 * same closed/complete-period, CAS, receipt and issue/void outbox contract the
 * deleted TypeScript approval wrote.
 *
 * `retry` also uses the native `require_target_command` gate. The retained
 * platform-only contract is preserved by the Holding-host navigation safe
 * default: a Platform reviewer is first navigated to the target Holding host,
 * where the action is authorized as that Holding's `holding_owner`.
 *
 * `change-plan`, `cancel-hosted` and `withdraw` are likewise native-only:
 * the native enrollment command is their only authority, so the retained
 * TypeScript cases were deleted.
 *
 * The target-evidence/provider/rollout/rate actions are likewise
 * native-only (see `native-billing.ts`). `enroll` and `approve-target`
 * are guarded native-only too: residual TypeScript calls fail closed and
 * their retained switch cases are deleted only after live native
 * verification. The Stripe payment actions (`portal`, `setup`,
 * `resolve-legacy`, `payment-mode`) are likewise guarded native-only
 * on the `require_payment_command` gate, which is exactly the retained
 * non-admin actor set; their retained switch cases stay unreachable
 * until live native verification. Every action in the retained input
 * enum is now native-guarded in this service.
 */
const nativeActions = new Set<BillingInput["action"]>([
  "cost",
  "delete-cost",
  "complete-costs",
  "approve",
  "void",
  "retry",
  "approve-target-rollout",
  "verify-statement",
  "verify-provider-cost",
  "record-operating-cost",
  "review-target-capacity",
  "approve-target-extra",
  "rate-target",
  "revise-plan",
  "assign-target",
  "change-plan",
  "cancel-hosted",
  "withdraw",
  "enroll",
  "approve-target",
  "portal",
  "setup",
  "resolve-legacy",
  "payment-mode",
]);
const adminActions = new Set([
  "cost",
  "delete-cost",
  "complete-costs",
  "revise-plan",
  "assign-target",
  "approve-target",
]);
async function storeTargetRating(
  c: BillingRepository,
  target: TargetBillingPeriodView,
  actor: BillingActor,
  reason: string,
  now: number,
) {
  if (!target.assignment || !target.price)
    fail("TARGET_ASSIGNMENT_REQUIRED", "Assign a target price before rating this month.");
  const bounds = monthBounds(target.month);
  const state = target.completeness.ready ? "ready" : "held";
  const snapshotId = target.completeness.meterSnapshotId ?? "missing";
  await c.recordRatingRun(ports.id(),target.holdingId,target.month,target.price.id,snapshotId,state,JSON.stringify(target.completeness.missing),JSON.stringify(target.lines),target.totalSatang,actor.userId,reason,now);
  await c.retainRatedPeriod(target.holdingId,target.month,target.price.id,target.assignment.effectiveMonth,target.assignment.mode,snapshotId,Math.max(bounds.start, target.assignment.serviceStartedAt),bounds.end,state,JSON.stringify(target.completeness.missing),JSON.stringify(target.lines),target.totalSatang,now);
}

async function advanceBilling(
  c: BillingRepository,
  holdingId: string,
  now: number,
) {
  const e = (
    await c.activeEnrollmentForAdvance(holdingId)
  ).rows[0];
  if (!e) return;
  const last = (
    await c.latestEnrollmentPeriod(e.id)
  ).rows[0];
  let start = last ? Number(last.end_at) : Number(e.started_at);
  for (let safety = 0; start <= now && safety < 1200; safety++) {
    if (e.effective_at && start >= Number(e.effective_at)) {
      await c.recordScheduledChange(ports.id(),holdingId,"system",e.pending_end ? "hosted-ended" : "plan-effective","Scheduled month-end change applied",JSON.stringify({
          enrollmentId: e.id,
          plan: e.pending_plan,
          effectiveAt: e.effective_at,
          sandbox: true,
        }),now);

      if (e.pending_end) {
        await c.endEnrollment(e.id);
        break;
      }
      if (e.pending_plan) e.plan_id = e.pending_plan;
      await c.activatePendingPlan(e.id,e.plan_id);
      e.effective_at = null;
    }
    const month = billingMonth(start),
      bounds = monthBounds(month);
    const plan = (
      await c.effectivePlan(e.plan_id,month)
    ).rows[0];
    if (!plan) throw new Error("BILLING_PLAN_MISSING");
    await c.createBillingPeriod(ports.id(),holdingId,e.id,month,start,bounds.end,plan.id,plan.revision,proratedSupport(Number(plan.support_satang), start, month));
    start = bounds.end;
  }
  await c.closeElapsedPeriods(holdingId,now);
}

async function billingCommand(
  actor: BillingActor,
  holdingId: string,
  input: BillingInput,
  key: string,
  stripe: BillingStripe,
  returnUrl: string,
  now = ports.now(),
) {
  input = billingInput.parse(input);
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw ports.error(
      422,
      "COMMAND_KEY_REQUIRED",
      "Idempotency-Key required.",
    );
  if (nativeActions.has(input.action))
    fail(
      "NATIVE_BILLING_REQUIRED",
      "This billing action is served by the native Billing command.",
    );
  if (
    actor.platform
      ? !adminActions.has(input.action)
      : adminActions.has(input.action) || actor.holdingId !== holdingId
  )
    throw ports.error(
      403,
      "FORBIDDEN",
      "This billing action is unavailable for this role.",
    );
  const digest = ports.hash(JSON.stringify({ actor: actor.userId, holdingId, input }));
  const c = await ports.session();
  try {
    await c.begin();
    await c.lockHolding(`billing:${holdingId}`);
    await c.lockCommand(`billing-command:${key}`);
    const receipt = (
      await c.receipt(key)
    ).rows[0];
    if (receipt) {
      if (receipt.digest !== digest)
        fail("KEY_CONFLICT", "This key belongs to another request.");
      await c.commitReplay();
      return JSON.parse(receipt.result_json) as { ok: boolean; url?: string };
    }
    const exists = (
      await c.holdingExists(holdingId)
    ).rowCount;
    if (!exists) throw ports.error(404, "NOT_FOUND", "Holding not found.");
    await c.ensureAccount(holdingId,now);
    const a = (
      await c.lockedAccount(holdingId)
    ).rows[0];
    if (Number(a.version) !== input.version)
      fail("VERSION_CONFLICT", "Billing changed. Refresh and review again.");
    await advanceBilling(c, holdingId, now);
    const e = (
      await c.activeEnrollment(holdingId)
    ).rows[0];
    const result: { ok: boolean; url?: string } = { ok: true };
    const customer = async () => {
      if (!a.customer_id) {
        const s = testObject(
          await stripe(
            "customers",
            { email: actor.email, "metadata[holding_id]": holdingId },
            `erpx-billing-customer-${holdingId}`,
          ),
        );
        a.customer_id = s.id;
        await c.retainCustomer(holdingId,s.id);
      }
      return a.customer_id as string;
    };
    switch (input.action) {
      case "enroll": {
        if (e) fail("ALREADY_ENROLLED", "A Hosted enrollment already exists.");
        if (!input.planId) fail("PLAN_REQUIRED", "Choose a Support plan.");
        const subscriptionList = await stripe(
          `subscriptions?customer=${encodeURIComponent(await customer())}&status=all&limit=100`,
        );
        if (subscriptionList.has_more)
          fail(
            "LEGACY_REVIEW_REQUIRED",
            "Review the full legacy Subscription history in Stripe before enrolling.",
          );
        const subscriptions = stripeList(subscriptionList);
        if (
          subscriptions.some(
            (s) =>
              !["canceled", "incomplete_expired"].includes(String(s.status)),
          )
        )
          fail(
            "LEGACY_ACTIVE",
            "Cancel the legacy test Subscription through Stripe before enrolling.",
          );
        await c.enroll(ports.id(),holdingId,input.planId,now);
        await advanceBilling(c, holdingId, now);
        break;
      }
      case "portal":
      case "resolve-legacy":
      case "setup": {
        const id = await customer();
        const setup = input.action === "setup";
        const s = await stripe(
          setup ? "checkout/sessions" : "billing_portal/sessions",
          setup
            ? {
                customer: id,
                mode: "setup",
                currency: "thb",
                "payment_method_types[0]": "card",
                success_url: returnUrl,
                cancel_url: returnUrl,
                "setup_intent_data[metadata][holding_id]": holdingId,
              }
            : { customer: id, return_url: returnUrl },
          `erpx-billing-link-${key}`,
        );
        result.url =
          stripeUrl(s.url, ["checkout.stripe.com", "billing.stripe.com"]) ??
          undefined;
        break;
      }
      case "payment-mode": {
        if (!input.paymentMode)
          fail("MODE_REQUIRED", "Choose manual or auto payment.");
        if (input.paymentMode === "auto") {
          if (input.consent !== true)
            fail("CONSENT_REQUIRED", "Explicit Auto-pay consent is required.");
          const card = stripeList(
            await stripe(
              `payment_methods?customer=${encodeURIComponent(await customer())}&type=card&limit=1`,
            ),
          )[0];
          if (!card)
            fail("CARD_REQUIRED", "Save a test card with Stripe first.");
          testObject(card);
          await stripe(
            `customers/${a.customer_id}`,
            { "invoice_settings[default_payment_method]": card.id },
            `erpx-billing-card-${key}`,
          );
          const details = z
            .object({
              brand: z.string(),
              last4: z.string(),
              exp_month: z.number(),
              exp_year: z.number(),
            })
            .parse(card.card);
          await c.retainConsentedCard(holdingId,JSON.stringify({ id: card.id, ...details }),now,actor.userId);
        } else {
          // Pause each open automatic invoice before acknowledging withdrawal. Stable keys survive retries.
          const open = (
            await c.automaticOpenInvoices(holdingId)
          ).rows;
          for (const inv of open) {
            await stripe(
              `invoices/${inv.stripe_id}`,
              { auto_advance: "false" },
              `erpx-stop-auto-${key}-${inv.id}`,
            );
            await c.queueManualInvoice(`manual-${inv.id}-${key}`,holdingId,inv.id,now);
          }
          await c.withdrawConsent(holdingId);
        }
        await c.setPaymentMode(holdingId,input.paymentMode);
        break;
      }
      case "approve-target": {
        if (!input.targetMonth) fail("TARGET_MONTH_REQUIRED", "Choose a target billing month.");
        // Projection refresh locks this snapshot row before replacing source
        // meters and seats. Hold the same row through invoice freeze so a
        // concurrent refresh cannot change the reviewed billing inputs.
        await c.lockTargetSnapshot(holdingId,input.targetMonth);
        const target = await c.calculateTarget( holdingId, input.targetMonth, now);
        if (target.assignment?.mode !== "sandbox_invoice")
          fail("TARGET_SHADOW_ONLY", "This Holding is configured for shadow rating only.");
        if (!(await c.targetRolloutEligible(holdingId,input.targetMonth)).rowCount)
          fail("TARGET_ROLLOUT_NOT_READY", "This Holding needs Sandbox test designation or approved rollout evidence.");
        if (!target.completeness.ready || target.totalSatang === null)
          fail("TARGET_PERIOD_INCOMPLETE", `Hold the entire invoice: ${target.completeness.missing.join(", ")}.`);
        if (target.invoice || (await c.approvedTargetPeriod(holdingId,input.targetMonth)).rowCount) fail("ALREADY_ISSUED", "The target period is already approved.");
        await storeTargetRating(c, target, actor, input.reason, now);
        const bounds = targetMonthBounds(input.targetMonth);
        await advanceBilling(c, holdingId, now);
        const legacy = (await c.legacyEnrollmentOverlap(holdingId,bounds.start,bounds.end)).rowCount;
        if (legacy) fail("LEGACY_ENROLLMENT_ACTIVE", "Close the grandfathered Support enrollment before switching a month to target billing.");
        const oldInvoices = (await c.monthInvoiceExists(holdingId,input.targetMonth)).rowCount;
        if (oldInvoices) fail("MONTH_ALREADY_INVOICED", "This Holding already has an invoice for the month.");
        let enrollment = (await c.activeTargetEnrollment(holdingId)).rows[0];
        if (!enrollment) {
          await c.enrollTarget(ports.id(),holdingId,Math.max(bounds.start, target.assignment.serviceStartedAt));
          await advanceBilling(c, holdingId, now);
          enrollment = (await c.retainedTargetEnrollment(holdingId)).rows[0];
        }
        const p = (await c.targetPeriod(enrollment.id,input.targetMonth)).rows[0];
        if (!p || !p.closed_at) fail("TARGET_PERIOD_MISSING", "The target service period is not closed.");
        if (a.payment_mode === "auto" && (!a.consent_at || !a.card_json))
          fail("CONSENT_REQUIRED", "Auto-pay needs a saved card and consent.");
        await customer();
        const lines = target.lines;
        const aiAmount = lines.filter(line => line.kind === "ai")
          .reduce((sum, line) => sum + (line.amountSatang ?? 0), 0);
        const extraAmount = lines.filter(line => line.kind === "extra")
          .reduce((sum, line) => sum + (line.amountSatang ?? 0), 0);
        const serviceStart = Math.max(bounds.start, target.assignment.serviceStartedAt);
        const invoiceLines: InvoiceLine[] = [
          { description: `Sandbox Holding platform fee · ${input.targetMonth}`,
            amount: lines.find(line => line.kind === "base")?.amountSatang ?? 0,
            start: serviceStart, end: bounds.end },
          { description: "Active named seats · prorated seat-months",
            amount: lines.find(line => line.kind === "seat" && line.sourceKey === null)?.amountSatang ?? 0,
            start: serviceStart, end: bounds.end },
          { description: "Original file storage over included allowance",
            amount: lines.find(line => line.kind === "storage" && line.sourceKey === null)?.amountSatang ?? 0,
            start: serviceStart, end: bounds.end },
          { description: "Verified Platform-key AI usage plus 10%",
            amount: aiAmount, start: serviceStart, end: bounds.end },
          { description: "Separately approved setup and Support services",
            amount: extraAmount, start: serviceStart, end: bounds.end },
        ].filter(line => line.amount !== 0);
        if (!invoiceLines.length) invoiceLines.push({ description: "Sandbox Holding service", amount: 0,
          start: serviceStart, end: bounds.end });
        const invoiceId = ports.id();
        await c.insertTargetInvoice(invoiceId,holdingId,p.id,target.totalSatang,JSON.stringify(invoiceLines),a.payment_mode,now,actor.userId);
        await c.approveTargetRating(holdingId,input.targetMonth,actor.userId,now,input.reason,invoiceId);
        await c.queueTargetIssue(`issue-${invoiceId}`,holdingId,invoiceId,now);
        break;
      }
    }
    await c.incrementAccountVersion(holdingId);
    await c.recordCommandAudit(ports.id(),holdingId,actor.userId,input.action,input.reason,JSON.stringify(input),now);
    await c.recordCommandReceipt(key,digest,JSON.stringify(result),now);
    await c.commit();
    return result;
  } catch (error) {
    await c.rollback();
    throw error;
  } finally {
    c.release();
  }
}
async function billingView(holdingId:string,now=ports.now()):Promise<BillingView>{return {sandbox:true,now,...await ports.view(holdingId)}}
return {advanceBilling,billingView,billingCommand};}
