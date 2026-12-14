import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { boundedBody } from "@erpx/legal-server/public/legal/body";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import {nativeLegalPortalDetail,nativeLegalPortalDownload,nativeLegalPortalList,nativeLegalPortalUpload,nativeLegalPortalCommand,nativeLegalPortalUnknown,nativeLegalPortalEnrollmentRecheck,nativeLegalPortalEnroll} from '../native-portal';
export const dynamic = "force-dynamic";
type Context = { params: Promise<{ holdingSlug: string; path?: string[] }> };
export async function GET(req: Request, ctx: Context) {
  try {
    const p = await ctx.params,
      path = p.path ?? [];
    if (path.length === 1 && path[0] === "continue") {
      const share = new URL(req.url).searchParams.get("share");
      if (!share)
        throw new ApiError(
          422,
          "INVALID_INVITATION_RETURN",
          "Invalid invitation return.",
        );
      const target = await nativeLegalPortalEnrollmentRecheck(
        req,
        p.holdingSlug,
        share,
      );
      return new Response(null, {
        status: 303,
        headers: {
          Location: target,
          "Cache-Control": "private, no-store",
          "Referrer-Policy": "no-referrer",
          "X-Content-Type-Options": "nosniff",
        },
      });
    }
    if (path.length === 2 && path[1] === "download")
      return await nativeLegalPortalDownload(req,p.holdingSlug,path[0]);
    if(path.length===1)return Response.json(canonicalDestinationLinks({data:await nativeLegalPortalDetail(req,p.holdingSlug,path[0])}),{headers:{'Cache-Control':'private, no-store'}});
    if(!path.length)return Response.json(canonicalDestinationLinks({data:await nativeLegalPortalList(req,p.holdingSlug)}),{headers:{'Cache-Control':'private, no-store'}});
    return await nativeLegalPortalUnknown(req,p.holdingSlug,'/'+path.map(encodeURIComponent).join('/'),'GET');
  } catch (e) {
    return errorResponse(e);
  }
}
export async function POST(req: Request, ctx: Context) {
  try {
    if (req.headers.get("origin") !== requestPublicOrigin(req))
      throw new ApiError(
        403,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
      );
    const params = await ctx.params;
    if (params.path?.length === 1 && params.path[0] === "enroll") {
      return Response.json(
        canonicalDestinationLinks({
          data: await nativeLegalPortalEnroll(
            req,
            await boundedBody(req, 16000),
          ),
        }),
        { headers: { "Cache-Control": "private, no-store" } },
      );
    }
    const key = req.headers.get("Idempotency-Key");
    if (!key)
      throw new ApiError(
        422,
        "COMMAND_KEY_REQUIRED",
        "A command key is required.",
      );
    if (params.path?.length === 2 && params.path[1] === "upload") {
      const name = decodeURIComponent(req.headers.get("X-File-Name") ?? "Document");
      return Response.json(canonicalDestinationLinks({
        data: await nativeLegalPortalUpload(
          req,
          params.holdingSlug,
          params.path[0],
          name,
          req.headers.get("Content-Type") ?? "",
          await boundedBody(req, 10 * 1024 * 1024),
          key,
        ),
      }));
    }
    if (params.path?.length) {
      return await nativeLegalPortalUnknown(req,params.holdingSlug,'/'+params.path.map(encodeURIComponent).join('/'),'POST',key);
    }
    let raw: unknown;
    try {
      raw = JSON.parse(
        new TextDecoder().decode(await boundedBody(req, 500000)),
      );
    } catch (error) {
      if (error instanceof SyntaxError)
        throw new ApiError(422, "INVALID_JSON", "Invalid JSON.");
      throw error;
    }
    return Response.json(
      canonicalDestinationLinks({
        data: await nativeLegalPortalCommand(req, params.holdingSlug, raw, key),
      }),
      { headers: { "Cache-Control": "private, no-store" } },
    );
  } catch (e) {
    return errorResponse(e);
  }
}
