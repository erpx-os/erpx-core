import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {describe,it,expect,vi} from 'vitest';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
vi.mock('server-only',()=>({}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'acme.example.com',cookie:'__Host-erpx-product=session',origin:'https://acme.example.com'})}));
import {createNativeQualityReader} from '../../../modules/quality/ui/src/adapters/server/native-quality';
import {createNativeQualityWorkContextReader} from '../../../modules/quality/ui/src/adapters/server/native-quality-context-read';
import {qualityHistorySessionKey,mergeQualityHistory,beginQualityHistoryRequest,finishQualityHistoryRequest} from '../../../modules/quality/ui/src/lib/quality-cancellation-history';
import {QualityCancellationHistory} from '../../../modules/quality/ui/src/components/quality-cancellation-history';
import {canonicalDestinationLinks} from '@erpx/work-projection-ui/lib/destination-links';

const config=(overrides:Record<string,unknown>={})=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44991',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme'}],
  ...overrides,
});
const incoming=(overrides:Record<string,string>={})=>new Headers({
  host:'acme.example.com',
  cookie:'__Host-erpx-product=session',
  origin:'https://acme.example.com',
  'x-erpx-context-company':'company',
  'x-erpx-context-assignment':'quality-assignment',
  'x-erpx-context-revision':'7',
  'x-erpx-context-assignment-version':'3',
  ...overrides,
});
const decision={canInspect:false,canRelease:true,canCancel:false,canReviewCancellation:false,canDisposition:false};
const hold={
  id:'hold-a',companyId:'company',branchId:'branch',warehouseId:'warehouse',productId:'product',lotId:'lot-1',
  reason:'Damaged packaging requires independent review',dueDate:'2026-11-10',status:'awaiting_release',
  createdBy:'maker',lastInspector:'inspector',lastResult:'pass',releasedBy:null,releaseReason:null,releasedAt:null,
  version:2,createdAt:1,updatedAt:2,specId:'spec-1',specVersion:2,quantityScope:'partial',heldQuantityMilli:1000,
  sourceType:'goods_receipt',sourceId:'receipt-1',cancelRequestedBy:null,cancelReason:null,cancelledBy:null,
  cancelledAt:null,dispositionKind:null,dispositionReason:null,dispositionRequestedBy:null,dispositionCountId:null,
  dispositionQuantityMilli:null,disposedBy:null,disposedAt:null,inspectionCount:1,productName:'Packaged goods',
  productUnit:'carton',trackingMode:'lot',warehouseName:'Main warehouse',lotCode:'LOT-1',serialNumber:null,
  expiryDate:'2027-01-01',eligibleCount:2,decision,nextAction:'Approve release of the passing inspection',
};
const stock={warehouseId:'warehouse',productId:'product',quantityMilli:2000,version:4,
  productName:'Packaged goods',trackingMode:'lot',warehouseName:'Main warehouse'};
const lot={id:'lot-1',warehouseId:'warehouse',productId:'product',quantityMilli:1000,balanceVersion:3,
  productName:'Packaged goods',warehouseName:'Main warehouse',trackingMode:'lot',lotCode:'LOT-1',
  serialNumber:null,expiryDate:'2027-01-01',qualityHeld:false};
const product={id:'product',sku:'SKU-1',name:'Packaged goods'};
const specification={id:'spec-1',productId:'product',name:'Receiving limits',status:'active',version:2,
  sku:'SKU-1',productName:'Packaged goods'};
const metric={id:'metric-weight',specId:'spec-1',code:'weight',label:'Weight',unit:'kg',minimum:'9.9',
  maximum:'10.1',ordinal:0};
const workspace={holds:[hold],stock:[stock],lots:[lot],products:[product],specifications:[specification],
  specMetrics:[metric],canHold:true,canManageSpecs:true};
