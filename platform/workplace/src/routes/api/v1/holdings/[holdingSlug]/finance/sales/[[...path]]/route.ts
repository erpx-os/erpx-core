import {nativeServiceCustomerReceiptReadback,requireNativeSalesReceipt,requireNativeSalesReceiptExport,nativeSalesDefaultsWorkspace,NativeFinanceReadError} from '@erpx/finance-ui/public/server';
import {nativeSalesInvoiceList} from '@erpx/finance-ui/lib/native-sales-invoice-list';
import {salesQuerySchema} from '@erpx/finance-server/public/sales';
import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { z } from "zod";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import {salesWorkspace} from '@erpx/finance-server/public/sales';
type Context = { params: Promise<{ holdingSlug: string; path?: string[] }> };
type Actor = Awaited<ReturnType<typeof requireWorkContext>>;
function nativeActor(actor: Actor, holdingSlug: string) {
  return actor.authority && actor.iam
    ? {
        userId: actor.userId,
        holdingId: actor.holdingId,
        holdingSlug,
        companyId: actor.companyId,
        branchId: actor.branchId,
        departmentId: actor.departmentId,
        assignmentId: actor.assignmentId,
        role: actor.role,
        assignmentScope: actor.assignmentScope,
        scope:
          actor.scope.kind === "holding"
            ? ({ kind: "holding" } as const)
            : actor.scope.kind === "branch"
              ? ({ kind: "branch" as const, branchSlug: actor.scope.branchSlug ?? "" })
              : {
                  kind: "department" as const,
                  branchSlug: actor.scope.branchSlug ?? undefined,
                  departmentSlug: actor.scope.departmentSlug ?? "",
                },
        authority: { revision: actor.authority.revision, assignmentVersion: actor.authority.assignmentVersion },
        modules: actor.modules,
        iam: { permissions: actor.iam.permissions },
      }
    : undefined;
}
const headers = { "Cache-Control": "private, no-store" };
export async function GET(request: Request, context: Context) {
  try {
    const { holdingSlug, path = [] } = await context.params;
    const actor = requirePermission(await requireWorkContext(holdingSlug), "finance.read");
    if(path[0]==='receipts'&&path[1]&&(path.length===2||path.length===3&&path[2]==='export')){
      if(process.env.ERPX_NATIVE_FINANCE_SERVICE_PAYMENT_CONFIG!==undefined){
        const native=await nativeServiceCustomerReceiptReadback(request,actor,holdingSlug,path[1],path[2]==='export');
        if(native)return native;
      }
      if(path.length===3)return await requireNativeSalesReceiptExport(request,actor,holdingSlug,path[1]);
      const data=await requireNativeSalesReceipt(actor,holdingSlug,path[1],request.headers);
      return Response.json(canonicalDestinationLinks({data}),{headers});
    }
    if (!path.length) {
      const raw = Object.fromEntries(new URL(request.url).searchParams);
      const query = salesQuerySchema.parse(raw);
      if (query.tab === "invoices") {
        const native = await nativeSalesInvoiceList(nativeActor(actor, holdingSlug), holdingSlug, {tab: "invoices", q: query.q || undefined, status: query.status || undefined, startDate: query.startDate, endDate: query.endDate, currency: query.currency, queue: query.queue, cursor: query.cursor});
        if (!native) throw new ApiError(503, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance sales service is unavailable.");
        return Response.json(canonicalDestinationLinks({ data: native }), { headers });
      }
      return Response.json(canonicalDestinationLinks({ data: await salesWorkspace(actor, raw) }), { headers });
    }
    if (path[0] === "defaults" && path.length === 1) {
      const native = await nativeSalesDefaultsWorkspace(nativeActor(actor, holdingSlug), holdingSlug);
      if (!native) throw new ApiError(503, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance sales defaults service is unavailable.");
      return Response.json(canonicalDestinationLinks({ data: native }), { headers });
    }
    throw new ApiError(404, "NOT_FOUND", "Sales interface not found.");
  } catch (error) { return failure(error); }
}
export async function POST(request: Request, context: Context) {
  try {
    const origin = request.headers.get("origin"); if (origin && origin !== requestPublicOrigin(request)) throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    const { holdingSlug, path = [] } = await context.params;
    throw new ApiError(404, "NOT_FOUND", "Sales command not found.");
  } catch (error) { return failure(error); }
}
function failure(error: unknown) {
  if (error instanceof NativeFinanceReadError) {
    if (error.code === "NATIVE_FINANCE_CONTEXT_CHANGED") return errorResponse(new ApiError(409, "WORK_CONTEXT_CHANGED", "Your work role changed. Reload and review before submitting."));
    const status = error.status && error.status >= 400 && error.status <= 599 ? error.status : 503;
    return errorResponse(new ApiError(status, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance sales service is unavailable."));
  }
  if (error instanceof z.ZodError) return errorResponse(new ApiError(422, "VALIDATION_FAILED", error.issues[0]?.message ?? "Check the sales form."));
  if (error instanceof SyntaxError) return errorResponse(new ApiError(422, "INVALID_JSON", "Use valid JSON."));
  return errorResponse(error);
}
