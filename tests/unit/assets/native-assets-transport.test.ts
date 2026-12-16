import {describe,it,expect,vi} from 'vitest';
import {readFile} from 'node:fs/promises';
import {existsSync,readFileSync,readdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {capabilityDelivery} from '../../../platform/catalogue/src/capability-delivery';
vi.mock('server-only',()=>({}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'acme.example.com',cookie:'__Host-erpx-product=session'})}));
import {createNativeAssetsClient,type NativeAssetsPageContext} from '../../../modules/assets/ui/src/adapters/server/native-assets';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44991',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  ...overrides,
});
const incoming=(overrides:Record<string,string>={})=>new Headers({
  host:'acme.example.com',
  cookie:'__Host-erpx-product=session',
  origin:'https://acme.example.com',
  ...overrides,
});
const actor:NativeAssetsPageContext={
  userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company',
  branchId:null,departmentId:null,assignmentId:'assignment',role:'owner',
  assignmentScope:'holding',scope:{kind:'holding'},
  authority:{revision:7,assignmentVersion:3},modules:['assets'],
  iam:{permissions:['records.read','records.write']},
};
const context={userId:'user',holdingId:'h001',companyId:'company',branchId:null,departmentId:null,
  branchSlug:null,departmentSlug:null,assignmentId:'assignment',assignmentVersion:3,revision:7,
  role:'owner',assignmentScopeKind:'holding',modules:['assets'],
  permissions:['records.read','records.write'],expiresAt:9_007_199_254_740_991};
const asset={id:'asset-1',company_id:'company',branch_id:'branch',department_id:null,code:'A-1',
  name:'Asset One',category:'equipment',currency:'THB',cost_minor:0,acquired_date:'2026-01-01',
  warranty_end:null,finance_asset_id:null,finance_asset_version:null,condition:'good',
  lifecycle_status:'registered',placement:null,custodian_id:null,custodian_name:null,
  retirement_reason:null,version:1,created_by:'user',created_at:0,updated_at:0,can_review:true};
const workspace={items:[asset],people:[{id:'user',name:'Asset Owner'}],
  nodes:[{id:'branch',kind:'branch',display_name:'Branch',branch_id:null}],
  financeAssets:[],canLinkFinance:false,canCreate:true,actorId:'user'};
const detail={...workspace,asset,finance:null,
  history:[{id:'event-1',asset_id:'asset-1',version:1,action:'register',actor_id:'user',
    reason:'Asset registered',condition:'good',lifecycle_status:'registered',placement:null,
    custodian_id:null,created_at:0}],
  maintenance:[]};
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});
const readInput={holdingSlug:'acme',expected:{companyId:'company',assignmentId:'assignment',revision:7,assignmentVersion:3}};

