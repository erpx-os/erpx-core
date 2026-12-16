import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {serviceNoChargeSchemaAvailable} from "@erpx/finance-server/adapters/service-no-charge-sources";
import {nativeFinanceReadAll} from './native-finance-read';
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { packageSettlementSource, type PackageSettlementSourceLock } from "@erpx/commercial-server/public/package-settlement-sources";

type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
const sources = new WeakMap<SqlDatabase, string>();

/** Acquire before any owner read/snapshot, including tables currently empty.
 * A naked transaction or an earlier serializable snapshot cannot mint this port. */
export async function lockFinancePackageObligationSources(owner: PostgresDatabase, lock: PackageSettlementSourceLock) {
  const { database, companyId } = packageSettlementSource(owner, lock);
  await database.batch(await nativeFinanceLock('finance_lock_command_receipts_share', [], database));
  await database.batch(await nativeFinanceLock('finance_lock_money_snapshots_share', [], database));
  await database.batch(await nativeFinanceLock('finance_lock_package_obligations_share', [], database));
  
  sources.set(database, companyId);
}

/** Both base and add-on withdrawal retain original financial/Legal/file history.
 * This port never cancels work, removes a source or changes an owner transaction. */
export async function financePackageObligations(owner: PostgresDatabase, database: SqlDatabase, input: Input) {
  owner.assertActiveTransaction(database);
  if (sources.get(database) !== input.companyId) throw new Error("FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
  if (input.moduleId !== "finance" || !["finance", "finance-advanced"].includes(input.packageId) || input.packageVersion !== 1 || !Number.isSafeInteger(input.now) || input.now < 0)
    throw new Error("FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
  const full = input.packageId === "finance";
  const kind = full
    ? (await serviceNoChargeSchemaAvailable(database)
      ? 'finance_rd_package_obligations_full_with_service_no_charge'
      : 'finance_rd_package_obligations_full_without_service_no_charge')
    : 'finance_rd_package_obligations_advanced';
  const facts = (await nativeFinanceReadAll(kind, [input.companyId], database)).results;
  return { companyId: input.companyId, packageId: input.packageId, moduleId: "finance", observedAt: input.now,
    revision: createHash("sha256").update(JSON.stringify({ companyId: input.companyId, packageId: input.packageId, packageVersion: input.packageVersion, facts })).digest("hex"), outstanding: facts.length };
}
