import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {billingInput,type BillingActor,type BillingInput} from '@erpx/billing-server/domain/billing';
import type {BillingView} from "@erpx/billing-ui/lib/billing";
import {billingMonth} from "@erpx/billing-ui/lib/billing";
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {type HoldingTargetBillingPeriodView,type TargetBillingPeriodView} from '@erpx/billing-server/domain/target';
/**
 * Billing command actions whose native owner command is the only authority.
 * `cost`, `delete-cost` and `complete-costs` use the native
 * `require_cost_command` gate, which requires exactly the platform
 * `platform_admin` actor the retained command required, so dispatching them
 * natively preserves the authorized actor set.
 *
 * `retry` and `approve-target-rollout` use the native `require_target_command`
 * gate, which authorizes the selected `holding_owner`. The retained
 * platform-only contract is preserved by the Holding-host navigation safe
 * default: the Platform console moves to the target Holding host before
 * dispatching, so the actor is the Holding owner.
 *
 * `verify-statement`, `verify-provider-cost`, `record-operating-cost`,
 * `review-target-capacity`, `approve-target-extra` and `rate-target` are
 * native-authoritative on the same gate. `enroll` (Holding-owner
 * `require_target_command`) and `approve-target` (platform-admin
 * `require_cost_command`) are native-authoritative too: composition mounts
 * both routers behind real Stripe ports, so absent native transport fails
 * closed instead of running the retained command. `change-plan`,
 * `cancel-hosted` and `withdraw` (Holding-owner `require_target_command`,
 * the retained non-admin set) and `revise-plan` / `assign-target`
 * (platform-admin `require_cost_command`, exactly the retained
 * `adminActions` set) are native-authoritative on the same terms:
 * composition mounts the enrollment and admin routers for every Holding,
 * and the retained service already fails these actions closed with
 * `NATIVE_BILLING_REQUIRED`, so no TypeScript writer is lost. The
 * Stripe payment actions (`portal`, `setup`, `resolve-legacy`,
 * `payment-mode`) are native-authoritative on the
 * `require_payment_command` gate (platform administrator for any
 * customer Holding, Holding owner only for their own — exactly the
 * retained non-admin set): composition mounts the native payment
 * router behind real Stripe ports, and the retained service fails
 * these actions closed with `NATIVE_BILLING_REQUIRED`, so no
 * TypeScript writer is lost there either. With `approve` / `void` on
 * the invoice command, every action in the retained input enum is
 * native-authoritative and this handler has no TypeScript writer
 * fallback.
 *
 * For every action in this set the TypeScript command is never an alternative
 * authority, so a missing or unavailable native transport fails closed.
 */