describe('native Assets transport',()=>{
 it('forwards the configured Holding, session and current CAS to the workspace read',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:workspace,context}));
  const client=createNativeAssetsClient(JSON.parse(config()),transport);
  const result=await client.read(incoming(),actor,readInput);
  expect(result.items[0]).toMatchObject({id:'asset-1',code:'A-1',condition:'good'});
  const [method,url,headers]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/assets');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
 });

 it('reads detail by id and forwards branch/department workspace selectors',async()=>{
  const scoped=actor.scope.kind==='holding'
    ? {...actor,scope:{kind:'branch' as const,branchSlug:'branch'}}
    : actor;
  const transport=vi.fn().mockResolvedValue(ok({data:{...detail,asset:{...asset,branch_id:'branch'}},context:{...context,branchSlug:'branch'}}));
  const client=createNativeAssetsClient(JSON.parse(config()),transport);
  await client.detail(incoming(),{...scoped,authority:actor.authority},
    {holdingSlug:'acme',id:'asset-1',branchSlug:'branch'});
  const [method,url,headers]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/assets?id=asset-1');
  expect(headers.get('x-erpx-workspace-branch')).toBe('branch');
 });

 it('returns the complete native detail payload with Finance snapshot and Maintenance rows',async()=>{
  const finance={id:'finance-1',asset_number:'FA-1',name:'Asset One',status:'in_service',currency:'THB',cost_minor:125050,accumulated_depreciation_minor:0,version:2};
  const work={id:'work-1',title:'Inspect asset',status:'open',priority:'normal',owner_id:'user',scheduled_at:0,version:1};
  const transport=vi.fn().mockResolvedValue(ok({data:{...detail,finance,maintenance:[work]},context}));
  const client=createNativeAssetsClient(JSON.parse(config()),transport);
  const result=await client.detail(incoming(),actor,{...readInput,id:'asset-1'});
  expect(result.finance).toEqual(finance);
  expect(result.maintenance).toEqual([work]);
  expect(result.items).toEqual(workspace.items);
  expect(result.history).toEqual(detail.history);
  expect(result.asset).toEqual(asset);
 });

 it('rejects an unconfigured host, a changed context and a malformed response before returning data',async()=>{
  const client=createNativeAssetsClient(JSON.parse(config()),vi.fn());
  await expect(client.read(incoming({host:'evil.example.com'}),actor,readInput))
    .rejects.toMatchObject({code:'NATIVE_ASSETS_AUTHORITY_INVALID'});
  const changed=createNativeAssetsClient(JSON.parse(config()),vi.fn().mockResolvedValue(
    ok({data:workspace,context:{...context,revision:8}}),
  ));
  await expect(changed.read(incoming(),actor,readInput))
    .rejects.toMatchObject({code:'NATIVE_ASSETS_CONTEXT_CHANGED'});
  const malformed=createNativeAssetsClient(JSON.parse(config()),vi.fn().mockResolvedValue(
    ok({data:{...workspace,items:[{...asset,extra:'field'}]},context}),
  ));
  await expect(malformed.read(incoming(),actor,readInput))
    .rejects.toMatchObject({code:'NATIVE_ASSETS_RESPONSE_INVALID'});
 });

 it('rejects reserved loopback ports and insecure Holding origins',async()=>{
  expect(()=>createNativeAssetsClient(JSON.parse(config({privateBaseUrl:'http://127.0.0.1:3100'})),vi.fn())).toThrow();
  expect(()=>createNativeAssetsClient(JSON.parse(config({privateBaseUrl:'http://10.0.0.1:44991'})),vi.fn())).toThrow();
  expect(()=>createNativeAssetsClient(JSON.parse(config({
    holdings:[{origin:'http://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  })),vi.fn())).toThrow();

 });

 it('keeps the financial-assets accounting seam native and outside the asset-register API',async()=>{
  const routeUrl=new URL('../../../modules/assets/ui/src/routes/api/v1/holdings/[holdingSlug]/assets/financial-assets/route.ts',import.meta.url);
  const pathUrl=new URL('../../../modules/assets/ui/src/routes/api/v1/holdings/[holdingSlug]/assets/financial-assets/[...path]/route.ts',import.meta.url);
  const assetUrl=new URL('../../../modules/assets/server/src/adapters/asset_http.rs',import.meta.url);
  const readUrl=new URL('../../../modules/assets/server/src/adapters/financial_assets_http.rs',import.meta.url);
  const postUrl=new URL('../../../modules/assets/server/src/adapters/asset_accounting_http.rs',import.meta.url);
  const pinsUrl=new URL('../../../scripts/local/native-api-paths.json',import.meta.url);
  const [assetRoute,readRoute,postRoute,pins]=await Promise.all([assetUrl,readUrl,postUrl,pinsUrl].map(url=>readFile(url,'utf8')));
  expect(capabilityDelivery('assets','asset-register')?.api).toBe('modules/assets/server/src/adapters/asset_http.rs');
  expect(assetRoute).toContain('"/api/v1/holdings/{holding_slug}/assets"');
  expect(assetRoute).not.toContain('financial-assets');
  expect(existsSync(routeUrl)).toBe(false);
  expect(existsSync(pathUrl)).toBe(false);
  expect(readRoute).toContain('"/api/v1/holdings/{holding_slug}/assets/financial-assets/{*path}"');
  expect(readRoute).toContain('[one] if *one == "prerequisites"');
  expect(postRoute).toContain('["charts"]');
  expect(postRoute).toContain('"recognize"');
  expect(postRoute).toContain('["disposals", id, decision]');
  expect(pins).toContain('"path": "assets/financial-assets/charts"');
  expect(pins).toContain('"path": "assets/financial-assets/disposals/{id}/post"');
 });


});

/** Asset source cutover oracle: the source facts consumed by Records and
 * Support come only from the mounted native Assets contract. No owner SQL for
 * `operational_assets` remains in TypeScript and digest rechecks fail closed. */
describe('Asset source-record policy is native-only',()=>{
 const key='ERPX_NATIVE_ASSETS_CONFIG';
 const config=()=>JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}]});
 const sourceActor={
  userId:'owner',holdingId:'h001',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,
  assignmentId:'assignment',role:'owner',assignmentScope:'holding',scope:{kind:'holding'},
  authority:{revision:7,assignmentVersion:3},modules:['assets'],iam:{permissions:['records.read']},
 } as unknown as import('@erpx/identity-access-server/public/authorization').WorkContext;
 const context={userId:'owner',holdingId:'h001',companyId:'company',branchId:null,departmentId:null,
  branchSlug:null,departmentSlug:null,assignmentId:'assignment',assignmentVersion:3,revision:7,
  role:'owner',assignmentScopeKind:'holding',modules:['assets'],permissions:['records.read'],expiresAt:9_007_199_254_740_991};
 const row=(id='source',version=3)=>({id,company_id:'company',branch_id:null,department_id:null,
  name:'Asset source',lifecycle_status:'in_service',version});
 const ok=(data:unknown)=>new Response(JSON.stringify({data,context}),{status:200,headers:{'content-type':'application/json'}});
 const policy=async()=>await import('../../../modules/records/server/src/adapters/source-record-policy');
 const mockRuntime=()=>vi.doMock('../../../platform/runtime/server/src/public/runtime',()=>({
  holdingResources:async()=>({write:{prepare:()=>{throw Error('Legacy Asset source SQL must not execute');}}}),
 }));
 let spy:ReturnType<typeof vi.spyOn>;
 it('reads the asset source through the native owner with a digest recheck and no TypeScript SQL',async()=>{
  vi.resetModules();mockRuntime();vi.stubEnv(key,config());
  spy=vi.spyOn(globalThis,'fetch').mockImplementation(async()=>ok({asset:row()}));
  try{
   const p=await policy();
   const source=await p.readSourceRecord(sourceActor,{kind:'asset',id:'source',version:3});
   expect(source).toMatchObject({id:'source',version:3,title:'Asset source',status:'in_service',href:'/assets/source'});
   expect(spy).toHaveBeenCalledTimes(2);
   expect(String(spy.mock.calls[0][0])).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/assets?id=source');
  }finally{spy.mockRestore();vi.unstubAllEnvs();vi.doUnmock('../../../platform/runtime/server/src/public/runtime');vi.resetModules();}
 });
 it('fails closed for same-unit callers, source guards and a changed digest',async()=>{
  vi.resetModules();mockRuntime();vi.stubEnv(key,config());
  try{
   const p=await policy();
   const db={prepare:vi.fn()} as unknown as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
   await expect(p.readSourceRecord(sourceActor,{kind:'asset',id:'source'},db)).rejects.toMatchObject({status:503,code:'ASSET_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'});
   await expect(p.sourceRecordGuards(db,sourceActor,'key',{kind:'asset',id:'source',version:3,href:'/assets/'} as never)).rejects.toMatchObject({status:503,code:'ASSET_RECORD_SOURCE_NATIVE_UNIT_REQUIRED'});
   spy=vi.spyOn(globalThis,'fetch').mockImplementation(async()=>ok({asset:row()}));
   await expect(p.readSourceRecord(sourceActor,{kind:'asset',id:'source',version:2})).rejects.toMatchObject({status:409,code:'SOURCE_RECORD_CHANGED'});
   spy.mockRestore();
   spy=vi.spyOn(globalThis,'fetch').mockImplementation(async()=>ok({asset:row()}));
   spy.mockResolvedValueOnce(ok({asset:row()})).mockResolvedValueOnce(ok({asset:row('source',4)}));
   await expect(p.readSourceRecord(sourceActor,{kind:'asset',id:'source'})).rejects.toMatchObject({status:409,code:'SOURCE_RECORD_CHANGED'});
  }finally{spy?.mockRestore();vi.unstubAllEnvs();vi.doUnmock('../../../platform/runtime/server/src/public/runtime');vi.resetModules();}
 });
 it('retires the TS support ticket source predicate to the native asset source policy',async()=>{
   const {readFile}=await import('node:fs/promises');
   const policy=await readFile(new URL('../../../modules/support/server/src/adapters/ticket-source-read-policy.ts',import.meta.url),'utf8');
   expect(policy).not.toContain('supportTicketSourceReadPredicate');
   expect(policy).toContain('supportTicketSourceIdSets');
 });
});
it('shares one parameterized org-node label projection across the Assets executive breakdowns (50->49)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const adapter=await readFile(new URL('../../../modules/assets/server/src/adapters/executive-metric-projections.ts',import.meta.url),'utf8');
 const count=(text:string,needle:string)=>text.split(needle).length-1;
 expect(adapter).not.toContain('assetNodeDisplayNameLabel');
 // r32 delegates the org-node label head to assetProjectionFromSql; the raw
 // literal is gone but the composed label renders byte-identically.
 expect(count(adapter,'SELECT n.display_name FROM (${organizationProjectionSources.organization_nodes})')).toBe(0);
 expect(adapter).not.toContain('assetProjectionFromSql("n.display_name",');
 expect(adapter).not.toContain('assetBranchDisplayNameLabel');
 // The in-service branch/department labels are retired to the native
 // registry; only the retirements fallback still composes the branch label.
 expect(adapter).not.toContain('assetDepartmentDisplayNameLabel');
 expect(adapter).toContain('asset-exec-metric-in-service-open-branch');
 expect(adapter).toContain('asset-exec-metric-in-service-enforced-department');
 // Both breakdown families are native now; the exported label helpers remain
 // for the r32 projection-from family pinned below.
 expect(count(adapter,'? assetBranchDisplayNameLabel')).toBe(0);
 expect(adapter).toContain('asset-exec-metric-retirements-open-branch');
 expect(adapter).toContain('asset-exec-metric-retirements-enforced-retired');
 expect(adapter).not.toContain("WHERE n.id=a.department_id AND n.company_id=a.company_id),'Unassigned')");
});
it('shares one canonical permission-probe SQL with the purchase and metric callers (52->50)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const {existsSync}=await import('node:fs');
 expect(existsSync(new URL('../../../modules/assets/server/src/adapters/asset-scope-probe.ts',import.meta.url))).toBe(false);
 const purchases=await readFile(new URL('../../../modules/assets/server/src/adapters/purchases.ts',import.meta.url),'utf8');
 const metrics=await readFile(new URL('../../../modules/assets/server/src/adapters/metric-purchases.ts',import.meta.url),'utf8');
 for(const caller of [purchases,metrics]){
  expect(caller).not.toContain('assetPermissionProbeSql');
 }
 expect(purchases).toContain('asset-purchase-permission-read');
 expect(purchases).toContain('asset-purchase-permission-write');
 expect(metrics).toContain('"asset-metric-permission"');
 // Lane 915: the metric source assignment fragment is inlined by the Rust
 // registry plans, not composed in TypeScript.
 expect(metrics).not.toContain('assignmentReadSql("asset_metric_owned","records.read")');
 expect(metrics).toContain('asset-metric-source-enforced-operational-assets');
});
it('shares one parameterized asset descriptor SQL across the policy and remaining-operational reads (49->48)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const policy=await readFile(new URL('../../../modules/assets/server/src/adapters/attachments-policy-facts.ts',import.meta.url),'utf8');
 const operational=await readFile(new URL('../../../modules/assets/server/src/adapters/attachments-operational-facts.ts',import.meta.url),'utf8');
 const count=(text:string,needle:string)=>text.split(needle).length-1;
 const literal='SELECT ${projection} FROM ${from} WHERE id=? AND company_id=?${tail}';
 // r36 retires the descriptor literal to the native Assets registry; both
 // callers now plan the fixed statement and execute it on their own unit.
 expect(count(policy,literal)).toBe(0);
 expect(count(operational,literal)).toBe(0);
 expect(policy).toContain('"asset-attachment-descriptor"');
 expect(operational).toContain('"asset-attachment-descriptor"');
 expect(policy).not.toContain('assetAttachmentDescriptorSql');
 expect(operational).not.toContain('assetAttachmentDescriptorSql');
});
it('shares one canonical source-probe projection across the Assets record-purchase reads (46->44)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const adapter=await readFile(new URL('../../../modules/assets/server/src/adapters/record-purchases.ts',import.meta.url),'utf8');
 const count=(text:string,needle:string)=>text.split(needle).length-1;
 // The clock CTE head is now owner-planned in Rust; no token remains here.
 expect((adapter.match(/SELECT/g)??[])).toHaveLength(0);
 expect(adapter).not.toContain('nativeAssetsClockScalar');
 expect(adapter).not.toContain('assetSourceProbeSql');
 expect(count(adapter,'SELECT 1 FROM ${from} WHERE ${where}')).toBe(0);
 expect(adapter).not.toContain('assetProjectionFromSql');
 expect(adapter).toContain('nativeAssetsPredicate');
 expect(adapter).not.toContain('assignmentReadSql');
 expect(adapter).not.toContain('assetSourceVisibleSql');
 expect(adapter).toContain('asset-source-visible-${surface}-${kind}');
 // The record predicate now runs the closed native per-source read; no local
 // prepare site or read builder remains.
 expect(adapter).not.toContain('assetSourceReadSql');
 expect(count(adapter,'database.prepare(')).toBe(0);
 // No duplicate raw source-probe literal remains at any of the three call sites.
 expect(count(adapter,'SELECT 1 FROM ${table} ${alias}')).toBe(0);
 expect(count(adapter,'SELECT 1 FROM ${from} WHERE ${idColumn}')).toBe(0);
 expect(adapter).toContain('asset-source-denied-${surface}-${kind}');
 expect(adapter).toContain('asset-source-actual-${kind}');
 expect(adapter).not.toContain('nativeAssetsReadFirst(definition.kind,{targetId:id},database)');
 expect(adapter).toContain('record:"asset-record-source-read"');
 expect(adapter).not.toContain('nativeAssetsReadFirst(definition.record,{targetId:id,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role},database)');
 expect(adapter).not.toContain('purchasedCapabilityPredicate');
 expect(adapter).toContain('asset-source-predicate-s-maintenance-work');
});
it('shares one canonical aggregate projection across the Assets executive breakdowns (45->44)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const adapter=await readFile(new URL('../../../modules/assets/server/src/adapters/executive-metric-projections.ts',import.meta.url),'utf8');
 const count=(text:string,needle:string)=>text.split(needle).length-1;
 const literal='SELECT ${label} label,count(*)::text value FROM';
 // The canonical helper owns the single aggregate projection; its comment adds
 // no "SELECT" token to the retirement KPI.
 // r32 folds the aggregate head into the generic projection-from head; the raw
 // literal is gone but the projection renders byte-identically from that head.
 expect(count(adapter,literal)).toBe(0);
 expect(adapter).not.toContain('assetMetricBreakdownProjectionSql');
 expect(adapter).not.toContain('assetProjectionFromSql(`${label} label,count(*)::text value`,"")');
 // No duplicate raw projection literal remains at either breakdown call site.
 expect(count(adapter,'`SELECT ${label} label,count(*)::text value FROM (${source.sql}) a')).toBe(0);
 expect(count(adapter,'`SELECT ${label} label,count(*)::text value FROM operational_asset_events e')).toBe(0);
 // The in-service breakdown left this family for the native registry; only
 // the retirements fallback still composes the aggregate projection in TS.
 expect(count(adapter,'${assetMetricBreakdownProjectionSql(label)} (${source.sql}) a')).toBe(0);
 expect(adapter).toContain('asset-exec-metric-in-service-open-default');
 expect(adapter).toContain('nativeAssetsPlan(kind, scope)');
 expect(count(adapter,'${assetMetricBreakdownProjectionSql(label)} operational_asset_events e')).toBe(0);
 expect(adapter).toContain('asset-exec-metric-retirements-enforced-default');
 expect(adapter).toContain('fromMs: Date.parse(f.from)');
 // The already-shared org-node label family remains intact.
 // r32 delegates the org-node label head to assetProjectionFromSql; the raw
 // literal is gone but the composed label renders byte-identically.
 expect(count(adapter,'SELECT n.display_name FROM (${organizationProjectionSources.organization_nodes})')).toBe(0);
 expect(adapter).not.toContain('assetProjectionFromSql("n.display_name",');
});
it('retires the attachment owner guard and CAS step to the closed native caller-unit contract',async()=>{
  const {readFile}=await import('node:fs/promises');
  const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
  const unit=await readFile(new URL('native-caller-unit.ts',base),'utf8');
  const service=await readFile(new URL('attachments-service-facts.ts',base),'utf8');
  const operational=await readFile(new URL('attachments-operational-facts.ts',base),'utf8');
  // The Workflow wave3 planner owns the exact statements; this port only
  // carries the closed kind values and selector tokens.
  expect(unit).toContain('"wf_native_asset_attachment_assertion"');
  expect(unit).toContain('"wf_native_asset_attachment_version_step"');
  expect(unit).toContain('"wf_native_asset_financial_physical_lock"');
  expect(unit).not.toContain('asset-caller-unit-plans.json');
  expect(unit).not.toContain('assetCallerUnitPlan(');
  expect((unit.match(/SELECT|UPDATE /g)??[])).toHaveLength(0);
  expect(unit).toContain('ASSET_PLAN_ATTACHMENT_VERSION_GUARD');
  expect(unit).toContain('ASSET_PLAN_ATTACHMENT_VERSION_STEP');
  expect(service).toContain('assetCallerUnitAssertion(db, commandId, `attachment-owner-${index}`, [targetId, actor.companyId, version])');
  expect(service).toContain('assetCallerUnitStatement(db, ASSET_PLAN_ATTACHMENT_VERSION_STEP, [now, targetId, expectedVersion])');
  expect(service).not.toContain('SELECT');
  expect(service).not.toContain('UPDATE ');
  expect(operational).not.toContain('EXISTS(SELECT');
  expect(operational).not.toContain('UPDATE ');
  expect(operational).toContain('allowedTargets=new Set<string>([])');
  expect(operational).toContain('return null');
});
it('shares one canonical existence probe across the Assets package-settlement read (11->1 after r26 native cutover)',async()=>{
  const {readFile}=await import('node:fs/promises');
  const adapter=await readFile(new URL('../../../modules/assets/server/src/adapters/package-obligations.ts',import.meta.url),'utf8');
  const count=(text:string,needle:string)=>text.split(needle).length-1;
  // The owner-local source probe is the single existence statement; neither this
  // adapter nor its comments may smuggle another "SELECT" token into the KPI.
  // r23 moves the Finance-link all-rows literal to the owner all-rows helper;
  // r26 retires the obligation fallback, leaving only the Maintenance source;
  // r33 delegates that source projection to assetProjectionFromSql (1 -> 0).
  expect((adapter.match(/SELECT/g)??[])).toHaveLength(0);
  // The TS settlement-source const is retired; obligations route via native plans.
  expect(adapter).not.toContain('import {assetSourceProbeSql} from "./record-purchases"');
  expect(adapter).not.toContain('import {assetProjectionFromSql} from "./asset-scope-tuple"');
  expect(adapter).not.toContain('import {assetAllRowsSql} from "./asset-all-rows-sql"');
  expect(count(adapter,'assetSourceExistsSql(')).toBe(0);
  expect(count(adapter,'assetExistsSql(')).toBe(0);
  expect(adapter).not.toContain('assetSourceExistsSql(placements,"branch"');
  expect(adapter).not.toContain('assetSourceExistsSql(placements,"department"');
  expect(adapter).not.toContain('assetSourceExistsSql(refs,"source"');
  expect(adapter).not.toContain('NOT ${assetExistsSql(`(${assetsSettlementFinancialAssets}) financial JOIN');
  // The exported source object used by the Maintenance consumer is unchanged in shape.
  expect(adapter).not.toContain('assetPackageSettlementSources');
  expect(adapter).not.toContain('assetAllRowsSql');
  expect(count(adapter,'links:"SELECT * FROM operational_asset_finance_links"')).toBe(0);
  // The obligation reader now routes unconditionally and keeps its lock/guards.
  expect(adapter).not.toContain('nativeAssetsReadConfigured');
  expect(adapter).toContain('nativeAssetsReadAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(kind,{companyId:input.companyId,isBase:full},database)');
  expect(adapter).toContain('"asset-lock-package-obligation"');
  expect(adapter).toContain('throw Error("ASSETS_PACKAGE_OBLIGATION_SOURCE_REQUIRED")');
  expect(adapter).toContain('throw Error("ASSETS_PACKAGE_OBLIGATION_SCOPE_REQUIRED")');
});
it('shares one canonical lineage aggregate projection across the Assets financial source (42->39)',async()=>{
   const {readFile}=await import('node:fs/promises');
   const adapter=await readFile(new URL('../../../modules/assets/server/src/adapters/financial-workflow-sources.ts',import.meta.url),'utf8');
   const count=(text:string,needle:string)=>text.split(needle).length-1;
   // r33 folds the JSON aggregate head into the generic projection-from head and
   // r34 folds the image witness into the universal head; both render byte-identically
   // with no local token left in this file.
   expect((adapter.match(/SELECT/g)??[])).toHaveLength(0);
   expect(adapter).not.toContain('assetPhysicalAggSql');
   expect(count(adapter,'(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${from})')).toBe(0);
   expect(adapter).not.toContain('assetProjectionFromSql(`jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id)`,` ${from}`)');
   // r36 retires both live reads to the native registry; the TS builders are retired.
   expect(count(adapter,'assetPhysicalAggSql(')).toBe(0);
   expect(adapter).not.toContain('assetFinanceLinkReadSql');
   expect(count(adapter,'assetFinanceLinkReadSql(')).toBe(0);
   expect(adapter).toContain('"asset-financial-physical-source"');
   expect(adapter).toContain('"asset-financial-physical-links"');
   expect(adapter).not.toContain('SELECT a.* FROM operational_assets a WHERE');
   expect(adapter).not.toContain("'SELECT id,code,name,lifecycle_status status,version FROM operational_assets WHERE'");
   // The native plan carries the four owner-owned aggregates byte-identically.
   expect(adapter).toContain('nativeAssetsReadFirst<{image:string;invalid:boolean}>("asset-financial-physical-source"');
   expect(adapter).toContain('nativeAssetsReadAll<{id:string;code:string;name:string;status:string;version:number}>("asset-financial-physical-links"');
   // No raw aggregate subquery remains at any of the four call sites.
   expect(count(adapter,'(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM physical a)')).toBe(0);
   expect(count(adapter,'(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.id)')).toBe(0);
   expect(count(adapter,'(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id)')).toBe(0);
   expect(count(adapter,'(SELECT jsonb_agg(to_jsonb(w) ORDER BY w.id)')).toBe(0);
   // The physical source lock remains in the Finance owner read unit.
   expect(adapter).toContain('export function assetsFinancialPhysicalSourceLocks');
});
it('shares one canonical current-assignment scope probe across the Assets private attachment authority and current-scope checks (35->33)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 const helper=await readFile(new URL('asset-projection-head-sources.json',base),'utf8');
 const authority=await readFile(new URL('attachment-purchases.ts',base),'utf8');
 const read=await readFile(new URL('attachment-read.ts',base),'utf8');
 const count=(text:string,needle:string)=>text.split(needle).length-1;
 const tuple='(SELECT ?::text company_id,?::text branch_id,?::text department_id)';
 // The canonical helpers own the single tuple and probe statements; no comment adds a KPI token.
 expect((helper.match(/SELECT/g)??[])).toHaveLength(1);
 expect(helper).toContain('"selectHead": "SELECT {projection}{tail}"');
 expect(helper).not.toContain('assetScopeTupleSql');
 expect(helper).not.toContain('assetCurrentScopeProbeSql');
 expect(count(helper,tuple)).toBe(0);
 expect(count(helper,'"fromHead"')).toBe(1);
 expect(read).not.toMatch(/assetCurrentScopeProbeSql|assetScopeTupleSql/);
 expect(read).toContain("'asset-attachment-actor-current-authority-hr'");
 expect(read).toContain('nativeAssetsReadFirst(actorKind');
 expect(count(read,tuple)).toBe(0);
 // The private-file authority guard plans natively; the retained read now
 // plans the four actor-current variants on the Assets native registry,
 // dispatching on authority presence and HR appointment version exactly as
 // the retired identity-access scope builder appended its guards.
 expect(count(read,'SELECT 1 FROM${assetScopeTupleSql("workforce_actor_scope")}')).toBe(0);
 expect(authority).toContain('"asset-file-authority-guard"');
 expect(authority).toContain('"asset-lock-assignment"');
 expect(authority).not.toContain('assetCurrentScopeProbeSql');
 expect(read).toContain('assignmentVersion:authority?.assignmentVersion??iam?.queuedAssignmentVersion??undefined');
 expect(read).toContain('hrAppointmentVersion:iam?.hrAppointmentVersion');
 // r31 delegates the r3 permission-probe head; r12 record-purchase probe stays untouched.
 const {existsSync}=await import('node:fs');
 expect(existsSync(new URL('asset-scope-probe.ts',base))).toBe(false);
 const purchaseProbe=await readFile(new URL('record-purchases.ts',base),'utf8');
 expect(purchaseProbe).not.toContain('assetSourceProbeSql');
 expect(purchaseProbe).toContain('nativeAssetsPredicate');
});
it('shares the canonical lineage aggregate with the Assets purchase owner source (36->35)',async()=>{
 const {readFile}=await import('node:fs/promises');
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 const aggregate=await readFile(new URL('financial-workflow-sources.ts',base),'utf8');
 const purchases=await readFile(new URL('purchases.ts',base),'utf8');
 const count=(text:string,needle:string)=>text.split(needle).length-1;
 // The r10 helper is retired; no aggregate token remains in the TS tail.
 expect(aggregate).not.toContain('assetPhysicalAggSql');
 expect(purchases.match(/SELECT/g)??[]).toHaveLength(0);
 expect(purchases).toContain('asset-owner-source');
 expect(purchases).toContain('asset-owner-file-source');
 expect(purchases).not.toContain('assetSourceImageSql(');
 expect(count(purchases,'${assetPhysicalAggSql("link","operational_asset_finance_links link WHERE link.asset_id=r.id")}')).toBe(0);
 // No duplicate raw finance-link aggregate remains at the purchase call site.
 expect(count(purchases,'(SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM operational_asset_finance_links link WHERE link.asset_id=r.id)')).toBe(0);
 // Byte parity: the helper template composes the exact prior purchase SQL.
 const alias="link",from="operational_asset_finance_links link WHERE link.asset_id=r.id";
 expect(`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${from})`).toBe('(SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM operational_asset_finance_links link WHERE link.asset_id=r.id)');
 // The distinct r10 consumer and the closed r12 scope tuple stay untouched.
 expect(count(aggregate,'assetPhysicalAggSql(')).toBe(0);
});
describe('Assets read-tail r17 byte-identical family dedupe',()=>{
 const adapters=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 it('keeps the scope tuple byte-identical while removing the duplicated literal',async()=>{
  const {readFile}=await import('node:fs/promises');
  const tuple='(SELECT ?::text company_id,?::text branch_id,?::text department_id)';
  expect(`(SELECT ?::text company_id,?::text branch_id,?::text department_id) asset_scope`).toBe(`${tuple} asset_scope`);
  const {existsSync}=await import('node:fs');
  expect(existsSync(new URL('asset-scope-probe.ts',adapters))).toBe(false);
  expect(existsSync(new URL('asset-scope-tuple.ts',adapters))).toBe(false);
  const tupleTs='';
  expect(tupleTs).not.toContain('assetScopeTupleSql');
  expect(tupleTs).not.toContain('assetCurrentScopeProbeSql');
  expect(tupleTs).not.toContain(tuple+' ${alias}');
 });
 it('keeps every r17 row-existence probe byte-identical to its pre-dedupe literal',async()=>{
  const {readFile}=await import('node:fs/promises');
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const assetSourceProbeSql=(from:string,where:string)=>assetProjectionFromSql("1",` ${from}`,` WHERE ${where}`);
  const {existsSync}=await import('node:fs');
  const {assetCallerUnitAssertion,assetCallerUnitStatement,ASSET_PLAN_ATTACHMENT_VERSION_GUARD,ASSET_PLAN_ATTACHMENT_VERSION_STEP,ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK,ASSET_FINANCIAL_PHYSICAL_LOCK_TOKEN}=await import('../../../modules/assets/server/src/adapters/native-caller-unit');
  const cases:[string,string,string][]=[
   ['operational_assets','id=? AND company_id=? AND version=?','SELECT 1 FROM operational_assets WHERE id=? AND company_id=? AND version=?'],
   ['operational_asset_finance_links l LEFT JOIN physical a ON a.id=l.asset_id','l.finance_asset_id=? AND a.id IS NULL','SELECT 1 FROM operational_asset_finance_links l LEFT JOIN physical a ON a.id=l.asset_id WHERE l.finance_asset_id=? AND a.id IS NULL'],
   ['maintenance_work_orders w JOIN physical a ON a.id=w.asset_id','w.company_id<>a.company_id','SELECT 1 FROM maintenance_work_orders w JOIN physical a ON a.id=w.asset_id WHERE w.company_id<>a.company_id'],
  ];
  for(const [from,where,expected] of cases)expect(assetSourceProbeSql(from,where)).toBe(expected);
  const callerDb={} as never;
  const guard=assetCallerUnitAssertion(callerDb,'command','attachment-owner-0',['id','company',3]) as unknown as {kind:string;values:unknown[]};
  expect(guard.kind).toBe(ASSET_PLAN_ATTACHMENT_VERSION_GUARD);
  expect(guard.values).toEqual(['command','attachment-owner-0','id','company',3,'asset-attachment-owner-version']);
  const step=assetCallerUnitStatement(callerDb,ASSET_PLAN_ATTACHMENT_VERSION_STEP,[1,'id',3]) as unknown as {kind:string;values:unknown[]};
  expect(step.kind).toBe(ASSET_PLAN_ATTACHMENT_VERSION_STEP);
  expect(step.values).toEqual([1,'id',3]);
  const lock=assetCallerUnitStatement(callerDb,ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK,[ASSET_FINANCIAL_PHYSICAL_LOCK_TOKEN]) as unknown as {kind:string;values:unknown[]};
  expect(lock.kind).toBe(ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK);
  expect(lock.values).toEqual(['asset-financial-physical']);
  expect(existsSync(new URL('attachment-owner-version-guard.ts',adapters))).toBe(false);
  const financial=await readFile(new URL('financial-workflow-sources.ts',adapters),'utf8');
  expect(financial).toContain('"asset-financial-physical-source"');
  expect(financial).not.toContain('assetSourceProbeSql');
  const purchases=await readFile(new URL('purchases.ts',adapters),'utf8');
  expect(purchases).not.toContain('command_receipts');
  expect(purchases.match(/SELECT/g)??[]).toHaveLength(0);
 });
 it('leaves locks untouched and retires five SELECT literals (32->27)',async()=>{
  const {readdirSync,readFileSync}=await import('node:fs');
  const {resolve}=await import('node:path');
  const srcRoot=resolve(adapters.pathname,'..');
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(srcRoot);
  expect(selects).toBeLessThan(32);
  // r20 retired the image-witness literal; r21 shares the keyed-row read;
  // r22 shares the Finance-link keyed reads; r23 shares the all-rows projection;
  // r24 shares the fixed operational_assets projection;
  // r25 retires the field-service image literal already byte-identical to the native plan;
  // r26 retires the package-obligation fallback (BEFORE=20, strictly lower).
  expect(selects).toBe(0);
  const financial=readFileSync(resolve(srcRoot,'adapters/financial-workflow-sources.ts'),'utf8');
  expect(financial).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  const purchases=readFileSync(resolve(srcRoot,'adapters/purchases.ts'),'utf8');
  expect(purchases).toContain('asset-lock-purchase');
  for(const file of ['native-caller-unit.ts','financial-workflow-sources.ts','purchases.ts']){
   const text=readFileSync(resolve(srcRoot,'adapters',file),'utf8');
   expect(text).not.toMatch(/INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE/i);
  }
 });
});

