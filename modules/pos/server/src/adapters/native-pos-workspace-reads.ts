import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { SqlValueRow } from '@erpx/platform-runtime-server/public/runtime/sql';
import { nativePosAll, nativePosOne, nativePosPlan } from './native-owner-write';

/**
 * Owner-issued POS workspace reads (lane 895) on caller-owned transactions.
 * The SQL for every kind lives in the native POS owner registry
 * (`erpx-server-pos::adapters::workspace_reads`); this bridge sends only a
 * typed kind and positional values. The caller executes the statement on its
 * own unit, so no TypeScript SQL, mirror or fallback reader remains for this
 * family. The day-close and OAuth kinds carry the caller's original row lock.
 * The advisory `pg_advisory_xact_lock` context write in `pos-core.ts` is a
 * write and retired in lane939 to the `core_writecontext1_559` owner-write
 * kind, not to this read registry.
 */

const REGISTER_CATALOG = 'pos_workspace_register_catalog';
const KITCHEN_LINES = 'pos_workspace_kitchen_lines';
const PMS_SOURCE_REVERSAL = 'pos_workspace_pms_source_reversal';
const PMS_SOURCE = 'pos_workspace_pms_source';
const PMS_SOURCE_PROPERTY = 'pos_workspace_pms_source_property';
const PMS_PROPERTY = 'pos_workspace_pms_property';
const OAUTH_STATE_LOCK = 'pos_workspace_oauth_state_lock';
const ALLOCATED_GROUPS = 'pos_workspace_allocated_groups';
const ALLOCATED_SOURCES = 'pos_workspace_allocated_sources';
const SALES_PAGE = 'pos_workspace_sales_page';

/** Register-catalog product list scoped by Company, Branch and catalog enablement. */
export async function nativePosRegisterCatalogListStatement(
  db: SqlDatabase,
  facts: {
    branch: string | null;
    branch2: string | null;
    company: string;
    fact3: boolean;
    branch3: string | null;
    branch4: string | null;
  },
): Promise<SqlValueRow[]> {
  return nativePosAll(db, facts.company, REGISTER_CATALOG, [
    facts.branch, facts.branch2, facts.company, facts.fact3, facts.branch3, facts.branch4,
  ]);
}

/** Open kitchen fulfillments joined to the Commerce product projection. */
export async function nativePosKitchenLinesStatement(
  db: SqlDatabase,
  facts: {
    company: string;
    branch: string | null;
    branch2: string | null;
  },
): Promise<SqlValueRow[]> {
  return nativePosAll(db, facts.company, KITCHEN_LINES, [
    facts.company, facts.branch, facts.branch2,
  ]);
}

/** PMS source/property row with the room-charge reversal for one sale. */
export async function nativePosPmsSourceReversalStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: {
    id: string | number | boolean | null;
    fact1: string;
    company: string;
    branch_id: string | number | boolean | null;
  },
): Promise<T | null> {
  return nativePosOne<T>(db, facts.company, PMS_SOURCE_REVERSAL, [
    facts.id, facts.fact1, facts.company, facts.branch_id,
  ]);
}

/** PMS source row by source key alone, for the day planner guest lookup. */
export async function nativePosPmsSourceStatement<T = SqlValueRow>(
  db: SqlDatabase,
  sourceKey: string,
): Promise<T | null> {
  return nativePosOne<T>(db, '', PMS_SOURCE, [sourceKey]);
}

/** PMS source/property row by source key, Company and Branch, for room charges. */
export async function nativePosPmsSourcePropertyStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: {
    fact0: string;
    company: string;
    branch_id: string | number | boolean | null;
  },
): Promise<T | null> {
  return nativePosOne<T>(db, facts.company, PMS_SOURCE_PROPERTY, [
    facts.fact0, facts.company, facts.branch_id,
  ]);
}

/** PMS property day facts by property id and Company, for room charges. */
export async function nativePosPmsPropertyStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: {
    propertyId: string;
    company: string;
  },
): Promise<T | null> {
  return nativePosOne<T>(db, facts.company, PMS_PROPERTY, [
    facts.propertyId, facts.company,
  ]);
}

/** OAuth state row with the caller's row lock, scoped by Company and user. */
export async function nativePosOauthStateLockStatement<T = SqlValueRow>(
  db: SqlDatabase,
  facts: {
    stateId: string;
    companyId: string;
    userId: string;
    fact3: number;
  },
): Promise<T | null> {
  return nativePosOne<T>(db, facts.companyId, OAUTH_STATE_LOCK, [
    facts.stateId, facts.companyId, facts.userId, facts.fact3,
  ]);
}

/** Allocated-totals report grouped by day, branch, register, shift and currency. */
export async function nativePosAllocatedGroupsStatement(
  db: SqlDatabase,
  facts: {
    company: string;
    company2: string;
    branch: string | null;
    branch2: string | null;
  },
): Promise<SqlValueRow[]> {
  return nativePosAll(db, facts.company, ALLOCATED_GROUPS, [
    facts.company, facts.company2, facts.branch, facts.branch2,
  ]);
}

/** Allocated-totals sale sources for one report group, paged by offset. */
export async function nativePosAllocatedSourcesStatement(
  db: SqlDatabase,
  facts: {
    companyId: string;
    companyId2: string;
    branchId: string | null;
    branchId2: string | null;
    businessDate: string;
    registerId: string;
    shiftId: string;
    currency: string;
    fact8: number;
  },
): Promise<SqlValueRow[]> {
  return nativePosAll(db, facts.companyId, ALLOCATED_SOURCES, [
    facts.companyId, facts.companyId2, facts.branchId, facts.branchId2,
    facts.businessDate, facts.registerId, facts.shiftId, facts.currency, facts.fact8,
  ]);
}

/**
 * Sales-history page fragment for the Work list-page paginator. The fragment
 * SQL is planned by the native owner registry and spliced by `readListPage`
 * into its fixed cursor wrapper on the caller's unit, exactly as the retired
 * inline literal was; no TypeScript SQL literal remains.
 */
export async function nativePosSalesPagePlan(
  company: string,
  facts: {
    company: string;
    branch: string | null;
    historyQuery: string;
  },
): Promise<{ sql: string; values: unknown[] }> {
  const query = facts.historyQuery.slice(0, 100);
  return nativePosPlan(company, SALES_PAGE, [
    facts.company, facts.branch, facts.branch, query, `%${query}%`,
  ]);
}
