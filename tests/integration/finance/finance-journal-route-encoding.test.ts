import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { isValidElement, type ReactElement, type ReactNode } from "react";
import { applyMigrations, env } from "../../support/runtime-env";
import { expenseFixture, expenseDb as db, key } from "../../support/helpers/expense-fixture";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { maintenanceDetail } from "@erpx/maintenance-server/adapters/work";
import { prepareInventoryConsumption } from "../../support/inventory/consumption-writer";
import {saveMaster} from '@erpx/commerce-server/public/commerce';
import {assignFlowPrimary,resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import JournalPage from "@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/finance/journals/[id]/screen";

vi.mock("next/headers", () => ({ headers: async () => new Headers({ host: "console-dev-erpx.jesadakorn.com" }) }));
vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({ holdingResources: async () => ({ write: db, files: env.H001_FILES }), runtimeEnv: async () => env }));
vi.mock("@erpx/identity-access-server/public/authorization", () => ({ requireWorkContext: async () => actor, currentSession: async () => ({ requestHeaders: new Headers({ host: "console-dev-erpx.jesadakorn.com" }) }), publicScope: () => ({ kind: "holding", holdingSlug: "test" }) }));
vi.mock("@erpx/work-projection-server/public/page-error", () => ({ pageError: (error: unknown) => { throw error; } }));
// Owner rows the native Assets register command persists; the TypeScript writer
// is retired and the native Rust suites own command behavior.
async function seedAsset(actor:{companyId:string;userId:string},input:{branchId:string;departmentId?:string|null;code:string;name:string;category:string;currency?:string;costMinor?:number;acquiredDate:string;warrantyEnd?:string|null}){
 const id=`asset-${key()}`,at=Date.now();
 await db.batch([
  db.prepare("INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,warranty_end,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(id,actor.companyId,input.branchId,input.departmentId??null,input.code,input.name,input.category,input.currency??'THB',input.costMinor??0,input.acquiredDate,input.warrantyEnd??null,actor.userId,at,at),
  db.prepare("INSERT INTO operational_asset_events VALUES(?,?,1,'register',?,'Asset registered','good','registered',NULL,NULL,?)").bind(`asset-event-${key()}`,id,actor.userId,at),
 ]);
 return {id,version:1};
}
let actor: WorkContext, f: Awaited<ReturnType<typeof expenseFixture>>, workId: string, journalId: string;
beforeAll(async () => { await applyMigrations(db, env.STAFF_TEST_MIGRATIONS); });
beforeEach(async () => {
  f = await expenseFixture();
  f.owner.modules = ["finance", "assets", "maintenance", "inventory"];
  actor = f.manager;
  const asset = await seedAsset(f.owner, { branchId: f.branch, code: key(), name: "Encoded spare cost source", category: "Inspection equipment", currency: "THB", costMinor: 0, acquiredDate: "2026-01-01" });
  const warehouse = String((await saveMaster(f.owner, "warehouses", null, { branchId: f.branch, code: key(), name: "Controlled spare store" }, key())).id);
  const product = String((await saveMaster(f.owner, "products", null, { sku: key(), name: "Replacement fuse", unit: "each", price: "5" }, key())).id);
  // Declared opening stock; the actual Maintenance command retains its issue and journal.
  await db.prepare("INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor) VALUES(?,?,3000,1001)").bind(warehouse, product).run();
  workId = `maintenance-${key()}`;
  const work = { id: workId, title: "Replace the inspected fuse", owner: f.owner.userId, at: Date.now() };
  await db.transaction(async tx => {
    await tx.prepare("INSERT INTO maintenance_work_orders(id,company_id,branch_id,department_id,asset_id,title,priority,status,owner_id,scheduled_at,downtime_started_at,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'in_progress',?,NULL,?,3,?,?,?)").bind(workId, f.company, f.branch, f.department, asset.id, work.title, "normal", work.owner, work.at, work.owner, work.at, work.at).run();
    for (const event of [
      { version: 1, action: "create", status: "open", start: null },
      { version: 2, action: "start", status: "in_progress", start: work.at },
      { version: 3, action: "issue-part", status: "in_progress", start: work.at },
    ]) await tx.prepare("INSERT INTO maintenance_work_events(id,work_order_id,version,action,actor_id,reason,status,owner_id,scheduled_at,downtime_started_at,downtime_ended_at,created_at) VALUES(?,?,?,?,?,?,?,?,NULL,?,NULL,?)").bind(`maintenance-event-${key()}`, workId, event.version, event.action, work.owner, "Native owner event retained for the parts journal.", event.status, work.owner, event.start, work.at).run();
    // Native Rust owns the issue-part command. This test-only oracle reproduces
    // the retired TypeScript consumption effects (consumption, Finance journal
    // and money snapshot) so the retained journal read is proved here.
    const prepared = await prepareInventoryConsumption(tx, f.owner, { key: key(), sourceKind: "maintenance", sourceId: workId, sourceVersion: 3, branchId: f.branch, departmentId: f.department, warehouseId: warehouse, productId: product, quantityMilli: 1000, entryDate: "2026-10-02", reason: "Issue one valued fuse through the native owner.", allocations: [] });
    for (const step of prepared.steps) await step.run();
    journalId = String(prepared.journalId);
  });
  const flow = await resolveFlow(db, f.owner, "journal", journalId);
  await assignFlowPrimary(db, f.owner, "journal", journalId, { stepKey: "draft", userId: actor.userId, reason: "Route the actual spare cost to an independent Finance approver.", saveDefault: false, expectedVersion: flow.version, recordVersion: flow.recordVersion }, key());
});

function elements(node: ReactNode): ReactElement<Record<string, unknown>>[] {
  if (Array.isArray(node)) return node.flatMap(elements);
  if (!isValidElement<Record<string, unknown>>(node)) return [];
  return [node, ...elements(node.props.children as ReactNode)];
}

it("renders the actual spare issue journal from its encoded owner suffix with independent posting controls and retained original source", async () => {
  expect(journalId).toMatch(/:parts$/);
  const page = await JournalPage({ params: Promise.resolve({ holdingSlug: "test", id: encodeURIComponent(journalId) }), searchParams: Promise.resolve({}) });
  const action = elements(page).find(element => element.props.journal && "canPost" in element.props)!;
  const consumption = (await maintenanceDetail(f.owner, workId)).consumptions[0];
  expect(action.props.journal).toMatchObject({ id: journalId, status: "draft", source_type: "maintenance_parts", source_id: consumption.id, created_by: f.owner.userId });
  expect(action.props.canPost).toBe(true);
  expect((await maintenanceDetail(f.owner, workId)).consumptions).toMatchObject([{ journal_id: journalId, value_minor: 334, journal_status: "draft" }]);
  expect(consumption).toMatchObject({ source_kind: "maintenance", source_id: workId });
  expect(await db.prepare("SELECT SUM(base_debit_minor) debit,SUM(base_credit_minor) credit FROM finance_journal_lines WHERE journal_id=?").bind(journalId).first()).toEqual({ debit: 334, credit: 334 });
});

it("preserves Finance Company and read authority checks when an encoded native journal link is opened", async () => {
  actor = { ...f.manager, companyId: "foreign-company" };
  await expect(JournalPage({ params: Promise.resolve({ holdingSlug: "test", id: encodeURIComponent(journalId) }), searchParams: Promise.resolve({}) })).rejects.toMatchObject({ status: 404, code: "JOURNAL_NOT_FOUND" });
  actor = { ...f.claimant };
  await expect(JournalPage({ params: Promise.resolve({ holdingSlug: "test", id: encodeURIComponent(journalId) }), searchParams: Promise.resolve({}) })).rejects.toMatchObject({ status: 403 });
  expect((await maintenanceDetail(f.owner, workId)).consumptions).toMatchObject([{ journal_id: journalId, journal_status: "draft" }]);
});