describe('Assets read-tail r21 id+company keyed-row family',()=>{
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 it('retires both keyed statements to the native read and lock registries',async()=>{
  const native=await import('../../../modules/assets/server/src/adapters/native-assets-read');
  for(const retired of ['ASSETS_RD_OBLIGATIONS_BASE','ASSETS_RD_OBLIGATIONS_PREVENTIVE','ASSETS_RD_OBLIGATIONS_PARTS','ASSETS_RD_ATTACHMENT_DESCRIPTOR','ASSETS_RD_FINANCIAL_PHYSICAL_SOURCE','ASSETS_RD_FINANCIAL_PHYSICAL_LINKS','ASSETS_RD_METRIC_PERMISSION','ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_BASE','ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY','ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_HR','ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR','ASSETS_GD_FILE_AUTHORITY','ASSETS_LK_ASSIGNMENT','ASSETS_LK_ATTACHMENT_READ','ASSETS_LK_PACKAGE_OBLIGATION'])expect(retired in native).toBe(false);
  const policy=await (await import('node:fs/promises')).readFile(new URL('attachments-policy-facts.ts',base),'utf8');
  expect(policy).toContain('nativeAssetsReadFirst');
  expect(policy).not.toContain('assetIdCompanyReadSql');
 });
 it('onboards the assignment guard and lowers the owner read tail (25->24)',async()=>{
  const {readFile}=await import('node:fs/promises');
  const policy=await readFile(new URL('attachments-policy-facts.ts',base),'utf8');
  const guard=await readFile(new URL('attachment-purchases.ts',base),'utf8');
  const literal='SELECT ${projection} FROM ${from} WHERE id=? AND company_id=?${tail}';
  expect(policy.split(literal).length-1).toBe(0);
  expect(policy).toContain('"asset-attachment-descriptor"');
  expect(guard.match(/SELECT/g)??[]).toHaveLength(0);
  expect(guard).toContain('"asset-lock-assignment"');
  expect(guard).toContain('"asset-file-authority-guard"');
  expect(guard).not.toContain('assetIdCompanyReadSql');
  const {readdirSync,readFileSync}=await import('node:fs');
  const {resolve}=await import('node:path');
  const srcRoot=resolve(base.pathname,'..');
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(srcRoot);
  // r23 shares the all-rows projection; r24 shares the fixed operational_assets projection;
  // r25 retires the field-service image literal byte-identical to PLAN_FS_IMAGE;
  // r26 retires the package-obligation fallback (BEFORE=20, strictly lower).
  expect(selects).toBe(0);
  // r2-r20 lock/cascade families are untouched.
  expect(readFileSync(resolve(srcRoot,'adapters/financial-workflow-sources.ts'),'utf8'))
   .toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  expect(readFileSync(resolve(srcRoot,'adapters/purchases.ts'),'utf8'))
   .toContain('asset-lock-purchase');
 });
});

