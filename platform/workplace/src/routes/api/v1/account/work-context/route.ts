import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { NextResponse } from "next/server";
import { z } from "zod";
import { nativeAccountWorkContext } from "@erpx/identity-access-server/public/native-account-entry";
import { errorResponse } from "@erpx/platform-runtime-server/public/http";

const query = z.object({ from: z.string().min(1).max(2000), companyId: z.string().min(1).max(128).optional() });

/** Thin native forward: the route keeps the exact query schema; the
 * native work-context owner resolves the session, workspace choices and
 * selection and returns the company cookie outcome, which this route
 * sets verbatim. Missing native transport configuration fails closed in
 * the bridge; there is no TypeScript fallback. */
export async function GET(request: Request) {
  try {
    const url = new URL(request.url);
    const input = query.parse({ from: url.searchParams.get("from"), companyId: url.searchParams.get("companyId") ?? undefined });
    const { data, setCookie } = await nativeAccountWorkContext(request, input);
    const response = NextResponse.json(canonicalDestinationLinks({ data }), { headers: { "Cache-Control": "private, no-store" } });
    if (setCookie) response.headers.append("set-cookie", setCookie);
    return response;
  } catch (error) { return errorResponse(error); }
}