const nativeBillingCommandActions = new Set<BillingInput["action"]>([
  "cost",
  "delete-cost",
  "complete-costs",
  "retry",
  "approve-target-rollout",
  "verify-statement",
  "verify-provider-cost",
  "record-operating-cost",
  "review-target-capacity",
  "approve-target-extra",
  "rate-target",
  "enroll",
  "approve-target",
  "change-plan",
  "cancel-hosted",
  "withdraw",
  "revise-plan",
  "assign-target",
  "portal",
  "setup",
  "resolve-legacy",
  "payment-mode",
]);
export interface BillingApiRepository {platformAccounts():Promise<{rows:Record<string,unknown>[]}>;holdingSlug(id:string):Promise<{rows:{slug:string}[]}>;}
interface BillingApiPorts {ready():Promise<void>;repository:BillingApiRepository;platformActor():Promise<{userId:string;email:string;role:string;assignmentId?:string}>;workActor(slug:string):Promise<WorkContext>;companyAuthority(actor:WorkContext):Promise<unknown>;error(status:number,code:string,message:string):Error;errorResponse(error:unknown):Response;now():number;id():string;origin():string;publicOrigin(request:Request):string;target(holdingId:string,month:string):Promise<TargetBillingPeriodView>;nativeTarget?(actor:BillingActor,holdingId:string,month:string):Promise<HoldingTargetBillingPeriodView|undefined>;view(actor:BillingActor,holdingId:string):Promise<BillingView|undefined>;body(request:Request):Promise<unknown>;command?(actor:BillingActor,holdingId:string,input:BillingInput,key:string,returnUrl:string):Promise<{ok:boolean;url?:string}>;nativeCostCommand?(actor:BillingActor,holdingId:string,input:BillingInput,key:string):Promise<{ok:boolean;url?:string}>;nativeInvoiceCommand?(actor:BillingActor,holdingId:string,route:string,body:unknown,key:string):Promise<{ok:boolean}>;nativeEvidenceUpload?(request:Request,holdingSlug:string):Promise<{data:{id:string;state:string};status:number}>;nativeEvidenceDownload?(request:Request,holdingSlug:string,evidenceId:string):Promise<{bytes:Uint8Array<ArrayBuffer>;contentType:string;contentDisposition:string}>;}
export function createBillingApi(ports:BillingApiPorts){
function billingHandler(platform: boolean) {
  return async (
    request: Request,
    context: { params: Promise<{ holdingSlug?: string; path?: string[] }> },
  ) => {
    try {
      const params = await context.params,
        
        url = new URL(request.url),
        path = params.path ?? [];
      await ports.ready();
      let holdingId: string | undefined,
        slug = params.holdingSlug,
        actor: BillingActor;
      if (platform) {
        const a = await ports.platformActor();
        if (
          !["platform_admin", "platform_auditor"].includes(a.role) ||
          (request.method !== "GET" && a.role !== "platform_admin")
        )
          throw ports.error(
            403,
            "FORBIDDEN",
            "Platform billing permission required.",
          );
        actor = {
          userId: a.userId,
          email: a.email,
          platform: true,
          assignmentId: a.assignmentId,
          role: a.role,
        };
        holdingId = url.searchParams.get("holdingId") ?? undefined;
      } else {
        const a = await ports.workActor(slug!);
        if (a.role !== "holding_owner")
          throw ports.error(
            403,
            "FORBIDDEN",
            "Only the Holding owner can access billing.",
          );
        await ports.companyAuthority(a);
        holdingId = a.holdingId;
        actor = {
          userId: a.userId,
          email: a.email,
          platform: false,
          holdingId,
          assignmentId: a.assignmentId,
          role: a.role,
        };
      }
      if (platform && !holdingId && request.method === "GET" && !path.length)
        return Response.json(canonicalDestinationLinks({
          data: {
            accounts: (
              await ports.repository.platformAccounts()
            ).rows,
          },
        }));
      if (platform && holdingId === "h003")
        throw ports.error(403, "ERPX_NOT_CUSTOMER", "ERPX is not a customer billing account.");
      if (!holdingId)
        throw ports.error(422, "HOLDING_REQUIRED", "Select a Holding.");
      const holding = (
        await ports.repository.holdingSlug(holdingId)
      ).rows[0];
      if (!holding) throw ports.error(404, "NOT_FOUND", "Holding not found.");
      slug = holding.slug;
      if(request.method==='GET'&&path.length===1&&path[0]==='target'){
        const month=url.searchParams.get('month')??billingMonth(ports.now());
        if(!/^\d{4}-(0[1-9]|1[0-2])$/.test(month))throw ports.error(422,'INVALID_BILLING_MONTH','Choose a valid billing month.');
        // Holding surface: the Rust owner projection is deliberately
        // narrowed (`approval`, `sources`, `statementReconciliation` and
        // `operatingCosts` never leave the owner) and is the sole
        // authority: a missing/unconfigured native read fails closed
        // instead of running the retained TypeScript projection.
        // The Platform surface keeps the full view (its Rust router serves
        // the gateway path directly with the finance projection).
        if(!platform){
          const native=ports.nativeTarget?await ports.nativeTarget(actor,holdingId,month):undefined;
          if(!native)throw ports.error(503,'NATIVE_BILLING_UNAVAILABLE','The native Billing view is unavailable.');
          return Response.json(canonicalDestinationLinks({data:native}),{headers:{'Cache-Control':'private, no-store'}});
        }
        return Response.json(canonicalDestinationLinks({data:await ports.target(holdingId,month)}),{headers:{'Cache-Control':'private, no-store'}});
      }
      // The native evidence transfer router is the sole authority for
      // upload/download. A missing transport fails closed; there is no
      // retained repository or object-store fallback.
      if (path[0] === "evidence") {
        if (!platform)
          throw ports.error(
            403,
            "FORBIDDEN",
            "Evidence is private to Platform billing.",
          );
        
        if (request.method === "GET" && path[1]) {
          const nativeEvidenceDownload = ports.nativeEvidenceDownload;
          if (!nativeEvidenceDownload)
            throw ports.error(
              503,
              "NATIVE_BILLING_EVIDENCE_UNAVAILABLE",
              "The native Billing evidence service is unavailable.",
            );
          const file = await nativeEvidenceDownload(
            request,
            holding.slug,
            path[1],
          );
          return new Response(file.bytes, {
            headers: {
              "Content-Type": file.contentType,
              "Content-Disposition": file.contentDisposition,
              "Cache-Control": "private, no-store",
              "X-Content-Type-Options": "nosniff",
            },
          });
        }
        if (request.method === "POST" && path.length === 1) {
          const nativeEvidenceUpload = ports.nativeEvidenceUpload;
          if (!nativeEvidenceUpload)
            throw ports.error(
              503,
              "NATIVE_BILLING_EVIDENCE_UNAVAILABLE",
              "The native Billing evidence service is unavailable.",
            );
          const uploaded = await nativeEvidenceUpload(request, holding.slug);
          return Response.json(
            canonicalDestinationLinks({ data: uploaded.data }),
            { status: uploaded.status },
          );
        }
      }
      const invoicePath =
        path.length === 3 &&
        path[0] === "invoices" &&
        typeof path[1] === "string" &&
        path[2] === "void";
      if (request.method === "POST" && (path.length === 0 || invoicePath)) {
        const input = billingInput.parse(await ports.body(request));
        const key = request.headers.get("Idempotency-Key") ?? "";
        const invoiceRoute = invoicePath
          ? `/${path[1]}/void`
          : input.action === "approve"
            ? ""
            : input.action === "void"
              ? input.invoiceId
                ? `/${input.invoiceId}/void`
                : "missing"
              : null;
        if (invoiceRoute !== null) {
          if (invoiceRoute === "missing")
            throw ports.error(
              422,
              "INVOICE_REQUIRED",
              "Choose the invoice to void.",
            );
          if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
            throw ports.error(
              422,
              "COMMAND_KEY_REQUIRED",
              "Idempotency-Key required.",
            );
          const nativeInvoiceCommand = ports.nativeInvoiceCommand;
          if (!nativeInvoiceCommand)
            throw ports.error(
              503,
              "NATIVE_BILLING_UNAVAILABLE",
              "The native Billing invoice command is unavailable.",
            );
          const data = await nativeInvoiceCommand(
            actor,
            holdingId,
            invoiceRoute,
            input,
            key,
          );
          if (!data)
            throw ports.error(
              503,
              "NATIVE_BILLING_UNAVAILABLE",
              "The native Billing invoice command is unavailable.",
            );
          return Response.json(canonicalDestinationLinks({ data }), {
            headers: { "Cache-Control": "private, no-store" },
          });
        }
        if (nativeBillingCommandActions.has(input.action)) {
          if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
            throw ports.error(
              422,
              "COMMAND_KEY_REQUIRED",
              "Idempotency-Key required.",
            );
          const nativeCostCommand = ports.nativeCostCommand;
          if (!nativeCostCommand)
            throw ports.error(
              503,
              "NATIVE_BILLING_UNAVAILABLE",
              "The native Billing command is unavailable.",
            );
          const data = await nativeCostCommand(actor, holdingId, input, key);
          if (!data)
            throw ports.error(
              503,
              "NATIVE_BILLING_UNAVAILABLE",
              "The native Billing command is unavailable.",
            );
          return Response.json(canonicalDestinationLinks({ data }), {
            headers: { "Cache-Control": "private, no-store" },
          });
        }
        // Unreachable: the retained input enum is exhaustive and every
        // action is handled above (invoice pair, then the native set).
        // No retained TypeScript writer remains as a fallback.
        throw ports.error(404, "NOT_FOUND", "Billing route not found.");
      }
      if (path.length)
        throw ports.error(404, "NOT_FOUND", "Billing route not found.");
      if (request.method === "GET") {
        // The native Billing workspace is the sole authority for the view. A
        // missing/unconfigured or malformed native response fails closed; the
        // retained TypeScript SQL view is no longer an alternative reader.
        const data = await ports.view(actor, holdingId);
        if (!data)
          throw ports.error(
            503,
            "NATIVE_BILLING_UNAVAILABLE",
            "The native Billing view is unavailable.",
          );
        return Response.json(
          canonicalDestinationLinks({ data }),
          { headers: { "Cache-Control": "private, no-store" } },
        );
      }
      throw ports.error(404, "NOT_FOUND", "Billing route not found.");
    } catch (error) {
      return ports.errorResponse(error);
    }
  };
}

return {billingHandler};}
