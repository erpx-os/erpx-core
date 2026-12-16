import {afterEach,beforeAll,beforeEach,it,expect,vi} from 'vitest';
import {applyMigrations,env} from "../../support/runtime-env";
import {expenseDb as db,expenseFixture,key} from "../../support/helpers/expense-fixture";
import {saveMaster,saveOrder,orderSchema} from '@erpx/commerce-server/public/commerce';
import {customerFollowupWork} from "@erpx/sales-server/adapters/followup-work";
import {nativeCustomerFollowupDetailRead,nativeCustomerFollowupWorkspaceRead} from "@erpx/sales-ui/public/native-sales-followups";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
let followupDatabase:SqlDatabase|undefined;
afterEach(()=>{vi.unstubAllEnvs();followupDatabase=undefined;});
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:followupDatabase??env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f:Awaited<ReturnType<typeof expenseFixture>>,orderId:string;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
beforeEach(async()=>{f=await expenseFixture();f.head.role='sales_operator';f.head.branchId=null;f.head.departmentId=null;f.head.assignmentId=await f.grant(f.head,'sales_operator');const party=await saveMaster(f.owner,'parties',null,{kind:'customer',code:key(),name:'Follow-up customer'},key()),warehouse=await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:key(),name:'Follow-up warehouse'},key()),product=await saveMaster(f.owner,'products',null,{sku:key(),name:'Follow-up product',price:'10'},key());const order=await saveOrder(f.owner,null,orderSchema.parse({kind:'quote',partyId:party.id,warehouseId:warehouse.id,orderDate:'2026-09-02',dueDate:'2026-09-03',lines:[{productId:product.id,quantity:'1',price:'10',taxBps:0}]}),key());orderId=String(order.id);});
/** Commands are native-only. Read oracles seed the exact owner rows the
 * `customer_followups_router` command persists, including its notification.
 * Reads run on the native paths: Work through the sales followup-work
 * composition, workspace and detail through the native clients (detail
 * `.row` replaces the retired get). Native reads re-derive authority from
 * DB assignments in the owner transaction, so transported cookie and
 * header role no longer decide access (see the scope-test deltas). Detail
 * assertions stay live-blocked until composition mounts
 * `native_r3_followup_detail::router_for_holdings` beside the workspace
 * mount. The h001 fixture host is acme.jesadakorn.com; the harness
 * publishes ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG for the 'test' fixture slug
 * and the proxy rewrites the path to the registered acme slug. */
const incoming=()=>new Headers({host:'acme.jesadakorn.com',origin:'https://acme.jesadakorn.com'});
const detail=(a:typeof f.owner,id:string)=>nativeCustomerFollowupDetailRead(a,id,incoming());
const workspace=(a:typeof f.owner,oid?:string)=>nativeCustomerFollowupWorkspaceRead(a,oid,incoming());
async function seedFollowup(ownerId=f.head.userId,status:'open'|'completed'='open'){
 const id=`followup-${key()}`,now=Date.now();
 await db.batch([
  db.prepare('INSERT INTO customer_followups(id,company_id,order_id,owner_id,due_date,next_action,status,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,1,?,?,?)').bind(id,f.company,orderId,ownerId,'2026-09-22','Call customer to clarify installation requirements before quoting.',status,f.owner.userId,now,now),
  db.prepare("INSERT INTO customer_followup_events(id,followup_id,version,action,actor_id,owner_id,due_date,reason,created_at) VALUES(?,?,1,'create',?,?,?,?,?)").bind(`followup-event-${id}`,id,f.owner.userId,ownerId,'2026-09-22','Initial customer contact',now),
  db.prepare("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,'customer_followup',?,1,?,?)").bind(`followup-notice-${id}`,f.company,ownerId,id,status==='open'?'Customer follow-up assigned: review next action and due date':'Customer follow-up outcome recorded',now),
 ]);
 return id;
}

