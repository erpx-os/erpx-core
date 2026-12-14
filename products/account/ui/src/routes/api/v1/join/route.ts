import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { z } from 'zod';
import { betaBody } from "@erpx/manage-erpx-server/public/beta-http";
import { nativeAccountJoin } from "@erpx/identity-access-server/public/native-account-entry";
import { errorResponse } from "@erpx/platform-runtime-server/public/http";

const inputSchema = z.object({holding:z.string().max(50),token:z.string().length(64)});

/** Thin native forward: `betaBody` keeps the supplied-origin guard, the
 * 24,000-byte bound and the JSON errors; the native join owner resolves
 * the session, verified email, Holding binding and acceptance. Missing
 * native transport configuration fails closed in the bridge. */
export async function POST(request:Request){try{const input=inputSchema.parse(await betaBody(request));return Response.json(canonicalDestinationLinks({data:await nativeAccountJoin(request,input)}));}catch(e){return errorResponse(e);}}
