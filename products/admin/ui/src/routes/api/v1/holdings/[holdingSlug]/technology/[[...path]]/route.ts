import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { z } from "zod";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../../../../../../../platform/runtime/server/src/public/runtime";
import { iamActorFromWork } from "@erpx/identity-access-server/public/iam-context";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import {
  technologyData,
  previewProvisioning,
  applyProvisioning,
  retryProvisioning,
} from "@erpx/identity-access-server/public/technology";
import { provisioningInput } from "@erpx/identity-access-server/public/rules/technology";
import { directoryOperationsApi } from "@erpx/identity-access-server/public/directory-operations-api";
import {
  nativePositionGpoCommand,
  nativePositionGpoOverview,
  nativeGpoRulesOverview,
  nativePreviewGpoRule,
  nativePublishGpoRule,
  nativePreviewRemoveGpoRule,
  nativeRemoveGpoRule,
  nativeRetryGpoRuleConfig,
  nativeMarkPositionGpoNotRequired,
} from "@erpx/identity-access-server/public/native-position-gpo";
import { readAdminOrganization } from "@erpx/platform-workplace/lib/native-admin-organization";
import {bindProvisioningEvidence} from "@erpx/platform-administration-server/public/system-evidence";
type Context = { params: Promise<{ holdingSlug: string; path?: string[] }> };
export const dynamic = "force-dynamic";
export async function GET(request: Request, context: Context) {
  try {
    const { holdingSlug,path=[] } = await context.params,
      actor = await requireWorkContext(holdingSlug),
      { write } = await holdingResources(actor.holdingId);
    const organization = () =>
      readAdminOrganization(actor, holdingSlug, request.headers);
    return Response.json(
      canonicalDestinationLinks({
        data: path[0] === "organization" ? await organization()
          : path[0] === "gpo-rules" ? await nativeGpoRulesOverview(request, holdingSlug)
          : path[0]==="position-gpo" ? await nativePositionGpoOverview(request, holdingSlug) : await technologyData(
          write as PostgresDatabase,
          iamActorFromWork(actor),
        ),
      }),
      { headers: { "Cache-Control": "private, no-store" } },
    );
  } catch (e) {
    return errorResponse(e);
  }
}
export async function POST(request: Request, context: Context) {
  try {
    const origin = request.headers.get("origin");
    if (origin && origin !== requestPublicOrigin(request))
      throw new ApiError(
        403,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
      );
    const key = request.headers.get("Idempotency-Key");
    if (!key)
      throw new ApiError(
        422,
        "IDEMPOTENCY_KEY_REQUIRED",
        "Idempotency-Key is required.",
      );
    const { holdingSlug, path = [] } = await context.params,
      contextActor = await requireWorkContext(holdingSlug),
      actor = iamActorFromWork(contextActor),
      { write } = await holdingResources(contextActor.holdingId),
      db = write as PostgresDatabase,
      raw = await request.json();
    if(path[0]==='provisioning'&&path[1]&&path[2]==='evidence'&&path.length===3)
      return Response.json(canonicalDestinationLinks({data:await bindProvisioningEvidence(db,contextActor,path[1],raw,key)}));
    if (path[0] === "directory" && path[1] === "fields")
      return Response.json(canonicalDestinationLinks({
        data: await directoryOperationsApi(
          db,
          contextActor,
          path.slice(1),
          raw,
          key,
          request.headers,
        ),
      }));
    if (path[0] === "gpo-rules") {
      if (path[1] === "not-required") return Response.json(canonicalDestinationLinks({ data: await nativeMarkPositionGpoNotRequired(request, holdingSlug, raw, key) }));
      if (path[1] === "preview") return Response.json(canonicalDestinationLinks({ data: await nativePreviewGpoRule(request, holdingSlug, raw) }));
      if (path[1] === "publish") return Response.json(canonicalDestinationLinks({ data: await nativePublishGpoRule(request, holdingSlug, raw, key) }));
      if (path[1] === "remove-preview") return Response.json(canonicalDestinationLinks({ data: await nativePreviewRemoveGpoRule(request, holdingSlug, raw) }));
      if (path[1] === "remove") return Response.json(canonicalDestinationLinks({ data: await nativeRemoveGpoRule(request, holdingSlug, raw, key) }));
      if (path[1] === "retry-config") return Response.json(canonicalDestinationLinks({ data: await nativeRetryGpoRuleConfig(request, holdingSlug, raw, key) }));
      throw new ApiError(404, "NOT_FOUND", "GPO rule operation not found.");
    }
    if(path[0]==="position-gpo" && path[1]==="preview")return Response.json(canonicalDestinationLinks({data:await nativePositionGpoCommand(request, holdingSlug, "preview", raw, key)}));
    if(path[0]==="position-gpo" && path[1]==="publish")return Response.json(canonicalDestinationLinks({data:await nativePositionGpoCommand(request, holdingSlug, "publish", raw, key)}));
    if(path[0]==="position-gpo" && path[1]==="unmap-preview")return Response.json(canonicalDestinationLinks({data:await nativePositionGpoCommand(request, holdingSlug, "unmap-preview", raw, key)}));
    if(path[0]==="position-gpo" && path[1]==="unmap")return Response.json(canonicalDestinationLinks({data:await nativePositionGpoCommand(request, holdingSlug, "unmap", raw, key)}));
    if(path[0]==="position-gpo" && path[1]==="retry")return Response.json(canonicalDestinationLinks({data:await nativePositionGpoCommand(request, holdingSlug, "retry", raw, key)}));
    if(path[0]==="position-gpo" && path[1]==="retry-config")return Response.json(canonicalDestinationLinks({data:await nativePositionGpoCommand(request, holdingSlug, "retry-config", raw, key)}));
    if (path[0] === "provisioning" && path[1] === "preview")
      return Response.json(canonicalDestinationLinks({
        data: await previewProvisioning(
          db,
          actor,
          provisioningInput.parse(raw),
        ),
      }));
    if (path[0] === "provisioning" && path[1] === "retry")
      return Response.json(canonicalDestinationLinks({
        data: await retryProvisioning(
          db,
          actor,
          z.string().parse(raw.id),
          z.number().int().parse(raw.expectedVersion),
          key,
        ),
      }));
    if (path[0] === "provisioning" && path[1] === "apply")
      return Response.json(canonicalDestinationLinks({
        data: await applyProvisioning(
          db,
          actor,
          provisioningInput.parse(raw),
          z.string().parse(raw.previewToken),
          key,
        ),
      }));
    throw new ApiError(404, "NOT_FOUND", "Technology operation not found.");
  } catch (e) {
    return errorResponse(e);
  }
}