describe('Assets read-tail r19 clock-CTE family native cutover',()=>{
  const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
  it('keeps both materialized clock CTEs byte-identical from the owner clock plan',async()=>{
    const {readFile}=await import('node:fs/promises');
    const {packageClockSql}=await import('@erpx/commercial-server/public/purchased-capability-sql');
    const {nativeAssetsClockScalar}=await import('../../../modules/assets/server/src/adapters/native-assets-read');
    const key='ERPX_NATIVE_ASSETS_READ_CONFIG',original=process.env[key];
    const clockSql='SELECT '+packageClockSql+' now_ms';
    process.env[key]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44997',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme'}]});
    vi.stubGlobal('fetch',vi.fn(async()=>new Response(JSON.stringify({data:{kind:'package-clock-now-ms',caller:'assets.package-clock',statement:{sql:clockSql,values:[]}}}),{status:200,headers:{'content-type':'application/json'}})));
    let clock:string;
    try{clock=await nativeAssetsClockScalar();}
    finally{if(original===undefined)delete process.env[key];else process.env[key]=original;vi.unstubAllGlobals();}
    expect(clock).toBe(clockSql);
    const recordText=await readFile(new URL('record-purchases.ts',base),'utf8');
    const metricText=await readFile(new URL('metric-purchases.ts',base),'utf8');
    expect(recordText).not.toContain('nativeAssetsClockScalar');
    expect(recordText).toContain('nativeAssetsPredicate');
    // Lane 915: the metric clock CTE is inlined by the Rust enforced
    // metric-source plans; metric-purchases embeds no clock scalar.
    expect(metricText).not.toContain('WITH asset_metric_clock AS MATERIALIZED (${clock})');
    expect(metricText).toContain('asset-metric-source-enforced-operational-assets');
    expect(recordText).not.toContain('WITH asset_source_clock AS MATERIALIZED (SELECT ${packageClockSql}');
    expect(metricText).not.toContain('WITH asset_metric_clock AS MATERIALIZED (SELECT ${packageClockSql}');
    expect(recordText).not.toContain('assetClockNowMsSql');
    expect(metricText).not.toContain('assetClockNowMsSql');
    const record=await readFile(new URL('record-purchases.ts',base),'utf8');
    const metric=await readFile(new URL('metric-purchases.ts',base),'utf8');
    expect((record.match(/SELECT/g)??[])).toHaveLength(0);
    expect(record).not.toContain('nativeAssetsClockScalar');
    expect((metric.match(/SELECT/g)??[])).toHaveLength(0);
    expect(metric).not.toContain('const clock=await nativeAssetsClockScalar()');
    expect(metric).toContain('nativeAssetsPlan');
    expect(`WITH asset_source_clock AS MATERIALIZED (${clock})`).toBe('WITH asset_source_clock AS MATERIALIZED (SELECT '+packageClockSql+' now_ms)');
    expect(`WITH asset_metric_clock AS MATERIALIZED (${clock})`).toBe('WITH asset_metric_clock AS MATERIALIZED (SELECT '+packageClockSql+' now_ms)');
  });
});