it('exposes the source-linked contact through Work detail workspace and the owner notification',async()=>{
 const id=await seedFollowup();
 expect((await customerFollowupWork(db,f.head)).find(x=>x.id===id)).toMatchObject({canAct:true,queue:'todo'});
 const own=await detail(f.owner,id);
 expect(own.history).toHaveLength(1);
 expect(own.canComplete).toBe(false);
 expect((await detail(f.head,id)).canComplete).toBe(true);
 expect(own.row).toMatchObject({id,status:'open',owner_id:f.head.userId});
 const {listStaffNotifications}=await import("@erpx/collaboration-server/public/staff-notifications");
 expect((await listStaffNotifications(db,f.head)).some(x=>x.record_id===id)).toBe(true);
 const ws=await workspace(f.owner,orderId);
 expect(ws.items.map(row=>String(row.id))).toContain(id);
});

it('hides details, counts, recipients and notifications outside source scope',async()=>{
 const id=await seedFollowup();
 // Native delta: an out-of-company actor has no current assignment in that
 // company, so the owner authority re-check denies 403 before the row
 // lookup (the retired TS read returned 404 detail / empty workspace).
 const denied={...f.owner,companyId:'other'};
 await expect(detail(denied,id)).rejects.toMatchObject({status:403});
 await expect(workspace(denied)).rejects.toMatchObject({status:403});
 expect(await customerFollowupWork(db,denied)).toEqual([]);
 for(const a of [{...f.owner,branchId:'other'},{...f.owner,departmentId:'other'}]){
  await expect(detail(a,id)).rejects.toMatchObject({status:404});
  expect((await workspace(a)).items).toEqual([]);
  expect(await customerFollowupWork(db,a)).toEqual([]);
 }
 // Native delta: header role is not transported on reads, so the retired
 // role-only employee probe is invisible to the owner; denial is proven
 // with an actor whose DB assignments are all revoked (no current
 // commerce.read assignment).
 await db.prepare('UPDATE assignments SET revoked_at=? WHERE user_id=?').bind(Date.now(),f.claimant.userId).run();
 await expect(detail(f.claimant,id)).rejects.toMatchObject({status:403});
 expect((await workspace(f.owner)).items).toHaveLength(1);
});

it('keeps revoked-owner work waiting and records immutable history',async()=>{
 const id=await seedFollowup();
 await db.prepare('UPDATE assignments SET revoked_at=? WHERE id=?').bind(Date.now(),f.head.assignmentId).run();
 expect((await customerFollowupWork(db,f.owner)).find(x=>x.id===id)).toMatchObject({canAct:false,queue:'waiting'});
 await expect(db.prepare('DELETE FROM customer_followup_events WHERE followup_id=?').bind(id).run()).rejects.toThrow('CUSTOMER_FOLLOWUP_HISTORY_IMMUTABLE');
});

async function purchasedFollowups(state:'active'|'draining'='active',endsAt:number|null=null){
 const {packageGrantStore,readCompanyPackageGrants}=await import('@erpx/commercial-server/public/package-grants'),prior=(await readCompanyPackageGrants(db,f.company)).find(row=>row.packageId==='sales');return packageGrantStore(db,{authorize:async()=>({userId:'isolated-followup-provider'}),obligations:async()=>{throw Error('FOLLOWUP_FIXTURE_CANNOT_INACTIVATE');}}).apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId:f.company,packageId:'sales',packageVersion:1,state,startsAt:0,endsAt,version:(prior?.version??0)+1,reason:'Isolated original quote Sales follow-up purchase',evidence:'test:followup-purchase'}});
}
it('applies the retained purchase history to Work reads',async()=>{
 const id=await seedFollowup();
 // Native delta: the workspace purchase-object and canCreate assertions
 // are retired from this suite. The native workspace backend derives its
 // package mode once at owner startup, so a per-test env stub cannot drive
 // it live; history filtering is covered by
 // rust-sales-followup-workspace-postgres and the backend aggregate and
 // gating unit tests. The followup-work composition still reads the same
 // grants in-process, so its retained-history gate stays asserted here.
 vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');
 expect(await customerFollowupWork(db,f.owner)).toEqual([]);
 await purchasedFollowups();
 expect((await customerFollowupWork(db,f.owner)).map(x=>x.id)).toContain(id);
 await purchasedFollowups('draining');
 expect((await customerFollowupWork(db,f.owner)).map(x=>x.id)).toContain(id);
});
