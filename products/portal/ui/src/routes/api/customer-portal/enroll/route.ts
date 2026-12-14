import { z } from "zod";
import { configuredProductHandoff, configuredProductOrigin, productHostForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { runtimeEnv } from "../../../../../../../../platform/runtime/server/src/public/runtime";
import { nativePortalEnrollment, nativePortalEnrollmentFailure } from "../../../../public/native-portal-enrollment";

export const dynamic = "force-dynamic";
const responseHeaders = { "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer", "X-Content-Type-Options": "nosniff" };
const bodySchema = z.discriminatedUnion("action",[
  z.object({action:z.literal("signup"),token:z.string().min(1).max(2048),name:z.string().trim().min(1).max(100),password:z.string().min(12).max(200)}),
  z.object({action:z.literal("accept"),token:z.string().min(1).max(2048)}),
]);
async function boundedPortalBody(request:Request,limit:number){
  const reader=request.body?.getReader();if(!reader)return new Uint8Array();const chunks:Uint8Array[]=[];let total=0;
  while(true){const {done,value}=await reader.read();if(done)break;total+=value.byteLength;if(total>limit){await reader.cancel();throw new ApiError(413,"BODY_TOO_LARGE","The request body is too large.");}chunks.push(value);}
  const body=new Uint8Array(total);let offset=0;for(const chunk of chunks){body.set(chunk,offset);offset+=chunk.byteLength;}return body;
}
/** The native enrollment owner is mandatory; the retired TypeScript writer has
 * no fallback. A bounded transport failure keeps the reviewed status policy. */
function enrollment() {
  const client = nativePortalEnrollment();
  if (!client)
    throw new ApiError(503, "NATIVE_PORTAL_ENROLLMENT_CONFIGURATION_REQUIRED", "Customer Portal enrollment requires the native Customer Authority service.");
  return client;
}
async function native<Result>(run: () => Promise<Result>): Promise<Result> {
  try {
    return await run();
  } catch (error) {
    const failure = nativePortalEnrollmentFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

export async function POST(request: Request) {
  try {
    const env=await runtimeEnv(),origin = requestPublicOrigin(request), accountOrigin = configuredProductOrigin("account")??env.BETTER_AUTH_URL, hostOwner=productHostForHost(request.headers.get("host"));
    if (origin!==accountOrigin || new URL(request.url).origin!==accountOrigin || request.headers.get("host")!==new URL(accountOrigin).host || hostOwner!==null&&hostOwner!=="account")
      throw new ApiError(404,"NOT_FOUND","Not found.");
    if (request.headers.get("origin")!==origin) throw new ApiError(403,"ORIGIN_FORBIDDEN","Use the Account application origin.");
    let raw: unknown;
    try { raw = JSON.parse(new TextDecoder().decode(await boundedPortalBody(request,16000))); }
    catch(error) { if(error instanceof SyntaxError)throw new ApiError(422,"INVALID_JSON","Invalid JSON.");throw error; }
    const input=bodySchema.parse(raw);
    /** Thin forward: the native signup owner checks mail configuration,
     * reserves and caps attempts, creates the invited credential, delivers
     * verification and releases on the retained failure branches inside its
     * orchestration, so no TS auth handler or delivery tracker remains
     * here. Non-200 native outcomes keep their status, code and message. */
    if(input.action==="signup") {
      const created=await native(()=>enrollment().signup(input.token,input.name,input.password));
      return Response.json(created,{headers:responseHeaders});
    }
    /** Thin forward: the native accept owner verifies the Control session
     * proof and its email-verified re-proof inside its transaction, so no
     * TS session read or actor policy remains here. A missing session
     * cookie mirrors the native ingress 401 instead of degrading to a
     * transport failure in the bounded client. */
    const cookie=request.headers.get("cookie")??"";
    if(!cookie)throw new ApiError(401,"CUSTOMER_PORTAL_SESSION_REQUIRED","Sign in again to accept this invitation.");
    const client=enrollment();
    const accepted=await native(()=>client.accept(input.token,cookie));
    const portalPath=`/customer-portal/${encodeURIComponent(accepted.holdingSlug)}`;
    return Response.json({data:{...accepted,portalUrl:configuredProductHandoff("portal",portalPath)??portalPath}},{headers:responseHeaders});
  } catch(error) { return errorResponse(error); }
}
