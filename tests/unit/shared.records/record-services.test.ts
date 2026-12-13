import {existsSync,readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {describe,expect,test,vi} from 'vitest';
import {createSourceRecordApplication} from "@erpx/records-server/application/source-record-policy";
import {createBusinessEvidenceApplication} from "@erpx/records-server/application/business-evidence";
import {createRequestPreviewApplication} from "@erpx/records-server/application/request-preview";
import {createRequestPageApplication} from "@erpx/records-server/application/request-page";
import {createSelfServiceApplication} from "@erpx/records-server/application/self-service";
import {createRecordDomainDetailsApplication} from "@erpx/records-server/application/record-domain-details";
import {createEmployeeRequestsApplication,type EmployeeRequestsRepository} from "@erpx/records-server/application/employee-requests";
type SourceRecordPorts<Effect>=Parameters<typeof createSourceRecordApplication<Effect>>[0];
type BusinessEvidencePorts<Effect>=Parameters<typeof createBusinessEvidenceApplication<Effect>>[0];
type RequestPreviewPorts<Effect>=Parameters<typeof createRequestPreviewApplication<Effect>>[0];
type RequestPagePorts<Effect>=Parameters<typeof createRequestPageApplication<Effect>>[0];
type SelfServicePorts<Effect>=Parameters<typeof createSelfServiceApplication<Effect>>[0];
type RecordDomainDetailsPorts<Effect>=Parameters<typeof createRecordDomainDetailsApplication<Effect>>[0];
type EmployeeRequestsPorts<Effect>=Parameters<typeof createEmployeeRequestsApplication<Effect>>[0];
import type {EmployeeRequest} from "@erpx/records-server/domain/employee-requests";
import type {SourceRow} from "@erpx/records-server/domain/source-record-policy";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {ApprovalRoute,StaffPerson} from "@erpx/operations-server/public/staff-policy-contract";
import type {AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
const actor:WorkContext={userId:'owner',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['operations','assets','support','maintenance','field_service'],assignments:[],workspaces:[],authority:{sessionId:'session',revision:1,assignmentVersion:1}};
function strict<Ports extends object>(facts:Partial<Ports>):Ports{return new Proxy(facts,{get(target,name){if(name in target)return target[name as keyof Ports];return ()=>{throw Error('Unexpected port: '+String(name));};}}) as Ports;}
describe('Generic record read decisions remain independent of persistence',()=>{
 test('retired application surface is absent (native-owned read)',()=>{
  const root=resolve(__dirname,'../../..');
  expect(existsSync(resolve(root,'modules/records/server/src/application/records.ts'))).toBe(false);
  expect(existsSync(resolve(root,'modules/records/server/src/adapters/native-records-operation.ts'))).toBe(false);
  expect(existsSync(resolve(root,'modules/records/server/src/adapters/records.ts'))).toBe(false);
  expect(readFileSync(resolve(root,'modules/records/server/package.json'),'utf8')).not.toContain('"./application/records"');
  expect(readFileSync(resolve(root,'modules/records/server/src/public/records.ts'),'utf8')).toContain('export declare const recordsPage');
  expect(readFileSync(resolve(root,'modules/records/server/src/adapters/native-records-detail/client.ts'),'utf8')).toContain('export async function getRecordTitle(');
 });
});
const source:SourceRow={id:'source',company_id:'company',branch_id:null,department_id:null,title:'Source',status:'active',version:2};
function sources(overrides:Partial<SourceRecordPorts<string>>={}){return createSourceRecordApplication(strict<SourceRecordPorts<string>>({clock:{now:()=>42},prepare:async()=>{},authorize:()=>{},source:async()=>source,...overrides}));}
describe('Source handoffs preserve current owner authority',()=>{
 test('missing owning module is rejected before reading its source',async()=>{await expect(sources().readSourceRecord({...actor,modules:[]},{kind:'asset',id:'source'})).rejects.toMatchObject({code:'MODULE_FORBIDDEN'});});
 test('POS sources cannot escape department restrictions',async()=>{await expect(sources().readSourceRecord({...actor,departmentId:'department'},{kind:'pos_sale',id:'source'})).rejects.toMatchObject({code:'SOURCE_RECORD_NOT_FOUND'});});
 test('missing sources and changed versions preserve distinct errors',async()=>{await expect(sources({source:async()=>null}).readSourceRecord(actor,{kind:'asset',id:'source'})).rejects.toMatchObject({status:404});await expect(sources().readSourceRecord(actor,{kind:'asset',id:'source',version:1})).rejects.toMatchObject({code:'SOURCE_RECORD_CHANGED'});});
 test('visibility hides only forbidden or missing records, preserving stale and infrastructure failures',async()=>{for(const status of [403,404])expect(await sources({source:async()=>{throw new BusinessRuleError(status,'DENIED','Denied');}}).visibleSourceRecord(actor,{kind:'asset',id:'source'})).toBeNull();await expect(sources().visibleSourceRecord(actor,{kind:'asset',id:'source',version:1})).rejects.toMatchObject({status:409});await expect(sources({source:async()=>{throw Error('offline');}}).visibleSourceRecord(actor,{kind:'asset',id:'source'})).rejects.toThrow('offline');});
 test('a source is reread at its expected version before staging ownership guards',async()=>{const guard=vi.fn(()=> ['owner-version']);const app=sources({sourceGuards:guard}),resolved=await app.readSourceRecord(actor,{kind:'asset',id:'source'});expect(await app.sourceRecordGuards(actor,'key',resolved)).toEqual(['owner-version']);expect(guard).toHaveBeenCalledWith(actor,'key',resolved,'source-record');});
 test('task access is checked using the injected clock before any task is loaded',async()=>{const grant=vi.fn(async()=>false);await expect(sources({taskGrant:grant}).readSourceRecord(actor,{kind:'staff_task',id:'task'})).rejects.toMatchObject({status:404});expect(grant).toHaveBeenCalledWith(actor,42);});
});
const policy:AttachmentPolicy={targetType:'request',purposeKey:'evidence',version:1,componentKinds:['action'],mediaTypes:['image/png'],maxFiles:5,maxBytes:1000,requiredCount:0,classification:'internal',retentionPolicyKey:null,publication:false,portalUpload:false};
const evidence={attachmentSetIds:['set','set'],targetTypes:['request'],targetId:'request',expectedTargetVersion:1,commandId:'key',bindingType:'action',bindingId:'event',contexts:[{purposeKey:'evidence',componentKind:'action' as const,componentRef:'event'},{purposeKey:'unrelated',componentKind:'action' as const,componentRef:'event'}]};
function businessEvidence(rows:{target_type:string}[],overrides:Partial<BusinessEvidencePorts<string>>={}){return createBusinessEvidenceApplication(strict<BusinessEvidencePorts<string>>({repository:{readPrepareBusinessEvidenceRows:async()=>({results:rows})},policies:[policy],...overrides}));}
describe('File bindings keep exact owner and action contexts',()=>{
 test('an empty binding does not read files or call a provider',async()=>{expect(await businessEvidence([]).prepareBusinessEvidence(actor,{...evidence,attachmentSetIds:[]})).toBeNull();});
 test('missing, mixed and foreign attachment owners are rejected',async()=>{for(const rows of [[],[{target_type:'foreign'}],[{target_type:'request'},{target_type:'foreign'}]])await expect(businessEvidence(rows).prepareBusinessEvidence(actor,evidence)).rejects.toMatchObject({code:'ATTACHMENT_BINDING_CONTEXT'});});
 test('aliases are deduplicated and only registered exact contexts reach Files',async()=>{const prepare=vi.fn(async()=>({manifest:[],guards:[],steps:[]}));await businessEvidence([{target_type:'request'}],{prepareAttachmentBinding:prepare}).prepareBusinessEvidence(actor,evidence);expect(prepare).toHaveBeenCalledWith(actor,expect.objectContaining({attachmentSetIds:['set'],bindingContract:{targetType:'request',bindingType:'action',contexts:[evidence.contexts[0]]}}));});
 test('a file set with no eligible action context cannot be consumed',async()=>{await expect(businessEvidence([{target_type:'request'}]).prepareBusinessEvidence(actor,{...evidence,contexts:[evidence.contexts[1]]})).rejects.toMatchObject({code:'ATTACHMENT_BINDING_CONTEXT'});});
});
const route:ApprovalRoute={steps:[{userId:'reviewer',authority:'named',stage:'department_review'},{userId:'missing',authority:'named'}],blockedReason:'Repair route',scope:{company_id:'company',branch_id:null,department_id:null}};
test('route labels use supplied person facts and preserve unavailable reviewers as explicit placeholders',async()=>{const app=createRequestPreviewApplication(strict<RequestPreviewPorts<string>>({repository:{readNamedRoutePeople:async()=>({results:[{user_id:'reviewer',legal_name:'Reviewer'}]})}}));expect(await app.namedRoute(actor,route)).toMatchObject({steps:[{label:'department review',person:'Reviewer'},{label:'named',person:'Eligible reviewer'}],blockers:['Repair route'],setupPath:'/profiles/owner'});});
const person:StaffPerson={person_id:'person',user_id:'owner',legal_name:'Owner',engagement_id:'engagement',engagement_version:1,company_id:'company',branch_id:'employee-branch',department_id:'employee-department',worker_type:'employee',start_date:'2020-01-01',end_date:null,manager_person_id:null,level_id:null,level_name:null,level_rank:null};
test('request options adopt employee location only when it belongs to the selected workspace',async()=>{const facts={repository:{readRequestPageOptionsNodesResultcompanySettings:async()=>({results:[]}),readRequestPageOptionsNodesResultcompanySettings2:async()=>({currency:'THB'})},activeStaff:async()=>person};for(const allowed of [true,false]){const app=createRequestPageApplication(strict<RequestPagePorts<string>>({...facts,inServiceWorkspace:()=>allowed}));expect(await app.requestPageOptions(actor)).toMatchObject({branchId:allowed?'employee-branch':null,departmentId:allowed?'employee-department':null,currency:'THB'});}});
test('self-service retains unavailable sections and never reports a false zero for unavailable Work',async()=>{const app=createSelfServiceApplication(strict<SelfServicePorts<string>>({clock:{now:()=>42},prepare:async()=>{},activeStaff:async()=>{throw new BusinessRuleError(409,'STAFF_LINK_REQUIRED','Missing');},leaveSummary:async()=>{throw Error('leave offline');},overtimeSetup:async()=>{throw new BusinessRuleError(409,'STAFF_LINK_REQUIRED','Missing');},workSnapshot:async()=>({items:[],unavailableSources:['Tasks']})}));const seed=await app.selfServiceSeed(actor);expect(seed.workCount).toBeNull();expect(seed.data).toMatchObject({asOf:42,staffSetupRequired:true,unavailableSources:['Leave','Tasks'],nextShift:null,leave:null});});
test('employee request version guard binds retained owner row facts without a writer command',async()=>{
 const guard=vi.fn((_key:string,_kind:'request-version',_id:string,_company:string,_version:number,_state:string,_evidence:number)=>'owner-version');
 const repository=strict<EmployeeRequestsRepository<string>>({guard1:guard});
 const app=createEmployeeRequestsApplication(strict<EmployeeRequestsPorts<string>>({clock:{now:()=>42},identifiers:{next:()=> 'event'},repository}));
 const row={id:'request',company_id:'company',version:3,state:'draft',evidence_version:2} as EmployeeRequest;
 expect(app.requestVersionGuard('key',row)).toEqual('owner-version');
 expect(guard).toHaveBeenCalledWith('key','request-version','request','company',3,'draft',2);
});
test('domain drawers refuse an absent record rather than showing another owner record',async()=>{const app=createRecordDomainDetailsApplication(strict<RecordDomainDetailsPorts<string>>({learningWorkspace:async()=>({courses:[],assignments:[],people:[],canWrite:false,canReview:false,actorId:actor.userId})}));await expect(app.recordDomainData(actor,'learning_course','missing')).rejects.toMatchObject({code:'RECORD_NOT_FOUND'});});

test('Field source cutover keeps provided-unit reads and guards native-only and fails closed without native configuration',async()=>{
 const prepare=vi.fn(()=>{throw Error('Legacy Field SQL must not execute');});
 const database={prepare} as unknown as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
 const previousFieldConfig=process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG;
 delete process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG;
 vi.doMock('@erpx/identity-access-server/public/iam-permissions',()=>({requirePermission:()=>{}}));
 vi.doMock('../../../platform/runtime/server/src/public/runtime',()=>({holdingResources:async()=>({write:database})}));
 try{
  const policy=await import('../../../modules/records/server/src/adapters/source-record-policy');
  const source={kind:'field_service_order',id:'source',version:3,title:'Service visit',href:'/field-service/source',label:'Service visit',companyId:'company',branchId:null,departmentId:null,status:'scheduled'} as const;
  await expect(policy.readSourceRecord(actor,{kind:'field_service_order',id:'source',version:3})).rejects.toMatchObject({status:503,code:'FIELD_RECORD_SOURCE_NATIVE_UNAVAILABLE'});expect(prepare).not.toHaveBeenCalled();
  await expect(policy.readSourceRecord(actor,{kind:'field_service_order',id:'source'},database)).rejects.toMatchObject({status:503,code:'FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'});expect(prepare).not.toHaveBeenCalled();
  await expect(policy.visibleSourceRecord(actor,{kind:'field_service_order',id:'source'})).rejects.toMatchObject({status:503,code:'FIELD_RECORD_SOURCE_NATIVE_UNAVAILABLE'});expect(prepare).not.toHaveBeenCalled();
  await expect(policy.sourceRecordGuards(database,actor,'key',source)).rejects.toMatchObject({status:503,code:'FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'});expect(prepare).not.toHaveBeenCalled();
 }finally{if(previousFieldConfig!==undefined)process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG=previousFieldConfig;vi.doUnmock('@erpx/identity-access-server/public/iam-permissions');vi.doUnmock('../../../platform/runtime/server/src/public/runtime');vi.resetModules();}
});

test('Records detail read fails closed through the native detail bridge without configuration',async()=>{
 const prepare=vi.fn(()=>{throw Error('Legacy Field SQL must not execute');});
 const database={prepare} as unknown as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
 const previousFieldConfig=process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG;
 const previousRecordsConfig=process.env.ERPX_NATIVE_RECORDS_CONFIG;
 delete process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG;
 delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
 vi.doMock('@erpx/identity-access-server/public/iam-permissions',()=>({requirePermission:()=>{}}));
 vi.doMock('../../../platform/runtime/server/src/public/runtime',()=>({holdingResources:async()=>({write:database})}));
 try{
  const records=await import('../../../modules/records/server/src/adapters/native-records-detail/client');
  await expect(records.getRecordTitle(actor,'field_service','source',null)).rejects.toMatchObject({status:503,code:'NATIVE_RECORDS_DETAIL_UNAVAILABLE'});expect(prepare).not.toHaveBeenCalled();
  await expect(records.getRecordTitle(actor,'field_service','source',database as unknown as string)).rejects.toMatchObject({status:503,code:'NATIVE_RECORDS_DETAIL_UNAVAILABLE'});expect(prepare).not.toHaveBeenCalled();
 }finally{if(previousFieldConfig!==undefined)process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG=previousFieldConfig;if(previousRecordsConfig!==undefined)process.env.ERPX_NATIVE_RECORDS_CONFIG=previousRecordsConfig;else delete process.env.ERPX_NATIVE_RECORDS_CONFIG;vi.doUnmock('@erpx/identity-access-server/public/iam-permissions');vi.doUnmock('../../../platform/runtime/server/src/public/runtime');vi.resetModules();}
});

test('workspace-record detail is native-only and fails closed without configuration',async()=>{
 const previous=process.env.ERPX_NATIVE_RECORDS_CONFIG;
 const reader={...actor,iam:{permissions:['records.read'],grantablePermissions:[],principalId:'principal',personId:null,roleRevision:1,identityVersion:1,freshUntil:null}} as WorkContext;
 const {recordSupplementData}=await import('@erpx/records-server/public/record-details');
 delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
 try{
  await expect(recordSupplementData(reader,{kind:'workspace_record',id:'record'},{module:'operations'})).rejects.toMatchObject({status:503,code:'NATIVE_RECORD_DETAILS_UNAVAILABLE'});
  await expect(recordSupplementData(reader,{kind:'workspace_record',id:'record'},{})).rejects.toMatchObject({status:422,code:'RECORD_TARGET_REQUIRED'});
 }finally{
  if(previous!==undefined)process.env.ERPX_NATIVE_RECORDS_CONFIG=previous;
  else delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
 }
});
