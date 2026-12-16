import {afterAll,beforeAll,expect,it,vi} from 'vitest';
import {randomUUID} from 'node:crypto';
import {hashPassword} from 'better-auth/crypto';
import { nativeTestPasswordHash, nativeTestSsoRequest } from '../../support/native-account-sso';
import {env,applyMigrations} from '../../support/runtime-env';
import {seedExpenseCompany} from '../../../fixtures/expenses/company';
const requestContext=vi.hoisted(()=>({headers:new Headers()}));
vi.mock('next/headers',()=>({headers:async()=>requestContext.headers}));
vi.mock("@erpx/platform-runtime-server/adapters/runtime",async original=>({...await original<typeof import("@erpx/platform-runtime-server/adapters/runtime")>(),runtimeEnv:async()=>env,holdingBindingBySlug:async(slug:string)=>{if(slug!=='test')throw Error('Original test Holding required');return {id:'h001',slug:'test',displayName:'Test'};},holdingResources:async(id:string)=>{if(id!=='h001')throw Error('Original test Holding required');return {write:env.H001_DB,files:env.H001_FILES};}}));
import {POST} from '@erpx/product-legal-portal-ui/routes/api/legal-portal/[holdingSlug]/[[...path]]/route';
import {createAuth} from '@erpx/identity-access-server/public/auth';
import {legalCommand,detail,hash} from '@erpx/legal-server/public/legal/service';
import {access} from '@erpx/legal-server/public/legal/access';
import {queueLegalAi,drainLegalAi} from '@erpx/legal-server/public/legal/jobs';
import {queueInspection} from '@erpx/legal-server/public/legal/processing';
import {withLegalQueuedCompletion} from '@erpx/legal-server/adapters/queued-purchases';
import {measureReads} from '@erpx/platform-runtime-server/public/runtime/read-metrics';
const holding=env.H001_DB,control=env.CONTROL_DB,issuer='https://account-dev-erpx.jesadakorn.com',portal='https://legal-portal-dev-erpx.jesadakorn.com';
beforeAll(async()=>{await applyMigrations(control,env.CONTROL_TEST_MIGRATIONS);await applyMigrations(holding,env.STAFF_TEST_MIGRATIONS);vi.stubEnv('ERPX_ENVIRONMENT','local');vi.stubEnv('ERPX_PRODUCT_ENVIRONMENT','development');vi.stubEnv('ERPX_PRODUCT_ROUTING','enabled');vi.stubEnv('ERPX_PRODUCT_SSO','enabled');vi.stubEnv('ERPX_LEGAL_PACKAGE_ENFORCEMENT','disabled');});
afterAll(()=>vi.unstubAllEnvs());
function request(origin:string,path:string,cookie='',method='GET',body?:unknown){return new Request(origin+path,{method,headers:{host:new URL(origin).host,origin,cookie,'content-type':'application/json'},...(body?{body:JSON.stringify(body)}:{})});}
const cookies=(response:Response)=>response.headers.getSetCookie().map(value=>value.split(';')[0]).join('; ');
async function normalPortalAccount(){
 const userId=randomUUID(),email=userId+'@example.test',now=Date.now(),password='Fictional-Legal-Completion-2026!';await control.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)').bind(userId,'Original external contract recipient',email,now,now).run();await control.prepare('INSERT INTO account(id,"accountId","providerId","userId",password,"createdAt","updatedAt",issuer) VALUES(?,?,\'credential\',?,?,?,?,\'local:credential\')').bind(randomUUID(),userId,userId,await nativeTestPasswordHash(password),now,now).run();
 const signedIn=await(await import("@erpx/identity-access-server/public/native-account-http")).nativeAccountHttp(request(issuer,'/api/auth/sign-in/email','','POST',{email,password}));expect(signedIn.status).toBe(200);const central=cookies(signedIn),start=await nativeTestSsoRequest(request(portal,'/sso/start?next='+encodeURIComponent('/legal-portal/test')),'start');expect(start.status).toBe(303);const authorizeUrl=new URL(start.headers.get('location')!),authorized=await nativeTestSsoRequest(request(issuer,authorizeUrl.pathname+authorizeUrl.search,central),'authorize');expect(authorized.status).toBe(303);const callbackUrl=new URL(authorized.headers.get('location')!),callback=await nativeTestSsoRequest(request(portal,callbackUrl.pathname+callbackUrl.search,cookies(start)),'callback');expect(callback.status).toBe(303);expect(await holding.prepare('SELECT 1 FROM assignments WHERE user_id=?').bind(userId).first()).toBeNull();expect(await control.prepare('SELECT 1 FROM platform_assignments WHERE user_id=?').bind(userId).first()).toBeNull();return {userId,email,cookie:cookies(callback)};
}

