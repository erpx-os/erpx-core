import { Agent, request as nativeRequest } from "node:http";
import { headers as incomingHeaders } from "next/headers";
import { nativeHoldingConfiguration } from "@erpx/platform-native-sdk/benefits";
import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {nativeWorkAll,WP_RD_WORK_CACHE_REVISIONS} from "@erpx/work-projection-server/public/native-work-plan";
import { z } from "zod";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../../../../../../../platform/runtime/server/src/public/runtime";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { filtersSchema, metricIds } from "@erpx/platform-shared-ui/lib/executive/canvas";
import { reportLibrary, reportView, reportData, reportAccess, recipients, recipientPreviewContexts, ownershipCandidates } from "@erpx/platform-runtime-server/public/executive/reports";
import { executiveAiContext } from "@erpx/platform-runtime-server/public/executive/context";
import { requireAuthor } from "@erpx/platform-runtime-server/public/executive/access";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { readExecutiveEvidence, searchExecutiveEvidence } from "@erpx/platform-runtime-server/public/executive/evidence";
type Context={params:Promise<{holdingSlug:string;path?:string[]}>};
const headers={"Cache-Control":"private, no-store"};
// Native Ezze reads call the Executive endpoints directly (the fail-closed
// transport shared with the retained metric-sources client). The native
// backend owns the demo gate; configuration, transport or shape problems throw.
type EzzeMetrics = {
  salesCount: number; salesMinor: number; staffCount: number;
  receivableCount: number; receivableMinor: number;
  payableCount: number; payableMinor: number; updatedAt: number;
};
type EzzeNarrative =
  | { status: "missing" | "unauthorized" | "unavailable" }
  | { status: "generated"; content: string };
