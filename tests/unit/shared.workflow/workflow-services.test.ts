import {describe,expect,test,vi} from 'vitest';
import {createWorkflowCommandGuards,type WorkflowAssertionPort} from '@erpx/identity-access-server/public/workflow-command-authority';
import type {SqlDatabase,SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import {createCommandApplication,type CommandRepository} from "@erpx/workflow-server/application/commands";
import {createCommandPolicyApplication} from "@erpx/workflow-server/application/command-policies";
import {createJobProjectorApplication} from "@erpx/workflow-server/application/job-projector";
import {createFlowAccessApplication} from "@erpx/workflow-server/application/flow-access";
import {createFlowWorkApplication,reconcileFieldServiceWork} from "@erpx/workflow-server/application/flow-work";
import {createFlowRoutingApplication,type FlowRoutingRepository} from "@erpx/workflow-server/application/flow-routing";
import {createRoutingAttentionApplication} from "@erpx/workflow-server/application/routing-attention";
type CommandPorts<Effect> = Parameters<typeof createCommandApplication<Effect>>[0];
type CommandPolicyPorts<Effect> = Parameters<typeof createCommandPolicyApplication<Effect>>[0];
type JobProjectorPorts = Parameters<typeof createJobProjectorApplication>[0];
type FlowWorkPorts = Parameters<typeof createFlowWorkApplication>[0];
type FlowRoutingPorts<Effect> = Parameters<typeof createFlowRoutingApplication<Effect>>[0];
type RoutingAttentionPorts<Effect> = Parameters<typeof createRoutingAttentionApplication<Effect>>[0];
type ApprovalAdministrationPorts = Parameters<typeof createApprovalAdministrationApplication>[0];
import {flowCommandTarget,flowRoleAllowed} from "@erpx/workflow-server/domain/flow-routing";
import {eventWork,type EventMessage} from "@erpx/workflow-server/domain/job-projector";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createApprovalAdministrationApplication,type ApprovalAdministrationRecord} from "@erpx/workflow-server/application/approval-administration";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {FlowView,FlowStep} from "@erpx/platform-shared-ui/lib/flow";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
const actor:WorkContext={userId:'owner',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['operations'],assignments:[],workspaces:[]};
type GuardDescriptor={kind:string;values:readonly unknown[]};
describe('Workflow authority assertion composition',()=>{
 const db={prepare:()=>({bind:()=>({}) as SqlStatement})} as unknown as SqlDatabase;
 const port=()=>({}) as SqlStatement;
 test('requires an explicit assertion port and keeps independently composed guard descriptors isolated',()=>{
  expect(()=>createWorkflowCommandGuards(undefined as unknown as WorkflowAssertionPort)).toThrow('WORKFLOW_ASSERTION_PORT_REQUIRED');
  const a=vi.fn<WorkflowAssertionPort>(port),b=vi.fn<WorkflowAssertionPort>(port),first=createWorkflowCommandGuards(a),second=createWorkflowCommandGuards(b);
  const firstGuard=first.workflowAssignmentGuard(db,actor,'first') as unknown as GuardDescriptor;
  const secondGuard=second.workflowAssignmentGuard(db,{...actor,userId:'other'},'second') as unknown as GuardDescriptor;
  expect(a).not.toHaveBeenCalled();expect(b).not.toHaveBeenCalled();
  expect(firstGuard).not.toBe(secondGuard);
  expect(firstGuard.kind).toBe('pc_workflow_assignment_guard');expect(secondGuard.kind).toBe('pc_workflow_assignment_guard');
  expect(firstGuard.values).toEqual(['assignment','owner','holding_owner','company',null,null]);
  expect(secondGuard.values).toEqual(['assignment','other','holding_owner','company',null,null]);
 });
 test('emits fresh captured session/revision/version guard descriptors without retaining actor state',()=>{
  const assertion=vi.fn<WorkflowAssertionPort>(port),guards=createWorkflowCommandGuards(assertion);
  expect(guards.workflowWorkContextGuards(db,actor,'legacy')).toEqual([]);expect(assertion).not.toHaveBeenCalled();
  const current={...actor,authority:{sessionId:'session',revision:4,assignmentVersion:7}};
  const emitted=guards.workflowWorkContextGuards(db,current,'one');
  expect(emitted).toHaveLength(4);
  expect(typeof (emitted[0] as unknown as {planStatement:unknown}).planStatement).toBe('function');
  expect(typeof (emitted[2] as unknown as {planStatement:unknown}).planStatement).toBe('function');
  const contextGuard=emitted[1] as unknown as GuardDescriptor;
  const versionGuard=emitted[3] as unknown as GuardDescriptor;
  expect(contextGuard.kind).toBe('pc_workflow_context_guard');
  expect(contextGuard.values).toEqual(['session','company','owner','assignment',4,7]);
  expect(versionGuard.kind).toBe('pc_workflow_assignment_version_guard');
  expect(versionGuard.values).toEqual(['assignment',7,'owner','holding_owner','company',null,null]);
  const refreshed=guards.workflowWorkContextGuards(db,{...current,authority:{...current.authority,revision:5,assignmentVersion:8}},'two')[1] as unknown as GuardDescriptor;
  expect(refreshed).not.toBe(contextGuard);
  expect(refreshed.values).toEqual(['session','company','owner','assignment',5,8]);
  expect(contextGuard.values).toEqual(['session','company','owner','assignment',4,7]);
 });
});
function administration(overrides:Partial<ApprovalAdministrationPorts>={}) {
 const order:string[]=[];
 const queue=vi.fn<ApprovalAdministrationPorts['queue']>(async()=>[]);
 const record=vi.fn<ApprovalAdministrationPorts['record']>(async(_actor,kind,id)=>{order.push(`record:${kind}:${id}`);return {version:'7'};});
 const approval=vi.fn<ApprovalAdministrationPorts['approval']>(async(_actor,kind,id)=>{order.push(`approval:${kind}:${id}`);return {instance:null,steps:[],history:[],currentApprover:null,blockedReason:null,canDecide:false,canOverride:false};});
 const ports:ApprovalAdministrationPorts={settings:async()=>({levels:[],people:[],departments:[],canManage:true}),queue,record,approval,inaccessible:error=>error instanceof BusinessRuleError&&[403,404].includes(error.status),...overrides};
 return {app:createApprovalAdministrationApplication(ports),queue,record,approval,order};
}
describe('Approval administration owner queries',()=>{
 test('administrative denial stops before reading the queue or business records',async()=>{const f=administration({settings:async()=>({levels:[],people:[],departments:[],canManage:false})});expect(await f.app.load(actor)).toBeNull();expect(f.queue).not.toHaveBeenCalled();expect(f.record).not.toHaveBeenCalled();});
 test('beta kind and invalid explicit record filters stop before the queue',async()=>{const f=administration();expect(await f.app.load({...actor,beta:true},'leave')).toBeNull();expect(await f.app.load(actor,'legal','record')).toBeNull();expect(await f.app.load(actor,undefined,'record')).toBeNull();expect(f.queue).not.toHaveBeenCalled();});
 test('an explicit record still reads the exact queue filter then resolves only that record',async()=>{const f=administration();f.queue.mockResolvedValue([{record_type:'task',record_id:'other'}]);expect((await f.app.load(actor,'expense','claim'))?.rows).toMatchObject([{record_type:'expense',record_id:'claim',version:7,destination:'expenses/claim'}]);expect(f.queue).toHaveBeenCalledWith('company','expense','claim');expect(f.order).toEqual(['record:expense:claim','approval:expense:claim']);});
 test('queue ordering and record-first access checks preserve each destination',async()=>{const rows:ApprovalAdministrationRecord[]=[{record_type:'leave',record_id:'leave'},{record_type:'task',record_id:'task'},{record_type:'expense',record_id:'claim'}];const f=administration();f.queue.mockResolvedValue(rows);const result=await f.app.load(actor);expect(f.queue).toHaveBeenCalledWith('company',null,null);expect(result?.rows.map(row=>row.destination)).toEqual(['tasks/people_payroll/leave','staff-tasks/task','expenses/claim']);expect(f.order).toEqual(['record:leave:leave','approval:leave:leave','record:task:task','approval:task:task','record:expense:claim','approval:expense:claim']);});
 test('beta queues exclude non-expense records before their access lookup',async()=>{const f=administration();f.queue.mockResolvedValue([{record_type:'leave',record_id:'hidden'},{record_type:'expense',record_id:'claim'}]);expect((await f.app.load({...actor,beta:true}))?.rows.map(row=>row.record_id)).toEqual(['claim']);expect(f.record).toHaveBeenCalledTimes(1);});
 test('inaccessible records never expose approvals and inaccessible approvals omit only their row',async()=>{const f=administration({record:async(_actor,_kind,id)=>{if(id==='denied')throw new BusinessRuleError(403,'DENIED','Denied');return {version:1};},approval:async(_actor,_kind,id)=>{if(id==='missing')throw new BusinessRuleError(404,'MISSING','Missing');return {instance:null,steps:[],history:[],currentApprover:null,blockedReason:null,canDecide:false,canOverride:false};}});f.queue.mockResolvedValue([{record_type:'expense',record_id:'denied'},{record_type:'expense',record_id:'missing'},{record_type:'expense',record_id:'visible'}]);expect((await f.app.load(actor))?.rows.map(row=>row.record_id)).toEqual(['visible']);});
 test('unexpected record and approval faults propagate instead of returning a partial queue',async()=>{const failure=Error('database unavailable');const f=administration({record:async()=>{throw failure;}});await expect(f.app.load(actor,'expense','claim')).rejects.toBe(failure);expect(f.approval).not.toHaveBeenCalled();const g=administration({approval:async()=>{throw failure;}});await expect(g.app.load(actor,'expense','claim')).rejects.toBe(failure);});
});
function strict<T extends object>(facts:Partial<T>):T{return new Proxy(facts,{get(target,name){if(name in target)return target[name as keyof T];return ()=>{throw Error('Unexpected port: '+String(name));};}}) as T;}
function command(overrides:Partial<CommandPorts<string>>={},facts:Partial<CommandRepository<string>>={}){
 const repository:CommandRepository<string>={receipt:async()=>null,clearAssertions:async()=> 'clear',...facts};
 const batch=vi.fn<CommandPorts<string>['batch']>(async()=>{});
 const ports:CommandPorts<string>={repository,identifiers:{next:()=> 'event-id'},digest:async value=>JSON.stringify(value),workContextGuards:()=>['context'],iamMutationGuards:()=>['iam'],batch,...overrides};
 return {app:createCommandApplication(ports),batch,ports};
}
describe('Workflow command replay authority',()=>{
 test('replay revalidates a revoked authority before returning persisted data',async()=>{const current={...actor,authority:{sessionId:'session',revision:1,assignmentVersion:1}};const f=command({digest:async()=> 'same',batch:async()=>{throw Object.assign(Error('access guard'),{code:'23514'});}},{receipt:async()=>({request_hash:'same',result_json:'{}'})});await expect(f.app.replayCommand(current,'command-key','task.start','record',{})).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});});
});
function policy(overrides:Partial<CommandPolicyPorts<string>>={}){return createCommandPolicyApplication(strict<CommandPolicyPorts<string>>({financeReview:async()=>['review'],flow:async()=>({before:['flow-before'],after:['flow-after']}),...overrides}));}
describe('Owner command handoff policy',()=>{
 test('finance evidence precedes flow and original owner effects',async()=>{expect(await policy().prepareOwnerCommandStatements(actor,'key','finance.journal.post',{},'journal',1,['owner'])).toEqual(['flow-before','review','owner','flow-after']);});
 test('invoice creation delegates its owner policy despite no generic target',async()=>{
  const invoiceTarget=vi.fn(async()=>({kind:'order' as const,id:'order',action:'invoice' as const})),flow=vi.fn(async()=>({before:['invoice-before'],after:['invoice-after']}));
  expect(await policy({invoiceTarget,flow}).prepareOwnerCommandStatements(actor,'key','commerce.invoice.create',{},'fulfillment',1,['owner'])).toEqual(['invoice-before','owner','invoice-after']);
  expect(invoiceTarget).toHaveBeenCalledWith(actor,'fulfillment');expect(flow).toHaveBeenCalledWith(actor,'key','order','order','invoice',{},1);
 });
 test('Expense payment delegates to its own payment policy',async()=>{
  const expensePaymentTarget=vi.fn(async()=>({kind:'expense' as const,id:'parent-expense',action:'payment' as const})),flow=vi.fn(async()=>({before:['payment-before'],after:['payment-after']}));
  expect(await policy({expensePaymentTarget,flow}).prepareOwnerCommandStatements(actor,'key','expense.payment.approve',{},'payment-draft',2,['owner'])).toEqual(['payment-before','owner','payment-after']);
  expect(expensePaymentTarget).toHaveBeenCalledWith(actor,'expense.payment.approve','payment-draft');expect(flow).toHaveBeenCalledWith(actor,'key','expense','parent-expense','payment',{},2);
 });
 test('a missing owner target preserves the owner effects without invoking a workflow',async()=>{
  const flow=vi.fn();expect(await policy({invoiceTarget:async()=>null,flow}).prepareOwnerCommandStatements(actor,'key','commerce.invoice.create',{},'missing',1,['owner'])).toEqual(['owner']);expect(flow).not.toHaveBeenCalled();
 });
 test('non-flow edits never acquire unrelated workflow contributions',async()=>{expect(await policy().prepareOwnerCommandStatements(actor,'key','record.mention',{},'record',2,['owner'])).toEqual(['owner']);});
 test('transition inputs choose the actual owner transition action',()=>{expect(flowCommandTarget('task.transition','task',{action:'complete'})).toEqual({kind:'staff_task',id:'task',action:'complete'});expect(flowCommandTarget('leave.self.submit','leave',{})).toBeNull();expect(flowCommandTarget('expense.payment.export','expense',{})).toBeNull();});
});
const message=(eventType:string,payload:Partial<EventMessage['payload']>={}):EventMessage=>({holdingId:'holding',id:'event',eventType,aggregateId:'source',aggregateVersion:2,payload:{id:'source',version:2,companyId:'company',branchId:null,departmentId:null,...payload}});
function projector(overrides:Partial<JobProjectorPorts>={}){const project=vi.fn(async()=>{}),source=vi.fn(async()=>({state:'completed',version:8,company_id:'fresh-company',branch_id:'fresh-branch',department_id:null}));const ports:JobProjectorPorts={knownHolding:()=>true,clock:{now:()=>42},production:false,customerNotificationId:async()=>null,deliverCustomerNotification:async()=>{},legalAi:async()=>{},socialAgent:async()=>{},expenseAi:async()=>{},financeAi:async()=>{},requestAi:async()=>{},ownerSource:source,project,...overrides};return {app:createJobProjectorApplication(ports),project,source,ports};}
describe('Workflow projection dispatch and source freshness',()=>{
 test('unknown holding fails before provider and projection effects',async()=>{const f=projector({knownHolding:()=>false});await expect(f.app.project(message('task.start'))).rejects.toThrow('INVALID_HOLDING');expect(f.source).not.toHaveBeenCalled();expect(f.project).not.toHaveBeenCalled();});
 test('tasks always reread the latest owner state instead of trusting delayed events',async()=>{const f=projector();await f.app.project(message('task.start',{state:'ready'}));expect(f.source).toHaveBeenCalledWith('task','source');expect(f.project).toHaveBeenCalledWith(expect.anything(),expect.objectContaining({state:'completed',version:8,companyId:'fresh-company'}),8,{sourceType:'staff_task',title:'Staff task',queue:'completed'}, {receiptAt:42,workAt:42,checkpointAt:42,updatedAt:42});});
 test('People events with an explicit state retain their event snapshot',async()=>{const f=projector();await f.app.project(message('leave.submit',{state:'pending_approval'}));expect(f.source).not.toHaveBeenCalled();expect(f.project.mock.calls[0]).toBeDefined();expect(f.project).toHaveBeenCalledWith(expect.anything(),expect.objectContaining({version:2}),2,expect.objectContaining({queue:'todo'}),expect.anything());});
 test('missing owner source rejects projection instead of creating an empty queue record',async()=>{const f=projector({ownerSource:async()=>null});await expect(f.app.project(message('people.payroll.preview'))).rejects.toThrow('PROJECTION_SOURCE_UNAVAILABLE');expect(f.project).not.toHaveBeenCalled();});
 test('eligibility and policy events do not masquerade as employee requests',()=>{expect(eventWork(message('leave.policy.update')).isLeave).toBe(false);expect(eventWork(message('overtime.eligibility')).isOvertime).toBe(false);});
 test('production defers unenabled legal providers while projecting the durable event',async()=>{const legalAi=vi.fn(async()=>{}),f=projector({production:true,legalAi});await f.app.project(message('legal.ai.queue'));expect(legalAi).not.toHaveBeenCalled();expect(f.project).toHaveBeenCalled();});
 test('enabled Expense AI runs in production before committing projection',async()=>{const order:string[]=[],f=projector({production:true,expenseAi:async()=>{order.push('expense');},project:async()=>{order.push('projection');}});await f.app.project(message('expense.ai.prepare'));expect(order).toEqual(['expense','projection']);});
 test('customer notification retry retains its aggregate ID without fulfillment lookup',async()=>{const notification=vi.fn(async()=>{}),lookup=vi.fn(async()=>null),f=projector({customerNotificationId:lookup,deliverCustomerNotification:notification});await f.app.project(message('commerce.customer-notification.retry'));expect(lookup).not.toHaveBeenCalled();expect(notification).toHaveBeenCalledWith('source');});
});
const step:FlowStep={key:'review',action:'Review',role:'finance_approver',allowedRoles:['finance_approver'],teamName:'Finance',primary:{userId:'reviewer',name:'Reviewer',teamId:null,teamName:'Finance'},candidates:[],status:'current',blocker:null};
const view=(patch:Partial<FlowView>={}):FlowView=>({kind:'order',recordId:'record',recordVersion:2,version:1,defaultsRevision:0,state:'submitted',steps:[step],current:step,next:null,canAct:false,canManage:false,blocker:null,history:[],...patch});
const item:WorkItem={id:'record',type:'order',title:'Order',detail:'Review',href:'/order',status:'submitted',updatedAt:1,queue:'todo',relationships:['assigned','approval','requested']};
describe('Owner access and work projections',()=>{
 test('owner read denial propagates after preparing the selected holding',async()=>{const order:string[]=[],failure=new BusinessRuleError(403,'DENIED','Denied');const app=createFlowAccessApplication({prepare:async id=>{order.push(id);},ownerRead:async()=>{throw failure;}});await expect(app.requireFlowAccess(actor,'order','record')).rejects.toBe(failure);expect(order).toEqual(['holding']);});
 test('allowed roles and personal approval semantics remain separate',()=>{expect(flowRoleAllowed('treasury',step)).toBe(false);expect(flowRoleAllowed('finance_approver',step)).toBe(true);expect(flowRoleAllowed('employee',{...step,role:'personal_approver',allowedRoles:[]})).toBe(true);expect(flowRoleAllowed('holding_owner',null)).toBe(false);});
 test('reassignment removes stale assigned/approval relationships from waiting work',async()=>{const app=createFlowWorkApplication(strict<FlowWorkPorts>({prepare:async()=>{},resolveFlow:async()=>view()}));const [row]=await app.enrichFlowWork(actor,[item]);expect(row.queue).toBe('waiting');expect(row.relationships).toEqual(['requested']);expect(row.responsibleQueue).toBe('Finance / Reviewer');});
 test('module-owned handoffs do not invoke generic flow resolution',async()=>{const app=createFlowWorkApplication(strict<FlowWorkPorts>({prepare:async()=>{}}));expect(await app.enrichFlowWork(actor,[{...item,type:'supplier_bill'}])).toEqual([{...item,type:'supplier_bill'}]);});
 test('missing scoped documents stay a 404 even when the owner query returned null',async()=>{const app=createFlowRoutingApplication(strict<FlowRoutingPorts<string>>({repository:strict<FlowRoutingRepository<string>>({readFlowRecordRow:async()=>null}),policyRead:(_key,run)=>run()}));await expect(app.flowRecord('company','order','foreign')).rejects.toMatchObject({code:'FLOW_NOT_FOUND',status:404});});
 test('branch-scoped managers cannot inspect Company routing attention',async()=>{const app=createRoutingAttentionApplication(strict<RoutingAttentionPorts<string>>({prepare:async()=>{}}));await expect(app.routingAttention({...actor,branchId:'branch'},{kind:'order'})).rejects.toMatchObject({code:'ROUTING_MANAGER_REQUIRED'});});
 test('routing attention skips owner-denied documents but propagates unexpected faults',async()=>{const rows=[{id:'one',title:'One',version:1},{id:'two',title:'Two',version:2}],ports:Partial<RoutingAttentionPorts<string>>={prepare:async()=>{},companyAuthority:async()=>true,clock:{now:()=>42},repository:{readRoutingAttentionRows:async()=>({results:rows})},requireFlowAccess:async(_a,_k,id)=>{if(id==='one')throw new BusinessRuleError(403,'DENIED','Denied');},resolveFlow:async()=>view({canManage:true,blocker:'Choose primary'})};const app=createRoutingAttentionApplication(strict(ports));expect((await app.routingAttention(actor,{kind:'order'})).items.map(row=>row.id)).toEqual(['two']);const fail=Error('database unavailable');ports.requireFlowAccess=async()=>{throw fail;};await expect(createRoutingAttentionApplication(strict(ports)).routingAttention(actor,{kind:'order'})).rejects.toBe(fail);});
});

test('native Field Work reconciliation keeps other owners and restricts stale Field actions to actual source evidence',async()=>{
 const field={id:'a',type:'field_service' as const,title:'Visit',detail:'Site',href:'/field-service/a',status:'in_visit',updatedAt:1,queue:'todo' as const,canAct:true,relationships:['assigned' as const,'team' as const]};
 const other={...field,id:'other',type:'support_ticket' as const};
 const result=reconcileFieldServiceWork([field,{...field,id:'hidden'},other],{data:[{id:'a',canAct:false},{id:'hidden',canAct:true}],workflowSourceIds:['a']});
 expect(result).toHaveLength(2);expect(result[0]).toMatchObject({id:'a',queue:'waiting',canAct:false,actionKind:'work',relationships:['team']});expect(result[1]).toEqual(other);const denied=reconcileFieldServiceWork([field,{...field,id:'hidden'},other],{data:[{id:'a',canAct:true},{id:'hidden',canAct:true}],workflowSourceIds:[]});expect(denied.map(row=>row.id)).toEqual(['other']);expect(field.canAct).toBe(true);
});
