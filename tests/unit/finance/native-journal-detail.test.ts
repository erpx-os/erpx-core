import {describe,it,expect,vi} from 'vitest';
import {readFile} from 'node:fs/promises';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
const{requestHeaders}=vi.hoisted(()=>({requestHeaders:vi.fn()}));vi.mock('server-only',()=>({}));vi.mock('next/headers',()=>({headers:requestHeaders}));
import {createNativeJournalListReader} from '../../../modules/finance/ui/src/adapters/server/native-journal-list';
import {createNativeJournalDetailClient,createNativeJournalWorkspaceClient,createNextNativeJournalDetailReader,createNextNativeJournalWorkspaceReader,NativeFinanceReadError} from '@erpx/finance-ui/public/server';
import type {NativeFinanceReadTransport,NativeJournalReadInput} from '@erpx/finance-ui/public/server';
import type {FinanceJournalReadResponse,FinanceJournalWorkspaceReadResponse} from '@erpx/platform-contracts/finance-journal-read';
const configuration={privateBaseUrl:'http://127.0.0.1:43117',holdings:[{origin:'https://acme.example.test',holdingSlug:'acme',holdingId:'h001'}],timeoutMs:250}as const;
const input:NativeJournalReadInput={holdingSlug:'acme',journalId:'journal-one'};
function data(user='original-user'):FinanceJournalReadResponse{return{data:{journal:{id:'journal-one',company_id:'company',chart_id:'chart',journal_number:'J-one',entry_date:'2026-01-01',version:1,status:'draft',created_by_name:'Original Person',posted_by_name:'Unlinked account'},lines:[{id:'line',journal_id:'journal-one',account_id:'cash',code:'100',name:'Cash',ordinal:0,debit_minor:100,credit_minor:0}],history:[]},context:{userId:user,holdingId:'h001',companyId:'company',branchId:null,departmentId:null,branchSlug:null,departmentSlug:null,assignmentId:'grant',assignmentVersion:3,revision:7,role:'reader',assignmentScopeKind:'holding',modules:['finance'],permissions:['finance.read','module.finance.read'],expiresAt:1800000000000}};}
function json(value:unknown,status=200){return new Response(JSON.stringify(value),{status,headers:{'content-type':'application/json'}});}
function incoming(cookie='opaque-original'){return new Headers({host:'acme.example.test',cookie,authorization:'never-forward','x-forwarded-host':'never-trust',origin:'https://untrusted.example.test'});}
describe('native Finance detail SSR transport',()=>{
 it('makes one owner read and preserves its original rendered account/context with exact request allowlist',async()=>{const calls:{url:URL;headers:Headers;signal:AbortSignal}[]=[];const transport:NativeFinanceReadTransport=async(url,headers,signal)=>{calls.push({url,headers,signal});return json(data());};const read=createNativeJournalDetailClient(configuration,transport);const result=await read(incoming(),input);expect(result.context.userId).toBe('original-user');expect(calls).toHaveLength(1);expect(calls[0]!.url.pathname).toBe('/api/v1/holdings/acme/finance/journals/journal-one');expect([...calls[0]!.headers.keys()].sort()).toEqual(['accept','cache-control','cookie','host']);expect(calls[0]!.headers.get('cookie')).toBe('opaque-original');});
 it('uses one actual asynchronous Next header snapshot for each render instead of a prior session or account',async()=>{requestHeaders.mockResolvedValueOnce(incoming('first-account')).mockResolvedValueOnce(incoming('second-account'));const seen:string[]=[];const read=createNativeJournalDetailClient(configuration,async(_url,headers)=>{const user=headers.get('cookie')!;seen.push(user);return json(data(user));});const current=createNextNativeJournalDetailReader(read);expect((await current(input)).context.userId).toBe('first-account');expect((await current(input)).context.userId).toBe('second-account');expect(requestHeaders).toHaveBeenCalledTimes(2);expect(seen).toEqual(['first-account','second-account']);});
 it('rejects foreign/protected/normalized authorities and bad selectors before any IO',async()=>{const transport=vi.fn<NativeFinanceReadTransport>(async()=>json(data()));for(const privateBaseUrl of ['http://localhost:43117','https://127.0.0.1:43117','http://127.0.0.1:3100','http://127.0.0.1:3101','http://127.0.0.1:3103','http://127.0.0.1:3204','http://127.0.0.1:5432','http://127.0.0.1:43117/'])expect(()=>createNativeJournalDetailClient({...configuration,privateBaseUrl},transport)).toThrow(NativeFinanceReadError);const read=createNativeJournalDetailClient(configuration,transport);await expect(read(new Headers({host:'foreign.example.test'}),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_AUTHORITY_INVALID'});await expect(read(incoming(),{...input,journalId:'../foreign'})).rejects.toMatchObject({code:'NATIVE_FINANCE_REQUEST_INVALID'});await expect(read(incoming('x'.repeat(8193)),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_COOKIE_LIMIT'});expect(transport).not.toHaveBeenCalled();});
 it('keeps supplied CAS frozen and rejects mismatched Company, account-context shape and unsafe numbers',async()=>{const expected={companyId:'company',assignmentId:'grant',revision:7,assignmentVersion:3};const selected={...input,expected};let unblock!:()=>void;const barrier=new Promise<void>(resolve=>{unblock=resolve;});let captured:Headers|undefined;const read=createNativeJournalDetailClient(configuration,async(_url,headers)=>{captured=headers;await barrier;return json(data());});const pending=read(incoming(),selected);expected.assignmentVersion=4;unblock();expect((await pending).context.assignmentVersion).toBe(3);expect(captured?.get('x-erpx-context-assignment-version')).toBe('3');for(const changed of [{...data(),context:{...data().context,companyId:'foreign'}},{...data(),context:{...data().context,actor:{permissions:['*']}}},{...data(),context:{...data().context,revision:9007199254740992}},{...data(),data:{...data().data,journal:{...data().data.journal,id:'journal-other'}}}])await expect(createNativeJournalDetailClient(configuration,async()=>json(changed))(incoming(),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_RESPONSE_INVALID'});});
 it('keeps unavailable responses distinct from owner data and cancels oversized or invalid bodies',async()=>{for(const status of [401,403,404,409,503])await expect(createNativeJournalDetailClient(configuration,async()=>json(null,status))(incoming(),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_UNAVAILABLE',status});let cancelled=0;const body=()=>new ReadableStream<Uint8Array>({start(c){c.enqueue(new Uint8Array(2*1024*1024+1));},cancel(){cancelled++;}});await expect(createNativeJournalDetailClient(configuration,async()=>new Response(body(),{headers:{'content-type':'application/json'}}))(incoming(),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_RESPONSE_LIMIT'});expect(cancelled).toBe(1);});
 it('cancels the owned response body at caller abort and absolute deadline',async()=>{let cancelled=0;const response=()=>new Response(new ReadableStream<Uint8Array>({cancel(){cancelled++;}}),{headers:{'content-type':'application/json'}});const controller=new AbortController();const pending=createNativeJournalDetailClient(configuration,async()=>response())(incoming(),input,controller.signal);controller.abort();await expect(pending).rejects.toMatchObject({code:'NATIVE_FINANCE_ABORTED'});await expect(createNativeJournalDetailClient(configuration,async()=>response())(incoming(),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_ABORTED'});expect(cancelled).toBe(2);});
});

function workspaceData(user='original-user'):FinanceJournalWorkspaceReadResponse{
 const original=data(user);return {context:original.context,data:{...original.data,chart:{id:'chart',company_id:'company',name:'Primary',base_currency:'THB'},accounts:[{id:'cash',chart_id:'chart',company_id:'company',code:'100',name:'Inactive account',status:'inactive'}],periods:[{id:'closed',company_id:'company',start_date:'2026-01-01',end_date:'2026-01-31',state:'closed'}],dimensions:[{id:'project',code:'project',name:'Project',required:1}],dimensionValues:[{id:'old-value',dimension_id:'inactive-parent',code:'one',name:'Still active value'}]}};
}
describe('native Journal record workspace SSR transport',()=>{
 it('reads all references and original context with one Next snapshot while retaining read-only historical states',async()=>{
  requestHeaders.mockClear();requestHeaders.mockResolvedValueOnce(incoming('workspace-account'));const calls:URL[]=[];
  const read=createNativeJournalWorkspaceClient(configuration,async(url)=>{calls.push(url);return json(workspaceData('workspace-account'));});
  const result=await createNextNativeJournalWorkspaceReader(read)(input);expect(calls).toHaveLength(1);expect(calls[0]!.pathname).toBe('/api/v1/holdings/acme/finance/journals/journal-one/workspace');expect(requestHeaders).toHaveBeenCalledTimes(1);expect(result.context.userId).toBe('workspace-account');expect(result.data.accounts[0]!.status).toBe('inactive');expect(result.data.periods[0]!.state).toBe('closed');expect(result.data.dimensionValues[0]!.dimension_id).toBe('inactive-parent');
  await expect(createNativeJournalDetailClient(configuration,async()=>json(workspaceData()))(incoming(),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_RESPONSE_INVALID'});
 });
 it('rejects foreign chart/accounts/periods and malformed dimension facts without synthesizing defaults',async()=>{
  const original=workspaceData();const rejected:unknown[]=[{...original,data:{...original.data,chart:{...original.data.chart,company_id:'foreign'}}},{...original,data:{...original.data,accounts:[{...original.data.accounts[0],chart_id:'foreign'}]}},{...original,data:{...original.data,periods:[{...original.data.periods[0],company_id:'foreign'}]}},{...original,data:{...original.data,dimensions:[{...original.data.dimensions[0],required:null}]}},{...original,data:{...original.data,dimensions:[{...original.data.dimensions[0],required:'1'}]}}];
  for(const value of rejected)await expect(createNativeJournalWorkspaceClient(configuration,async()=>json(value))(incoming(),input)).rejects.toMatchObject({code:'NATIVE_FINANCE_RESPONSE_INVALID'});
 });
 it('keeps requested branch separate from the inherited original assignment scope',async()=>{
  let sent:Headers|undefined;const reply=workspaceData();reply.context.branchId='branch';reply.context.branchSlug='bangkok';
  const read=createNativeJournalWorkspaceClient(configuration,async(_url,headers)=>{sent=headers;return json(reply);});
  const result=await read(incoming(),{...input,branchSlug:'bangkok'});expect(sent?.get('x-erpx-workspace-branch')).toBe('bangkok');expect(result.context.branchSlug).toBe('bangkok');expect(result.context.assignmentScopeKind).toBe('holding');
 });
});

describe('native journal page integration',()=>{
 it('uses the real workspace adapter with the genuine page context and rejects an account mismatch',async()=>{
  const {createNativeJournalPageReader}=await import('@erpx/finance-ui/public/server');
  const actor={userId:'original-user',holdingId:'h001',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,assignmentId:'grant',role:'reader',assignmentScope:'holding',scope:{kind:'holding',holdingId:'h001',holdingSlug:'acme',holdingName:'Acme',companyId:'company'},authority:{revision:7,assignmentVersion:3},modules:['finance'],iam:{permissions:['finance.read','module.finance.read']}} as import('@erpx/finance-ui/public/server').NativeJournalPageContext;
  requestHeaders.mockClear();requestHeaders.mockResolvedValue(incoming('genuine-cookie'));
  let calls=0;const read=createNativeJournalWorkspaceClient(configuration,async(_url,headers)=>{calls++;expect(headers.get('cookie')).toBe('genuine-cookie');expect(headers.get('x-erpx-context-revision')).toBe('7');return json(workspaceData());});
  const page=createNativeJournalPageReader(read);const result=await page(actor,'acme','journal-one');expect(result.journal.id).toBe('journal-one');expect(calls).toBe(1);expect(requestHeaders).toHaveBeenCalledTimes(1);
  const foreign=createNativeJournalPageReader(createNativeJournalWorkspaceClient(configuration,async()=>json(workspaceData('other-user'))));
  await expect(foreign(actor,'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONTEXT_CHANGED'});
  for(const changed of [{...actor,holdingId:'h002'},{...actor,role:'different'},{...actor,branchId:'other'},{...actor,assignmentScope:'branch' as const},{...actor,authority:undefined},{...actor,modules:['finance','other']},{...actor,iam:{permissions:['finance.read']}}])await expect(page(changed,'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONTEXT_CHANGED'});
 });
 it('propagates configured native failures and rejects malformed configuration rather than reading legacy data',async()=>{
  const {createNativeJournalPageReader,nativeJournalPageWorkspace}=await import('@erpx/finance-ui/public/server');
  const actor={userId:'original-user',holdingId:'h001',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,assignmentId:'grant',role:'reader',assignmentScope:'holding',scope:{kind:'holding',holdingId:'h001',holdingSlug:'acme',holdingName:'Acme',companyId:'company'},authority:{revision:7,assignmentVersion:3},modules:['finance'],iam:{permissions:['finance.read','module.finance.read']}} as import('@erpx/finance-ui/public/server').NativeJournalPageContext;
  requestHeaders.mockResolvedValue(incoming());
  const read=createNativeJournalWorkspaceClient(configuration,async()=>json(null,503));
  await expect(createNativeJournalPageReader(read)(actor,'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_UNAVAILABLE',status:503});
  const previous=process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG;
  try{delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG;await expect(nativeJournalPageWorkspace(actor,'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONFIGURATION_REQUIRED'});process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG='{broken';await expect(nativeJournalPageWorkspace(actor,'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONFIGURATION_INVALID'});process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG=JSON.stringify({...configuration,privateBaseUrl:'http://127.0.0.1:3100'});await expect(nativeJournalPageWorkspace(actor,'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONFIGURATION_INVALID'});}
  finally{if(previous===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG=previous;}
 });
});

describe('native journal page error policy',()=>{
 it('maps expected native outcomes into the existing page policy and leaves unexpected failures alone',async()=>{
  const {nativeJournalPageFailure}=await import('@erpx/finance-ui/public/server');
  const {createPageErrorService}=await import('@erpx/work-projection-server/application/page-error');
  const service=createPageErrorService({headers:async()=>new Headers({'x-erpx-page-path':'/holdings/acme/finance/accounting'}),requestedHoldingScope:async()=>{throw Error('unexpected scope read');},forbidden:()=>{throw Error('FORBIDDEN_PAGE');},notFound:()=>{throw Error('NOT_FOUND_PAGE');},redirect:(url:string)=>{throw Error(`REDIRECT:${url}`);},unstableRethrow:()=>{},isApiError:(e:unknown):e is Error&{code:string;status:number}=>e instanceof Error&&'code'in e&&'status'in e});
  for(const [error,expected] of [[new NativeFinanceReadError('NATIVE_FINANCE_UNAVAILABLE',401),'REDIRECT:/login?'],[new NativeFinanceReadError('NATIVE_FINANCE_UNAVAILABLE',403),'FORBIDDEN_PAGE'],[new NativeFinanceReadError('NATIVE_FINANCE_UNAVAILABLE',404),'NOT_FOUND_PAGE'],[new NativeFinanceReadError('NATIVE_FINANCE_CONTEXT_CHANGED'),'FORBIDDEN_PAGE'],[new NativeFinanceReadError('NATIVE_FINANCE_UNAVAILABLE',409),'REDIRECT:/access?']] as const){
   const mapped=nativeJournalPageFailure(error);expect(mapped).toBeDefined();const translated=Object.assign(new Error(mapped!.message),mapped);await expect(service.pageError(translated,'acme')).rejects.toThrow(expected);
  }
  for(const error of [new NativeFinanceReadError('NATIVE_FINANCE_UNAVAILABLE',503),new NativeFinanceReadError('NATIVE_FINANCE_CONFIGURATION_INVALID'),new NativeFinanceReadError('NATIVE_FINANCE_RESPONSE_INVALID'),new Error('unexpected')])expect(nativeJournalPageFailure(error)).toBeUndefined();
 });
});

describe('native journal posting confirmation',()=>{
 it('accepts only the exact retained journal receipt and matching native readback',async()=>{
  const {postedReceipt,confirmedReadback}=await import('../../../modules/finance/ui/src/application/native-journal-post');
  const original=workspaceData(); const context=original.context;
  const {expiresAt: _expiresAt,...snapshot}=context; void _expiresAt;
  const attempt={id:'journal-one',input:{expectedVersion:1},body:'{"expectedVersion":1}',key:'original-key',context:snapshot};
  expect(postedReceipt(attempt,{id:'journal-one',status:'posted',version:2})).toEqual({id:'journal-one',status:'posted',version:2});
  for(const bad of [{id:'other',status:'posted',version:2},{id:'journal-one',status:'draft',version:2},{id:'journal-one',status:'posted',version:3},{id:'journal-one',status:'posted',version:2,extra:true}])expect(postedReceipt(attempt,bad)).toBeUndefined();
  const saved={...attempt,receipt:{id:'journal-one',status:'posted',version:2}};
  const readback={...original,data:{...original.data,journal:{...original.data.journal,status:'posted',version:2}}};
  expect(confirmedReadback(saved,readback)).toBe(true);
  expect(confirmedReadback(saved,{...readback,context:{...readback.context,userId:'other'}})).toBe(false);
  expect(confirmedReadback(saved,{...readback,context:{...readback.context,assignmentVersion:4}})).toBe(false);
  expect(confirmedReadback(saved,{...readback,data:{...readback.data,journal:{...readback.data.journal,version:3}}})).toBe(false);
 });
});

describe('native journal post edge',()=>{
 it('forwards the original bounded body and context without fallback and rejects an invalid configuration',async()=>{
  const {createServer}=await import('node:http');
  const {nativeJournalPost}=await import('@erpx/finance-ui/public/server');
  let seen:{body:string;key?:string|string[];company?:string|string[];origin?:string}|undefined; let missing=false;
  const server=createServer((req,res)=>{let body='';req.setEncoding('utf8');req.on('data',chunk=>body+=chunk);req.on('end',()=>{seen={body,key:req.headers['idempotency-key'],company:req.headers['x-erpx-context-company'],origin:req.headers.origin};if(missing){res.writeHead(404,{'content-type':'text/plain'});res.end('Not Found');return;}res.writeHead(200,{'content-type':'application/json'});res.end(JSON.stringify({data:{id:'journal-one',status:'posted',version:2}}));});});
  await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));
  const old=process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG;
  try{
   const address=server.address();if(!address||typeof address==='string')throw new Error('missing port');
   process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG=JSON.stringify({...configuration,privateBaseUrl:`http://127.0.0.1:${address.port}`});
   const request=()=>new Request('https://acme.example.test/api/v1/holdings/acme/finance/journals/journal-one/post',{method:'POST',headers:{host:'acme.example.test',cookie:'opaque','content-type':'application/json','idempotency-key':'original-key','x-erpx-context-company':'company','x-erpx-context-assignment':'grant','x-erpx-context-revision':'7','x-erpx-context-assignment-version':'3'},body:'{"expectedVersion":1}'});
   expect((await nativeJournalPost(request(),'acme','journal-one'))?.status).toBe(200);
   expect(seen).toEqual({body:'{"expectedVersion":1}',key:'original-key',company:'company',origin:undefined});
   missing=true;const notFound=await nativeJournalPost(request(),'acme','journal-one');expect(notFound?.status).toBe(404);expect(await notFound?.json()).toMatchObject({error:{code:'NOT_FOUND'}});
   process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG='{';
   await expect(nativeJournalPost(request(),'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONFIGURATION_INVALID'});
  }finally{if(old===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG=old;await new Promise<void>((resolve,reject)=>server.close(error=>error?reject(error):resolve()));}
 });
});
it('uses the independent reverse config and forwards the original reversal body to the real local HTTP edge',async()=>{
 const {createServer}=await import('node:http');const {nativeJournalReverse,nativeJournalPost}=await import('@erpx/finance-ui/public/server');
 const seen:{body:string;path:string;key:string|string[]|undefined}[]=[];
 const server=createServer((req,res)=>{let body='';req.setEncoding('utf8');req.on('data',chunk=>body+=chunk);req.on('end',()=>{const key=req.headers['idempotency-key'];seen.push({body,path:req.url!,key});if(JSON.parse(body).memo===null){res.writeHead(422,{'content-type':'application/json'});res.end(JSON.stringify({error:{code:'VALIDATION_FAILED',message:'Invalid input'}}));return;}res.writeHead(201,{'content-type':'application/json'});res.end(JSON.stringify({data:{reversalJournalId:`reversal-${key}`,reversedJournalId:'journal-one'}}));});});
 await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));const beforeReverse=process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG,beforePost=process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG;
 try {const address=server.address();if(!address||typeof address==='string')throw Error('missing port');process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG=JSON.stringify({...configuration,privateBaseUrl:`http://127.0.0.1:${address.port}`});delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG;
  const request=(body:string)=>new Request('https://acme.example.test/api/v1/holdings/acme/finance/journals/journal-one/reverse',{method:'POST',headers:{host:'acme.example.test','idempotency-key':'original','content-type':'application/json'},body});
  const bodies=['{"periodId":"period","entryDate":"2026-01-02"}','{"periodId":"period","entryDate":"2026-01-02","memo":""}','{"periodId":"period","entryDate":"2026-01-02","memo":null}'];
  expect((await nativeJournalPost(request(bodies[0]!), 'acme','journal-one'))?.status).toBe(503);for(const [index,body] of bodies.entries())expect((await nativeJournalReverse(request(body),'acme','journal-one'))?.status).toBe(index===2?422:201);
  expect(seen.map(v=>v.body)).toEqual(bodies);expect(seen.every(v=>v.path==='/api/v1/holdings/acme/finance/journals/journal-one/reverse'&&v.key==='original')).toBe(true);
 } finally {if(beforeReverse===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG=beforeReverse;if(beforePost===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG=beforePost;await new Promise<void>((resolve,reject)=>server.close(e=>e?reject(e):resolve()));}
});
it('forwards create body and original CAS under its independent configuration',async()=>{
 const {createServer}=await import('node:http');const {nativeJournalCreate,nativeJournalReverse}=await import('@erpx/finance-ui/public/server');let seen:{body:string;path:string;company:undefined|string|string[];key:undefined|string|string[]}|undefined;let badNumber=false;
 const server=createServer((req,res)=>{let body='';req.setEncoding('utf8');req.on('data',chunk=>body+=chunk);req.on('end',()=>{const key=req.headers['idempotency-key'];seen={body,path:req.url!,company:req.headers['x-erpx-context-company'],key};res.writeHead(201,{'content-type':'application/json'});res.end(JSON.stringify({data:{id:`journal-${key}`,number:badNumber?'wrong':`J-${key}`,status:'draft',version:1,debit:'1',credit:'1',fxRateMicros:1000000,baseCurrency:'THB'}}));});});
 await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));const old=process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG,oldReverse=process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG;
 try {const address=server.address();if(!address||typeof address==='string')throw Error('missing port');process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG=JSON.stringify({...configuration,privateBaseUrl:`http://127.0.0.1:${address.port}`});delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG;const body='{"chartId":"chart","sourceType":"manual"}';const request=()=>new Request('https://acme.example.test/api/v1/holdings/acme/finance/journals',{method:'POST',headers:{host:'acme.example.test',cookie:'opaque','idempotency-key':'original','x-erpx-context-company':'company','content-type':'application/json'},body});expect((await nativeJournalReverse(request(),'acme','journal-one'))?.status).toBe(503);expect((await nativeJournalCreate(request(),'acme'))?.status).toBe(201);expect(seen).toEqual({body,path:'/api/v1/holdings/acme/finance/journals',company:'company',key:'original'});badNumber=true;expect((await nativeJournalCreate(request(),'acme'))?.status).toBe(502);process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG='{';await expect(nativeJournalCreate(request(),'acme')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONFIGURATION_INVALID'});
 } finally {if(old===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG=old;if(oldReverse===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_REVERSE_CONFIG=oldReverse;await new Promise<void>((resolve,reject)=>server.close(e=>e?reject(e):resolve()));}
});
it('forwards strict edit body and original CAS only under the independent edit configuration',async()=>{
 const {createServer}=await import('node:http');const {nativeJournalEdit,nativeJournalCreate}=await import('@erpx/finance-ui/public/server');let seen:{body:string;path:string;company:string|string[]|undefined;key:string|string[]|undefined}|undefined;
 const server=createServer((req,res)=>{let body='';req.setEncoding('utf8');req.on('data',chunk=>body+=chunk);req.on('end',()=>{seen={body,path:req.url!,company:req.headers['x-erpx-context-company'],key:req.headers['idempotency-key']};res.writeHead(200,{'content-type':'application/json'});res.end(JSON.stringify({data:{id:'journal-one',status:'draft',version:2}}));});});await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));const old=process.env.ERPX_NATIVE_FINANCE_JOURNAL_EDIT_CONFIG,oldCreate=process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG;
 try {const address=server.address();if(!address||typeof address==='string')throw Error('missing port');process.env.ERPX_NATIVE_FINANCE_JOURNAL_EDIT_CONFIG=JSON.stringify({...configuration,privateBaseUrl:`http://127.0.0.1:${address.port}`});delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG;const body='{"chartId":"chart","periodId":"period","entryDate":"2026-01-02","currency":"THB","memo":"edit","lines":[],"expectedVersion":1,"reason":"Revision reason"}';const request=()=>new Request('https://acme.example.test/api/v1/holdings/acme/finance/journals/journal-one/edit',{method:'POST',headers:{host:'acme.example.test',cookie:'opaque','idempotency-key':'original','x-erpx-context-company':'company','content-type':'application/json'},body});expect((await nativeJournalCreate(request(),'acme'))?.status).toBe(503);expect((await nativeJournalEdit(request(),'acme','journal-one'))?.status).toBe(200);expect(seen).toEqual({body,path:'/api/v1/holdings/acme/finance/journals/journal-one/edit',company:'company',key:'original'});process.env.ERPX_NATIVE_FINANCE_JOURNAL_EDIT_CONFIG='{';await expect(nativeJournalEdit(request(),'acme','journal-one')).rejects.toMatchObject({code:'NATIVE_FINANCE_CONFIGURATION_INVALID'});
 }finally {if(old===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_EDIT_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_EDIT_CONFIG=old;if(oldCreate===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_CREATE_CONFIG=oldCreate;await new Promise<void>((resolve,reject)=>server.close(e=>e?reject(e):resolve()));}
});
it('passes the exact generated Service journal identity and original post to the configured native edge',async()=>{
 const {createServer}=await import('node:http'),{nativeJournalPost}=await import('@erpx/finance-ui/public/server');let path='',body='',key='';const id='journal-original:parts';
 const server=createServer((req,res)=>{path=req.url!;key=String(req.headers['idempotency-key']);req.setEncoding('utf8');req.on('data',chunk=>body+=chunk);req.on('end',()=>{res.writeHead(200,{'content-type':'application/json'});res.end(JSON.stringify({data:{id,status:'posted',version:2}}));});});await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));const old=process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG;
 try{const address=server.address();if(!address||typeof address==='string')throw Error('missing port');process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG=JSON.stringify({...configuration,privateBaseUrl:`http://127.0.0.1:${address.port}`});const request=new Request('https://acme.example.test/api/v1/holdings/acme/finance/journals/journal-original%3Aparts/post',{method:'POST',headers:{host:'acme.example.test',cookie:'opaque','content-type':'application/json','idempotency-key':'original-key','x-erpx-context-company':'company'},body:' { "expectedVersion":1 } '});const response=await nativeJournalPost(request,'acme',id);expect(response?.status).toBe(200);expect(await response?.json()).toEqual({data:{id,status:'posted',version:2}});expect(path).toBe('/api/v1/holdings/acme/finance/journals/journal-original%3Aparts/post');expect(body).toBe(' { "expectedVersion":1 } ');expect(key).toBe('original-key');}finally{if(old===undefined)delete process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG;else process.env.ERPX_NATIVE_FINANCE_JOURNAL_POST_CONFIG=old;await new Promise<void>((resolve,reject)=>server.close(error=>error?reject(error):resolve()));}
});

describe('native Field invoice writer dispatch',()=>{
 it('uses a successful native source observation only; preserves body and closes errors without legacy fallback',async()=>{
  const {createServer}=await import('node:http');const {nativeServiceInvoicePost}=await import('@erpx/finance-ui/public/server');
  let runtime='rust',failure=false;const seen:{method?:string;path?:string;body:string;key?:string|string[]}[]=[];
  const server=createServer((req,res)=>{let body='';req.setEncoding('utf8');req.on('data',v=>body+=v);req.on('end',()=>{seen.push({method:req.method,path:req.url,body,key:req.headers['idempotency-key']});res.writeHead(failure?503:200,{'content-type':'application/json'});res.end(JSON.stringify(failure?{error:{code:'SOURCE_UNAVAILABLE',message:'Unavailable.'}}:req.method==='GET'?{data:{id:'field-invoice-one',runtime}}:{data:{id:'field-invoice-one',status:'posted',journalId:'journal-exact-key'}}));});});
  await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));const old=process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG;
  const request=()=>new Request('https://acme.example.test/api/v1/holdings/acme/finance/invoices/field-invoice-one/post',{method:'POST',headers:{host:'acme.example.test',origin:'https://acme.example.test',cookie:'opaque','idempotency-key':'exact-key','x-erpx-context-company':'company','x-erpx-context-assignment':'grant','x-erpx-context-revision':'7','x-erpx-context-assignment-version':'3'},body:'{ "expectedVersion": 1 }'});
  try{
   delete process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG;expect((await nativeServiceInvoicePost(request(),'acme','field-invoice-one'))?.status).toBe(503);expect(seen).toHaveLength(0);
   const address=server.address();if(!address||typeof address==='string')throw new Error('missing port');process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG=JSON.stringify({...configuration,privateBaseUrl:`http://127.0.0.1:${address.port}`});
   expect((await nativeServiceInvoicePost(request(),'acme','field-invoice-one'))?.status).toBe(200);expect(seen.map(v=>v.method)).toEqual(['GET','POST']);expect(seen[1]).toMatchObject({path:'/api/v1/holdings/acme/finance/invoices/field-invoice-one/post',body:'{ "expectedVersion": 1 }',key:'exact-key'});
   runtime='legacy';expect((await nativeServiceInvoicePost(request(),'acme','field-invoice-one'))?.status).toBe(503);expect(seen.map(v=>v.method)).toEqual(['GET','POST','GET']);
   failure=true;expect((await nativeServiceInvoicePost(request(),'acme','field-invoice-one'))?.status).toBe(503);expect(seen).toHaveLength(4);
   failure=false;runtime='unknown';expect((await nativeServiceInvoicePost(request(),'acme','field-invoice-one'))?.status).toBe(502);expect(seen).toHaveLength(5);
  }finally{if(old===undefined)delete process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG;else process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG=old;await new Promise<void>((resolve,reject)=>server.close(e=>e?reject(e):resolve()));}
 });
});

it('transports Field no-charge only to Rust and rejects unrelated acknowledgement fields',async()=>{
 const {createServer}=await import('node:http');const {nativeServiceNoCharge}=await import('@erpx/finance-ui/public/server');
 const seen:{method?:string;path?:string;body:string;key?:string|string[]}[]=[];let poisoned=false;
 const server=createServer((req,res)=>{let body='';req.setEncoding('utf8');req.on('data',v=>body+=v);req.on('end',()=>{seen.push({method:req.method,path:req.url,body,key:req.headers['idempotency-key']});res.writeHead(200,{'content-type':'application/json'});res.end(JSON.stringify({data:poisoned?{id:'field-invoice-one',status:'paid',version:2,confirmationId:'service-no-charge-exact-key'}:{id:'field-invoice-one',status:'no_charge_confirmed',version:2,confirmationId:'service-no-charge-exact-key'}}));});});
 await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));const old=process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG;
 const body=JSON.stringify({expectedVersion:1,contextKey:'a'.repeat(64),reason:'Independent full warranty confirmation'});
 const request=()=>new Request('https://acme.example.test/api/v1/holdings/acme/finance/invoices/field-invoice-one/confirm-no-charge',{method:'POST',headers:{host:'acme.example.test',origin:'https://acme.example.test','idempotency-key':'exact-key','x-erpx-context-company':'company'},body});
 try{
  delete process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG;expect((await nativeServiceNoCharge(request(),'acme','field-invoice-one')).status).toBe(503);expect(seen).toHaveLength(0);
  const address=server.address();if(!address||typeof address==='string')throw Error('missing port');process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG=JSON.stringify({...configuration,privateBaseUrl:`http://127.0.0.1:${address.port}`});
  expect((await nativeServiceNoCharge(request(),'acme','field-invoice-one')).status).toBe(200);expect(seen).toEqual([{method:'POST',path:'/api/v1/holdings/acme/finance/invoices/field-invoice-one/confirm-no-charge',body,key:'exact-key'}]);
  poisoned=true;expect((await nativeServiceNoCharge(request(),'acme','field-invoice-one')).status).toBe(502);
 }finally{if(old===undefined)delete process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG;else process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG=old;await new Promise<void>((resolve,reject)=>server.close(e=>e?reject(e):resolve()));}
});

describe('native finance journal-list cutover',()=>{
 const listConfig=JSON.stringify({...configuration,privateBaseUrl:'http://127.0.0.1:44991'});
 const actor={userId:'original-user',holdingId:'h001',holdingSlug:'acme',companyId:'company',branchId:null,departmentId:null,assignmentId:'grant',role:'reader',assignmentScope:'holding',scope:{kind:'holding'},authority:{revision:7,assignmentVersion:3},modules:['finance'],iam:{permissions:['finance.read','module.finance.read']}} as import('@erpx/finance-ui/public/server').NativeJournalPageContext;
 const listReply=(data:Record<string,unknown>={})=>json({context:{userId:'original-user',holdingId:'h001',companyId:'company',branchId:null,departmentId:null,branchSlug:null,departmentSlug:null,assignmentId:'grant',assignmentVersion:3,revision:7,modules:['finance'],permissions:['finance.read','module.finance.read'],expiresAt:1800000000000},data:{charts:[{id:'chart',name:'Operations ledger'}],chart:{id:'chart',name:'Operations ledger',base_currency:'THB'},accounts:[],periods:[],dimensions:[],dimensionValues:[],journals:[{id:'j1',status:'posted'}],nextCursor:null,...data}});
 it('reads the mounted journal list through the exact native route with context headers and query',async()=>{
  const calls:{url:URL;headers:Headers}[]=[];
  const result=await createNativeJournalListReader(listConfig,async(url,headers)=>{calls.push({url,headers});return listReply();})(incoming(),actor,'acme',{chart:'chart',status:'posted',cursor:'cursor-1'});
  expect(calls).toHaveLength(1);
  expect(calls[0]!.url.pathname).toBe('/api/v1/holdings/acme/finance/journals');
  expect(calls[0]!.url.searchParams.get('chart')).toBe('chart');
  expect(calls[0]!.url.searchParams.get('status')).toBe('posted');
  expect(calls[0]!.url.searchParams.get('cursor')).toBe('cursor-1');
  expect(calls[0]!.headers.get('x-erpx-context-company')).toBe('company');
  expect(calls[0]!.headers.get('x-erpx-context-assignment-version')).toBe('3');
  expect(result.journals).toEqual([{id:'j1',status:'posted'}]);
  expect(result.journalPage).toBeNull();
 });
 it('fails closed on unavailable, malformed and mismatched native journal-list responses',async()=>{
  await expect(createNativeJournalListReader(listConfig,async()=>json(null,503))(incoming(),actor,'acme',{})).rejects.toMatchObject({code:'NATIVE_FINANCE_UNAVAILABLE',status:503});
  await expect(createNativeJournalListReader(listConfig,async()=>listReply({journals:'not-rows'}))(incoming(),actor,'acme',{})).rejects.toMatchObject({code:'NATIVE_FINANCE_RESPONSE_INVALID'});
  await expect(createNativeJournalListReader(listConfig,async()=>listReply())(incoming(),{...actor,companyId:'foreign'},'acme',{})).rejects.toMatchObject({code:'NATIVE_FINANCE_CONTEXT_CHANGED'});
 });
 it('keeps the TS journal-list SELECT retired and delegates legacy and root reads to Rust',async()=>{
  const source=(path:string)=>readFile(new URL('../../../'+path,import.meta.url),'utf8');
  const [adapter,bridge,reads,workplace,root]=await Promise.all([
   source('modules/finance/server/src/adapters/finance-invoice-read.ts'),
   source('modules/finance/server/src/adapters/finance.ts'),
   source('modules/finance/server/src/application/finance-reads.ts'),
   source('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts'),
   source('modules/finance/server/src/adapters/finance_root_aggregate/postgres.rs'),
  ]);
  expect(adapter+bridge+reads).not.toMatch(/listJournals|SELECT \* FROM finance_journals WHERE \$\{clauses/);
  expect(adapter).toMatch(/financeOverviewCounts: async/);
  expect(workplace).not.toMatch(/nativeJournalList/);
  expect(workplace).not.toMatch(/listJournals/);
  expect(workplace).toMatch(/NATIVE_FINANCE_UNAVAILABLE/);
  expect(root).toContain('read_journal_list(');
  await expect(source('modules/finance/ui/src/routes/api/v1/holdings/[holdingSlug]/finance/route.ts')).rejects.toMatchObject({code:'ENOENT'});
 });
 it('owns GET finance/journals at the gateway pin and the single mounted Rust transport',async()=>{
  const source=(path:string)=>readFile(new URL('../../../'+path,import.meta.url),'utf8');
  const [workplace,pins,http,adapterMod,publicMod]=await Promise.all([
   source('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts'),
   source('scripts/local/native-api-paths.json'),
   source('platform/composition/src/finance_journal_detail_http.rs'),
   source('modules/finance/server/src/adapters/mod.rs'),
   source('modules/finance/server/src/public/mod.rs'),
  ]);
  expect(workplace).not.toMatch(/if \(parts\[0\] === "journals"\)/);
  expect(JSON.parse(pins).holdingPaths).toContainEqual({method:'GET',path:'finance/journals'});
  expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/journals"');
  expect(http).toContain('get(list::<C>)');
  expect(adapterMod+publicMod).not.toContain('journal_list_http');
  await expect(source('modules/finance/server/src/adapters/journal_list_http.rs')).rejects.toMatchObject({code:'ENOENT'});
  await expect(source('modules/finance/server/src/public/journal_list_http.rs')).rejects.toMatchObject({code:'ENOENT'});
 });
});

describe('finance flow-routing posted_by read dedupe',()=>{
 const SQL='SELECT posted_by FROM finance_journals WHERE id=? AND company_id=?';
 it('keeps one byte-identical literal and adopts no FOR SHARE variant',async()=>{
  const text=await readFile(new URL('../../../modules/finance/server/src/adapters/workflow-flow-routing-facts.ts',import.meta.url),'utf8');
  expect(text).not.toContain("columnByIdSql('posted_by', 'finance_journals')");
  expect(text).toContain("'finance_rd_workflow_journal_posted_by'");
  expect(text).not.toContain('FOR SHARE');
 });
 it('both readDefinitionsJournal variants delegate to the native posted_by read with the same binds',async()=>{
  const text=await readFile(new URL('../../../modules/finance/server/src/adapters/workflow-flow-routing-facts.ts',import.meta.url),'utf8');
  expect(text).toContain("nativeFinanceReadFirst<{posted_by: string}>('finance_rd_workflow_journal_posted_by',[journal_id,company_id],database)");
  expect(text).toContain("nativeFinanceReadFirst<{posted_by:string}>('finance_rd_workflow_journal_posted_by',[journal_id,company_id],database)");
  expect(text).not.toContain("columnByIdSql('posted_by', 'finance_journals')");
  const rust=await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs',import.meta.url),'utf8');
  expect(rust).toContain(SQL);
 });
});

describe('finance next-read-family retirement lock (retire.finance.next-read-family)',()=>{
 it('executes zero TS SQL under modules/finance/server/src; Rust native read owns the reads',async()=>{
  const {audit}=await import('../../../scripts/testing/ts-sql-execution-audit');
  const findings=audit().filter(f=>f.path.startsWith('modules/finance/server/src/'));
  expect(findings).toEqual([]);
 },120_000);
 it('keeps the TS read/lock bridges kind-based with no SQL literal',async()=>{
  const source=(path:string)=>readFile(new URL('../../../'+path,import.meta.url),'utf8');
  const [read,lock]=await Promise.all([
   source('modules/finance/server/src/adapters/native-finance-read.ts'),
   source('modules/finance/server/src/adapters/native-finance-lock.ts'),
  ]);
  expect(read+lock).not.toMatch(/SELECT |INSERT INTO|DELETE FROM|UPDATE \w+ SET/);
  expect(read).toContain('financePlanStatements');
  expect(read).toContain('FINANCE_NATIVE_READ_UNAVAILABLE');
 });
});

describe('finance root-downstream-reads retirement lock (retire.finance.root-downstream-reads)',()=>{
 const source=(path:string)=>readFile(new URL('../../../'+path,import.meta.url),'utf8');
 it('keeps the TS payments-list chain deleted; Rust downstream_reads owns the plan',async()=>{
  const [reads,bridge,adapter,pub,owner]=await Promise.all([
   source('modules/finance/server/src/application/finance-reads.ts'),
   source('modules/finance/server/src/adapters/finance.ts'),
   source('modules/finance/server/src/adapters/finance-invoice-read.ts'),
   source('modules/finance/server/src/public/finance.ts'),
   source('modules/finance/server/src/adapters/downstream_reads.rs'),
  ]);
  expect(reads+bridge+adapter+pub).not.toContain('listPayments');
  expect(adapter).not.toContain('finance_rd_invoice2_payments');
  expect(owner).toContain('pub async fn read_payments_list(');
  expect(owner).toContain('RD_INVOICE2_PAYMENTS');
  expect(owner).toContain('pub async fn lock_downstream_read_sources(');
  expect(owner).toContain('finance_payments,finance_parties,finance_charts,finance_periods');
 });
 it('keeps the TS ledger statements wiring deleted; TS trialBalance/statements retained for records',async()=>{
  const [ledger,app,bridge,owner]=await Promise.all([
   source('modules/finance/server/src/adapters/ledger.ts'),
   source('modules/finance/server/src/application/ledger.ts'),
   source('modules/finance/server/src/adapters/finance.ts'),
   source('modules/finance/server/src/adapters/downstream_reads.rs'),
  ]);
  expect(ledger).not.toContain('statements: (periodId');
  expect(app).not.toContain('statements(');
  expect(owner).toContain('pub async fn read_statements(');
  expect(owner).toContain('pub async fn read_trial_balance_excluding_year_close(');
  // Retained-live blocker: records record-details still binds the TS reads.
  expect(bridge).toContain('export async function trialBalance(');
  expect(bridge).toContain('export async function statements(');
 });
});
