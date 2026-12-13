import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../../../../../../../platform/runtime/server/src/public/runtime";
import { errorResponse, ApiError } from "@erpx/platform-runtime-server/public/http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";

export const dynamic = "force-dynamic";
type Context={params:Promise<{holdingSlug:string;path?:string[]}>};

// GET arms deleted (N360): gateway pins own all five inbox GETs (Rust inbox_router, PDA-mounted).
export async function POST(request:Request,context:Context){
  try{
    const origin=request.headers.get("origin");
    if(origin&&origin!==requestPublicOrigin(request))throw new ApiError(403,"ORIGIN_FORBIDDEN","Use the application origin.");
    const key=request.headers.get("Idempotency-Key");
    if(!key)throw new ApiError(422,"IDEMPOTENCY_KEY_REQUIRED","Idempotency-Key is required.");
    const {holdingSlug}=await context.params;
    const actor=await requireWorkContext(holdingSlug);
    await holdingResources(actor.holdingId);
    await request.json();
    // POST notices arm deleted (OCW618): gateway pin inbox/notices owns it
    // natively (Rust inbox_write_router, composition InboxWriteBackend).
    // POST notifications/{id}/state arm deleted (N507, N478 200-path proof):
    // gateway pin inbox/notifications/{id}/state owns it natively.
    throw new ApiError(404,"INBOX_RESOURCE_NOT_FOUND","Inbox resource not found.");
  }catch(error){return errorResponse(error);}
}