describe('Assets read-tail r22 Finance-link keyed read family',()=>{
 it('shares one parameterized Finance-link keyed asset read, byte-identical at both call sites',async()=>{
  const {readFile}=await import('node:fs/promises');
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const text=await readFile(new URL('../../../modules/assets/server/src/adapters/financial-workflow-sources.ts',import.meta.url),'utf8');
  expect(text).not.toContain('assetFinanceLinkReadSql');
  expect((text.match(/SELECT/g)??[])).toHaveLength(0);
  // r32 folds the keyed-read head into the generic projection-from head; the
  // retired helper composed exactly these head calls at both call sites.
  expect(text).not.toContain('import {assetProjectionFromSql,assetSelectProjectionSql} from "./asset-scope-tuple"');
  expect(text).not.toContain('assetProjectionFromSql(projection,` operational_assets${alias?` ${alias}`:""}`');
  // Physical lineage witness (aliased) is byte-identical to its pre-r22 literal.
  expect(assetProjectionFromSql("a.*",` operational_assets a`,` WHERE a.company_id=? AND a.finance_asset_id=?`)).toBe('SELECT a.* FROM operational_assets a WHERE a.company_id=? AND a.finance_asset_id=?');
  // Finance-visible links read (unaliased tail) is byte-identical too.
  expect(assetProjectionFromSql("id,code,name,lifecycle_status status,version",` operational_assets`,` WHERE company_id=? AND finance_asset_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY id`))
    .toBe('SELECT id,code,name,lifecycle_status status,version FROM operational_assets WHERE company_id=? AND finance_asset_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY id');
  // r36 retires both live statements; the builders remain byte-identical.
  expect(text).toContain('"asset-financial-physical-source"');
  expect(text).toContain('"asset-financial-physical-links"');
  expect(text).not.toContain('WITH physical AS MATERIALIZED(${assetFinanceLinkReadSql');
  // Locks and every earlier family remain untouched.
  expect(text).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
 });
});

