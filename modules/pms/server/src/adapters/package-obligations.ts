import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { packageSettlementSource, type PackageSettlementSourceLock } from "@erpx/commercial-server/public/package-settlement-sources";
import { pmsPaymentIdentityUnionSql } from "./finance-record-sources";
import { pmsPropertyJoinFromSql } from "./pms-read-tail-r59-sql";
import {nativePmsLockRun,nativePmsReadAll} from "./native-pms-read";

type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
const sources = new WeakMap<SqlDatabase, string>();
export async function lockPmsPackageObligationSources(owner: PostgresDatabase, lock: PackageSettlementSourceLock) {
  const { database, companyId } = packageSettlementSource(owner, lock);
  await nativePmsLockRun("pms_lock_package_obligation_sources", [], database);
  sources.set(database, companyId);
}
export function assertPmsPackageObligationSources(owner: PostgresDatabase, database: SqlDatabase, companyId: string) {
  owner.assertActiveTransaction(database);
  if (sources.get(database) !== companyId) throw new Error("PMS_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
}
/** Closed, owner-declared projections for included owners. They must acquire
 * this same source lease, rather than inventing their own Hotel joins. */
export const pmsPackageSettlementSources = {
  properties: "SELECT id,company_id,branch_id,config_json FROM pms_properties",
  postings: `SELECT p.company_id,pp.property_id,pp.source_key,pp.journal_id ${pmsPropertyJoinFromSql('postings')} UNION ALL SELECT company_id,property_id,id,opening_journal_id FROM pms_import_batches WHERE state='applied' AND opening_journal_id IS NOT NULL`,
  payments: pmsPaymentIdentityUnionSql(false),
  stockMoves: "SELECT p.company_id,m.* FROM pms_stock_moves m JOIN pms_properties p ON p.id=m.property_id",
  roomCharges: `SELECT p.company_id,s.property_id,s.source_key ${pmsPropertyJoinFromSql('sources')} WHERE s.source_key LIKE 'pos:%'`,
  clearing: "SELECT p.company_id,c.account_id FROM pms_properties p CROSS JOIN LATERAL (VALUES (p.config_json::jsonb#>>'{accounts,edc}'),(p.config_json::jsonb#>>'{accounts,receivable}'),(p.config_json::jsonb#>>'{accounts,advance}'),(p.config_json::jsonb#>>'{accounts,deposit}'),(p.config_json::jsonb#>>'{onlineAccounting,refundPayable}'),(p.config_json::jsonb#>>'{onlineAccounting,unallocated}')) c(account_id) WHERE c.account_id IS NOT NULL AND c.account_id<>'' UNION SELECT company_id,clearing_account FROM pms_booking_payments WHERE clearing_account IS NOT NULL UNION SELECT company_id,clearing_account FROM pms_stripe_payments WHERE clearing_account IS NOT NULL",
} as const;
export async function pmsPackageObligations(owner: PostgresDatabase, database: SqlDatabase, input: Input) {
  assertPmsPackageObligationSources(owner, database, input.companyId);
  if (input.moduleId !== "pms" || input.packageId !== "pms" || input.packageVersion !== 1 || !Number.isSafeInteger(input.now) || input.now < 0)
    throw new Error("PMS_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
  // Frozen guest receipt/access mail and failed-mail retries retain history
  // rights after inactivation; they do not orphan a settlement obligation.
  const facts = (await nativePmsReadAll("pms_rd_package_obligation_facts", [input.companyId], database)).results;
  return { companyId: input.companyId, packageId: input.packageId, moduleId: "pms", observedAt: input.now,
    revision: createHash("sha256").update(JSON.stringify({ companyId: input.companyId, packageVersion: input.packageVersion, facts })).digest("hex"), outstanding: facts.length };
}