type Kind='ai'|'inspection';
const aiEnvironment:Parameters<typeof drainLegalAi>[1]={AI_BASE_URL:'https://fixture.invalid',AI_MODEL:'isolated-completion-fixture',AI_API_KEY:'fictional-fixture-only'};
/**
 * Native-seeding oracle for the retired TypeScript processing drain.
 *
 * The production OCR/PDF job worker is native (`platform/composition/src/legal_runtime_worker.rs`
 * with `erpx-server-legal/src/adapters/postgres_processing.rs`); the runtime job
 * scheduler calls it instead of the deleted TS drain. Retained integration tests
 * still need a claimed job to reach its durable terminal rows, so this helper
 * reproduces only the native worker's owner effects directly against PostgreSQL:
 * recover expired leases, claim one eligible job, retain the matching inspection
 * and access evidence, then complete or fail it through the retained completion
 * envelope (`withLegalQueuedCompletion`), which keeps the same current-assignment
 * and deferred authority checks. It is test-only and never runs in a request path.
 */
async function drainNativeInspectionJobs(database:typeof holding){
 const now=Date.now(),token=randomUUID();
 await database.prepare("UPDATE legal_processing_jobs SET state=CASE WHEN attempts<3 THEN 'queued' ELSE 'failed' END,error='PROCESSING_INTERRUPTED',lease_token=NULL,lease_until=NULL WHERE state='running' AND lease_until<?").bind(now).run();
 const job=await database.prepare(`UPDATE legal_processing_jobs SET state='running',attempts=attempts+1,lease_token=?,lease_until=? WHERE id=(SELECT j.id FROM legal_processing_jobs j WHERE j.state='queued' ORDER BY j.created_at FOR UPDATE OF j SKIP LOCKED LIMIT 1) RETURNING *`).bind(token,now+600000).first<{id:string;item_id:string;document_id:string;checksum:string;kind:string;actor_json:string}>();
 if(!job)return;
 const actor=JSON.parse(job.actor_json) as {userId:string},inspectionId=randomUUID();
 const result={text:'Native seeded OCR evidence for the retained completion oracle',pages:[{page:1,text:'Native seeded OCR evidence'}],pageMapping:false,truncated:false,checksum:job.checksum,requiresReview:true,inspectionId,processingJobId:job.id};
 await database.prepare("INSERT INTO legal_document_inspections(id,document_id,kind,result_json,created_by,created_at) VALUES(?,?,?,?,?,?)").bind(inspectionId,job.document_id,job.kind,JSON.stringify(result),actor.userId,now).run();
 await database.prepare("INSERT INTO legal_access_events VALUES(?,?,?,?,?,?)").bind(randomUUID(),job.item_id,job.document_id,actor.userId,`document.${job.kind}`,now).run();
 try{
  await withLegalQueuedCompletion(database,'legal_processing_jobs',job.id,async owner=>{await owner.prepare("UPDATE legal_processing_jobs SET state='completed',result_json=?,error=NULL,lease_token=NULL,lease_until=NULL WHERE id=? AND lease_token=? AND state='running'").bind(JSON.stringify(result),job.id,token).run();});
 }catch(error){
  const code=error instanceof Error&&'code' in error?String(error.code):'DOCUMENT_PROCESSING_FAILED';
  await database.prepare("UPDATE legal_processing_jobs SET state='failed',error=?,lease_token=NULL,lease_until=NULL WHERE id=? AND lease_token=?").bind(code,job.id,token).run();
 }
}
async function claimedFixture(kind:Kind){
 const account=await normalPortalAccount(),f=await seedExpenseCompany(holding,env.H001_FILES),owner=await f.member('original-queued-completion-'+kind,'legal_manager');await legalCommand(holding,owner,{action:'settings',enabled:true,aiEnabled:true},randomUUID());const item=await legalCommand(holding,owner,{action:'create',item:{kind:'contract',classification:'confidential',title:'Original '+kind+' claimed-job source',ownerId:owner.userId,data:{contractType:'Supply',parties:'Company and Supplier'}}},randomUUID());
 const command=async(action:string,extra:Record<string,unknown>={})=>legalCommand(holding,owner,{action,id:item.id,expectedVersion:(await access(holding,owner,item.id)).version,...extra},randomUUID());await command('document',{name:'Original immutable processing evidence',body:'Original source text for local inspection and supplied AI generation.'});const document=(await detail(holding,owner,item.id)).documents[0];await command('share',{documentId:document.id,email:account.email,expiresAt:Date.now()+86400000});const share=(await detail(holding,owner,item.id)).shares[0],source=await access(holding,owner,item.id),jobId=randomUUID();
 if(kind==='ai')await queueLegalAi(holding,owner,{id:item.id,expectedVersion:source.version,question:'Summarize the actual original evidence'},jobId);else await queueInspection(holding,owner,document.id,'ocr',jobId);
 let providerCalls=0;const generate:NonNullable<Parameters<typeof drainLegalAi>[2]> = async()=>{providerCalls++;return {result:{summary:'Unverified fixture summary; requires independent review',draft:'',risks:[],sources:[],claims:[]},inputTokens:1,outputTokens:1};};
 return {account,owner,item,document,share,source,jobId,drain:(replacement:NonNullable<Parameters<typeof drainLegalAi>[2]>=generate)=>kind==='ai'?drainLegalAi(holding,aiEnvironment,replacement):drainNativeInspectionJobs(holding),providerCalls:()=>providerCalls};
}
const table=(kind:Kind)=>kind==='ai'?'legal_ai_proposals':'legal_processing_jobs',terminal=(kind:Kind)=>kind==='ai'?'proposed':'completed';
it.each(['ai','inspection'] as const)('finalizes an actual claimed disabled %s job concurrently with its normal SSO Portal comment without a hidden database retry',async kind=>{
 const measured=await measureReads(async()=>{
  const f=await claimedFixture(kind),name='legal_completion_order_'+randomUUID().replaceAll('-',''),gate=await holding.pool.connect(),gatePid=Number((await gate.query<{pid:number}>('SELECT pg_backend_pid() pid')).rows[0].pid);await gate.query('SELECT pg_advisory_lock(hashtextextended($1,0))',[name]);await holding.exec(`CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock(hashtextextended('${name}',0));RETURN NEW;END $$;CREATE TRIGGER ${name} BEFORE UPDATE ON ${table(kind)} FOR EACH ROW WHEN (NEW.id='${f.jobId}' AND NEW.state='${terminal(kind)}') EXECUTE FUNCTION ${name}()`);
  const completing=f.drain(),commentKey=randomUUID();let external:Promise<Response>|undefined,writerPid:number|undefined,settled=false;
  try{for(let i=0;i<150;i++){const row=await holding.prepare('SELECT pid FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(gatePid).first<{pid:number}>();if(row){writerPid=Number(row.pid);break;}await new Promise(resolve=>setTimeout(resolve,10));}expect(writerPid).toBeDefined();expect(await holding.prepare(`SELECT state FROM ${table(kind)} WHERE id=?`).bind(f.jobId).first('state')).toBe('running');const req=request(portal,'/api/legal-portal/test',f.account.cookie,'POST',{action:'comment',shareId:f.share.id,body:'Original external comment while '+kind+' completion is paused'});req.headers.set('Idempotency-Key',commentKey);requestContext.headers=req.headers;external=POST(req,{params:Promise.resolve({holdingSlug:'test',path:[]})});void external.then(()=>{settled=true;},()=>{settled=true;});let observed=false;for(let i=0;i<150;i++){observed=settled||!!await holding.prepare('SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND ?=ANY(pg_blocking_pids(pid)) LIMIT 1').bind(writerPid!).first();if(observed)break;await new Promise(resolve=>setTimeout(resolve,10));}expect(observed).toBe(true);}
  finally{await gate.query('SELECT pg_advisory_unlock(hashtextextended($1,0))',[name]);await Promise.allSettled([completing,...(external?[external]:[])]);gate.release();await holding.exec(`DROP TRIGGER ${name} ON ${table(kind)};DROP FUNCTION ${name}()`);}
  await completing;expect((await external!)?.status).toBe(200);expect(await access(holding,f.owner,f.item.id)).toEqual(f.source);expect((await detail(holding,f.owner,f.item.id)).documents).toHaveLength(1);expect(await holding.prepare(`SELECT state,error FROM ${table(kind)} WHERE id=?`).bind(f.jobId).first()).toEqual({state:terminal(kind),error:null});
  if(kind==='ai'){expect(f.providerCalls()).toBe(1);expect(await holding.prepare("SELECT proposal->>'evidenceStatus' evidence_status,proposal->'provenance'->>'sourceHash' source_hash FROM legal_ai_proposals WHERE id=?").bind(f.jobId).first()).toEqual({evidence_status:'insufficient_evidence',source_hash:hash(JSON.stringify(f.source))});expect(await holding.prepare('SELECT status,input_tokens::int input_tokens,output_tokens::int output_tokens FROM ai_provider_usage WHERE id=?').bind(f.jobId).first()).toEqual({status:'succeeded',input_tokens:1,output_tokens:1});}
  else{expect(f.providerCalls()).toBe(0);expect(await holding.prepare("SELECT attempts,lease_token,lease_until,result_json::jsonb->>'checksum' checksum FROM legal_processing_jobs WHERE id=?").bind(f.jobId).first()).toEqual({attempts:1,lease_token:null,lease_until:null,checksum:f.document.checksum});expect(await holding.prepare('SELECT count(*)::int n FROM legal_document_inspections WHERE document_id=?').bind(f.document.id).first('n')).toBe(1);}
  expect(await holding.prepare('SELECT count(*)::int n FROM legal_comments WHERE created_by=?').bind(f.account.userId).first('n')).toBe(1);expect(await holding.prepare('SELECT count(*)::int n FROM legal_portal_receipts WHERE id=?').bind(commentKey).first('n')).toBe(1);
 });expect({deadlocks:measured.metrics.deadlockFailures??0,serialization:measured.metrics.serializationFailures??0,retries:measured.metrics.transactionRetries??0}).toEqual({deadlocks:0,serialization:0,retries:0});
});
it.each(['ai','inspection'] as const)('refuses a late queued-role withdrawal during actual disabled %s completion without publishing the output or rolling back completed provider work',async kind=>{
 const f=await claimedFixture(kind),name='legal_completion_authority_'+randomUUID().replaceAll('-','');await holding.exec(`CREATE FUNCTION ${name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.owner.assignmentId}';RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${name} AFTER UPDATE ON ${table(kind)} DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.id='${f.jobId}' AND NEW.state='${terminal(kind)}') EXECUTE FUNCTION ${name}()`);
 try{await f.drain();}finally{await holding.exec(`DROP TRIGGER ${name} ON ${table(kind)};DROP FUNCTION ${name}()`);}
  expect(await holding.prepare(`SELECT state,error FROM ${table(kind)} WHERE id=?`).bind(f.jobId).first()).toEqual({state:'failed',error:'LEGAL_ACCESS_CHANGED'});expect(await holding.prepare('SELECT revoked_at FROM assignments WHERE id=?').bind(f.owner.assignmentId).first('revoked_at')).toBeNull();expect(await access(holding,f.owner,f.item.id)).toEqual(f.source);
  if(kind==='ai'){expect(f.providerCalls()).toBe(1);expect(await holding.prepare('SELECT proposal FROM legal_ai_proposals WHERE id=?').bind(f.jobId).first('proposal')).toBeNull();expect(await holding.prepare('SELECT status,input_tokens::int input_tokens,output_tokens::int output_tokens FROM ai_provider_usage WHERE id=?').bind(f.jobId).first()).toEqual({status:'failed',input_tokens:1,output_tokens:1});}
  else{expect(f.providerCalls()).toBe(0);expect(await holding.prepare('SELECT result_json FROM legal_processing_jobs WHERE id=?').bind(f.jobId).first('result_json')).toBeNull();expect(await holding.prepare('SELECT count(*)::int n FROM legal_document_inspections WHERE document_id=?').bind(f.document.id).first('n')).toBe(1);expect(await holding.prepare("SELECT count(*)::int n FROM legal_access_events WHERE document_id=? AND actor_id=? AND action='document.ocr'").bind(f.document.id,f.owner.userId).first('n')).toBe(1);}
});
it('retains the original conflicted AI terminal and source provenance after a normal owner version advance during supplied generation',async()=>{
 const f=await claimedFixture('ai');let calls=0;await f.drain(async()=>{calls++;await legalCommand(holding,f.owner,{action:'comment',id:f.item.id,expectedVersion:f.source.version,body:'Normal human source update while the supplied generator runs',visibility:'internal'},randomUUID());return {result:{summary:'Unverified generated fixture requires review',draft:'',risks:[],sources:[],claims:[]},inputTokens:1,outputTokens:1};});
 expect(calls).toBe(1);expect((await access(holding,f.owner,f.item.id)).version).toBe(f.source.version+1);expect(await holding.prepare("SELECT state,error,proposal->'provenance'->>'sourceHash' source_hash,(proposal->'provenance'->>'sourceVersion')::int source_version FROM legal_ai_proposals WHERE id=?").bind(f.jobId).first()).toEqual({state:'conflicted',error:null,source_hash:hash(JSON.stringify(f.source)),source_version:f.source.version});expect(await holding.prepare('SELECT status,input_tokens::int input_tokens,output_tokens::int output_tokens FROM ai_provider_usage WHERE id=?').bind(f.jobId).first()).toEqual({status:'failed',input_tokens:0,output_tokens:0});expect((await detail(holding,f.owner,f.item.id)).documents).toHaveLength(1);
});