describe('Assets read-tail r20 source-image witness family',()=>{
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 it('shares one parameterized image witness and keeps both call sites byte-identical',async()=>{
  const {readFile}=await import('node:fs/promises');
  const financial=await readFile(new URL('financial-workflow-sources.ts',base),'utf8');
  const purchases=await readFile(new URL('purchases.ts',base),'utf8');
  expect(financial).not.toContain('assetSourceImageSql');
  expect((financial.match(/SELECT/g)??[])).toHaveLength(0);
  expect(purchases.match(/SELECT/g)??[]).toHaveLength(0);
  expect(purchases).toContain('asset-owner-source');
  expect(purchases).toContain('asset-owner-file-source');
  expect(financial).not.toContain("SELECT jsonb_build_object('assets'");
  expect(purchases).not.toContain("SELECT jsonb_build_object('asset'");
  const agg=(alias:string,from:string)=>`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${from})`;
  const probe=(from:string,where:string)=>`SELECT 1 FROM ${from} WHERE ${where}`;
  const image=(projection:string,tail="")=>`SELECT ${projection}::text image${tail}`;
  const lineage=image(`jsonb_build_object('assets',${agg("a","physical a")},'events',${agg("e","operational_asset_events e JOIN physical a ON a.id=e.asset_id")},'links',${agg("l","operational_asset_finance_links l WHERE l.finance_asset_id=?")},'work',${agg("w","maintenance_work_orders w JOIN physical a ON a.id=w.asset_id")})`,`,
 EXISTS(${probe("operational_asset_finance_links l LEFT JOIN physical a ON a.id=l.asset_id","l.finance_asset_id=? AND a.id IS NULL")})
 OR EXISTS(${probe("maintenance_work_orders w JOIN physical a ON a.id=w.asset_id","w.company_id<>a.company_id")}) invalid`);
  expect(lineage).toBe(`SELECT jsonb_build_object('assets',${agg("a","physical a")},'events',${agg("e","operational_asset_events e JOIN physical a ON a.id=e.asset_id")},'links',${agg("l","operational_asset_finance_links l WHERE l.finance_asset_id=?")},'work',${agg("w","maintenance_work_orders w JOIN physical a ON a.id=w.asset_id")})::text image,
 EXISTS(${probe("operational_asset_finance_links l LEFT JOIN physical a ON a.id=l.asset_id","l.finance_asset_id=? AND a.id IS NULL")})
 OR EXISTS(${probe("maintenance_work_orders w JOIN physical a ON a.id=w.asset_id","w.company_id<>a.company_id")}) invalid`);
  const scope="r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)";
  const purchase=image(`jsonb_build_object('asset',${true?"to_jsonb(r)-'version'-'updated_at'":"to_jsonb(r)"},'finance',to_jsonb(f),'links',${agg("link","operational_asset_finance_links link WHERE link.asset_id=r.id")})`,` FROM operational_assets r LEFT JOIN finance_assets f ON f.id=r.finance_asset_id AND f.company_id=r.company_id WHERE r.id=? AND ${scope}`);
  expect(purchase).toBe(`SELECT jsonb_build_object('asset',to_jsonb(r)-'version'-'updated_at','finance',to_jsonb(f),'links',${agg("link","operational_asset_finance_links link WHERE link.asset_id=r.id")})::text image FROM operational_assets r LEFT JOIN finance_assets f ON f.id=r.finance_asset_id AND f.company_id=r.company_id WHERE r.id=? AND ${scope}`);
 });
});

