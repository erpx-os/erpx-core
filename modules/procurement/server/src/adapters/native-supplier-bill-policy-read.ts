import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { hasPermission } from '@erpx/platform-contracts/permissions';
import { holdingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { withSupplierBillPurchasedRead } from './bill-purchases';
import { nativeProcurementReadAll, nativeProcurementReadFirst } from './native-procurement-read';

/**
 * Native Procurement supplier-invoice policy read.
 *
 * Caller-unit bridge reads plan the owner head and events kinds in Rust and
 * run them on the purchased-read unit, mirroring the domain projection:
 * finance.read gates the read, events are revealed only under company-level
 * finance.approve, and a missing head row yields the retained defaults.
 * Missing bridge configuration or invalid rows fail closed with no fallback.
 */
type Row = Record<string, unknown>;

type NativeSupplierBillPolicyEvent = {
  id: string;
  company_id: string;
  version: number;
  previous_mode: 'optional' | 'required';
  matching_mode: 'optional' | 'required';
  actor_id: string;
  reason: string;
  created_at: number;
  actor_name: string | null;
};
type NativeSupplierBillPolicyPurchase = {
  newWork: boolean;
  settleExisting: boolean;
  history: boolean;
  revision: string;
};

/** Exact native policy-read `data` payload projected by the owner. */
type NativeSupplierBillPolicy = {
  matchingMode: 'optional' | 'required';
  version: number;
  updatedByName: string | null;
  updatedAt: number | null;
  canManage: boolean;
  events: NativeSupplierBillPolicyEvent[];
  companyId: string;
  purchase?: NativeSupplierBillPolicyPurchase;
};

const fail = (status: number, code: string, message = 'The native Procurement policy read is unavailable.'): never => {
  throw new ApiError(status, code, message);
};
const invalid = (): never => fail(503, 'NATIVE_PROCUREMENT_RESPONSE_INVALID');
const record = (value: unknown): value is Row => value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string => text(value, 200) && value.length > 0 && !/[\u0000-\u001f\u007f]/.test(value);
const integer = (value: unknown, min = 0): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= min;
const mode = (value: unknown): value is 'optional' | 'required' => value === 'optional' || value === 'required';

function head(row: Row | null): Pick<NativeSupplierBillPolicy, 'matchingMode' | 'version' | 'updatedByName' | 'updatedAt'> {
  if (row === null) return { matchingMode: 'optional', version: 0, updatedByName: null, updatedAt: null };
  if (!mode(row.matching_mode) || !integer(row.version, 0) || !identifier(row.updated_by) ||
    !integer(row.updated_at, Number.MIN_SAFE_INTEGER) ||
    !(row.updated_by_name === null || text(row.updated_by_name, 400))) return invalid();
  return {
    matchingMode: row.matching_mode,
    version: row.version,
    updatedByName: row.updated_by_name ?? row.updated_by,
    updatedAt: row.updated_at,
  };
}

function event(value: unknown, companyId: string): NativeSupplierBillPolicyEvent {
  if (!record(value) || !identifier(value.id) || value.company_id !== companyId ||
    !integer(value.version, 1) || !mode(value.previous_mode) || !mode(value.matching_mode) ||
    !identifier(value.actor_id) || !text(value.reason, 2000) ||
    !integer(value.created_at, Number.MIN_SAFE_INTEGER) ||
    !(value.actor_name === null || text(value.actor_name, 400))) return invalid();
  return {
    id: value.id,
    company_id: value.company_id,
    version: value.version,
    previous_mode: value.previous_mode,
    matching_mode: value.matching_mode,
    actor_id: value.actor_id,
    reason: value.reason,
    created_at: value.created_at,
    actor_name: value.actor_name,
  };
}

/** Sole supplier-invoice policy read authority. Fails closed without config. */
export async function nativeSupplierBillPolicy(actor: WorkContext): Promise<NativeSupplierBillPolicy> {
  if (!hasPermission(actor, 'finance.read')) {
    return fail(403, 'PERMISSION_REQUIRED', 'Your current role does not grant Finance read access.');
  }
  const canManage = hasPermission(actor, 'finance.approve') && actor.branchId === null && actor.departmentId === null;
  return withSupplierBillPurchasedRead(actor, async (provided, purchase) => {
    const db = provided ?? (await holdingResources(actor.holdingId)).write;
    const headRow = await nativeProcurementReadFirst<Row>('procurement_rd_supplier_bill_policy_head', [actor.companyId], db);
    const rows = canManage
      ? (await nativeProcurementReadAll<Row>('procurement_rd_supplier_bill_policy_events', [actor.companyId], db)).results
      : [];
    if (!Array.isArray(rows) || rows.length > 500) return invalid();
    const events = rows.map((row) => event(row, actor.companyId)).sort((a, b) => b.version - a.version);
    return {
      ...head(headRow),
      canManage,
      events,
      companyId: actor.companyId,
      ...(purchase ? { purchase } : {}),
    };
  });
}
