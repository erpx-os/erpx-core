import {beforeAll,beforeEach,afterEach,it,expect,vi} from 'vitest';
import {applyMigrations,env} from "../../support/runtime-env";
import {expenseDb as db,expenseFixture,key} from "../../support/helpers/expense-fixture";
import {saveMaster,saveOrder,orderSchema} from '@erpx/commerce-server/public/commerce';
import {getSupportTicket} from '@erpx/support-server/public/support';
import {seedSupportTicket} from '../../support/helpers/support-ticket-seed';
import {seedSupportClock,seedSupportPolicy} from '../../support/helpers/support-sla-seed';
import {addBusinessTime} from '@erpx/platform-shared-ui/lib/business-time';
import {getSupportPolicy,supportPolicyWork} from "@erpx/support-server/public/support-sla";
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
let f:Awaited<ReturnType<typeof expenseFixture>>,order:string;
const policy={calendar:{timezone:'Asia/Bangkok',weekdays:[1,2,3,4,5],opensAtMinute:540,closesAtMinute:1020,holidays:[]},targetMinutes:60,pauseWhileWaiting:true};
const fixtureClock=(snapshot:typeof policy,now:number)=>{const remainingMs=snapshot.targetMinutes*60000;return {snapshot,remainingMs,startedAt:now,dueAt:addBusinessTime(snapshot.calendar,now,remainingMs),state:'running' as const,breachedAt:null};};
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
afterEach(()=>{vi.restoreAllMocks();});
beforeEach(async()=>{f=await expenseFixture();for(const [a,role] of [[f.head,'support_agent'],[f.manager,'support_manager']] as const){a.role=role;a.branchId=null;a.departmentId=null;a.assignmentId=await f.grant(a,role);}const customer=await saveMaster(f.owner,'parties',null,{kind:'customer',code:key(),name:'SLA customer'},key()),w=await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:key(),name:'SLA warehouse'},key()),p=await saveMaster(f.owner,'products',null,{sku:key(),name:'SLA item',price:'10'},key());order=String((await saveOrder(f.owner,null,orderSchema.parse({kind:'quote',partyId:customer.id,warehouseId:w.id,orderDate:'2026-09-20',dueDate:'2026-09-23',lines:[{productId:p.id,quantity:'1',price:'10',taxBps:0}]}),key())).id);});
async function ticket(){return String((await seedSupportTicket(db,f.owner,{orderId: order,title:'SLA support case',issue:'Customer installation question',ownerId:f.head.userId,dueDate:'2026-09-24'})).id);}
it('reads an approved target and its attached clock with scope isolation',async()=>{
 const p=await seedSupportPolicy(db,f.owner,{name:'Reviewed target',policy}),id=await ticket(),clock=fixtureClock(policy,Date.parse('2026-09-21T02:00:00Z'));
 await seedSupportClock(db,id,{policyId:p.id,policyVersion:2,clock,actorId:f.owner.userId,reason:'Attach reviewed target'});
 await expect(getSupportPolicy({...f.owner,companyId:'other'},String(p.id))).rejects.toMatchObject({status:404});
 expect(await getSupportTicket(f.head,id)).toMatchObject({sla_policy_version:2,version:2});
 expect((await supportPolicyWork(f.manager)).find(row=>row.id===p.id)?.queue).toBe('completed');
});
it('retains durable breach escalation across retries, checks live routing and records a manager without changing the ticket',async()=>{
 const {supportAlertWork}=await import("@erpx/support-server/public/support-sla-alerts"); const {supportAlerts}=await import("../../support/support-sla-alerts-oracle");
 const p=await seedSupportPolicy(db,f.owner,{name:'Escalation target',policy}),id=await ticket(),clock=fixtureClock(policy,Date.parse('2026-09-21T02:00:00Z'));
 await seedSupportClock(db,id,{policyId:p.id,policyVersion:2,clock,actorId:f.owner.userId,reason:'Start observed target'});
 await db.prepare("INSERT INTO support_sla_alerts(id,ticket_id,source_version,breached_at,detected_at) SELECT ?,id,version,?,? FROM support_tickets WHERE id=?").bind(`support-breach-${id}`,Date.parse('2026-09-21T03:00:00Z'),Date.parse('2026-09-21T03:01:00Z'),id).run();
 const alert=(await supportAlerts(f.manager))[0];expect(alert).toMatchObject({ticket_id:id,source_version:2,breached_at:Date.parse('2026-09-21T03:00:00Z'),version:1});
 expect((await supportAlertWork(f.manager))[0]).toMatchObject({canAct:true,queue:'todo'});
 expect(await supportAlerts({...f.manager,branchId:'other'})).toEqual([]);
 await db.prepare("UPDATE hr_people SET status='inactive' WHERE user_id=? AND company_id=?").bind(f.manager.userId,f.company).run();
 expect((await supportAlertWork(f.manager))[0].canAct).toBe(false);
 await db.prepare("UPDATE hr_people SET status='active' WHERE user_id=? AND company_id=?").bind(f.manager.userId,f.company).run();
 const before=await getSupportTicket(f.owner,id);
 await db.prepare("UPDATE support_sla_alerts SET acknowledged_by=?,acknowledged_at=?,reason=?,version=version+1 WHERE id=? AND acknowledged_by IS NULL").bind(f.manager.userId,Date.now(),'I will contact the customer and coordinate the recovery with the case owner',alert.id).run();
 expect(await getSupportTicket(f.owner,id)).toEqual(before);
 expect(await supportAlerts(f.manager)).toHaveLength(1);
 expect((await supportAlertWork(f.manager))[0]).toMatchObject({queue:'completed',canAct:false});
 await expect(db.prepare('DELETE FROM support_sla_alerts WHERE id=?').bind(alert.id).run()).rejects.toThrow('SUPPORT_ALERT_IMMUTABLE');
 await expect(db.prepare("UPDATE support_sla_alerts SET reason='rewrite evidence' WHERE id=?").bind(alert.id).run()).rejects.toThrow('SUPPORT_ALERT_IMMUTABLE');
});
it('removes a withdrawn reviewer from policy actions and never approves through stale HR eligibility',async()=>{
 const p=await seedSupportPolicy(db,f.owner,{name:'Routing eligibility',policy,status:'draft',createdBy:f.owner.userId});
 await db.prepare("UPDATE hr_people SET status='inactive' WHERE user_id=? AND company_id=?").bind(f.manager.userId,f.company).run();
 expect((await supportPolicyWork(f.manager)).find(x=>x.id===p.id)?.canAct).toBe(false);
 expect(await getSupportPolicy(f.owner,String(p.id))).toMatchObject({status:'draft',version:1});
});