const detail={
  hold,inspections:[{id:'inspection-1',holdId:'hold-a',reviewedVersion:1,result:'pass',
    evidence:'Independent inspection evidence',inspectedBy:'inspector',createdAt:1,specId:null,specVersion:null}],
  measurements:[{id:'measurement-1',inspectionId:'inspection-1',metricId:'metric-weight',
    code:'weight',label:'Weight',unit:'kg',minimum:'9.9',maximum:'10.1',measuredValue:'10.0',
    passed:true,ordinal:0}],
  cancellations:[{id:'cancel-1',holdId:'hold-a',version:1,action:'request',
    reason:'Mistaken scope',actorId:'maker',createdAt:0}],
  dispositions:[],specMetrics:[metric],alerts:[],
};
const receipt={id:'hold-a',holdId:'hold-a',cancellationId:'quality-cancel-http',status:'cancel_pending',version:2};
const ok=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});

describe('native Quality transport',()=>{
 it('resets sessions by selected context and never treats an empty continuation as completion',()=>{
  expect(qualityHistorySessionKey('hold-a','company-a:assignment-a:1')).not.toBe(qualityHistorySessionKey('hold-a','company-b:assignment-b:1'));
  expect(qualityHistorySessionKey('hold-a','company-a:assignment-a:1')).not.toBe(qualityHistorySessionKey('hold-a','company-a:assignment-a:2'));
  const revision=`qch1:${'a'.repeat(64)}`;
  const item={id:'cancel-1',holdId:'hold-a',version:7,action:'request' as const,reason:'Incorrect scope',actorId:'maker',createdAt:1};
  const current={items:[item],nextBefore:7,headVersion:9,historyRevision:revision};
  const first=QualityCancellationHistory({holdId:'hold-a',endpoint:'/quality/hold-a/cancellations',initialPage:current,contextResetKey:'company-a:assignment-a:1'});
  const switched=QualityCancellationHistory({holdId:'hold-a',endpoint:'/quality/hold-a/cancellations',initialPage:current,contextResetKey:'company-b:assignment-b:1'});
  expect(first.key).not.toBe(switched.key);
  const samePage=QualityCancellationHistory({holdId:'hold-a',endpoint:'/quality/hold-a/cancellations',initialPage:{...current,items:[...current.items]},contextResetKey:'company-a:assignment-a:1'});
  expect(first.key).toBe(samePage.key);
  const changedPage=QualityCancellationHistory({holdId:'hold-a',endpoint:'/quality/hold-a/cancellations',initialPage:{...current,historyRevision:`qch1:${'b'.repeat(64)}`},contextResetKey:'company-a:assignment-a:1'});
  expect(first.key).not.toBe(changedPage.key);
  const slot:{current:AbortController|null}={current:null}, a=new AbortController(), b=new AbortController();
  expect(beginQualityHistoryRequest(slot,a)).toBe(true);
  expect(beginQualityHistoryRequest(slot,b)).toBe(false);
  finishQualityHistoryRequest(slot,b);expect(slot.current).toBe(a);
  finishQualityHistoryRequest(slot,a);expect(beginQualityHistoryRequest(slot,b)).toBe(true);
  expect(mergeQualityHistory(current,{...current,items:[],nextBefore:null})).toBeNull();
  expect(mergeQualityHistory(current,{...current,items:[{...item,id:'cancel-2',version:5}],nextBefore:null,historyRevision:`qch1:${'b'.repeat(64)}`})).toBeNull();
  expect(mergeQualityHistory(current,{...current,items:[{...item,version:5}],nextBefore:null})).toBeNull();
  expect(mergeQualityHistory(current,{...current,items:[{...item,id:'cancel-2',version:5}],nextBefore:null})?.items.map(x=>x.version)).toEqual([7,5]);
 });
 it('preserves an authenticated history cursor and rejects inconsistent pages',async()=>{
  const revision=`qch1:${'a'.repeat(64)}`;
  const item={id:'cancel-1',holdId:'hold-a',version:7,action:'request',reason:'Incorrect scope',actorId:'maker',createdAt:1};
  const transport=vi.fn().mockResolvedValue(ok({data:{items:[item],nextBefore:7,headVersion:9,historyRevision:revision}}));
  const client=createNativeQualityReader(config(),transport);
  await expect(client.cancellationHistory(incoming(),'acme','hold-a')).resolves.toMatchObject({items:[item],nextBefore:7,headVersion:9,historyRevision:revision});
  const [method,url,headers]=transport.mock.calls[0];
  expect(method).toBe('GET');expect(url.pathname).toBe('/api/v1/holdings/acme/quality/hold-a/cancellations');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');expect(headers.get('x-erpx-context-company')).toBe('company');
  transport.mockResolvedValueOnce(ok({data:{items:[{...item,id:'cancel-2',version:5}],nextBefore:null,headVersion:9,historyRevision:revision}}));
  await client.cancellationHistory(incoming(),'acme','hold-a',{before:7,head:9,revision});
  expect(transport.mock.calls[1][1].searchParams.get('before')).toBe('7');
  expect(transport.mock.calls[1][1].searchParams.get('revision')).toBe(revision);
  transport.mockResolvedValueOnce(ok({data:{items:[item],nextBefore:null,headVersion:10,historyRevision:revision}}));
  await expect(client.cancellationHistory(incoming(),'acme','hold-a',{before:7,head:9,revision})).rejects.toMatchObject({code:'NATIVE_QUALITY_RESPONSE_INVALID'});
  transport.mockResolvedValueOnce(ok({data:{items:[],nextBefore:null,headVersion:9,historyRevision:revision}}));
  await expect(client.cancellationHistory(incoming(),'acme','hold-a',{before:7,head:9,revision})).rejects.toMatchObject({code:'NATIVE_QUALITY_RESPONSE_INVALID'});
  await expect(client.cancellationHistory(incoming(),'acme','hold-a',{before:-0,head:9,revision})).rejects.toMatchObject({code:'NATIVE_QUALITY_REQUEST_INVALID'});
 });
 it('retains signed historic versions independently of the current hold version',async()=>{
  const revision=`qch1:${'a'.repeat(64)}`;
  const item={id:'later',holdId:'hold-a',version:12,action:'request',reason:'Historic',actorId:'maker',createdAt:1};
  const transport=vi.fn().mockResolvedValueOnce(ok({data:{items:[item,{...item,id:'zero',version:0}],nextBefore:0,headVersion:9,historyRevision:revision}}))
   .mockResolvedValueOnce(ok({data:{items:[{...item,id:'negative',version:-3}],nextBefore:null,headVersion:9,historyRevision:revision}}));
  const client=createNativeQualityReader(config(),transport);
  await expect(client.cancellationHistory(incoming(),'acme','hold-a')).resolves.toMatchObject({nextBefore:0,items:[{version:12},{version:0}]});
  await expect(client.cancellationHistory(incoming(),'acme','hold-a',{before:0,head:9,revision})).resolves.toMatchObject({items:[{version:-3}]});
  expect(transport.mock.calls[1][1].searchParams.get('before')).toBe('0');
 });
 it('forwards the configured Holding and current session to the workspace read',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:workspace}));
  const client=createNativeQualityReader(config(),transport);
  const result=await client.workspace(incoming(),'acme');
  expect(result.holds[0]).toMatchObject({id:'hold-a',status:'awaiting_release',decision:{canRelease:true},
    productName:'Packaged goods',warehouseName:'Main warehouse',trackingMode:'lot',lotCode:'LOT-1',
    expiryDate:'2027-01-01',eligibleCount:2,specId:'spec-1',specVersion:2,
    quantityScope:'partial',heldQuantityMilli:1000,sourceType:'goods_receipt'});
  expect(result.stock[0]).toMatchObject({warehouseId:'warehouse',productId:'product',quantityMilli:2000,
    version:4,warehouseName:'Main warehouse',trackingMode:'lot'});
  expect(result.lots[0]).toMatchObject({id:'lot-1',balanceVersion:3,qualityHeld:false,lotCode:'LOT-1'});
  expect(result.products[0]).toEqual({id:'product',sku:'SKU-1',name:'Packaged goods'});
  expect(result.specifications[0]).toMatchObject({id:'spec-1',productId:'product',status:'active',
    version:2,sku:'SKU-1',productName:'Packaged goods'});
  expect(result.specMetrics[0]).toMatchObject({id:'metric-weight',specId:'spec-1',minimum:'9.9',maximum:'10.1'});
  expect(result.canHold).toBe(true);expect(result.canManageSpecs).toBe(true);
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/quality');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('quality-assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(body).toBeUndefined();
 });

 it('reads detail by id and exposes the native decision and inspection history',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:detail}));
  const client=createNativeQualityReader(config(),transport);
  const result=await client.detail(incoming({'x-erpx-workspace-branch':'bangkok'}),'acme','hold-a');
  expect(result.hold.decision.canRelease).toBe(true);
  expect(result.inspections[0]).toMatchObject({id:'inspection-1',result:'pass'});
  expect(result.cancellations[0]).toMatchObject({action:'request',version:1});
  const [method,url,headers]=transport.mock.calls[0];
  expect(method).toBe('GET');
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/quality/hold-a');
  expect(headers.get('x-erpx-workspace-branch')).toBe('bangkok');
 });

 it('sends one keyed acknowledgement with origin and validates the exact owner receipt',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:{id:'alert-a',version:2,acknowledgedBy:'manager'}}));
  const client=createNativeQualityReader(config(),transport);
  const result=await client.acknowledgeAlert(incoming({'x-erpx-workspace-branch':'bangkok'}),'acme','alert-a',{
    expectedVersion:1,reason:'Quality manager accepted the escalation',
  },'quality-alert-ack');
  expect(result).toEqual({id:'alert-a',version:2,acknowledgedBy:'manager'});
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('POST');
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/quality/alert-a/acknowledge');
  expect(headers.get('origin')).toBe('https://acme.example.com');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('quality-assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('x-erpx-workspace-branch')).toBe('bangkok');
  expect(headers.get('idempotency-key')).toBe('quality-alert-ack');
  expect(headers.get('content-type')).toBe('application/json');
  expect(JSON.parse(body)).toEqual({expectedVersion:1,reason:'Quality manager accepted the escalation'});
  for(const value of [null,{id:'alert-a',version:2},{id:'alert-a',version:0,acknowledgedBy:'manager'},{id:'alert-a',version:2,acknowledgedBy:''}]) {
   transport.mockResolvedValueOnce(ok({data:value}));
   await expect(client.acknowledgeAlert(incoming(),'acme','alert-a',{},'quality-alert-bad')).rejects.toMatchObject({code:'NATIVE_QUALITY_RESPONSE_INVALID'});
  }
 });

 it('sends one keyed cancellation with origin and returns the owner acknowledgement',async()=>{
  const transport=vi.fn().mockResolvedValue(ok({data:receipt}));
  const client=createNativeQualityReader(config(),transport);
  const result=await client.cancel(incoming({'x-erpx-workspace-branch':'bangkok','x-erpx-workspace-department':'inspection'}),'acme','hold-a',{
    expectedVersion:1,action:'request',reason:'Incorrect receiving hold',
  },'quality-cancel-http');
  expect(result).toEqual(receipt);
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('POST');
  expect(url.toString()).toBe('http://127.0.0.1:44991/api/v1/holdings/acme/quality/hold-a/cancel');
  expect(headers.get('origin')).toBe('https://acme.example.com');
  expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
  expect(headers.get('x-erpx-context-company')).toBe('company');
  expect(headers.get('x-erpx-context-assignment')).toBe('quality-assignment');
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(headers.get('x-erpx-workspace-branch')).toBe('bangkok');
  expect(headers.get('x-erpx-workspace-department')).toBe('inspection');
  expect(headers.get('idempotency-key')).toBe('quality-cancel-http');
  expect(headers.get('content-type')).toBe('application/json');
  expect(JSON.parse(body)).toEqual({expectedVersion:1,action:'request',reason:'Incorrect receiving hold'});
 });

 it('forwards missing or mismatched selected context to the owner without inventing authority',async()=>{
  const transport=vi.fn().mockResolvedValue(new Response(
    JSON.stringify({error:{code:'WORK_CONTEXT_CHANGED',message:'Reload and review.'}}),
    {status:409,headers:{'content-type':'application/json'}},
  ));
  const client=createNativeQualityReader(config(),transport);
  const selected=incoming({'x-erpx-context-company':'other-company'});
  selected.delete('x-erpx-context-assignment');
  selected.delete('x-erpx-context-assignment-version');
  await expect(client.cancel(selected,'acme','hold-a',{
    expectedVersion:1,action:'request',reason:'Incorrect receiving hold',
  },'quality-cancel-http')).rejects.toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
  const [, , headers, body]=transport.mock.calls[0];
  expect(headers.get('x-erpx-context-company')).toBe('other-company');
  expect(headers.get('x-erpx-context-assignment')).toBeNull();
  expect(headers.get('x-erpx-context-assignment-version')).toBeNull();
  expect(headers.get('x-erpx-context-revision')).toBe('7');
  expect(headers.get('idempotency-key')).toBe('quality-cancel-http');
  expect(JSON.parse(body)).toEqual({expectedVersion:1,action:'request',reason:'Incorrect receiving hold'});
 });

 it('surfaces a bounded owner error with its status, code and message',async()=>{
  const transport=vi.fn().mockResolvedValue(new Response(
    JSON.stringify({error:{code:'QUALITY_CANCELLATION_CONFLICT',message:'The saved Quality cancellation differs from this request.'}}),
    {status:409,headers:{'content-type':'application/json'}},
  ));
  const client=createNativeQualityReader(config(),transport);
  await expect(client.cancel(incoming(),'acme','hold-a',{
    expectedVersion:1,action:'approve',reason:'Independent review',
  },'quality-cancel-http')).rejects.toMatchObject({
    code:'QUALITY_CANCELLATION_CONFLICT',status:409,
    message:'The saved Quality cancellation differs from this request.',
  });
 });

 it('rejects an unknown host or slug before transport and refuses malformed responses',async()=>{
  const client=createNativeQualityReader(config(),vi.fn());
  await expect(client.workspace(incoming({host:'evil.example.com'}),'acme'))
    .rejects.toMatchObject({code:'NATIVE_QUALITY_AUTHORITY_INVALID'});
  await expect(client.workspace(incoming(),'other'))
    .rejects.toMatchObject({code:'NATIVE_QUALITY_AUTHORITY_INVALID'});
  const malformed=createNativeQualityReader(config(),vi.fn().mockResolvedValue(
    ok({data:{...workspace,holds:[{...hold,decision:{...decision,canRelease:'yes'}}]}}),
  ));
  await expect(malformed.workspace(incoming(),'acme'))
    .rejects.toMatchObject({code:'NATIVE_QUALITY_RESPONSE_INVALID'});
 });

 it('rejects reserved loopback ports, insecure origins and a missing command key',async()=>{
  expect(()=>createNativeQualityReader(config({privateBaseUrl:'http://127.0.0.1:3100'}),vi.fn())).toThrow();
  expect(()=>createNativeQualityReader(config({privateBaseUrl:'http://10.0.0.1:44991'}),vi.fn())).toThrow();
  expect(()=>createNativeQualityReader(config({
    holdings:[{origin:'http://acme.example.com',holdingSlug:'acme'}],
  }),vi.fn())).toThrow();
  const transport=vi.fn();
  const client=createNativeQualityReader(config(),transport);
  await expect(client.cancel(incoming(),'acme','hold-a',{},
    '')).rejects.toMatchObject({code:'COMMAND_KEY_REQUIRED'});
  expect(transport).not.toHaveBeenCalled();
 });

 it('keeps the canonical workspace wire exact and free of destination presentation',async()=>{
  const wire={data:workspace};
  const transport=vi.fn().mockResolvedValue(ok(wire));
  const client=createNativeQualityReader(config(),transport);
  const result=await client.workspace(incoming(),'acme');
  expect(Object.keys(result).sort()).toEqual(['canHold','canManageSpecs','holds','lots','products','specMetrics','specifications','stock']);
  expect(canonicalDestinationLinks(wire)).toEqual(wire);
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('GET');expect(url.pathname).toBe('/api/v1/holdings/acme/quality');
  expect(url.search).toBe('');expect(headers.get('host')).toBe('acme.example.com');
  expect(body).toBeUndefined();
 });

 it('reads the public detail wire and ignores private metric aliases',async()=>{
  const wire={data:detail};
  const transport=vi.fn().mockResolvedValue(ok(wire));
  const client=createNativeQualityReader(config(),transport);
  const result=await client.detail(incoming(),'acme','hold-a');
  expect(Object.keys(result).sort()).toEqual(['alerts','cancellations','dispositions','hold','inspections','measurements','specMetrics']);
  expect(result.specMetrics).toEqual([metric]);
  expect(canonicalDestinationLinks(wire)).toEqual(wire);
  const aliases={...metric,minimumValue:'9.9',maximumValue:'10.1'};
  const privateClient=createNativeQualityReader(config(),vi.fn().mockResolvedValue(ok({data:{...detail,specMetrics:[aliases]}})));
  await expect(privateClient.detail(incoming(),'acme','hold-a')).resolves.toMatchObject({specMetrics:[metric]});
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('GET');expect(url.pathname).toBe('/api/v1/holdings/acme/quality/hold-a');
  expect(url.search).toBe('');expect(headers.get('host')).toBe('acme.example.com');
  expect(body).toBeUndefined();
 });

 it('keeps the cancellation history envelope exact and free of destination presentation',async()=>{
  const page={items:[{id:'cancel-1',holdId:'hold-a',version:7,action:'request' as const,reason:'Incorrect scope',actorId:'maker',createdAt:1}],
    nextBefore:null,headVersion:9,historyRevision:`qch1:${'a'.repeat(64)}`};
  const wire={data:page};
  const transport=vi.fn().mockResolvedValue(ok(wire));
  const client=createNativeQualityReader(config(),transport);
  await expect(client.cancellationHistory(incoming(),'acme','hold-a')).resolves.toEqual(page);
  expect(Object.keys(page).sort()).toEqual(['headVersion','historyRevision','items','nextBefore']);
  expect(canonicalDestinationLinks(wire)).toEqual(wire);
  const [method,url,headers,body]=transport.mock.calls[0];
  expect(method).toBe('GET');expect(url.pathname).toBe('/api/v1/holdings/acme/quality/hold-a/cancellations');
  expect(url.search).toBe('');expect(headers.get('host')).toBe('acme.example.com');
  expect(body).toBeUndefined();
 });

});

