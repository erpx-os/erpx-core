import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { LeaveCalendarMonth } from "../domain/leave-self-service";
import { readNativeHoldingJson } from "./native-holding-read";

const monthPattern = /^\d{4}-(0[1-9]|1[0-2])$/;
const requestRow = z.strictObject({
  id: z.string(),
  number: z.string(),
  start_date: z.string(),
  end_date: z.string().nullable(),
  start_segment: z.string().nullable(),
  end_segment: z.string().nullable(),
  calculated_units: z.number().nullable(),
  days: z.int(),
  state: z.string(),
  cancellation_state: z.string().nullable(),
  version: z.int(),
  created_at: z.int(),
  updated_at: z.int(),
  decision_note: z.string().nullable(),
  leave_type_name: z.string().nullable(),
});
const responseEnvelope = z.strictObject({
  data: z.strictObject({
    month: z.string().regex(monthPattern),
    requests: z.array(requestRow),
    holidays: z.array(z.strictObject({ holiday_date: z.string(), name: z.string() })),
  }),
});
function unavailable() {
  return new ApiError(503, "PEOPLE_PAYROLL_LEAVE_CALENDAR_READ_UNAVAILABLE", "The native People Payroll leave-calendar service is unavailable.");
}

export async function nativeLeaveCalendarMonth(
  actor: WorkContext, month: string, incoming: Pick<Headers, "get">,
): Promise<LeaveCalendarMonth> {
  if (!monthPattern.test(month)) throw unavailable();
  const response = await readNativeHoldingJson(actor, incoming, {
    resource: "leave/calendar",
    endpoint: process.env.ERPX_NATIVE_LEAVE_CALENDAR_API,
    query: new URLSearchParams({ month }),
    maxBytes: 2 * 1024 * 1024,
    unavailable,
  });
  const parsed = responseEnvelope.safeParse(response);
  if (!parsed.success || parsed.data.data.month !== month) throw unavailable();
  return parsed.data.data;
}
