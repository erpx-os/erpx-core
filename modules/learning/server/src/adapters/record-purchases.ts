import "server-only";
import { Agent, request as httpRequest } from 'node:http';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {learningPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";

/** Enforced fragment rendering is owned by Rust (`record_scope.rs` staff/
 * inbox surfaces). This wrapper keeps the mode gate, shadow telemetry and
 * fact resolution in TS and delegates only fragment rendering to the
 * learning command-plan owner route, fail-closed on any invalid reply.
 * The route is mounted by the learning HTTP router; its config stays
 * deployment-provisioned, and enforced reads fail closed with 503 here
 * while either is missing. */
const OWNER_CONFIG = 'ERPX_NATIVE_LEARNING_OWNER_READ_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const CAPS = ['learn.courses', 'learn.assignments', 'learn.results', 'learn.certificates'] as const;

type OwnerConfig = Readonly<{ base: string; host: string; holdingSlug: string; origin: string; timeoutMs: number }>;

const fail = (code: string, message: string): never => { throw new ApiError(503, code, message); };
const obj = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const txt = (value: unknown, max: number): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;

function ownerConfig(raw: string | undefined): OwnerConfig {
  if (!raw) return fail('LEARNING_OWNER_READ_UNAVAILABLE', 'The native Learning read service is not configured.');
  let value: Record<string, unknown>;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!obj(parsed)) throw new Error('not an object');
    value = parsed;
  } catch {
    return fail('LEARNING_OWNER_READ_CONFIG_INVALID', 'The native Learning read transport is misconfigured.');
  }
  if (
    !txt(value.privateBaseUrl, 512) || !txt(value.host, 512) || !txt(value.holdingSlug, 128) ||
    !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) || !txt(value.origin, 512) ||
    typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) ||
    value.timeoutMs < 250 || value.timeoutMs > 30_000
  ) return fail('LEARNING_OWNER_READ_CONFIG_INVALID', 'The native Learning read transport is misconfigured.');
  let base: URL, origin: URL;
  try { base = new URL(value.privateBaseUrl); origin = new URL(value.origin); } catch {
    return fail('LEARNING_OWNER_READ_CONFIG_INVALID', 'The native Learning read transport is misconfigured.');
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299) ||
    base.username || base.password || base.origin !== value.privateBaseUrl ||
    origin.protocol !== 'https:' || origin.origin !== value.origin || origin.host !== value.host ||
    origin.username || origin.password
  ) return fail('LEARNING_OWNER_READ_CONFIG_INVALID', 'The native Learning read transport is misconfigured.');
  return { base: base.origin, host: origin.host, holdingSlug: value.holdingSlug, origin: origin.origin, timeoutMs: value.timeoutMs };
}

function post(url: URL, headers: Record<string, string>, body: string, timeoutMs: number): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import('node:http').ProxyEnv });
    const out = httpRequest(url, {
      method: 'POST', agent,
      headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) },
      signal: AbortSignal.timeout(timeoutMs), maxHeaderSize: 8192,
    }, incoming => {
      const chunks: Buffer[] = [];
      incoming.on('data', chunk => chunks.push(Buffer.from(chunk as Buffer)));
      incoming.on('end', () => {
        agent.destroy();
        const payload = Buffer.concat(chunks).toString('utf8');
        let value: unknown = null;
        try { value = payload ? JSON.parse(payload) : null; } catch { value = null; }
        resolve({ status: incoming.statusCode ?? 502, value });
      });
      incoming.on('error', error => { agent.destroy(); reject(error); });
    });
    out.on('error', error => { agent.destroy(); reject(error); });
    out.end(body);
  });
}

/** Evaluation may cite only an actual currently readable Learning result. */
export async function learningSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'staff'|'inbox'){
 const mode=await learningPackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'learn.assignments'});return {where:'TRUE',args:[] as unknown[]};}
 const permitted=hasModuleAccess(actor.modules,'learning')&&hasPermission(actor,'records.read');
 const history: Record<string, boolean> = {};
 for (const capability of CAPS) history[capability] = (await readPurchasedAccess(database, 'enforced', { companyId: actor.companyId, capability })).history;
 const cfg = ownerConfig(process.env[OWNER_CONFIG]);
 const scheduled = scheduledFeaturePredicate('learning_source.company_id', 'learning');
 let response: { status: number; value: unknown };
 try {
   response = await post(
     new URL(`/api/v1/holdings/${encodeURIComponent(cfg.holdingSlug)}/learning/command-plan`, cfg.base),
     { host: cfg.host, origin: cfg.origin, accept: 'application/json', 'content-type': 'application/json', 'cache-control': 'no-cache' },
     JSON.stringify({ sourceScope: { surface, actor: { companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId, assignmentId: actor.assignmentId, userId: actor.userId, role: actor.role, permissions: permitted ? ['records.read'] : [], modules: actor.modules, historyCourses: history['learn.courses'], historyAssignments: history['learn.assignments'], historyResults: history['learn.results'], historyCertificates: history['learn.certificates'] }, scheduled } }),
     cfg.timeoutMs,
   );
 } catch {
   return fail('LEARNING_OWNER_READ_UNAVAILABLE', 'The native Learning read service is unavailable.');
 }
 if (response.status !== 200) return fail('LEARNING_OWNER_READ_UNAVAILABLE', 'The native Learning read service is unavailable.');
 const value = response.value;
 if (!obj(value) || !obj(value.data) || !Array.isArray(value.data.statements) || value.data.statements.length !== 1)
   return fail('LEARNING_OWNER_READ_RESPONSE_INVALID', 'The native Learning read reply was invalid.');
 const entry = value.data.statements[0] as Record<string, unknown>;
 if (!obj(entry) || typeof entry.sql !== 'string' || entry.sql.length === 0 || entry.sql.length > 64_000 ||
   !Array.isArray(entry.values) || entry.values.length !== 9 ||
   !entry.values.every(item => item === null || typeof item === 'string'))
   return fail('LEARNING_OWNER_READ_RESPONSE_INVALID', 'The native Learning read reply was invalid.');
 return { where: entry.sql, args: entry.values as (string | null)[] };
}
export async function filterLearningWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 if(await learningPackageEnforcementMode()==='disabled'||!items.some(item=>item.type==='learning_assignment'))return items;
 let current:WorkItem[];try{current=await (await import('@erpx/learning-server/public/learning')).nativeLearningWork(actor);}catch(error){if(error instanceof ApiError&&[403,404].includes(error.status))return items.filter(item=>item.type!=='learning_assignment');throw error;}
 const sources=new Map(current.map(item=>[item.id,item]));return items.flatMap(item=>{if(item.type!=='learning_assignment')return [item];const source=sources.get(item.id);if(!source)return [];const canAct=item.canAct&&source.canAct;return [{...item,canAct,...(!canAct?{queue:item.queue==='completed'?'completed' as const:'waiting' as const,actionKind:'work' as const,relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value)),flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined}:{})}];});
}