const ezzeReadsEnv = "ERPX_NATIVE_EXECUTIVE_READS_CONFIG";
function ezzeObject(value: unknown): value is Record<string, unknown> { return !!value && typeof value === "object" && !Array.isArray(value); }
function ezzeText(value: unknown): value is string { return typeof value === "string" && value.length > 0; }
function ezzeInteger(value: unknown): value is number { return typeof value === "number" && Number.isSafeInteger(value); }
function ezzeSameSet(left: readonly string[], right: unknown) { return Array.isArray(right) && right.every(ezzeText) && left.length === right.length && new Set(left).size === new Set(right).size && left.every(value => right.includes(value)); }
function ezzeFail(code: string): never { throw new Error(code); }
function ezzeConfiguration() {
  const raw = process.env[ezzeReadsEnv];
  if (!raw) ezzeFail("NATIVE_EXECUTIVE_READS_CONFIGURATION_REQUIRED");
  const profile = process.env.NODE_ENV === "development" && process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === "container-localhost" ? "contributor" : "public";
  try {
    return nativeHoldingConfiguration(raw, profile);
  } catch {
    return ezzeFail("NATIVE_EXECUTIVE_READS_CONFIGURATION_INVALID");
  }
}
async function ezzeRequestTarget(actor: WorkContext, method: "GET" | "POST", suffix: string, body?: string): Promise<{ status: number; body: unknown }> {
  const config = ezzeConfiguration();
  const incoming = await incomingHeaders();
  const target = config.holdings.find(candidate => new URL(candidate.origin).host === incoming.get("host") && candidate.holdingId === actor.holdingId && candidate.holdingSlug === actor.holdingSlug);
  if (!target || !actor.authority || !actor.iam) ezzeFail("WORK_CONTEXT_CHANGED");
  const origin = incoming.get("origin");
  if (origin !== null && origin !== target.origin) ezzeFail("ORIGIN_FORBIDDEN");
  const record: Record<string, string> = {
    host: new URL(target.origin).host,
    accept: "application/json",
    "cache-control": "no-cache",
    "x-erpx-context-company": actor.companyId,
    "x-erpx-context-assignment": actor.assignmentId,
    "x-erpx-context-revision": String(actor.authority.revision),
    "x-erpx-context-assignment-version": String(actor.authority.assignmentVersion),
  };
  if (body !== undefined) record["content-type"] = "application/json";
  const cookie = incoming.get("cookie");
  if (cookie) {
    if (Buffer.byteLength(cookie) > 8192) ezzeFail("NATIVE_EXECUTIVE_READS_UNAVAILABLE");
    record.cookie = cookie;
  }
  if (origin) record.origin = origin;
  if (actor.scope.kind !== "holding" && actor.scope.branchSlug) record["x-erpx-workspace-branch"] = actor.scope.branchSlug;
  if (actor.scope.kind === "department") record["x-erpx-workspace-department"] = actor.scope.departmentSlug;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/executive/${suffix}`, config.privateBaseUrl);
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import("node:http").ProxyEnv });
    const outgoing = nativeRequest(url, { method, agent, headers: record, signal: AbortSignal.timeout(config.timeoutMs), maxHeaderSize: 8192 }, incomingResponse => {
      const chunks: Buffer[] = [];
      let size = 0;
      incomingResponse.on("data", (chunk: Buffer) => {
        size += chunk.length;
        if (size > 2 * 1024 * 1024) outgoing.destroy(new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE"));
        chunks.push(chunk);
      });
      incomingResponse.on("end", () => {
        agent.destroy();
        let value: unknown = null;
        try {
          value = JSON.parse(Buffer.concat(chunks).toString("utf8")) as unknown;
        } catch {
          reject(new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE"));
          return;
        }
        resolve({ status: incomingResponse.statusCode ?? 502, body: value });
      });
      incomingResponse.on("error", error => { agent.destroy(); reject(error); });
    });
    outgoing.on("error", error => { agent.destroy(); reject(error.message === "NATIVE_EXECUTIVE_READS_UNAVAILABLE" ? error : new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE")); });
    outgoing.end(body);
  });
}
function ezzeVerifiedData(actor: WorkContext, body: unknown): unknown {
  if (!ezzeObject(body) || !ezzeObject(body.context) || !(ezzeObject(body.data) || Array.isArray(body.data))) ezzeFail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
  const c = body.context;
  const expected = {
    holdingId: actor.holdingId,
    userId: actor.userId,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
    branchSlug: actor.scope.kind === "holding" ? null : actor.scope.branchSlug ?? null,
    departmentSlug: actor.scope.kind === "department" ? actor.scope.departmentSlug : null,
    assignmentId: actor.assignmentId,
    assignmentVersion: actor.authority?.assignmentVersion,
    revision: actor.authority?.revision,
    role: actor.role,
    assignmentScopeKind: actor.assignmentScope,
  };
  if (Object.entries(expected).some(([key, value]) => c[key] !== value) || !actor.iam || !ezzeSameSet(actor.modules, c.modules) || !ezzeSameSet(actor.iam.permissions, c.permissions) || !ezzeInteger(c.expiresAt) || c.expiresAt <= Date.now()) ezzeFail("WORK_CONTEXT_CHANGED");
  return body.data;
}
function ezzeErrorCode(body: unknown): string | undefined {
  return ezzeObject(body) && ezzeObject(body.error) && ezzeText(body.error.code) ? body.error.code : undefined;
}
const ezzeMetricFields = ["salesCount", "salesMinor", "staffCount", "receivableCount", "receivableMinor", "payableCount", "payableMinor", "updatedAt"] as const;
function validEzzeMetrics(value: unknown): value is EzzeMetrics {
  return ezzeObject(value) && ezzeMetricFields.every(field => ezzeInteger(value[field]));
}
async function nativeEzzeMetrics(actor: WorkContext): Promise<EzzeMetrics> {
  const reply = await ezzeRequestTarget(actor, "GET", "ezze-demo/metrics");
  if (reply.status !== 200) {
    const code = ezzeErrorCode(reply.body);
    ezzeFail(code ?? "NATIVE_EXECUTIVE_READS_UNAVAILABLE");
  }
  const data = ezzeVerifiedData(actor, reply.body) as Record<string, unknown>;
  if (!validEzzeMetrics(data)) ezzeFail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
  return {
    salesCount: data.salesCount, salesMinor: data.salesMinor, staffCount: data.staffCount,
    receivableCount: data.receivableCount, receivableMinor: data.receivableMinor,
    payableCount: data.payableCount, payableMinor: data.payableMinor, updatedAt: data.updatedAt,
  };
}
async function nativeEzzeNarrative(actor: WorkContext, metrics: EzzeMetrics): Promise<EzzeNarrative> {
  if (!validEzzeMetrics(metrics)) ezzeFail("NATIVE_EXECUTIVE_READS_REQUEST_INVALID");
  const body = JSON.stringify({ metrics });
  if (new TextEncoder().encode(body).length > 4096) ezzeFail("NATIVE_EXECUTIVE_READS_REQUEST_INVALID");
  const reply = await ezzeRequestTarget(actor, "POST", "ezze-demo/narrative", body);
  if (reply.status !== 200) {
    const code = ezzeErrorCode(reply.body);
    ezzeFail(code ?? "NATIVE_EXECUTIVE_READS_UNAVAILABLE");
  }
  const data = ezzeVerifiedData(actor, reply.body) as Record<string, unknown>;
  if (data.status === "generated" && ezzeText(data.content) && data.content.length <= 2400) return { status: "generated", content: data.content };
  if (data.status === "missing" || data.status === "unauthorized" || data.status === "unavailable") return { status: data.status };
  return ezzeFail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
}
export async function GET(request:Request,context:Context) {
  try {
    const {holdingSlug,path=[]}=await context.params,a=await requireWorkContext(holdingSlug),{write}=await holdingResources(a.holdingId),q=new URL(request.url).searchParams;
    const [id,action,recordId]=path;let data:unknown;
    if(!id)data=await reportLibrary(write,a);
    else if(id==="evidence"&&!action)data=await searchExecutiveEvidence(write,a,{
      metric:q.get("metric"),
      filters:filtersSchema.parse({from:q.get("from"),to:q.get("to"),currency:q.get("currency")}),
      query:q.get("query")??"",
      cursor:q.get("cursor")??undefined,
      limit:q.get("limit")??25,
    });
    else if(id==="evidence"&&action&&recordId)data=await readExecutiveEvidence(write,a,z.enum(metricIds).parse(action),recordId,
      filtersSchema.parse({from:q.get("from"),to:q.get("to"),currency:q.get("currency")}));
    else if(!action)data=await reportView(write,a,id);
    else if(action==="data")data=await reportData(write,a,id,q.has("from")?filtersSchema.parse(Object.fromEntries(q)):undefined);
    else if(action==="context"){await requireAuthor(write,a);const report=await reportAccess(write,a,id);if(!report.canEdit)throw new ApiError(403,"REPORT_READ_ONLY","Only report authors can inspect AI context.");data=await executiveAiContext(write,a,report.filters);}
    else if(action==="recipients")data=await recipients(write,a,id,(q.get("q")??"").slice(0,100));
    else if(action==="preview-contexts")data=await recipientPreviewContexts(write,a,id,q.get("recipientId")??"");
    else if(action==="transfer-candidates")data=await ownershipCandidates(write,a,id);
    else if(action==="events") {
      await reportAccess(write,a,id);
      let timer:ReturnType<typeof setTimeout>|undefined,closed=false;
      const encoder=new TextEncoder(),started=Date.now();
      const stream=new ReadableStream({async start(controller) {
        const stop=()=>{if(closed)return;closed=true;if(timer)clearTimeout(timer);controller.close();};
        request.signal.addEventListener("abort",stop,{once:true});
        let last=request.headers.get("Last-Event-ID")??"";
        const tick=async()=>{if(closed)return;try{
          const access=await reportAccess(write,a,id);
          if(access.share?.mode==="distribution")await requireAuthor(write,JSON.parse(access.share.publisher_json) as WorkContext,"executive.data.distribute");
          // Transactional table watermarks cover commands, jobs and direct SQL. Reconnect always reconciles the full snapshot.
          const revisions=(await nativeWorkAll(WP_RD_WORK_CACHE_REVISIONS,[],write)).results;
          const revision=await sha256(JSON.stringify([revisions,access.r.version,access.share?.version]));
          if(!closed){controller.enqueue(encoder.encode(revision!==last?`id: ${revision}\nevent: revision\ndata: {}\n\n`:`: heartbeat\n\n`));last=revision;}
          if(Date.now()-started>50000){stop();return;}
          if(!closed)timer=setTimeout(()=>void tick(),3000);
        }catch(error){if(!closed){const denied=error instanceof ApiError&&[401,403,404].includes(error.status);controller.enqueue(encoder.encode(denied?'event: revoked\ndata: {}\n\n':'event: reconnect\ndata: {}\n\n'));stop();}}};
        await tick();
      },cancel(){closed=true;if(timer)clearTimeout(timer);}});
      return new Response(stream,{headers:{...headers,"Content-Type":"text/event-stream","X-Accel-Buffering":"no","Connection":"keep-alive"}});
    }else throw new ApiError(404,"NOT_FOUND","This Executive resource does not exist.");
    return Response.json(canonicalDestinationLinks({data}),{headers});
  }catch(e){return errorResponse(e);}
}
export async function POST(request:Request,context:Context) {
  try {
    if(request.headers.get("origin")!==requestPublicOrigin(request))throw new ApiError(403,"ORIGIN_FORBIDDEN","Use the application origin.");
    const { holdingSlug, path = [] } = await context.params;
    if (path.length === 1 && path[0] === "ezze-demo") {
      // Native Executive owns the demo gate; denied reads fail closed here.
      const actor = await requireWorkContext(holdingSlug);
      const metrics = await nativeEzzeMetrics(actor);
      const narrative = await nativeEzzeNarrative(actor, metrics);
      return Response.json({ data: { metrics, narrative } }, { headers });
    }
    throw new ApiError(404,"NOT_FOUND","This Executive action does not exist.");
  }catch(e){return errorResponse(e);}
}
