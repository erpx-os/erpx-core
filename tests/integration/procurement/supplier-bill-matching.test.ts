import {seedCommerceFulfillment} from "../../support/helpers/commerce-fulfillment-seed";
import {afterEach,beforeAll,beforeEach,expect,it,vi} from 'vitest';
import {applyMigrations,env} from "../../support/runtime-env";
import {expenseDb as db,expenseFixture,key} from "../../support/helpers/expense-fixture";
import {assignFlowPrimary,resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import {markFinanceJournalPosted} from '../../support/helpers/finance-journal-seed';
import {invoiceFulfillment,orderSchema,saveMaster,saveOrder,transitionOrder} from '@erpx/commerce-server/public/commerce';
import {getOrder} from '@erpx/commerce-server/public/commerce-order-read';
import {seedRequiredSupplierBillPolicy} from "../../../fixtures/procurement/supplier-bill-policy";
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f:Awaited<ReturnType<typeof expenseFixture>>;
afterEach(()=>vi.unstubAllEnvs());
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await expenseFixture();for(const [a,role] of [[f.manager,'finance_approver'],[f.head,'purchasing_manager']] as const){a.role=role;a.branchId=null;a.departmentId=null;a.assignmentId=await f.grant(a,role);}for(const [suffix,category] of [['inventory','asset'],['clearing','liability']])await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,?,?,?,'THB',1,1)").bind(`${f.company}-${suffix}`,f.chart,f.company,suffix,suffix,category).run();await db.prepare('UPDATE commerce_settings SET inventory_account_id=?,clearing_account_id=? WHERE company_id=?').bind(`${f.company}-inventory`,`${f.company}-clearing`,f.company).run();});
async function assign(kind:'order'|'invoice'|'journal',id:string,stepKey:string,userId:string){const flow=await resolveFlow(db,f.owner,kind,id);await assignFlowPrimary(db,f.owner,kind,id,{stepKey,userId,reason:'Assign simulation responsibility',saveDefault:false,expectedVersion:flow.version,recordVersion:flow.recordVersion},key());}
async function receipt(){const warehouse=await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:key(),name:'Matching warehouse'},key()),product=await saveMaster(f.owner,'products',null,{sku:key(),name:'Matching product',price:'10'},key()),party=await saveMaster(f.owner,'parties',null,{kind:'supplier',code:key(),name:'Matching supplier'},key());const order=await saveOrder(f.owner,null,orderSchema.parse({kind:'purchase',partyId:party.id,warehouseId:warehouse.id,orderDate:'2026-09-02',dueDate:'2026-09-03',lines:[{productId:product.id,quantity:'2',price:'10',taxBps:0}]}),key()),id=String(order.id);await transitionOrder(f.owner,id,{action:'submit',expectedVersion:1},key());await transitionOrder(f.head,id,{action:'approve',expectedVersion:2},key());await assign('order',id,'stock_gl',f.manager.userId);const details=await getOrder(f.owner,id);const result=await seedCommerceFulfillment(db, f.owner,id,{expectedVersion:3,date:'2026-09-02',lines:[{lineId:String(details.lines[0].id),quantity:'2'}]},key());const journal=String(await db.prepare('SELECT journal_id FROM commerce_fulfillments WHERE id=?').bind(result.fulfillmentId).first('journal_id'));await assign('journal',journal,'draft',f.manager.userId);await markFinanceJournalPosted(db,journal,f.manager.userId);await assign('order',id,'invoicing',f.owner.userId);const line=(await getOrder(f.owner,id)).fulfillmentLines[0];return {warehouse,product,orderId:id,fulfillmentId:String(result.fulfillmentId),lineId:String(line.id)};}
// OC738: input()/splitReceipts()/crossOrderReceipts() seeded bills through
// the deleted supplier-bill-oracle writers and are retired with their cases.
// OC738: the capture/decide oracle cases above (price posting/reversal,
// discrepancy review, capture serialization, corrected-bill returns, race
// winners, two-receipt links, cross-order capture) are retired with the
// deleted supplier-bill-oracle writers; Rust supplier_bill_command_http owns
// capture/decide (see tests/unit/procurement/supplier-bills-route-gone.test.ts
// and the Rust supplier-bill suites). Policy and direct-AP cases stay.

it('seeds a required supplier policy and one immutable initial history entry',async()=>{
 const policyKey=key(),now=Date.now(),reason='Disposable fixture requires independent supplier matching';
 await seedRequiredSupplierBillPolicy(db,{companyId:f.company,actorId:f.owner.userId,key:policyKey,reason,now});
 const head=await db.prepare(
  'SELECT matching_mode,version::int AS version,updated_by,updated_at::text AS updated_at FROM procurement_invoice_policies WHERE company_id=?',
 ).bind(f.company).first();
 expect(head).toEqual({matching_mode:'required',version:1,updated_by:f.owner.userId,updated_at:String(now)});
 const history=await db.prepare(
  'SELECT id,version::int AS version,previous_mode,matching_mode,actor_id,reason,created_at::text AS created_at FROM procurement_invoice_policy_events WHERE company_id=?',
 ).bind(f.company).all();
 expect(history.results).toEqual([{
  id:`supplier-policy-${policyKey}`,version:1,previous_mode:'optional',matching_mode:'required',
  actor_id:f.owner.userId,reason,created_at:String(now),
 }]);
 await expect(db.prepare("UPDATE procurement_invoice_policy_events SET reason='erase' WHERE id=?")
  .bind(`supplier-policy-${policyKey}`).run()).rejects.toThrow('PROCUREMENT_POLICY_HISTORY_IMMUTABLE');
});
it('requires an independently approved match before creating supplier AP under the required policy',async()=>{
 const r=await receipt();
 await seedRequiredSupplierBillPolicy(db,{
  companyId:f.company,actorId:f.owner.userId,key:key(),now:Date.now(),
  reason:'Company requires independent three-way matching before every supplier AP',
 });
 await expect(invoiceFulfillment(f.owner,r.fulfillmentId,{expectedVersion:1,date:'2026-09-02',dueDate:'2026-09-03'},key())).rejects.toMatchObject({code:'SUPPLIER_BILL_MATCH_REQUIRED',message:'Company policy requires an independently approved supplier invoice match before AP can be prepared.'});
});
it('permits direct supplier AP when receipt matching is optional',async()=>{
 const r=await receipt();
 const invoice=await invoiceFulfillment(f.owner,r.fulfillmentId,{expectedVersion:1,date:'2026-09-02',dueDate:'2026-09-03'},key());
 expect(await db.prepare('SELECT invoice_id FROM commerce_fulfillments WHERE id=?').bind(r.fulfillmentId).first('invoice_id')).toBe(invoice.invoiceId);
});
// OC738: the matched-evidence attachment case above was built on the
// deleted oracle writers and retired with them (see note above).