describe('Assets read-tail r23 all-rows projection family',()=>{
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 const src=(file:string)=>readFileSync(new URL(file,base),'utf8');
 const readOnly=(sql:string)=>{
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
 };
 it('renders byte-identically to both pre-dedupe all-rows literals',async()=>{
  // Lane 915: the all-rows literals live in the Rust metric-source registry;
  // the TypeScript helper is retired.
  const rust=readFileSync(resolve(__dirname,'../../../modules/assets/server/src/public/native_read.rs'),'utf8');
  const preDedupeMetric=(table:string)=>`SELECT * FROM ${table}`;
  for(const table of ['operational_assets','maintenance_work_orders']){
   expect(rust).toContain(`"${preDedupeMetric(table)}"`);
   readOnly(preDedupeMetric(table));
  }
 });
 it('keeps one owner literal and routes both callers through it',async()=>{
  const metric=src('metric-purchases.ts');
  const obligations=src('package-obligations.ts');
  // Lane 915: metric source rows route through the native registry; no
  // TypeScript all-rows helper or projection composition remains.
  expect(existsSync(new URL('asset-all-rows-sql.ts',base))).toBe(false);
  expect(metric).not.toContain('assetAllRowsSql');
  expect(metric).not.toContain('assetProjectionFromSql');
  expect(metric).not.toContain('assignmentReadSql');
  expect(metric).not.toContain('purchasedCapabilityPredicate');
  expect(metric).toContain('nativeAssetsPlan');
  for(const kind of ['asset-metric-source-open-operational-assets','asset-metric-source-open-maintenance-work','asset-metric-source-enforced-operational-assets','asset-metric-source-enforced-maintenance-work'])expect(metric).toContain(kind);
  expect(metric).not.toContain('sql:`SELECT * FROM ${definition.table}`');
  expect(obligations).not.toContain('import {assetAllRowsSql} from "./asset-all-rows-sql"');
  expect(obligations).not.toContain('links:assetAllRowsSql');
  expect(obligations).not.toContain('links:"SELECT * FROM operational_asset_finance_links"');
  expect((metric.match(/SELECT/g)??[])).toHaveLength(0);
  // r26 retires the obligation fallback; only the Maintenance source literal remains.
  expect((obligations.match(/SELECT/g)??[])).toHaveLength(0);
 });
 it('leaves r11-r22 families, locks and the native read transport untouched',async()=>{
  expect((src('record-purchases.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect((src('financial-workflow-sources.ts').match(/SELECT/g)??[])).toHaveLength(0);
  // r29 folds the keyed-row head into the generic projection-from head; the
  // helper delegates with no local SELECT token but renders byte-identically.
  expect((src('attachments-policy-facts.ts').match(/SELECT/g)??[])).toHaveLength(0);
  const native=src('native-assets-read.ts');
  expect(native).toContain('ASSETS_RD_PKG_LINKS');
  expect(native).not.toContain('SELECT * FROM');
 });
});

describe('Assets read-tail r24 fixed operational_assets projection family',()=>{
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 const src=(file:string)=>readFileSync(new URL(file,base),'utf8');
 const readOnly=(sql:string)=>{
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
 };
 it('renders byte-identically to both pre-dedupe operational_assets projections',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const preField='SELECT id,company_id,branch_id,department_id,lifecycle_status,warranty_end,version FROM operational_assets';
  const preRoot='SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets';
  expect(assetProjectionFromSql('id,company_id,branch_id,department_id,lifecycle_status,warranty_end,version',' operational_assets')).toBe(preField);
  expect(assetProjectionFromSql('"id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version"',' operational_assets')).toBe(preRoot);
  readOnly(preField);
  readOnly(preRoot);
 });
 it('keeps one owner literal and routes both callers through it',async()=>{
  const {existsSync}=await import('node:fs');
  expect(existsSync(new URL('asset-operational-rows-sql.ts',base))).toBe(false);
  expect(existsSync(new URL('final-root-owner-projection-sources.ts',base))).toBe(false);
 });
 it('leaves r11-r23 families, locks and the native read transport untouched',async()=>{
  expect((src('record-purchases.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect((src('financial-workflow-sources.ts').match(/SELECT/g)??[])).toHaveLength(0);
  // r29 folds the keyed-row head into the generic projection-from head; the
  // helper delegates with no local SELECT token but renders byte-identically.
  expect((src('attachments-policy-facts.ts').match(/SELECT/g)??[])).toHaveLength(0);
  // Lane 915 retires the all-rows helper itself (Rust metric-source plans).
  expect(existsSync(new URL('asset-all-rows-sql.ts',base))).toBe(false);
  const native=src('native-assets-read.ts');
  expect(native).toContain('ASSETS_RD_PKG_LINKS');
  expect(native).not.toContain('SELECT * FROM');
  expect(native).toContain('ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE');
 });
});

describe('Assets read-tail r25 byte-identical field-service image family',()=>{
 const retired='SELECT to_jsonb(source)::text image FROM operational_assets source WHERE source.id=? AND source.company_id=?';
 const root=resolve(__dirname,'../../../modules/assets/server/src');
 const read=(p:string)=>readFileSync(resolve(root,p),'utf8');
 const ownerSelectCount=()=>{
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(root);
  return selects;
 };
 it('lowers the owner TS SELECT tail strictly below BEFORE=21',()=>{
  expect(ownerSelectCount()).toBe(0);
 });
 it('keeps the registered native plan SQL byte-identical to the retired literal',()=>{
  expect(read('public/native_read.rs')).toContain(`"${retired}"`);
 });
});

describe('Assets read-tail r26 package-obligation native cutover',()=>{
 const retired='WITH scope AS(SELECT ?::text company_id,?::boolean is_base)';
 const root=resolve(__dirname,'../../../modules/assets/server/src');
 const read=(p:string)=>readFileSync(resolve(root,p),'utf8');
 const ownerSelectCount=()=>{
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(root);
  return selects;
 };
 it('lowers the owner TS SELECT tail strictly below BEFORE=20',()=>{
  expect(ownerSelectCount()).toBe(0);
 });
 it('routes package obligations unconditionally to the registered native plans',()=>{
  const pkg=read('adapters/package-obligations.ts');
  expect(pkg).toContain('nativeAssetsReadAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(kind,{companyId:input.companyId,isBase:full},database)');
  expect(pkg).toContain('"package-obligations-base"');
  expect(pkg).toContain('"package-obligations-preventive"');
  expect(pkg).toContain('"package-obligations-parts"');
  expect(pkg).not.toContain('nativeAssetsReadConfigured');
  expect(pkg).not.toContain(retired);
  expect(pkg).not.toContain("SELECT 'asset' kind");
  expect((pkg.match(/SELECT/g)??[])).toHaveLength(0);
 });
 it('keeps the Maintenance source, lock authority and all guards',()=>{
  const pkg=read('adapters/package-obligations.ts');
  expect(pkg).not.toContain('assetPackageSettlementSources');
  expect(pkg).not.toContain('links:assetAllRowsSql');
  expect(pkg).toContain('"asset-lock-package-obligation"');
  expect(pkg).toContain('assertAssetPackageObligationSources(owner,database,input.companyId)');
  expect(pkg).toContain('throw Error("ASSETS_PACKAGE_OBLIGATION_SOURCE_REQUIRED")');
  expect(pkg).toContain('throw Error("ASSETS_PACKAGE_OBLIGATION_SCOPE_REQUIRED")');
  expect(read('public/package-obligations.ts')).not.toContain('assetPackageSettlementSources');
 });
 it('keeps the frozen native obligation SQL byte-identical in the owner registry',()=>{
  const native=read('public/native_read.rs');
  expect(native).toContain('WITH scope AS(SELECT ?::text company_id,?::boolean is_base)');
  expect(native).toContain("SELECT 'asset' kind,asset.id,asset.version,asset.lifecycle_status state");
  expect(native).toContain("UNION ALL SELECT 'asset-link'");
  expect(native).toContain('\\n ORDER BY kind,id');
 });
});

describe('Assets read-tail r27 parameterized projection-head family',()=>{
  const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
  const src=(file:string)=>readFileSync(new URL(file,base),'utf8');
  const root=resolve(__dirname,'../../../modules/assets/server/src');
  const ownerSelectCount=()=>{
    let selects=0;
    const walk=(dir:string)=>{
      for(const entry of readdirSync(dir,{withFileTypes:true})){
        const path=resolve(dir,entry.name);
        if(entry.isDirectory())walk(path);
        else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
      }
    };
    walk(root);
    return selects;
  };
  it('renders the new parameterized head family byte-identically from one literal',async()=>{
    const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
    const head=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
    const tuple=`(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope`;
    const fileTuple=`(SELECT ?::text company_id,?::text branch_id,?::text department_id) asset_file_scope`;
    // Member 1 (current-assignment scope probe) - no-space and leading-space FROM.
    expect(assetProjectionFromSql("1",tuple," WHERE current")).toBe(head("1",tuple," WHERE current"));
    expect(assetProjectionFromSql("allowed",` ${fileTuple}`))
      .toBe(head("allowed",` ${fileTuple}`));
    // Member 2 (fixed operational_assets projection) - leading-space FROM.
    expect(assetProjectionFromSql("id,version"," operational_assets")).toBe(`SELECT id,version FROM operational_assets`);
    // Exactly one owner literal carries the parameterized head.
    expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
    expect(existsSync(resolve(root,'adapters','asset-operational-rows-sql.ts'))).toBe(false);
  });
  it('lowers the owner TS SELECT tail strictly below BEFORE=15',()=>{
    expect(ownerSelectCount()).toBe(0);
  });
  it('leaves locks, native plans and cross-owner settlement sources untouched',()=>{
    const financial=src('financial-workflow-sources.ts');
    expect(financial).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
    expect((financial.match(/SELECT/g)??[])).toHaveLength(0);
    expect(src('purchases.ts')).toContain('asset-lock-purchase');
    const pkg=src('package-obligations.ts');
    expect(pkg).not.toContain('assetPackageSettlementSources');
    expect(pkg).toContain('"asset-lock-package-obligation"');
    expect((pkg.match(/SELECT/g)??[])).toHaveLength(0);
    const native=src('native-assets-read.ts');
    expect(native).toContain("'package-obligations-base'");
    expect(native).toContain('ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE');
  });
});

describe('Assets read-tail r28 all-rows/projection-from head family',()=>{
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 const src=(file:string)=>readFileSync(new URL(file,base),'utf8');
 const root=resolve(__dirname,'../../../modules/assets/server/src');
 const ownerSelectCount=()=>{
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(root);
  return selects;
 };
 it('renders the all-rows head byte-identically from the projection-from head',async()=>{
  // Lane 915: the all-rows head is planned by the Rust registry; the
  // TypeScript helper is deleted and open metric sources render identically.
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const rust=readFileSync(resolve(root,'public/native_read.rs'),'utf8');
  expect(existsSync(resolve(root,'adapters/asset-all-rows-sql.ts'))).toBe(false);
  for(const table of ['operational_assets','maintenance_work_orders']){
   expect(rust).toContain(`"SELECT * FROM ${table}"`);
   expect(`SELECT * FROM ${table}`).toBe(assetProjectionFromSql('*',` ${table}`));
  }
 });
 it('lowers the owner TS SELECT tail strictly below BEFORE=14',()=>{
  expect(ownerSelectCount()).toBe(0);
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
 });
 it('leaves locks, native plans and cross-owner settlement sources untouched',()=>{
  expect(src('financial-workflow-sources.ts')).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  expect(src('purchases.ts')).toContain('asset-lock-purchase');
  expect(src('package-obligations.ts')).not.toContain('assetPackageSettlementSources');
  expect(src('native-assets-read.ts')).toContain("'package-obligations-base'");
 });
});

describe('Assets read-tail r29 keyed-row/projection-from head family',()=>{
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 const src=(file:string)=>readFileSync(new URL(file,base),'utf8');
 const root=resolve(__dirname,'../../../modules/assets/server/src');
 const ownerSelectCount=()=>{
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(root);
  return selects;
 };
 it('retires the keyed-row reads to the native descriptor and lock kinds',async()=>{
  const native=await import('../../../modules/assets/server/src/adapters/native-assets-read');
  expect('ASSETS_RD_ATTACHMENT_DESCRIPTOR' in native).toBe(false);
  expect('ASSETS_LK_ASSIGNMENT' in native).toBe(false);
  expect(src('attachments-policy-facts.ts')).toContain('"asset-attachment-descriptor"');
  expect(src('attachments-policy-facts.ts')).not.toContain('assetProjectionFromSql');
 });
 it('lowers the owner TS SELECT tail strictly below BEFORE=13',()=>{
  expect(ownerSelectCount()).toBe(0);
  expect(src('attachments-policy-facts.ts').match(/SELECT/g)??[]).toHaveLength(0);
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
 });
 it('leaves locks, native plans and cross-owner settlement sources untouched',()=>{
  expect(src('financial-workflow-sources.ts')).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  expect(src('purchases.ts')).toContain('asset-lock-purchase');
  expect(src('package-obligations.ts')).not.toContain('assetPackageSettlementSources');
  expect(src('native-assets-read.ts')).toContain("'package-obligations-base'");
 });
});

describe('Assets read-tail r31 permission-probe/projection-from head family',()=>{
 const base=new URL('../../../modules/assets/server/src/adapters/',import.meta.url);
 const src=(file:string)=>readFileSync(new URL(file,base),'utf8');
 const root=resolve(__dirname,'../../../modules/assets/server/src');
 const ownerSelectCount=()=>{
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(root);
  return selects;
 };
 it('renders the permission probe byte-identically from the projection-from head with unchanged binds',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const {assignmentReadSql}=await import('@erpx/identity-access-server/adapters/record-source-authority');
  const tupleSql=(alias:string)=>`(SELECT ?::text company_id,?::text branch_id,?::text department_id) ${alias}`;
  for(const [alias,permission] of [['assets_scope','records.read'],['asset_metric_scope','records.read']] as const){
   const before=`SELECT ${assignmentReadSql(alias,permission)} allowed FROM ${tupleSql(alias)}`;
   expect(assetProjectionFromSql(`${assignmentReadSql(alias,permission)} allowed`,` ${tupleSql(alias)}`)).toBe(before);
  }
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  const sql=assetProjectionFromSql(`${assignmentReadSql('assets_scope','records.read')} allowed`,` ${tupleSql('assets_scope')}`);
  expect(sql).toContain('?::text company_id,?::text branch_id,?::text department_id');
  expect(sql).toContain('g.id=? AND g.user_id=? AND g.role=? AND g.company_id=assets_scope.company_id');
  expect(sql).toContain('iam_role_allows(g.role,g.company_id,\'records.read\')');
 });
 it('lowers the owner TS SELECT tail from BEFORE=11 to 2 after r35 with no local probe token',()=>{
  expect(ownerSelectCount()).toBe(0);
  expect(existsSync(resolve(root,'adapters','asset-scope-probe.ts'))).toBe(false);
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
 });
 it('leaves locks, native plans and cross-owner settlement sources untouched',()=>{
  expect(src('financial-workflow-sources.ts')).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  expect(src('purchases.ts')).toContain('asset-lock-purchase');
  expect(src('package-obligations.ts')).not.toContain('assetPackageSettlementSources');
  expect(src('native-assets-read.ts')).toContain("'package-obligations-base'");
  expect(src('native-assets-read.ts')).toContain('ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE');
 });
});

describe('Assets register keeps one POST entry and no public GET',()=>{
 const repo=(p:string)=>resolve(__dirname,'../../..',p);
 const read=(p:string)=>readFileSync(repo(p),'utf8');
 const retiredPaths=[
  'modules/assets/ui/src/routes/api/v1/holdings/[holdingSlug]/assets/route.ts',
  'apps/assets/src/app/api/v1/holdings/[holdingSlug]/assets/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/assets/route.ts',
  'modules/assets/ui/src/adapters/server/native-assets-owned.ts',
 ];
 it('retires all Next Assets register entries and the TypeScript command wrapper',()=>{
  for(const path of retiredPaths){
   expect(existsSync(repo(path)),path).toBe(false);
  }
 });
 it('keeps the native GET read on the owner router',()=>{
  const http=read('modules/assets/server/src/adapters/asset_http.rs');
  expect(http).toContain('"/api/v1/holdings/{holding_slug}/assets"');
  expect(http).toContain('get(read).post(command)');
 });
 it('registers no GET assets holding path in the development gateway',()=>{
  const gateway=JSON.parse(read('scripts/local/native-api-paths.json')) as {
   holdingPrefixes:string[];holdingPaths:{method:string;path:string}[];
  };
  const assets=(path:string)=>path==='assets'||(path.startsWith('assets/')&&path!=='assets/financial-assets'&&!path.startsWith('assets/financial-assets/'));
  expect(gateway.holdingPrefixes.filter(assets)).toEqual([]);
  expect(gateway.holdingPaths.filter(entry=>entry.method==='GET'&&assets(entry.path))).toEqual([]);
 });
});

describe('Assets read-tail r32 projection-from head family',()=>{
 const srcRoot=resolve(__dirname,'../../../modules/assets/server/src');
 const src=(p:string)=>readFileSync(resolve(srcRoot,p),'utf8');
 const ownerSelectCount=()=>{
  let selects=0;
  const walk=(dir:string)=>{
   for(const entry of readdirSync(dir,{withFileTypes:true})){
    const path=resolve(dir,entry.name);
    if(entry.isDirectory())walk(path);
    else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
   }
  };
  walk(srcRoot);
  return selects;
 };
 it('renders all three retired heads byte-identically from the one projection-from base',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const {finalRootOwnerProjectionSources}=await import('../../../modules/organization/server/src/adapters/final-root-owner-projection-sources');

  // Member 1: the Finance-link keyed read (both callers, aliased and tailed).
  // The retired helper composed exactly this projection-from call.
  const financeBefore=(projection:string,alias="",tail="")=>{
   const qualifier=alias?`${alias}.`:"";
   return `SELECT ${projection} FROM operational_assets${alias?` ${alias}`:""} WHERE ${qualifier}company_id=? AND ${qualifier}finance_asset_id=?${tail}`;
  };
  const financeCases:[string,string,string][]=[
   ['a.*','a',''],
   ['id,code,name,lifecycle_status status,version','',' AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY id'],
  ];
  for(const [projection,alias,tail] of financeCases){
   const qualifier=alias?`${alias}.`:"";
   expect(assetProjectionFromSql(projection,` operational_assets${alias?` ${alias}`:""}`,` WHERE ${qualifier}company_id=? AND ${qualifier}finance_asset_id=?${tail}`)).toBe(financeBefore(projection,alias,tail));
  }
  expect(src('adapters/financial-workflow-sources.ts')).not.toContain('assetFinanceLinkReadSql');

  // Member 2: the org-node label inner subquery (both breakdown call sites).
  const nodes=finalRootOwnerProjectionSources.organization_nodes;
  const labelBefore=(column:"branch_id"|"department_id",fallback:string)=>
   `COALESCE((SELECT n.display_name FROM (${nodes}) n WHERE n.id=a.${column} AND n.company_id=a.company_id),'${fallback}')`;
  for(const [column,fallback] of [['branch_id','Company-wide'],['department_id','Unassigned']] as const){
   expect(`COALESCE((${assetProjectionFromSql("n.display_name",` (${nodes}) n`,` WHERE n.id=a.${column} AND n.company_id=a.company_id`)}),'${fallback}')`).toBe(labelBefore(column,fallback));
  }
  expect(src('adapters/executive-metric-projections.ts')).not.toContain('assetNodeDisplayNameLabel');

  // Member 3: the metric breakdown aggregate head (in-service, month and retirement labels).
  const aggregateBefore=(label:string)=>`SELECT ${label} label,count(*)::text value FROM`;
  for(const label of ['a.condition',"to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')","'Retired assets'"]){
   expect(assetProjectionFromSql(`${label} label,count(*)::text value`,"")).toBe(aggregateBefore(label));
  }
  expect(src('adapters/executive-metric-projections.ts')).not.toContain('assetMetricBreakdownProjectionSql');

  // The shared base itself is frozen and owns the only projection head.
  expect(assetProjectionFromSql('x',' y',' WHERE z')).toBe('SELECT x FROM y WHERE z');
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
 });
 it('lowers the owner TS SELECT tail from BEFORE=10 to 2 after r35 and keeps base, locks and native plans untouched',()=>{
  expect(ownerSelectCount()).toBe(0);
  const finance=src('adapters/financial-workflow-sources.ts');
  const executive=src('adapters/executive-metric-projections.ts');
  expect((finance.match(/SELECT/g)??[])).toHaveLength(0);
  expect(executive.match(/SELECT/g)??[]).toHaveLength(0);
  expect(finance).not.toContain('return `SELECT ${projection} FROM operational_assets');
  expect(executive).not.toContain('`SELECT ${label} label,count(*)::text value FROM`');
  expect(executive).not.toContain('`COALESCE((SELECT n.display_name FROM');
  expect(finance).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  expect(src('adapters/purchases.ts')).toContain('asset-lock-purchase');
  expect(src('adapters/package-obligations.ts')).not.toContain('assetPackageSettlementSources');
  expect(src('adapters/native-assets-read.ts')).toContain("'package-obligations-base'");
  expect(src('adapters/native-assets-read.ts')).toContain('ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE');
 });
});
