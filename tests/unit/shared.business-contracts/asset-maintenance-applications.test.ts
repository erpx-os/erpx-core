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
it('uses the original Asset, Work and preventive command identities before accepting an acknowledgement',async()=>{
 const {validAssetReceipt}=await import("@erpx/assets-ui/lib/command");
 const base={context:"original-role",key:"command",body:"{}"};
 expect(validAssetReceipt({...base,path:"assets"},{id:"asset-command",version:1})).toBe(true);expect(validAssetReceipt({...base,path:"assets"},{id:"asset-other",version:1})).toBe(false);expect(validAssetReceipt({...base,path:"maintenance"},{id:"maintenance-command",version:1})).toBe(true);expect(validAssetReceipt({...base,path:"maintenance/plans"},{id:"maintenance-plan-command",version:1})).toBe(true);
 const change={...base,path:"assets" as const,body:JSON.stringify({id:"actual-asset",action:"condition",expectedVersion:4})};expect(validAssetReceipt(change,{id:"actual-asset",version:5})).toBe(true);for(const result of [{id:"actual-asset",version:4},{id:"other-asset",version:5},{id:"actual-asset"},null])expect(validAssetReceipt(change,result)).toBe(false);
 const generation={...base,path:"maintenance/plans" as const,body:JSON.stringify({id:"actual-plan",action:"generate",expectedVersion:2})};expect(validAssetReceipt(generation,{id:"actual-plan",version:3})).toBe(false);expect(validAssetReceipt(generation,{id:"actual-plan",version:3,workOrderId:"maintenance-command:work",nextDueAt:123,nextDueLocal:"2026-10-17T09:00"})).toBe(true);expect(validAssetReceipt(generation,{id:"actual-plan",version:3,workOrderId:"maintenance-other:work",nextDueAt:123,nextDueLocal:"2026-10-17T09:00"})).toBe(false);
});
it('keeps the exact uncertain Asset body, command key, owner path and selected context before allowing later edits',async()=>{
 const {createAssetAttempts}=await import("@erpx/assets-ui/lib/command"),attempts=createAssetAttempts(),first={path:"assets" as const,context:"company:original-role",key:"first-key",body:JSON.stringify({id:"actual-asset",expectedVersion:4,action:"condition",condition:"good"})};attempts.unresolved(first);expect(attempts.select({...first,key:"new-key"},first.context)).toBe(first);expect(()=>attempts.select({...first,body:first.body+" "},first.context)).toThrow("Retry the submitted");expect(()=>attempts.select({...first,path:"maintenance"},first.context)).toThrow("Retry the submitted");expect(()=>attempts.select(first,"company:other-role")).toThrow("workspace changed");attempts.resolved();expect(attempts.retry()).toBeNull();
});
it('requires active new-work flags but retains original Asset condition, maintenance settlement and preventive closure while draining',async()=>{
 const {assetCommandAllowed}=await import("@erpx/assets-ui/lib/command"),draining={newWork:false,settleExisting:true,history:true,revision:"retained"},purchases={"assets.register":draining,"assets.custody":draining,"assets.maintenance":draining,"assets.preventive":draining};
 expect(assetCommandAllowed("assets",{},purchases)).toBe(false);expect(assetCommandAllowed("assets",{id:"a",action:"place"},purchases)).toBe(false);expect(assetCommandAllowed("assets",{id:"a",action:"condition"},purchases)).toBe(true);expect(assetCommandAllowed("maintenance",{},purchases)).toBe(false);expect(assetCommandAllowed("maintenance",{id:"w",action:"complete"},purchases)).toBe(true);expect(assetCommandAllowed("maintenance",{id:"w",action:"issue-part"},purchases)).toBe(false);expect(assetCommandAllowed("maintenance/plans",{id:"p",action:"generate"},purchases)).toBe(false);expect(assetCommandAllowed("maintenance/plans",{id:"p",action:"pause"},purchases)).toBe(true);expect(assetCommandAllowed("maintenance/plans",{id:"p",action:"cancel"},purchases)).toBe(true);expect(assetCommandAllowed("maintenance",{},undefined)).toBe(true);
});
it('does not clear a newer Asset editor revision when an earlier submitted command is acknowledged',async()=>{
 const {assetFormUnchanged}=await import("@erpx/assets-ui/lib/command");let revision="submitted";const form={isConnected:true,getAttribute:()=>revision} as unknown as HTMLFormElement,completion={form,formEditVersion:"submitted"};expect(assetFormUnchanged(completion)).toBe(true);revision="later-edit";expect(assetFormUnchanged(completion)).toBe(false);const detached={form:{isConnected:false,getAttribute:()=>"submitted"} as unknown as HTMLFormElement,formEditVersion:"submitted"};expect(assetFormUnchanged(detached)).toBe(false);
});
it('sends Asset commands with caller-validated acknowledgement and the exact original body and key',async()=>{
 const {sendAssetCommand}=await import("@erpx/assets-ui/lib/command"),calls:unknown[][]=[],attempt={path:"maintenance/plans" as const,body:'{"id":"actual-plan","action":"cancel","expectedVersion":4}',key:"original-key",context:"original-role"},send:typeof import("@erpx/work-projection-ui/lib/work-fetch").workFetch=async(...args)=>{calls.push(args);return Response.json({data:{id:"actual-plan",version:5}});};
 await sendAssetCommand("/holdings/test",attempt,send);expect(calls[0]).toEqual(["/api/v1/holdings/test/maintenance/plans",{method:"POST",headers:{"Content-Type":"application/json","Idempotency-Key":"original-key"},body:attempt.body},undefined,"caller"]);
});
