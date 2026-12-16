import { flushFinanceDeferredEffects } from "@erpx/finance-server/public/finance-transactions";
import { nativeClearCommandAssertionsMany } from '@erpx/collaboration-server/public/native/native-command-assertions';
import "server-only";
import { randomUUID } from "node:crypto";
import type { SqlDatabase, TransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {companyPurchaseReadLocks, checkPurchasedCapability, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {pmsPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type { PmsCounterPurchase } from "@erpx/pms-server/application/pms-stripe";
import { assertPmsProviderAuthority } from "@erpx/pms-server/adapters/provider-authority";

const capabilities = ["pms.guest-accounts", "finance.hotel-posting"] as const;
const scopes = (input: PmsCounterPurchase) => capabilities.map(capability => ({ companyId: input.companyId, capability, purpose: input.purpose ?? "settle-existing" as const }));
/** Shared Stripe transport does not require POS management or a former cashier
 * assignment. Hotel's own package includes its posting foundation. */
export async function requirePmsCounterPurchase(database: SqlDatabase, input: PmsCounterPurchase) {
  const mode = await pmsPackageEnforcementMode();
  if (mode === "disabled") return;
  for (const scope of scopes(input)) await checkPurchasedCapability(database, mode, scope);
  if (input.actor) await assertPmsProviderAuthority(database, input.actor, input.permission);
}
export async function withPmsCounterPurchasedTransaction<Result>(owner: TransactionalSqlDatabase, input: PmsCounterPurchase, run: (transaction: SqlDatabase) => Promise<Result>) {
  const mode = await pmsPackageEnforcementMode();
  if (mode === "disabled") return owner.transaction(run);
  try {
    return await owner.transaction(async transaction => {
      await transaction.batch(companyPurchaseReadLocks(transaction, input.companyId));
      for (const scope of scopes(input)) await checkPurchasedCapability(transaction, mode, scope);
      if (input.actor) await assertPmsProviderAuthority(transaction, input.actor, input.permission);
      const key = `pms-counter:${randomUUID()}`, boundaries = await Promise.all(scopes(input).map(async (scope, index) => (await primePurchaseBoundary(transaction, mode, `${key}:${index}`, scope))!));
      await runPurchaseBoundary(transaction, boundaries.flatMap(boundary => boundary.before));
      const result = await run(transaction);
      await flushFinanceDeferredEffects(transaction);
      if (input.actor) await assertPmsProviderAuthority(transaction, input.actor, input.permission);
      const observed = await runPurchaseBoundary(transaction, [...boundaries.flatMap(boundary => boundary.after),
        await nativeClearCommandAssertionsMany(transaction, input.companyId, capabilities.map((_, index) => `${key}:${index}`))]);
      boundaries[0]?.observe?.(observed);
      return result;
    });
  } catch (error) { throw purchaseCommandFailure(error) ?? error; }
}
