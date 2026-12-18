import {requireWorkContext} from "@erpx/identity-access-server/public/authorization";
import {transitCancelSchema, transitDispatchSchema, transitLossDecisionSchema, transitLossSchema, transitReceiveSchema} from "@erpx/inventory-server/public/inventory-transit";
import {requestPublicOrigin} from "@erpx/manage-erpx-server/public/public-origin";
import {ApiError, errorResponse} from "@erpx/platform-runtime-server/public/http";
import {nativeStockTransitCommand} from "@erpx/product-supply-ui/lib/native-stock-transit";

type Context = {params: Promise<{holdingSlug: string; path?: string[]}>};

const unavailable = () => new ApiError(503, "NATIVE_INVENTORY_TRANSIT_UNAVAILABLE", "The transport command is unavailable.");

function parseAction(action: string, input: unknown) {
  switch (action) {
    case "dispatch":
      return {action: "dispatch" as const, parsed: transitDispatchSchema.parse(input)};
    case "receive":
      return {action: "receive" as const, parsed: transitReceiveSchema.parse(input)};
    case "loss":
      return {action: "loss" as const, parsed: transitLossSchema.parse(input)};
    case "decide-loss":
      return {action: "decide-loss" as const, parsed: transitLossDecisionSchema.parse(input)};
    case "cancel":
      return {action: "cancel" as const, parsed: transitCancelSchema.parse(input)};
    default:
      throw new ApiError(404, "NOT_FOUND", "Transport action not found.");
  }
}

export async function GET(_request: Request, context: Context) {
  try {
    const {holdingSlug} = await context.params;
    await requireWorkContext(holdingSlug);
    throw unavailable();
  } catch (error) {
    return errorResponse(error);
  }
}

export async function POST(request: Request, context: Context) {
  try {
    const origin = request.headers.get("origin");
    if (origin && origin !== requestPublicOrigin(request)) throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    const {holdingSlug, path = []} = await context.params;
    await requireWorkContext(holdingSlug);
    if (!request.headers.get("Idempotency-Key")) throw new ApiError(422, "COMMAND_KEY_REQUIRED", "Idempotency-Key is required.");
    if (path.length !== 2) throw new ApiError(404, "NOT_FOUND", "Transport action not found.");
    const {action, parsed} = parseAction(path[1], await request.json());
    if (action === "decide-loss" && parsed.decision === "approve" && (!parsed.periodId?.trim() || !parsed.expenseAccountId?.trim())) {
      throw new ApiError(422, "LOSS_ACCOUNT_REQUIRED", "Select the open period and inventory-loss expense account.");
    }
    const native = await nativeStockTransitCommand(request, holdingSlug, path[0], action, parsed);
    if (native) return native;
    throw unavailable();
  } catch (error) {
    return errorResponse(error);
  }
}
