import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

import { packageSettlementSource, type PackageSettlementSourceLock } from "@erpx/commercial-server/public/package-settlement-sources";
import { nativeSupportLock, nativeSupportReadAll } from "@erpx/support-server/adapters/native-support-read";

type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
type Fact = { kind: string; id: string; version: number; state: string };
const sources = new WeakMap<SqlDatabase, string>();
const portalSources = new WeakSet<SqlDatabase>();

export async function lockSupportPackageObligationSources(owner: PostgresDatabase, lock: PackageSettlementSourceLock) {
  const { database, companyId } = packageSettlementSource(owner, lock);
  await database.batch(await nativeSupportLock('support_lock_support_package_command', [], database));
  await database.batch(await nativeSupportLock('support_lock_support_package_obligation', [], database));
  // The enclosing settlement already holds the strong package fence. All new
  // Portal writers require that same fence, so this pre-install catalogue read
  // cannot race a normal Portal birth; ordinary pre-1065 paths remain valid.
  if((await nativeSupportReadAll<{installed:boolean}>('support_rd_portal_bindings_installed', [], database)).results[0]?.installed){
    await database.batch(await nativeSupportLock('support_lock_support_package_portal', [], database));
    portalSources.add(database);
  }
  sources.set(database, companyId);
}

/** A Company-wide settlement observation, never a user's permission projection.
 * Keep both existing rows and absent future rows stable until the caller commits.
 * The owner wrapper must establish these sources before the first snapshot.
 */
export async function supportPackageObligations(owner: PostgresDatabase, transaction: SqlDatabase, input: Input) {
  owner.assertActiveTransaction(transaction);
  if (sources.get(transaction) !== input.companyId) throw new Error("SUPPORT_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
  // Field Service keeps its original handoff owner. The Portal add-on observes
  // only its own reviewed access; it never inherits ticket/SLA obligations.
  if (input.moduleId !== "support" || !["support","support-portal"].includes(input.packageId) || input.packageVersion !== 1 || !input.companyId ||
    !Number.isSafeInteger(input.now) || input.now < 0) throw new Error("SUPPORT_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
  const portal=portalSources.has(transaction)?(await nativeSupportReadAll<{id:string;pending:boolean}>('support_rd_support_package_portal_bindings', [input.now,input.companyId], transaction)).results:[];
  const facts = input.packageId==='support-portal'?[]:(await nativeSupportReadAll<Fact>('support_rd_support_package_obligation_facts', [input.companyId, input.companyId, input.companyId, input.now, input.companyId, input.now], transaction)).results;
  // Counts/revisions leave the owner. Customer content, staff identities and
  // private evidence never enter a Commercial observation.
  const revision = createHash("sha256").update(JSON.stringify({ companyId: input.companyId,
    packageId: input.packageId, packageVersion: input.packageVersion, facts, portal })).digest("hex");
  return { companyId: input.companyId, packageId: input.packageId, moduleId: "support", observedAt: input.now,
    revision, outstanding: facts.length+portal.filter(row=>row.pending).length };
}
