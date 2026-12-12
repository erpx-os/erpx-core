import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../../../../../../../platform/runtime/server/src/public/runtime";
import { errorResponse, ApiError } from "@erpx/platform-runtime-server/public/http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { isTransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { sendNotice, changeInboxState } from "@erpx/collaboration-server/public/inbox";

export const dynamic = "force-dynamic";
type Context={params:Promise<{holdingSlug:string;path?:string[]}>};
const response=(data:unknown)=>Response.json(canonicalDestinationLinks({data}),{headers:{"Cache-Control":"private, no-store"}});

// GET arms deleted (N360): gateway pins own all five inbox GETs (Rust inbox_router, PDA-mounted).
export async function POST(request:Request,context:Context){
  try{
    const origin=request.headers.get("origin");
    if(origin&&origin!==requestPublicOrigin(request))throw new ApiError(403,"ORIGIN_FORBIDDEN","Use the application origin.");
    const key=request.headers.get("Idempotency-Key");
    if(!key)throw new ApiError(422,"IDEMPOTENCY_KEY_REQUIRED","Idempotency-Key is required.");
    const {holdingSlug,path=[]}=await context.params;
    const actor=await requireWorkContext(holdingSlug),{write}=await holdingResources(actor.holdingId);
    const input=await request.json();
    if(path.length===1&&path[0]==="notices"){
      if(!isTransactionalSqlDatabase(write))throw new Error("TRANSACTION_REQUIRED");
      return response(await sendNotice(write,actor,input,key));
    }
    if(path.length===3&&path[0]==="notifications"&&path[2]==="state"){
      if(!input||typeof input!=="object"||
        !("read" in input||"archived" in input)||
        ("read" in input&&typeof input.read!=="boolean")||
        ("archived" in input&&typeof input.archived!=="boolean"))
        throw new ApiError(422,"INVALID_INBOX_STATE","Choose a read or archive state.");
      return response(await changeInboxState(write,actor,path[1],input,key));
    }
    throw new ApiError(404,"INBOX_RESOURCE_NOT_FOUND","Inbox resource not found.");
  }catch(error){return errorResponse(error);}
}
