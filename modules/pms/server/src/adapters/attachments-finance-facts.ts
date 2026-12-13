import "server-only";
import type {SqlDatabase,SqlResult,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/files-server/public/contracts/attachments-finance";
import { nativePmsGuard, nativePmsReadAll, nativePmsReadFirst } from "./native-pms-read";
// Closed owner write kinds for the version step (`pms_wr_attachment_*` in
// `native_read_sql.rs`); each kind plans the exact retired UPDATE bytes in
// Rust with `[now, targetId, expectedVersion]` as positional binds.
const versionStepKinds:Record<string,string>={"pms_room_type": "pms_wr_attachment_version_step_room_type", "pms_guest": "pms_wr_attachment_version_step_guest", "pms_reservation": "pms_wr_attachment_version_step_reservation", "pms_stay": "pms_wr_attachment_version_step_stay", "pms_task": "pms_wr_attachment_version_step_task", "pms_lost_property": "pms_wr_attachment_version_step_lost", "pms_property": "pms_wr_attachment_version_step_property"};
const pmsKinds:Record<string,string>={"pms_room_type": "room_type", "pms_guest": "guest", "pms_reservation": "reservation", "pms_stay": "stay", "pms_task": "task", "pms_lost_property": "lost"};
const allowedTargets=new Set(["pms_room_type", "pms_guest", "pms_reservation", "pms_stay", "pms_task", "pms_lost_property", "pms_property"]);
function financeOperationsAttachmentTargetVersionGuard(
  _db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
  if (targetType in pmsKinds)
    return nativePmsGuard('pms_guard_attachment_record_version', commandId, `attachment-owner-${index}`, [targetId, companyId, version, pmsKinds[targetType]]);
  if (targetType === 'pms_property')
    return nativePmsGuard('pms_guard_attachment_property_version', commandId, `attachment-owner-${index}`, [targetId, companyId, version]);
  return null;
}
type StepContext = { holdingId?: string; db?: SqlDatabase; companyId?: string; key?: string; now?: number };
type PmsStep = SqlStatement & {
  readonly __nativeWrite: true;
  withContext(next: StepContext): PmsStep;
};
/** Synchronous SqlStatement-shaped descriptor for one owner-planned version
 * step. It carries only the closed Rust kind and positional values — never
 * SQL — and plans through the strict native transport on the caller's unit
 * (context db when supplied, otherwise the factory db), failing closed with
 * no TypeScript fallback. The batch resolver recognizes `__nativeWrite`. */
function nativePmsAttachmentVersionStep(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): PmsStep {
  const context: StepContext = {};
  let bound = [...values];
  const run = async (): Promise<SqlResult> =>
    nativePmsReadAll<Record<string, unknown>>(kind, bound, context.db ?? db);
  const descriptor: PmsStep = {
    __nativeWrite: true,
    withContext(next: StepContext) { Object.assign(context, next); return descriptor; },
    bind(...extra: unknown[]) { bound = [...bound, ...extra]; return descriptor; },
    async run<T = Record<string, unknown>>() { return await run() as SqlResult<T>; },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await run(); return null; },
    async all<T = Record<string, unknown>>() { const result = await run(); return { ...result, results: [] as T[] }; },
    async raw<T = unknown[]>() { await run(); return [] as T[]; },
  };
  return descriptor;
}
function financeOperationsAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
  const kind = versionStepKinds[targetType];
  if (!kind) return null;
  return nativePmsAttachmentVersionStep(db, kind, [now, targetId, expectedVersion]);
}
export function FinanceAttachmentPmsFacts(db:SqlDatabase){return {
readOwner4:(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>nativePmsReadFirst<Row>('pms_rd_attachment_owner_fact',[facts.targetId,facts.companyId],db),
readOwner5:(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>nativePmsReadFirst<Row>('pms_rd_attachment_property_owner',[facts.targetId,facts.companyId],db),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>financeOperationsAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>financeOperationsAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
