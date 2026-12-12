import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { z } from "zod";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import {
  saveExpensePayment,
  revokePaymentSlip,
  expensePaymentSchema,
} from "@erpx/people-payroll-server/expense";
import {
  reverseExpense,
  expenseReversalSchema,
  postExpense,
  revokeExpenseAttachment,
  expenseVersionSchema,
  expensePostSchema,
} from "@erpx/people-payroll-server/expense";
type Context = { params: Promise<{ holdingSlug: string; path?: string[] }> };
export async function POST(request: Request, context: Context) {
  try {
    const origin = request.headers.get("origin");
    if (origin && origin !== requestPublicOrigin(request))
      throw new ApiError(
        403,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
      );
    const { holdingSlug, path: p = [] } = await context.params;
    const actor = await requireWorkContext(holdingSlug),
      key = request.headers.get("Idempotency-Key");
    if (!key)
      throw new ApiError(
        422,
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required.",
      );
    const input = await request.json();
    let data;
    if (p.length === 3 && p[1] === "payments")
      data = await saveExpensePayment(
        actor,
        p[2],
        expensePaymentSchema.parse(input),
        key,
        p[0],
      );
    else if (
      p.length === 6 &&
      p[1] === "payments" &&
      p[3] === "attachments" &&
      p[5] === "revoke"
    )
      data = await revokePaymentSlip(
        actor,
        p[0],
        p[2],
        p[4],
        expenseVersionSchema.parse(input).expectedVersion,
        key,
      );
    else if (p.length === 2 && p[1] === "reverse")
      data = await reverseExpense(
        actor,
        p[0],
        expenseReversalSchema.parse(input),
        key,
      );
    else if (p.length === 2 && p[1] === "post")
      data = await postExpense(
        actor,
        p[0],
        expensePostSchema.parse(input),
        key,
      );
    else if (p.length === 4 && p[1] === "attachments" && p[3] === "revoke")
      data = await revokeExpenseAttachment(
        actor,
        p[0],
        p[2],
        expenseVersionSchema.parse(input).expectedVersion,
        key,
      );
    else throw new ApiError(404, "NOT_FOUND", "Expense action not found.");
    return Response.json(canonicalDestinationLinks({ data }), { status: 200 });
  } catch (e) {
    if (e instanceof z.ZodError)
      return errorResponse(
        new ApiError(
          422,
          "VALIDATION_FAILED",
          e.issues[0]?.message ?? "Invalid input.",
        ),
      );
    if (e instanceof SyntaxError)
      return errorResponse(
        new ApiError(422, "INVALID_JSON", "Use valid JSON."),
      );
    return errorResponse(e);
  }
}
