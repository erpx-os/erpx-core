import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

type RequiredSupplierBillPolicySeed = Readonly<{
  companyId: string;
  actorId: string;
  key: string;
  reason: string;
  now: number;
}>;

/** Seed the policy head and its initial history in a disposable fixture. */
export async function seedRequiredSupplierBillPolicy(
  database: SqlDatabase,
  { companyId, actorId, key, reason, now }: RequiredSupplierBillPolicySeed,
): Promise<void> {
  await database.batch([
    database.prepare(
      "INSERT INTO procurement_invoice_policies(company_id,matching_mode,version,updated_by,updated_at) VALUES (?,'required',1,?,?)",
    ).bind(companyId, actorId, now),
    database.prepare(
      "INSERT INTO procurement_invoice_policy_events(id,company_id,version,previous_mode,matching_mode,actor_id,reason,created_at) VALUES (?,?,1,'optional','required',?,?,?)",
    ).bind(`supplier-policy-${key}`, companyId, actorId, reason, now),
  ]);
}
