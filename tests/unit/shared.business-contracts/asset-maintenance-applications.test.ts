import { expect, it, vi } from "vitest";
vi.mock("@erpx/platform-shared-ui/lib/destination-router",()=>({useRouter:()=>({push:vi.fn(),refresh:vi.fn()})}));
import type { Row } from "@erpx/commerce-server/public/commerce";
// Local mirror of the retired assets domain Asset (lane 243): native owner
// owns the register; this shape keeps the historical command pins intact.
type Asset = Row & { finance_asset_id: string | null; finance_asset_version: number | null; id: string; version: number; lifecycle_status: string; condition: string; placement: string | null; custodian_id: string | null; retirement_reason: string | null; created_by: string; updated_at: number };
import { createMaintenanceApplication, type MaintenanceRepository } from "@erpx/maintenance-server/adapters/work";

function repository<Repository extends object>(operations: Partial<Repository>): Repository {
  return new Proxy(operations as Repository, { get(target, property) {
    if (property === "then" || property === "transaction" && !(property in target)) return undefined;
    if (property in target) return Reflect.get(target, property);
    return () => { throw new Error(`unexpected owner operation: ${String(property)}`); };
  } });
}
const error = (_status: number, code: string) => new Error(code);
const asset: Asset = { id: "asset", version: 2, created_by: "author", updated_at: 50, lifecycle_status: "retirement_pending", condition: "good", placement: "Floor 1", custodian_id: "custodian", retirement_reason: "End of service", finance_asset_id: "finance-asset", finance_asset_version: 2, cost_minor: 50000 };
function maintenance(source: MaintenanceRepository, overrides: Partial<Parameters<typeof createMaintenanceApplication>[0]> = {}) {
  return createMaintenanceApplication({ actorId: "owner", authorize: () => {}, canRead: () => true, canWrite: () => true, canReview: () => false, repository: async () => source, clock: { now: () => 100 }, error, ...overrides });
}
it("Work projection needs no database when Maintenance is outside the current role", async () => {
  expect(await maintenance(repository<MaintenanceRepository>({}), { canRead: () => false, repository: async () => { throw new Error("unexpected database"); } }).maintenanceWork()).toEqual([]);
});
it('Dioxus assets port validates original Asset, Work and preventive receipt identities and sends commands with the original key',async()=>{
 const {readFile}=await import('node:fs/promises'),port=await readFile(new URL('../../../products/assets/ui/src/port.rs',import.meta.url),'utf8'),screens=(await Promise.all(['plans.rs','work.rs'].map(name=>readFile(new URL(`../../../products/assets/ui/src/${name}`,import.meta.url),'utf8')))).join('\n');
 for(const pin of ['format!("asset-{}", request.idempotency_key)','format!("maintenance-{}", request.idempotency_key)','format!("maintenance-plan-{}", request.idempotency_key)','format!("maintenance-{}:work", request.idempotency_key)','outcome.version != 1','"asset command receipt mismatch"','"work command receipt mismatch"','"plan command receipt mismatch"','"idempotency-key".to_owned()','"content-type".to_owned()','"{}/api/v1/holdings/{}{}"','self.post("/maintenance/plans"','self.post("/maintenance"','purchase_settle_existing(&data, "assets.register", "asset")','purchase_settle_existing(&data, "assets.maintenance", "work")'])expect(port,pin).toContain(pin);
 for(const pin of ['maintenance_settle_existing != Some(false)','held.idempotency_key'])expect(screens,pin).toContain(pin);
});
