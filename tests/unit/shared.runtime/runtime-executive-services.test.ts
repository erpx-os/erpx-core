import {describe,expect,test,vi} from 'vitest';
import {createServer} from 'node:http';
import {createExecutiveAccessApplication,type ExecutiveAccessPorts} from "@erpx/platform-runtime-server/application/executive/access";
import {createAdministrationApplication,type AdministrationPorts} from "@erpx/platform-runtime-server/application/administration";
import {createBusinessReadinessApplication} from "@erpx/platform-runtime-server/application/business-readiness";
import {createExecutiveContextApplication,type ExecutiveContextPorts} from "@erpx/platform-runtime-server/application/executive/context";
import {executiveScope} from "@erpx/platform-runtime-server/domain/executive/access";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {MetricData} from "@erpx/platform-shared-ui/lib/executive/canvas";
import {defaultFilters as explicitDefaultFilters} from "@erpx/platform-runtime-server/public/rules/canvas-domain";
import {createExecutiveReportApplication,type ExecutiveReportPorts} from "@erpx/platform-runtime-server/application/executive/reports";
const actor:WorkContext={userId:'owner',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['operations'],assignments:[],workspaces:[]};
function strict<T extends object>(facts:Partial<T>):T{return new Proxy(facts,{get(target,name){if(name==='then')return undefined;if(name in target)return target[name as keyof T];return ()=>{throw Error('Unexpected port: '+String(name));};}}) as T;}
function access(facts:Partial<ExecutiveAccessPorts['repository']>={}){return createExecutiveAccessApplication({clock:{now:()=>42},repository:{authority:async()=>true,eligibleEngagement:async()=>false,sharedReport:async()=>false,...facts}});}
describe('Executive report date defaults use the injected clock',()=>{
 test('uses the explicit UTC year at its boundary regardless of the host year',()=>{expect(explicitDefaultFilters(new Date('2031-01-01T00:00:00Z'))).toEqual({from:'2031-01-01',to:'2031-12-31',currency:'THB'});expect(explicitDefaultFilters(new Date('2030-12-31T23:59:59Z')).to).toBe('2030-12-31');});
 test('creates the original report and revision filters from the supplied application clock',async()=>{
  const create=vi.fn(()=> 'native-create'),commitSpy=vi.fn(),now=Date.parse('2031-01-01T00:00:00Z');
  const commit:ExecutiveReportPorts<string>['commands']['commit']=async(...args)=>{commitSpy(...args);return args[6];};
  const app=createExecutiveReportApplication(strict<ExecutiveReportPorts<string>>({clock:{now:()=>now},requireAuthor:async()=>{},commands:strict<ExecutiveReportPorts<string>['commands']>({commit}),repository:strict<ExecutiveReportPorts<string>['repository']>({stageCreateReport:create})}));
  expect(await app.createReport(actor,'key','Annual report')).toEqual({id:'report-key'});
  expect(create).toHaveBeenCalledWith('report-key','company','owner',expect.any(String),JSON.stringify({from:'2031-01-01',to:'2031-12-31',currency:'THB'}),now);
  expect(commitSpy).toHaveBeenCalledWith(actor,'key','executive.report.create',{title:'Annual report'},'report-key',1,{id:'report-key'},['native-create']);
 });
});
describe('Runtime executive access uses current actor facts',()=>{
 test('access revocation fails with the exact public error and supplied instant',async()=>{const authority=vi.fn(async()=>false);await expect(access({authority}).currentAuthority(actor)).rejects.toMatchObject({code:'EXECUTIVE_ACCESS_CHANGED',status:403});expect(authority).toHaveBeenCalledWith(actor,42);});
 test('active Holding owners retain eligibility without a synthetic employee engagement',async()=>{const engagement=vi.fn(async()=>false);expect(await access({eligibleEngagement:engagement}).executiveEligible(actor)).toBe(true);expect(engagement).not.toHaveBeenCalled();});
 test('employee level alone cannot authorize report authoring',async()=>{expect(await access({eligibleEngagement:async()=>true}).canAuthor({...actor,role:'employee'})).toBe(false);});
 test('report authoring first checks fresh authority',async()=>{const app=access({authority:async()=>false});await expect(app.requireAuthor(actor)).rejects.toMatchObject({code:'EXECUTIVE_ACCESS_CHANGED'});});
 test('viewer report shares grant visibility without report authoring',async()=>{const sharedReport=vi.fn(async()=>true),reader={...actor,role:'employee'};expect(await access({sharedReport}).executiveVisible(reader)).toBe(true);expect(sharedReport).toHaveBeenCalledWith(reader,42);});
 test('cache scope changes when an assignment or IAM revision changes',()=>{expect(executiveScope({...actor,assignmentId:'new'})).not.toBe(executiveScope(actor));expect(executiveScope({...actor,iam:{permissions:[],grantablePermissions:[],principalId:"principal",personId:null,roleRevision:2,identityVersion:3,freshUntil:9999999999999}})).not.toBe(executiveScope(actor));});
});
function administration(overrides:Partial<AdministrationPorts>={}){return createAdministrationApplication({prepare:async()=>{},companyAuthority:async()=>false,canManagePeople:()=>false,...overrides});}
describe('Administration section policies stay scoped',()=>{
 test('Company ownership grants all original administrative sections',async()=>{expect((await administration({companyAuthority:async()=>true,canManagePeople:()=>true}).administrationAccess(actor)).sections).toEqual(['people','organization','approvals','usage','ai','feedback']);});
 test('an IT administrator gets AI first without ownership/usage escalation',async()=>{const app=administration({companyAuthority:async(_actor,roles)=>!!roles?.includes('it_admin')});expect((await app.administrationAccess(actor)).sections).toEqual(['ai','approvals','feedback']);});
 test('a branch work scope cannot acquire holding administrative sections',async()=>{const branch={...actor,scope:{kind:'branch' as const,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company',branchId:'branch',branchSlug:'branch',branchName:'Branch'}};expect((await administration({companyAuthority:async()=>true,canManagePeople:()=>true}).administrationAccess(branch)).sections).toEqual(['people','organization','feedback']);});
});
describe('Readiness reports distinguish Company and release acceptance',()=>{
 test('branch managers fail before any acceptance query',async()=>{const companyAcceptance=vi.fn(async()=>({status:'accepted'})),app=createBusinessReadinessApplication({prepare:async()=>{},companyAuthority:async()=>true,companyAcceptance,releaseAcceptance:async()=>({state:'passed'})});await expect(app.businessReadiness({...actor,branchId:'branch'})).rejects.toMatchObject({code:'COMPANY_READINESS_ACCESS_REQUIRED'});expect(companyAcceptance).not.toHaveBeenCalled();});
 test('released software does not substitute for Company sign-off',async()=>{const app=createBusinessReadinessApplication({prepare:async()=>{},companyAuthority:async()=>true,companyAcceptance:async()=>({status:'pending',reference:'company-input'}),releaseAcceptance:async()=>({state:'passed',reference:'release-input'})}),data=await app.businessReadiness(actor);expect(data).toMatchObject({companySignOff:false,setupSignOff:false,releaseSignOff:true,scope:'workspace_simulation',companyAcceptance:{reference:'company-input'},releaseAcceptance:{reference:'release-input'}});expect(data.scenarios).toHaveLength(21);});
});
const filters={from:'2026-01-01',to:'2026-01-31',currency:'THB',branchIds:[],departmentIds:[]};
const metric:MetricData={schemaVersion:2,metric:'headcount',total:'21',rows:Array.from({length:21},(_,i)=>({label:'Person '+i,value:'1'})),unit:'count',valueScale:0,currency:null,formula:'count',definition:'Current allowed people',scope:'Company',scopeBoundary:{level:'company',revision:'scope'},referenceAt:42,updatedAt:42,sourceRevision:'source',queryDefinitionRevision:'query',revision:'revision',status:'ready',sourceReferences:[]};
function context(overrides:Partial<ExecutiveContextPorts>={}){return createExecutiveContextApplication({clock:{now:()=>42},currentAuthority:async()=>{},catalog:async()=>[],metric:async()=>metric,nodes:async()=>[],positions:async()=>[],...overrides});}
describe('Executive model context contains only authorized bounded facts',()=>{
 test('unavailable catalogue metrics are never sent to metric adapters',async()=>{const read=vi.fn(async()=>metric),app=context({catalog:async()=>[{id:'headcount',label:'People',description:'People',unit:'count',dateBasis:'current',available:false}],metric:read});expect((await app.executiveAiContext(actor,filters)).snapshots).toEqual([]);expect(read).not.toHaveBeenCalled();});
 test('unavailable owner metrics are excluded while another authorized metric remains usable',async()=>{
  const unavailable=Error('unavailable');
  const app=context({catalog:async()=>[
   {id:'headcount',label:'People',description:'People',unit:'count',dateBasis:'current',available:true},
   {id:'receivables',label:'Receivables',description:'Receivables',unit:'money',dateBasis:'current',available:true},
  ],metric:async(_actor,id)=>{if(id==='receivables')throw unavailable;return metric;},sourceUnavailable:error=>error===unavailable});
  const result=await app.executiveAiContext(actor,filters);
  expect(result.catalog.map(m=>m.id)).toEqual(['headcount']);
  expect(result.unavailableMetrics).toEqual(['receivables']);
 });
 test('authorized snapshot rows are capped at20 and truthfully marked truncated',async()=>{const app=context({catalog:async()=>[{id:'headcount',label:'People',description:'People',unit:'count',dateBasis:'current',available:true}]});expect((await app.executiveAiContext(actor,filters)).snapshots[0]).toMatchObject({rows:metric.rows.slice(0,20),rowsTruncated:true,total:'21'});});
 test('out-of-snapshot manager references are removed from the model context',async()=>{const app=context({positions:async()=>[{id:'one',reports_to_position_id:'two'},{id:'two',reports_to_position_id:'hidden'}]});expect((await app.executiveAiContext(actor,filters)).organization).toMatchObject({positions:[{id:'one',reports_to_position_id:'two'},{id:'two',reports_to_position_id:null}]});});
 test('revocation after snapshots prevents returning any generated context',async()=>{let reads=0;const app=context({currentAuthority:async()=>{if(++reads===2)throw Error('revoked during read');}});await expect(app.executiveAiContext(actor,filters)).rejects.toThrow('revoked during read');});
});

import {createExecutiveMetricApplication,type ExecutiveMetricPorts,type RawMetricRow} from "@erpx/platform-runtime-server/application/executive/metrics";
import {exactInteger,sumExact,percentHundredths,moneyRatioMinor} from "@erpx/platform-runtime-server/domain/executive/metrics";
import {createAgentEvidenceApplication,type AgentEvidencePorts} from "@erpx/platform-runtime-server/application/executive/agent-evidence";
const metricActor:WorkContext={...actor,modules:['people_payroll','pms','inventory','finance','agent','operations','brand']};
const metricFilters={from:'2026-10-01',to:'2026-10-31',currency:'THB'};
function metricApp(raw:RawMetricRow[],overrides:Partial<ExecutiveMetricPorts>={}){return createExecutiveMetricApplication({clock:{now:()=>99},digest:async value=>value,production:()=>false,companyAuthority:async()=>true,enabledModules:async()=>new Set(['finance']),assertModule:async()=>{},read:async()=>({raw,referenceAtOverride:null,watermarks:async()=>[],source:async()=>({row:{name:'group',description:'source'},rows:[],page:1,hasNext:false})}),...overrides});}
describe('Executive metrics keep exact calculations separate from source adapters',()=>{
 test('unsafe floating point source values fail rather than round silently',()=>{expect(()=>exactInteger(Number.MAX_SAFE_INTEGER+1)).toThrow();expect(()=>exactInteger('1.5')).toThrow();});
 test('large integer totals remain exact beyond JavaScript number precision',()=>{expect(sumExact(['9007199254740993','9007199254740993'])).toBe('18014398509481986');});
 test('weighted percentage totals use summed numerators and denominators',async()=>{const result=await metricApp([{label:'one',numerator:'1',denominator:'2'},{label:'two',numerator:'9',denominator:'10'}]).queryMetric(metricActor,'hotel-occupancy',metricFilters);expect(result).toMatchObject({total:'8333',rows:[{label:'one',value:'5000'},{label:'two',value:'9000'}]});});
 test('native Field completion facts retain the original report values and forbidden-module error',async()=>{
  // Source membership/current authorization/audits execute in the native
  // PostgreSQL case. This existing presentation port keeps its public wire values.
  const fieldActor={...metricActor,modules:['field_service']};
  for(const [breakdown,raw,rows]of [
   ['default',[{label:'Field visits',numerator:'1',denominator:'2'}],[{label:'Field visits',value:'5000'}]],
   ['month',[{label:'2026-10',numerator:'1',denominator:'2'}],[{label:'2026-10',value:'5000'}]],
   ['status',[{label:'completed',numerator:'1',denominator:'1'},{label:'scheduled',numerator:'0',denominator:'1'}],[{label:'completed',value:'10000'},{label:'scheduled',value:'0'}]],
  ] as const){const report=await metricApp([...raw]).queryMetric(fieldActor,'field-visit-completion',metricFilters,breakdown);expect(report).toMatchObject({total:'5000',rows});}
  const read=vi.fn(async()=>{throw Error('Forbidden Field reader must not run');});
  await expect(metricApp([],{read}).queryMetric({...fieldActor,modules:['support']},'field-visit-completion',metricFilters)).rejects.toMatchObject({code:'METRIC_FORBIDDEN'});expect(read).not.toHaveBeenCalled();
 });
 test('invalid percentages are rejected with their stable business error',()=>{expect(()=>percentHundredths('11','10')).toThrow();expect(()=>percentHundredths('-1','10')).toThrow();expect(percentHundredths('0','0')).toBe('0');});
 test('money ratios round positive and negative half values symmetrically',()=>{expect(moneyRatioMinor('5','2')).toBe('3');expect(moneyRatioMinor('-5','2')).toBe('-3');expect(moneyRatioMinor('5','0')).toBe('0');});
 test('incompatible product units have no synthetic combined total',async()=>{const result=await metricApp([{label:'water',value:'1200',unit:'litre'},{label:'bolts',value:'4500',unit:'piece'}]).queryMetric(metricActor,'available-stock',metricFilters);expect(result).toMatchObject({total:null,valueScale:3,rows:[{label:'water',value:'1200',unit:'litre'},{label:'bolts',value:'4500',unit:'piece'}]});});
 test('compatible quantities preserve exact total and recorded unit',async()=>{const result=await metricApp([{label:'A',value:'1500',unit:'piece'},{label:'B',value:'2500',unit:'piece'}]).queryMetric(metricActor,'available-stock',metricFilters);expect(result).toMatchObject({total:'4000',valueScale:3});});
 test('quantity pagination retains the full source total while marking partial rows',async()=>{const raw=Array.from({length:101},(_,i)=>({label:String(i),value:'1000',unit:'piece'})),result=await metricApp(raw).queryMetric(metricActor,'available-stock',metricFilters);expect(result).toMatchObject({total:'101000',status:'partial'});expect('rows'in result&&result.rows).toHaveLength(100);});
 test('unsupported breakdowns fail before any source reader can run',async()=>{const read=vi.fn(async()=>{throw Error('Must not read');});await expect(metricApp([],{read}).queryMetric(metricActor,'payroll-summary',metricFilters,'technician')).rejects.toMatchObject({code:'BREAKDOWN_UNAVAILABLE'});expect(read).not.toHaveBeenCalled();});
 test('pending business acceptance blocks production reads before repository access',async()=>{const read=vi.fn(async()=>{throw Error('Must not read');});await expect(metricApp([],{production:()=>true,enabledModules:async()=>new Set(['inventory']),read}).queryMetric(metricActor,'available-stock',metricFilters)).rejects.toMatchObject({code:'METRIC_FORBIDDEN'});expect(read).not.toHaveBeenCalled();});
 test('unavailable production modules never call their source adapters',async()=>{const read=vi.fn(async()=>{throw Error('Must not read');});await expect(metricApp([],{production:()=>true,enabledModules:async()=>new Set(),read}).queryMetric(metricActor,'receivables',metricFilters)).rejects.toMatchObject({code:'METRIC_FORBIDDEN'});expect(read).not.toHaveBeenCalled();});
 test('source facts retain the source reference instant and injected capture clock',async()=>{const app=metricApp([],{read:async()=>({raw:[{label:'posted',value:'100'}],referenceAtOverride:41,watermarks:async()=>[{table_name:'finance_invoices',revision:'7'}],source:async()=>({row:{name:'posted',description:'source'},rows:[],page:1,hasNext:false})})});expect(await app.queryMetric(metricActor,'receivables',metricFilters)).toMatchObject({referenceAt:41,updatedAt:41,sourceRevision:JSON.stringify([{table_name:'finance_invoices',revision:'7'}])});});
});
function agentEvidence(repository:Partial<AgentEvidencePorts['repository']>,overrides:Partial<AgentEvidencePorts>={}){return createAgentEvidenceApplication({clock:{now:()=>51},digest:async()=> 'query-hash',repository:strict(repository),assertProductionModuleEnabled:async()=>{},currentAuthority:async()=>{},metricCatalogFor:async()=>[{id:'approved-agent-versions',available:true}] as Awaited<ReturnType<AgentEvidencePorts['metricCatalogFor']>>,...overrides});}
describe('Executive evidence projections enforce scope and fresh authority',()=>{
 test('missing module access rejects before reading owner facts',async()=>{const searchRows0=vi.fn(async()=>({rows:[],fields:[]}));await expect(agentEvidence({searchRows0}).searchAgentEvidence({...metricActor,modules:[]},{metric:'approved-agent-versions',filters:metricFilters})).rejects.toMatchObject({code:'EVIDENCE_FORBIDDEN'});expect(searchRows0).not.toHaveBeenCalled();});
 test('invalid cursors fail before native query facts are requested',async()=>{const searchRows0=vi.fn(async()=>({rows:[],fields:[]}));await expect(agentEvidence({searchRows0}).searchAgentEvidence(metricActor,{metric:'approved-agent-versions',filters:metricFilters,cursor:'invalid'})).rejects.toMatchObject({code:'EVIDENCE_CURSOR_INVALID'});expect(searchRows0).not.toHaveBeenCalled();});
 test('revocation after source read prevents audit and projection release',async()=>{let checks=0;const source0=vi.fn(async()=>({success:true}));const app=agentEvidence({searchRows0:async()=>({rows:[{id:'version',agent_id:'agent',agent_name:'Agent',agent_status:'approved',version_status:'approved',version_number:1,version:2,created_at:1,updated_at:2}],fields:['agent.name']}),source0},{currentAuthority:async()=>{if(++checks===2)throw Object.assign(Error('revoked'),{code:'EXECUTIVE_ACCESS_CHANGED'});}});await expect(app.searchAgentEvidence(metricActor,{metric:'approved-agent-versions',filters:metricFilters})).rejects.toMatchObject({code:'EXECUTIVE_ACCESS_CHANGED'});expect(source0).not.toHaveBeenCalled();});
 test('empty searches do not produce misleading record access receipts',async()=>{const source0=vi.fn(async()=>({success:true}));expect(await agentEvidence({searchRows0:async()=>({rows:[],fields:[]}),source0}).searchAgentEvidence(metricActor,{metric:'approved-agent-versions',filters:metricFilters})).toMatchObject({items:[],hasMore:false,nextCursor:null});expect(source0).not.toHaveBeenCalled();});
});

import {createExecutiveEvidenceApplication,type ExecutiveEvidencePorts} from "@erpx/platform-runtime-server/application/executive/evidence";
const invoiceFact={id:'invoice',invoice_number:'INV-1',kind:'receivable' as const,invoice_date:'2026-10-05',due_date:'2026-10-31',currency:'THB',total_minor:'100',outstanding_minor:'80',status:'posted',version:3};
function mainEvidence(repository:Partial<ExecutiveEvidencePorts['repository']>,overrides:Partial<ExecutiveEvidencePorts>={}){return createExecutiveEvidenceApplication(strict<ExecutiveEvidencePorts>({clock:{now:()=>77},digest:async()=> 'evidence-query',repository:strict(repository),currentAuthority:async()=>{},metricCatalogFor:async()=>[{id:'receivables',available:true,label:'Receivables',description:'Posted',unit:'money',dateBasis:'invoice date'},{id:'approved-leave-duration',available:true,label:'Approved leave',description:'Personal',unit:'quantity',dateBasis:'work date'}],assertProductionModuleEnabled:async()=>{},...overrides}));}
describe('Main Executive evidence keeps owner facts bounded and current',()=>{
 test('branch-scoped Finance readers are denied before the owner query',async()=>{const factsSearchFinanceEvidence=vi.fn(async()=>({rows:[invoiceFact]}));await expect(mainEvidence({factsSearchFinanceEvidence}).searchFinanceEvidence({...metricActor,branchId:'branch'},{metric:'receivables',filters:metricFilters})).rejects.toMatchObject({code:'EVIDENCE_FORBIDDEN'});expect(factsSearchFinanceEvidence).not.toHaveBeenCalled();});
 test('malformed cursors never reach source queries',async()=>{const factsSearchFinanceEvidence=vi.fn(async()=>({rows:[]}));await expect(mainEvidence({factsSearchFinanceEvidence}).searchFinanceEvidence(metricActor,{metric:'receivables',filters:metricFilters,cursor:'bad'})).rejects.toMatchObject({code:'EVIDENCE_CURSOR_INVALID'});expect(factsSearchFinanceEvidence).not.toHaveBeenCalled();});
 test('source adapters cannot expand search projection to private row fields',async()=>{const factsAudit=vi.fn(async()=>{});const result=await mainEvidence({factsSearchFinanceEvidence:async()=>({rows:[{...invoiceFact,secret:'private supplier details'}]}),factsAudit}).searchFinanceEvidence(metricActor,{metric:'receivables',filters:metricFilters});expect(JSON.stringify(result)).not.toContain('private supplier details');expect(result.items[0]).toMatchObject({id:'invoice',version:3,href:'/finance/invoices/invoice'});expect(factsAudit.mock.calls[0]).toEqual([metricActor,'finance-invoices','receivables','search',expect.not.arrayContaining(['secret']),'evidence-query',77,[{id:'invoice',version:3}]]);});
 test('revocation after source read prevents both audit and result release',async()=>{let checks=0;const factsAudit=vi.fn(async()=>{}),app=mainEvidence({factsSearchFinanceEvidence:async()=>({rows:[invoiceFact]}),factsAudit},{currentAuthority:async()=>{if(++checks===2)throw Error('revoked');}});await expect(app.searchFinanceEvidence(metricActor,{metric:'receivables',filters:metricFilters})).rejects.toThrow('revoked');expect(factsAudit).not.toHaveBeenCalled();});
 test('audit failure prevents releasing evidence and a fresh retry succeeds',async()=>{let failure=true;const factsAudit=vi.fn(async()=>{if(failure)throw Error('audit storage unavailable');}),app=mainEvidence({factsSearchFinanceEvidence:async()=>({rows:[invoiceFact]}),factsAudit});await expect(app.searchFinanceEvidence(metricActor,{metric:'receivables',filters:metricFilters})).rejects.toThrow('audit storage unavailable');failure=false;expect((await app.searchFinanceEvidence(metricActor,{metric:'receivables',filters:metricFilters})).items).toHaveLength(1);expect(factsAudit).toHaveBeenCalledTimes(2);});
 test('empty source results never create an access event',async()=>{const factsAudit=vi.fn(async()=>{});expect(await mainEvidence({factsSearchFinanceEvidence:async()=>({rows:[]}),factsAudit}).searchFinanceEvidence(metricActor,{metric:'receivables',filters:metricFilters})).toMatchObject({items:[],hasMore:false,nextCursor:null});expect(factsAudit).not.toHaveBeenCalled();});
 test('broader Leave evidence visibility does not expose a request outside the metric cohort',async()=>{const factsAudit=vi.fn(async()=>{});await expect(mainEvidence({leaveEvidenceRow:async()=>null,leaveEvidenceVisibility:async()=>({id:'request'}),factsAudit}).readExecutiveEvidence(metricActor,'approved-leave-duration','request',metricFilters)).rejects.toMatchObject({code:'EVIDENCE_NOT_FOUND'});expect(factsAudit).not.toHaveBeenCalled();});
 test('an invisible Leave request retains the original not-found response',async()=>{await expect(mainEvidence({leaveEvidenceRow:async()=>null,leaveEvidenceVisibility:async()=>null}).readExecutiveEvidence(metricActor,'approved-leave-duration','request',metricFilters)).rejects.toMatchObject({code:'NOT_FOUND'});});
});

import {metricSourceSelection} from "@erpx/platform-runtime-server/domain/executive/metric-sources";
describe('Metric source groups follow the aggregate boundary',()=>{
 test('a vanished group is rejected before owner source callbacks',async()=>{const source=vi.fn(async()=>{throw Error('unexpected source query');}),app=metricApp([],{read:async()=>({raw:[{label:'January',value:'100'}],referenceAtOverride:null,watermarks:async()=>[],source})});await expect(app.queryMetric(metricActor,'receivables',metricFilters,'default',{label:'December',page:1})).rejects.toMatchObject({code:'METRIC_GROUP_NOT_FOUND'});expect(source).not.toHaveBeenCalled();});
 test('a source group unit must match the selected aggregate unit',()=>{expect(()=>metricSourceSelection({label:'Water',unit:'piece',page:1},[{label:'Water',unit:'litre',value:'1000'}])).toThrow();});
 test('Other sources exclude exactly the first99 displayed groups',()=>{const raw=Array.from({length:101},(_,i)=>({label:'Group '+i,value:'1'}));expect(metricSourceSelection({label:'Other',page:1},raw)).toEqual({other:true,labels:raw.slice(0,99).map(row=>row.label)});});
});

import {inventoryExecutiveOwnerProjectionsAsync} from "@erpx/commerce-server/public/inventory-executive-owner-projections";
import {inventoryExecutiveOwnerProjections as peopleSnapshots} from "@erpx/people-payroll-server/public/inventory-executive-owner-projections";
import {inventoryExecutiveOwnerProjections as financeSnapshots} from "../../support/finance-executive-projections-oracle";
describe('Closed owner projections keep native Executive snapshots bounded',()=>{
 test('consumer code cannot replace an owner projection with arbitrary SQL',()=>{
  const original=peopleSnapshots.hr_people;
  expect(Reflect.set(peopleSnapshots,'hr_people','SELECT private_rows FROM another_owner')).toBe(false);
  expect(peopleSnapshots.hr_people).toBe(original);
 });
 test('stock and financial snapshot relations enumerate owner columns instead of adopting future fields',async()=>{
  const sqlByKind:Record<string,string>={commerce_rd_projection_order_lines:'SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines',commerce_rd_projection_products:'SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products',commerce_rd_projection_return_lines:'SELECT "id","return_id","fulfillment_line_id","product_id","quantity_milli","value_minor","subtotal_minor","tax_minor","ordinal","condition_code","condition_note","quality_due_date","expected_subtotal_minor" FROM commerce_return_lines',commerce_rd_projection_return_lot_allocations:'SELECT "id","return_line_id","fulfillment_allocation_id","lot_id","quantity_milli","value_minor","snapshot_quantity_milli","snapshot_value_minor","snapshot_version" FROM commerce_return_lot_allocations'};
  const server=createServer((req,res)=>{const chunks:Buffer[]=[];req.on('data',chunk=>chunks.push(Buffer.from(chunk)));req.on('end',()=>{const {kind}=JSON.parse(Buffer.concat(chunks).toString('utf8')) as {kind:string};const sql=sqlByKind[kind];res.writeHead(sql?200:404,{'content-type':'application/json'});res.end(JSON.stringify(sql?{data:{statements:[{sql,values:[]}]}}:{}));});});
  await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));
  const address=server.address();if(!address||typeof address==='string')throw Error('no listener');
  process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG=JSON.stringify({privateBaseUrl:`http://127.0.0.1:${address.port}`,host:'acme.example.com',holdingSlug:'acme',origin:'https://acme.example.com',timeoutMs:1000});
  let commerceSnapshots;
  try{commerceSnapshots=await inventoryExecutiveOwnerProjectionsAsync();}finally{server.close();delete process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;}
  for(const sources of [commerceSnapshots,peopleSnapshots,financeSnapshots])for(const query of Object.values(sources)){
   expect(query).toMatch(/^SELECT "[a-z_]+"(?:,"[a-z_]+")* FROM [a-z_]+$/);
   expect(query).not.toContain('*');
   expect(query).not.toContain('?');
  }
  expect(commerceSnapshots.commerce_products).toContain('"unit"');
  expect(financeSnapshots.finance_journals).toContain('"posted_at"');
 });
});