/** G4 / retire.quality.workspace-read: the mounted Axum reads execute sqlx in
 * Rust and return complete typed JSON. These witnesses pin the native
 * work-context transport, the exact mounted paths, the absence of a SQL plan or
 * TypeScript fallback branch, and the already-native workplace presenters. */
describe('Quality workspace/detail work-context cutover',()=>{
  const root=resolve(process.cwd()),read=(path:string)=>readFileSync(resolve(root,path),'utf8');
  const workContextConfig=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44992',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme'}]});
  const workContextOk=(value:unknown)=>new Response(JSON.stringify(value),{status:200,headers:{'content-type':'application/json'}});
  const snapshot={
    holdingId:'h1',userId:'inspector',companyId:'company',branchId:null,departmentId:null,
    branchSlug:null,departmentSlug:null,assignmentId:'assignment',assignmentVersion:3,revision:7,
    role:'quality_manager',assignmentScopeKind:'holding',modules:['quality'],
    permissions:['quality.read','quality.inspect'],expiresAt:Date.now()+60_000,
  };
  const wcActor={
    userId:'inspector',companyId:'company',branchId:null,departmentId:null,holdingId:'h1',
    holdingSlug:'acme',assignmentId:'assignment',role:'quality_manager',
    scope:{kind:'holding',holdingId:'h1',holdingSlug:'acme',holdingName:'Acme',companyId:'company'},
    assignmentScope:'holding',modules:['quality'],
    authority:{sessionId:'session',revision:7,assignmentVersion:3},
    iam:{roleRevision:1,identityVersion:1,permissions:snapshot.permissions,grantablePermissions:[]},
  } as unknown as WorkContext;
  const wcWorkItem={
    id:'hold-a',type:'quality_hold',
    source:{kind:'quality_hold',id:'hold-a',href:'/quality/hold-a',label:'Quality hold',version:1},
    actionKind:'work',title:'Quality hold · Product',detail:'Warehouse',href:'/quality/hold-a',
    status:'held',updatedAt:1,queue:'todo',canAct:true,dueAt:null,
    responsibleQueue:'Quality inspection team',nextAction:'Inspect stock and record evidence',
    blocker:null,relationships:['team'],
  };
  const wcHold={
    id:'hold-a',companyId:'company',branchId:'branch',warehouseId:'warehouse',productId:'product',
    lotId:null,reason:'Inspect damaged packaging',dueDate:'2026-11-10',status:'held',createdBy:'maker',
    lastInspector:null,lastResult:null,releasedBy:null,releaseReason:null,releasedAt:null,version:1,
    createdAt:1,updatedAt:1,specId:null,specVersion:null,quantityScope:'whole',heldQuantityMilli:1000,
    sourceType:'manual',sourceId:null,cancelRequestedBy:null,cancelReason:null,cancelledBy:null,
    cancelledAt:null,dispositionKind:null,dispositionReason:null,dispositionRequestedBy:null,
    dispositionCountId:null,dispositionQuantityMilli:null,disposedBy:null,disposedAt:null,
    inspectionCount:0,productName:'Product',productUnit:'unit',trackingMode:'none',
    warehouseName:'Warehouse',lotCode:null,serialNumber:null,expiryDate:null,eligibleCount:2,
    nextAction:'Inspect stock and record evidence',
  };
  const wcCore={hold:wcHold,inspections:[],measurements:[],dispositions:[],specMetrics:[],alerts:[],cancellationHistory:'paged'};

  it('reads the complete owner Work payload from the work-context path with no SQL',async()=>{
    const transport=vi.fn().mockResolvedValue(workContextOk({data:{items:[wcWorkItem]},context:snapshot}));
    const result=await createNativeQualityWorkContextReader(workContextConfig,transport).work(wcActor);
    expect(result.items).toEqual([wcWorkItem]);
    const [url,headers]=transport.mock.calls[0];
    expect(url.pathname).toBe('/api/v1/holdings/acme/quality/work-context/work');
    expect(headers.get('x-erpx-context-company')).toBe('company');
    expect(headers.get('x-erpx-context-assignment')).toBe('assignment');
    expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
    expect(result).not.toHaveProperty('sql');
    expect(result).not.toHaveProperty('statements');
  });

  it('reads the complete owner detail-core payload from the work-context path with no SQL',async()=>{
    const transport=vi.fn().mockResolvedValue(workContextOk({data:wcCore,context:snapshot}));
    const result=await createNativeQualityWorkContextReader(workContextConfig,transport).detailCore(wcActor,'hold-a');
    expect(result.hold).toEqual(wcHold);
    expect(result.cancellationHistory).toBe('paged');
    expect(transport.mock.calls[0][0].pathname).toBe('/api/v1/holdings/acme/quality/work-context/holds/hold-a/detail-core');
    expect(result).not.toHaveProperty('sql');
    expect(result).not.toHaveProperty('statements');
  });

  it('fails closed when the returned WorkContext snapshot differs',async()=>{
    const transport=vi.fn().mockResolvedValue(workContextOk({data:{items:[wcWorkItem]},context:{...snapshot,companyId:'foreign'}}));
    await expect(createNativeQualityWorkContextReader(workContextConfig,transport).work(wcActor))
      .rejects.toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});
    expect(()=>createNativeQualityWorkContextReader(undefined,transport))
      .toThrow(expect.objectContaining({code:'NATIVE_QUALITY_WORK_CONTEXT_UNAVAILABLE'}));
  });

  it('mounts exactly two sqlx-backed work-context reads and four page reads',()=>{
    const workContext=read('platform/composition/src/quality_work_context_read.rs');
    const privateApi=read('platform/composition/src/private_development_api.rs');
    const qualityHttp=read('modules/quality/server/src/adapters/quality_http.rs');
    const qualityRead=read('modules/quality/server/src/adapters/quality_read.rs');
    const compositionQuality=read('platform/composition/src/quality.rs');
    expect(workContext.match(/\.route\(/g)).toHaveLength(2);
    expect(workContext).toContain('"/api/v1/holdings/{holding_slug}/quality/work-context/work"');
    expect(workContext).toContain('"/api/v1/holdings/{holding_slug}/quality/work-context/holds/{id}/detail-core"');
    expect(privateApi).toContain('crate::quality_work_context_read::quality_work_context_router(');
    expect(workContext).toContain('PgQualityRead { connection }');
    expect(compositionQuality).toContain('PgQualityRead { connection }');
    expect(qualityHttp).toContain('get(read_workspace).post(create_hold)');
    expect(qualityHttp).toContain('get(read_alert_queue)');
    expect(qualityHttp).toContain('get(read_history)');
    expect(qualityHttp).toContain('"/api/v1/holdings/{holding_slug}/quality/{id}/detail-core"');
    expect(qualityHttp).toContain('get(read_detail_core)');
    expect(qualityRead).toContain('pub async fn read_quality_workspace(');
    expect(qualityRead).toContain('pub async fn read_quality_detail_core(');
    expect(qualityRead.match(/sqlx::query\(/g)!.length).toBeGreaterThanOrEqual(4);
    expect(qualityRead).toContain('fetch_all(&mut *c)');
  });

  it('deletes the TypeScript read branch and keeps the page presenters native',()=>{
    const adapter=read('modules/quality/server/src/adapters/quality.ts');
    const barrel=read('modules/quality/ui/src/public/server.ts');
    const page=read('modules/quality/ui/src/adapters/server/native-quality-page.ts');
    const contextClient=read('modules/quality/ui/src/adapters/server/native-quality-context-read.ts');
    const pageClient=read('modules/quality/ui/src/adapters/server/native-quality.ts');
    const workspaceScreen=read('platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/quality/screen.tsx');
    const detailScreen=read('platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/quality/[id]/screen.tsx');
    for(const text of [adapter,barrel,page,contextClient,pageClient]){
      expect(text).not.toContain('SELECT ');
      expect(text).not.toContain('/quality/read-plan');
      expect(text).not.toContain('nativeQualityReadSql');
    }
    for(const text of [barrel,page,contextClient,pageClient])expect(text).not.toContain('statements');
    expect(adapter).not.toContain('hasPermission');
    expect(adapter).not.toContain('return (await nativeQualityWork(actor)).items;');
    expect(read('modules/quality/server/src/adapters/quality_work.rs')).toContain('pub fn visible_quality_holds');
    expect(adapter).toContain('return holdRow(detail.hold);');
    expect(adapter).toContain('quality_rd_customer_return_hold_insert');
    expect(adapter).not.toContain('customer-return-hold-statement');
    expect(adapter).not.toContain('nativeCustomerReturnHoldStatements');
    expect(adapter).not.toContain('nativeStatement(');
    expect(barrel).toContain('nativeQualityWork');
    expect(barrel).toContain('nativeQualityHoldDetail');
    expect(page).toContain('native.workspace((await currentSession()).requestHeaders, holdingSlug)');
    expect(page).toContain('native.detailCore((await currentSession()).requestHeaders, holdingSlug, id)');
    expect(page).toContain('native.alertQueue((await currentSession()).requestHeaders, holdingSlug)');
    expect(page).toContain('native.cancellationHistory((await currentSession()).requestHeaders, holdingSlug, id, cursor)');
    expect(workspaceScreen).toContain('nativeQualityWorkspace(actor.holdingSlug)');
    expect(detailScreen).toContain('nativeQualityDetailCore(holdingSlug, id)');
  });
});
