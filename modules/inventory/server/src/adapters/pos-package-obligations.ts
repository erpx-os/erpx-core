import {recordAttachmentVersionSourceReadLocks} from '@erpx/files-server/public/record-version-receipts';
import {nativeInventoryLock,nativeInventoryReadAll} from './native-inventory-read';
import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { packageSettlementSource, type PackageSettlementSourceLock } from "@erpx/commercial-server/public/package-settlement-sources";
import { assertPosPackageObligationSources } from "@erpx/pos-server/public/package-obligations";
type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
const sources = new WeakMap<SqlDatabase, string>();
export async function lockPosInventoryPackageObligationSources(owner: PostgresDatabase, lock: PackageSettlementSourceLock) {
  const { database, companyId } = packageSettlementSource(owner, lock);
  await database.batch(recordAttachmentVersionSourceReadLocks(database));
  await database.batch(await nativeInventoryLock('inventory_lock_pos_package_obligations',[],database));
  sources.set(database, companyId);
}
export async function posInventoryPackageObligations(owner: PostgresDatabase, database: SqlDatabase, input: Input) {
  owner.assertActiveTransaction(database);
  if (sources.get(database) !== input.companyId) throw new Error("POS_INVENTORY_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
  assertPosPackageObligationSources(owner, database, input.companyId);
  if (input.moduleId !== "inventory" || input.packageId !== "pos" || input.packageVersion !== 1 || !Number.isSafeInteger(input.now) || input.now < 0)
    throw new Error("POS_INVENTORY_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
  const reservations = (await nativeInventoryReadAll<Record<string,unknown>>('inventory_rd_pos_package_reservations',[input.companyId],database)).results;
  // A foundation can be the Company's remaining Stock capability. Pending
  // count/transfer/valuation documents must not be orphaned by its withdrawal.
  // Ordinary documents retain their original conservative attribution; the new private source is exact.
  const facts = (await nativeInventoryReadAll<Record<string,unknown>>('inventory_rd_pos_package_facts',[input.companyId],database)).results;
  return { companyId: input.companyId, packageId: input.packageId, moduleId: "inventory", observedAt: input.now,
    revision: createHash("sha256").update(JSON.stringify({ companyId: input.companyId, packageVersion: input.packageVersion, reservations, facts })).digest("hex"), outstanding: reservations.length + facts.filter(fact=>fact.pending!==false).length };
}
