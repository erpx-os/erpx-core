import {afterEach,beforeEach,describe,expect,test,vi} from 'vitest';
const nativeRequestMock=vi.hoisted(()=>({request:vi.fn()}));
vi.mock('@erpx/platform-runtime-server/public/native-http',()=>({nativeRequest:nativeRequestMock.request}));
import {createAiGatewayApplication,type AiGatewayRepository,type AiGatewayReservationRepository} from "@erpx/agent-server/application/gateway";
import {reservationAllowed,type AiPolicyFacts,type AiGatewayFacts} from "@erpx/agent-server/domain/gateway";
import {createAgentGovernanceApplication,createAssistantGovernanceGuards,type AgentGovernanceRepository} from "@erpx/agent-server/application/governance";
import {createWorkspaceAssistantApplication,type AssistantRepository} from "@erpx/agent-server/application/assistant";
type WorkspaceAssistantPorts<Effect> = Parameters<typeof createWorkspaceAssistantApplication<Effect>>[0];
import type {AssistantGovernance} from "@erpx/agent-server/domain/governance";
import {scopeKey} from "@erpx/agent-server/domain/assistant";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {collaborationHomeSources} from '@erpx/agent-server/adapters/collaboration-home-sources';
import {collaborationTextSources} from '@erpx/agent-server/adapters/collaboration-text-sources';
import {collaborationAgentSources} from '@erpx/agent-server/adapters/collaboration-agent-sources';
import {collaborationAiSources} from '@erpx/agent-server/adapters/collaboration-ai-sources';
import {nativeAgentGuard,nativeAgentReadAll,nativeAgentReadFirst,nativeAgentReadPlan} from '../../../modules/agent/server/src/adapters/native-agent-read';
import {AGENT_LOCK_PRIVATE_SESSION,nativeAgentLock} from '../../../modules/agent/server/src/adapters/native-agent-lock';
const actor:WorkContext={userId:'author',name:'Owner',email:'owner@example.test',assignmentId:'assignment',role:'holding_owner',companyId:'company',branchId:null,departmentId:null,holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',scope:{kind:'holding',holdingId:'holding',holdingSlug:'holding',holdingName:'Holding',companyId:'company'},assignmentScope:'holding',inherited:false,modules:['agent','collaboration'],assignments:[],workspaces:[]};
const policy:AiPolicyFacts={platform_enabled:true,monthly_request_limit:10,monthly_spend_cap_satang:100,reservation_satang:10,updated_by:'owner',updated_at:42,monthly_requests:1,monthly_reserved_or_verified_satang:0,pending_platform_cost_requests:0};
const scope:AiGatewayFacts={holdingId:'holding',companyId:'company',branchId:null,connectionId:null,fundingSource:'erpx',feature:'assistant',requestId:'request'};
const governance:AssistantGovernance={sessionId:'session',assignmentId:null,assignmentVersion:null,agentVersionId:null,agentVersionRevision:null,catalogVersion:null,poolId:null,poolVersion:null,prompt:null,allowedSources:['/']};
/** Unexpected facts fail immediately; only typed staged effects have a recorder. */
function repository<Repository extends object>(facts:Partial<Repository>,calls:string[]):Repository{return new Proxy(facts,{get(target,name){if(name==='then')return undefined;if(name in target)return target[name as keyof Repository];if(typeof name==='string'&&/^(prepare|guard|lock|clear)/.test(name))return ()=>{calls.push(name);return name;};return ()=>{throw new Error('Unexpected operation: '+String(name));};}})as Repository;}
function gateway(facts:Partial<AiGatewayRepository>={}){const calls:string[]=[],tx=repository<AiGatewayReservationRepository>({async lockHolding(){calls.push('lock');},async policy(){calls.push('policy');return policy;},async reservationFacts(){calls.push('scope');return {scopeValid:true,alreadyReserved:false};},async reserve(){calls.push('reserve');return true;},...facts},calls),r=repository<AiGatewayRepository>(facts,calls);const app=createAiGatewayApplication({repository:r,reservations:{async run(action){calls.push('begin');try{const result=await action(tx);calls.push('commit');return result;}catch(error){calls.push('rollback');throw error;}}},clock:{now:()=>42},identifiers:{next:()=> 'id'}});return {calls,app};}
function gov(facts:Partial<AgentGovernanceRepository<string>>={}){const calls:string[]=[],r=repository<AgentGovernanceRepository<string>>({async policyCandidates(){return [];},async latestPrivateSession(){return null;},async batch(effects){calls.push('batch:'+effects.join(','));},...facts},calls);return {calls,r,app:createAgentGovernanceApplication({async repository(){calls.push('repository');return r;},clock:{now:()=>42},async hash(input){return 'digest:'+input;},authorize:()=>calls.push('authority')})};}
function assistant(facts:Partial<AssistantRepository<string>>={}){const calls:string[]=[],r=repository<AssistantRepository<string>>({async verifyAuthority(){calls.push('authority');},async conversationTurns(){return [];},async previousTurn(){return null;},async commit(_actor,_key,operation,_input,_id,_version,result,effects){calls.push(operation+':'+effects.join(','));return result;},async batch(effects){calls.push('batch:'+effects.join(','));},quotaLock:()=> 'quota-lock',snapshotGuard:()=> 'snapshot',usage:async (_id,_snapshot,_feature,status)=> 'usage:'+status,governanceGuards:()=> ['governance'],...facts},calls),posts:{id:string;version:number}[]=[];const ports:WorkspaceAssistantPorts<string>={repository:r,sources:repository({async assertProductionModuleEnabled(){calls.push('rollout');},async homePosts(){return posts;}} as Partial<WorkspaceAssistantPorts<string>['sources']>,calls),clock:{now:()=>42},identifiers:{next:()=> 'authority-key'},async hash(value){return 'digest:'+value;},production:false,async provider(){calls.push('provider');return {endpoint:{baseUrl:'https://provider.test',apiKey:null,model:'model'},snapshot:{companyId:'company',connectionId:null,revision:0,model:'model',settingsVersion:0,kind:'text'}};},async providerOverview(){throw new Error('Unexpected settings projection');},bindGateway:(endpoint)=>endpoint,async generate(){calls.push('generate');return {result:{answer:'Guide only',sourceIds:['secret'],followUps:[]},inputTokens:1,outputTokens:2};},async generateTranslation(){throw new Error('Unexpected translation');},governance:{async context(){calls.push('context');return governance;},async validate(){calls.push('validate');},async record(_actor,input){calls.push('evidence:'+input.outcome);}}};return {calls,ports,posts,app:createWorkspaceAssistantApplication(ports)};}
const ask={path:'/home',mode:'page' as const,contextPaths:[],question:'Which work should I review?'};
describe('Agent budget policy and transaction',()=>{
 test.each([{funding:'erpx' as const,p:{...policy,platform_enabled:false},scope:true,duplicate:false,allowed:false},{funding:'byok' as const,p:{...policy,platform_enabled:false,monthly_reserved_or_verified_satang:200},scope:true,duplicate:false,allowed:true},{funding:'erpx' as const,p:{...policy,monthly_requests:10},scope:true,duplicate:false,allowed:false},{funding:'erpx' as const,p:{...policy,monthly_reserved_or_verified_satang:91},scope:true,duplicate:false,allowed:false},{funding:'byok' as const,p:policy,scope:false,duplicate:false,allowed:false},{funding:'byok' as const,p:policy,scope:true,duplicate:true,allowed:false}])('budget eligibility $funding/$allowed',row=>{expect(reservationAllowed(row.p,row.funding,row.scope,row.duplicate)).toBe(row.allowed);});
 test('reservation locks and reads the supplied transaction before accepting the provider attempt',async()=>{const f=gateway();await f.app.reserveAiGatewayRequest(scope,'provider','model');expect(f.calls).toEqual(['begin','lock','policy','scope','reserve','commit']);});
 test('concurrent fence rejection rolls back without returning a reservation',async()=>{const f=gateway({async reserve(){return false;}});await expect(f.app.reserveAiGatewayRequest(scope,'provider','model')).rejects.toMatchObject({code:'AI_GATEWAY_BLOCKED'});expect(f.calls.at(-1)).toBe('rollback');});
});
describe('Agent independent governance and private sessions',()=>{
 test('unapproved applicable policies block new private session creation',async()=>{const f=gov({async policyCandidates(){return [{scope_path:'/',version_status:'draft',catalog_status:'approved'}];}});await expect(f.app.assistantGovernanceContext(actor,'home','scope','/home')).rejects.toMatchObject({code:'AI_AGENT_UNAVAILABLE'});expect(f.calls.some(c=>c.startsWith('batch'))).toBe(false);});
 test('expired private sessions get a stable incremented generation and controls together',async()=>{let generation=0;const f=gov({async latestPrivateSession(){return {id:'old',generation:2,status:'active',expires_at:41};},async preparePrivateSession(_id,_company,_user,_assignment,_scope,_conversation,_assigned,_now,number){generation=number;return 'session';},async preparePrivateSessionControls(){return 'controls';}});const result=await f.app.assistantGovernanceContext(actor,'home','scope','/home');expect(result.sessionId).toContain('3');expect(generation).toBe(3);expect(f.calls.at(-1)).toBe('batch:session,controls');});
 test('private expiry blocks continuing even if the approved policy is unchanged',async()=>{const f=gov({async activePrivateSession(){return null;}});await expect(f.app.validateAssistantGovernance(actor,'/home',governance)).rejects.toMatchObject({code:'AI_SESSION_EXPIRED'});});
 test('governance effects lock the assigned pool before checking policy facts',()=>{const f=gov();createAssistantGovernanceGuards(f.r)(actor,'key','/home',{...governance,assignmentId:'assigned',poolId:'pool'});expect(f.calls).toEqual(['lockSession','guardPrivateSession','lockApprovedAssignment','lockAssignedPool','guardApprovedPolicy']);});
});
describe('Workspace assistant authorization and evidence',()=>{
 test.each(['/crm','/customers'])('%s guide preserves Commerce authority and rejects unauthorized or revoked contexts before evidence and provider reads',async(path)=>{
  const iam={roleRevision:1,identityVersion:1,permissions:['commerce.read'],grantablePermissions:[],principalId:actor.userId,personId:null,freshUntil:null};
   for(const eligible of [actor,{...actor,role:'sales_operator'},{...actor,role:'custom_commerce_reader',iam}]){
    const f=assistant(),sources=await f.app.assistantSources(eligible,path);
    expect(sources).toHaveLength(1);expect(sources[0]).toMatchObject({path,version:'1'});expect(sources[0].id).toMatch(/^guide:/);expect(f.calls).toEqual(['rollout']);
   }
   for(const denied of [{...actor,role:'staff'},{...actor,iam:{...iam,permissions:[]}},{...actor,iam:{...iam,permissions:['people.read']}}]){
    const f=assistant();await expect(f.app.assistantSources(denied,path)).rejects.toMatchObject({status:403,code:'AI_CONTEXT_FORBIDDEN'});expect(f.calls).toEqual(['rollout']);
   }
   const revoked=assistant({async verifyAuthority(){throw new Error('revoked');}});await expect(revoked.app.assistantView({...actor,iam},path,'page')).rejects.toMatchObject({status:409,code:'WORK_CONTEXT_CHANGED'});expect(revoked.calls).toEqual([]);
   const cross=assistant();await expect(cross.app.askAssistant({...actor,iam},{...ask,path,mode:'workspace',contextPaths:[path==='/crm'?'/customers':'/crm']},'cross')).rejects.toMatchObject({status:403,code:'AI_CONTEXT_FORBIDDEN'});expect(cross.calls).toEqual(['authority']);
 });
 test('revoked work context stops before any provider or source is read',async()=>{const f=assistant({async verifyAuthority(){throw new Error('revoked');}});await expect(f.app.askAssistant(actor,ask,'key')).rejects.toMatchObject({code:'WORK_CONTEXT_CHANGED'});expect(f.calls).toEqual([]);});
 test('page mode refuses extra contexts before provider IO',async()=>{const f=assistant();await expect(f.app.askAssistant(actor,{...ask,contextPaths:['/work']},'key')).rejects.toMatchObject({code:'AI_CONTEXT_FORBIDDEN'});expect(f.calls).toEqual(['authority']);});
 test('limited home rollout retains only the manual guide',async()=>{const f=assistant();f.ports.sources.assertProductionModuleEnabled=async()=>{throw new BusinessRuleError(403,'FEATURE_COMING_SOON','Coming soon');};expect((await f.app.assistantSources(actor,'/home')).map(s=>s.id.startsWith('guide:'))).toEqual([true]);});
 test('production Finance engine context is rejected before source queries',async()=>{const f=assistant();f.ports.production=true;await expect(createWorkspaceAssistantApplication(f.ports).assistantSources(actor,'/finance?view=engines')).rejects.toMatchObject({code:'FEATURE_COMING_SOON'});expect(f.calls).toEqual([]);});
 test('completed same-context replay checks governance and avoids provider IO',async()=>{const f=assistant(),sources=await f.app.assistantSources(actor,'/home');f.ports.repository.previousTurn=async()=>({id:'key',question:ask.question,paths_json:JSON.stringify(['/home']),sources_json:JSON.stringify(sources.map(({id,title,path,version,source})=>({id,title,path,version,...(source?{source}:{})}))),answer_json:null,state:'ready',created_at:42,private_session_id:'session',user_id:actor.userId,company_id:actor.companyId,assignment_id:actor.assignmentId,scope_key:scopeKey(actor)});f.calls.length=0;expect(await createWorkspaceAssistantApplication(f.ports).askAssistant(actor,ask,'key')).toEqual({id:'key'});expect(f.calls).toEqual(['authority','context','rollout','validate']);});
 test('a changed source after provider response never commits a ready answer',async()=>{const f=assistant();f.ports.generate=async()=>{f.posts.push({id:'changed',version:2});return {result:{answer:'Answer',sourceIds:[],followUps:[]},inputTokens:1,outputTokens:1};};await expect(createWorkspaceAssistantApplication(f.ports).askAssistant(actor,ask,'key')).rejects.toMatchObject({code:'AI_SOURCE_CHANGED'});expect(f.calls.some(c=>c.startsWith('assistant.message.complete'))).toBe(false);expect(f.calls).toContain('evidence:failed');expect(f.calls).toContain('batch:prepareFailedTurn,usage:failed');});
 test('completion includes governance, provider snapshot and usage in the same staged command',async()=>{const f=assistant();expect(await f.app.askAssistant(actor,ask,'key')).toEqual({id:'key'});expect(f.calls).toContain('assistant.message.complete:governance,snapshot,prepareAnswer,usage:succeeded');expect(f.calls.at(-1)).toBe('evidence:succeeded');});
 test('late completion failure records failed usage and does not return success',async()=>{const f=assistant();f.ports.repository.commit=async(_actor,_key,op,_input,_id,_version,result)=>{if(op==='assistant.message.complete')throw new Error('late outbox failure');return result;};await expect(createWorkspaceAssistantApplication(f.ports).askAssistant(actor,ask,'key')).rejects.toThrow('late outbox failure');expect(f.calls).toContain('batch:prepareFailedTurn,usage:failed');expect(f.calls.at(-1)).toBe('evidence:failed');});
});
describe('Agent home AI name native read family',()=>{
 const homeSql='SELECT home_ai_name FROM ai_company_settings WHERE company_id=?';
 const historySql='SELECT 1 FROM ai_home_name_history WHERE company_id=? AND name=?';
 test('the owner registry owns the only home AI name and history literals',async()=>{
  const {readFile}=await import('node:fs/promises');
  const base=new URL('../../../modules/agent/server/src/adapters/',import.meta.url);
  const registry=(await readFile(new URL('native_read_sql.rs',base),'utf8')).replaceAll('\\n','\n');
  expect(registry).toContain(homeSql);
  expect(registry).toContain(historySql);
  for(const name of ['collaboration-home-sources.ts','collaboration-text-sources.ts','collaboration-agent-sources.ts']){
   const source=await readFile(new URL(name,base),'utf8');
   expect(source,name).not.toContain(homeSql);
   expect(source,name).not.toContain('SELECT home_ai_name');
  }
  expect(await readFile(new URL('collaboration-home-sources.ts',base),'utf8')).toContain("'ag_rd_home_ai_name'");
  for(const name of ['collaboration-text-sources.ts','collaboration-agent-sources.ts']){
   const source=await readFile(new URL(name,base),'utf8');
   expect(source,name).not.toContain("'ag_rd_home_ai_name'");
   expect(source,name).toContain('homeAiName(db, companyId)');
  }
  const text=await readFile(new URL('collaboration-text-sources.ts',base),'utf8');
  expect(text).not.toContain(historySql);
  expect(text).toContain("'ag_rd_home_name_history_exists'");
 });
});
describe('Agent workspace-turns monthly usage fixed-SQL read family',()=>{
 test('the canonical owner fixed SQL is the only authored monthly usage literal',async()=>{
  const {readFile}=await import('node:fs/promises');
  const base=new URL('../../../modules/agent/server/src/adapters/',import.meta.url);
  const read=async(name:string)=>(await readFile(new URL(name,base),'utf8'));
  for(const name of ['collaboration-agent-sources.ts','collaboration-ai-sources.ts']){
   const source=await read(name);
   const literals=source.match(/SELECT company_id,to_char\(to_timestamp\(created_at\/1000\.0\) AT TIME ZONE 'UTC','YYYY-MM'\) AS month FROM ai_workspace_turns/g)??[];
   expect(literals,name).toHaveLength(0);
  }
  await expect(read('agent-monthly-usage-source.ts')).rejects.toThrow();
  expect(await read('native_read_sql.rs')).toContain("SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')");
  await expect(read('records-ai-quota.ts')).rejects.toThrow();
  expect(await read('collaboration-agent-sources.ts')).toContain("'ag_rd_collaboration_agent_quota'");
  expect(await read('collaboration-ai-sources.ts')).toContain("'ag_guard_collaboration_ai_quota'");
 });
 test('quota reads and guards delegate to the native registries with closed kinds',async()=>{
  const {readFile}=await import('node:fs/promises');
  const base=new URL('../../../modules/agent/server/src/adapters/',import.meta.url);
  const read=async(name:string)=>(await readFile(new URL(name,base),'utf8'));
  expect(await read('collaboration-agent-sources.ts')).toContain("nativeAgentReadFirst<{ allowed: number }>('ag_rd_collaboration_agent_quota'");
  expect(await read('collaboration-agent-sources.ts')).toContain("nativeAgentGuard('ag_guard_collaboration_agent_quota'");
  await expect(read('collaboration-guided-intake-quota.ts')).rejects.toThrow();
  await expect(read('executive-generation-quota.ts')).rejects.toThrow();
  expect(await read('native_read_sql.rs')).toContain('ag_guard_executive_generation_quota');
 });
});
describe('Agent assistant-rate fixed-SQL read family',()=>{
 test('the canonical owner fixed SQL is the only authored rate-guard literal',async()=>{
  const {readFile}=await import('node:fs/promises');
  const base=new URL('../../../modules/agent/server/src/adapters/',import.meta.url);
  await expect(readFile(new URL('operations-guided-intake-facts.ts',base),'utf8')).rejects.toThrow();
  const consumer=await readFile(new URL('workspace-assistant.ts',base),'utf8');
  const lockRegistry = await readFile(new URL('native_read_sql.rs', base), 'utf8');
  expect(lockRegistry).toContain('ag_guard_assistant_rate');
  expect(lockRegistry).toContain('(SELECT count(*) FROM ai_workspace_turns WHERE company_id=? AND created_at>?)<20');
  expect(consumer.match(/\(SELECT count\(\*\) FROM ai_workspace_turns WHERE company_id=\? AND created_at>\?\)<20/g)??[]).toHaveLength(0);
  expect(consumer).toContain("'ag_guard_assistant_rate'");
 });
 test('guided-intake guard composes the one fixed SQL with unchanged args',()=>{
  const descriptor=nativeAgentGuard('ag_guard_assistant_rate','id','assistant-rate',['company',42],{} as never,'company') as unknown as {__nativeWrite:boolean;values?:unknown[]};
  expect(descriptor.__nativeWrite).toBe(true);
  expect(descriptor.values).toBeUndefined();
 });
});

describe('native Agent caller-unit read plan',()=>{
 const configKey='ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG',workflowKey='ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG';
 const originalConfig=process.env[configKey],originalWorkflow=process.env[workflowKey];
 const configure=()=>{process.env[configKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:62802',holdingSlug:'acme',holdingId:'h001',origin:'https://acme.jesadakorn.com',timeoutMs:15000});process.env[workflowKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:62802',timeoutMs:15000});};
 const nativeReadDb=(rows:Record<string,unknown>[]=[{id:'row-1'}])=>{const calls:{sql:string;values:unknown[]}[]=[];const db={prepare(sql:string){const statement={bind(...values:unknown[]){calls.push({sql,values});return statement;},async all(){return {results:rows,success:true,meta:{changes:0,duration:0}};},async first(){return rows[0]??null;},async run(){return {results:[],success:true,meta:{changes:1,duration:0}};},async raw(){return [];}};return statement;},async batch(statements:{all():Promise<unknown>}[]){return Promise.all(statements.map(statement=>statement.all()));}};return {db:db as never,calls};};
 const reply=(body:unknown,status=200)=>new Response(JSON.stringify(body),{status,headers:{'content-type':'application/json'}});
 beforeEach(()=>{configure();nativeRequestMock.request.mockReset();});
 afterEach(()=>{vi.unstubAllGlobals();nativeRequestMock.request.mockReset();if(originalConfig===undefined)delete process.env[configKey];else process.env[configKey]=originalConfig;if(originalWorkflow===undefined)delete process.env[workflowKey];else process.env[workflowKey]=originalWorkflow;});
 test('plans one owner SELECT and executes it on the caller unit with the exact binds',async()=>{
  const sql='SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL';
  nativeRequestMock.request.mockImplementation(async()=>reply({data:{kind:'ag_rd_ai_connection',statements:[{sql,values:['conn-1','company-1']}]}}));
  const {db,calls}=nativeReadDb();
  const result=await nativeAgentReadAll('ag_rd_ai_connection',['conn-1','company-1'],db);
  expect(result.results).toEqual([{id:'row-1'}]);
  expect(calls).toEqual([{sql,values:['conn-1','company-1']}]);
  const [url,init,timeout]=nativeRequestMock.request.mock.calls[0] as unknown as [URL,{method:string;headers:Record<string,string>;body:string},number];
  expect(String(url)).toContain('/api/v1/holdings/acme/agent/read-plan');
  expect(timeout).toBe(15000);
  expect(init.method).toBe('POST');
  expect(init.headers.host).toBe('acme.jesadakorn.com');
  expect(init.headers.origin).toBe('https://acme.jesadakorn.com');
  expect(init.headers['idempotency-key']).toMatch(/^agent-read-[0-9a-f]{32}$/);
  const body=JSON.parse(init.body as string) as {kind:string;values:unknown[]};
  expect(body).toEqual({kind:'ag_rd_ai_connection',values:['conn-1','company-1']});
  expect(JSON.stringify(body)).not.toContain('SELECT');
 });
 test('executes a first read with driver first semantics',async()=>{
  const sql='SELECT * FROM ai_workspace_turns WHERE id=?';
  nativeRequestMock.request.mockImplementation(async()=>reply({data:{kind:'ag_rd_workspace_turn',statements:[{sql,values:['turn-1']}]}}));
  const {db,calls}=nativeReadDb([{id:'turn-1',state:'ready'}]);
  expect(await nativeAgentReadFirst('ag_rd_workspace_turn',['turn-1'],db)).toEqual({id:'turn-1',state:'ready'});
  expect(calls).toEqual([{sql,values:['turn-1']}]);
 });
 test('rejects an unexpected kind, SQL shape or bind count before touching the caller unit',async()=>{
  nativeRequestMock.request.mockImplementation(async()=>reply({data:{kind:'ag_rd_workspace_turn',statements:[{sql:'SELECT 1',values:[]}]}}));
  await expect(nativeAgentReadPlan('ag_rd_ai_connection',['conn-1','company-1'])).rejects.toMatchObject({status:503,code:'AGENT_NATIVE_READ_RESPONSE_INVALID'});
  nativeRequestMock.request.mockImplementation(async()=>reply({error:{code:'AGENT_OWNER_WRITE_INVALID',message:'Review the owner write request.'}},422));
  await expect(nativeAgentReadPlan('ag_rd_ai_connection',['conn-1','company-1'])).rejects.toMatchObject({status:422,code:'AGENT_OWNER_WRITE_INVALID'});
  nativeRequestMock.request.mockImplementation(async()=>new Response('Not Found',{status:404,headers:{'content-type':'text/plain'}}));
  await expect(nativeAgentReadPlan('ag_rd_ai_connection',['conn-1','company-1'])).rejects.toMatchObject({status:404,code:'AGENT_NATIVE_READ_FAILED'});
  nativeRequestMock.request.mockImplementation(async()=>reply({},503));
  await expect(nativeAgentReadPlan('ag_rd_ai_connection',['conn-1','company-1'])).rejects.toMatchObject({status:503,code:'AGENT_NATIVE_READ_UNAVAILABLE'});
  nativeRequestMock.request.mockRejectedValue(new Error('connect refused'));
  await expect(nativeAgentReadPlan('ag_rd_ai_connection',['conn-1','company-1'])).rejects.toMatchObject({status:503,code:'AGENT_NATIVE_READ_UNAVAILABLE'});
  const {db,calls}=nativeReadDb();expect(calls).toEqual([]);void db;
 });
 test('lazily plans one guard and hands the exact condition to the Workflow assertion on the caller unit',async()=>{
  const guardSql='EXISTS(SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status=\'active\' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)';
  const assertionSql='INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (EXISTS(SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status=\'active\' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)) THEN 1 ELSE 0 END)';
  nativeRequestMock.request.mockImplementation(async()=>reply({data:{kind:'ag_guard_private_session',statements:[{sql:guardSql,values:['session-1','company-1','user-1','assignment-1']}]}}));
  const fetchMock=vi.fn(async()=>reply({data:{sql:assertionSql,values:['key:guard','private-session','session-1','company-1','user-1','assignment-1']}}));vi.stubGlobal('fetch',fetchMock);
  const {db,calls}=nativeReadDb([]);
  const guard=nativeAgentGuard('ag_guard_private_session','key:guard','private-session',['session-1','company-1','user-1','assignment-1'],db,'company-1') as unknown as {__nativeWrite:boolean;values?:unknown[];run():Promise<unknown>};
  expect(guard.__nativeWrite).toBe(true);expect(guard.values).toBeUndefined();
  await guard.run();
  expect(nativeRequestMock.request).toHaveBeenCalledTimes(1);
  expect(fetchMock).toHaveBeenCalledTimes(1);
  const assertionCall=fetchMock.mock.calls[0] as unknown as [URL,RequestInit];
  const body=JSON.parse(assertionCall[1].body as string) as {kind:string;values:unknown[]};
  expect(body.kind).toBe('wf_native_command_assertions_3');
  expect(body.values).toEqual(['key:guard','private-session','session-1','company-1','user-1','assignment-1',guardSql]);
  expect(calls).toEqual([{sql:assertionSql,values:['key:guard','private-session','session-1','company-1','user-1','assignment-1']}]);
 });
 test('home-name readers run the owner plan on the caller unit with only the company bind',async()=>{
  const sql='SELECT home_ai_name FROM ai_company_settings WHERE company_id=?';
  nativeRequestMock.request.mockImplementation(async()=>reply({data:{kind:'ag_rd_home_ai_name',statements:[{sql,values:['company']}]}}));
  for(const read of [
   (db:never)=>collaborationHomeSources(db).aiName('company'),
   (db:never)=>collaborationTextSources(db).assistantName('company'),
   (db:never)=>collaborationTextSources(db).currentAssistantName('company'),
   (db:never)=>collaborationAgentSources(db).assistantName('company'),
  ]){
   const {db,calls}=nativeReadDb([{home_ai_name:'Guide'}]);
   await expect(read(db)).resolves.toEqual({home_ai_name:'Guide'});
   expect(calls).toEqual([{sql,values:['company']}]);
  }
  const body=JSON.parse((nativeRequestMock.request.mock.calls[0] as unknown as [URL,{body:string}])[1].body) as {kind:string;values:unknown[]};
  expect(body).toEqual({kind:'ag_rd_home_ai_name',values:['company']});
 });
 test('the previous-name witness runs the owner plan on the caller unit',async()=>{
  const sql='SELECT 1 FROM ai_home_name_history WHERE company_id=? AND name=?';
  nativeRequestMock.request.mockImplementation(async()=>reply({data:{kind:'ag_rd_home_name_history_exists',statements:[{sql,values:['company','Guide']}]}}));
  const {db,calls}=nativeReadDb([{one:1}]);
  await expect(collaborationTextSources(db).previousAssistantName('company','Guide')).resolves.toEqual({one:1});
  expect(calls).toEqual([{sql,values:['company','Guide']}]);
 });
 test('the lock descriptor plans lazily and runs the owner statement on the caller unit',async()=>{
  const sql='SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE';
  nativeRequestMock.request.mockImplementation(async()=>reply({data:{kind:AGENT_LOCK_PRIVATE_SESSION,statements:[{sql,values:['session-1']}]}}));
  const {db,calls}=nativeReadDb([]);
  const lock=nativeAgentLock(AGENT_LOCK_PRIVATE_SESSION,['session-1'],db) as unknown as {__nativeWrite:boolean;run():Promise<unknown>};
  expect(lock.__nativeWrite).toBe(true);
  expect(nativeRequestMock.request).not.toHaveBeenCalled();
  await lock.run();
  expect(calls).toEqual([{sql,values:['session-1']}]);
  const [lockUrl,lockInit,lockTimeout]=nativeRequestMock.request.mock.calls[0] as unknown as [URL,{headers:Record<string,string>;body:string},number];
  expect(String(lockUrl)).toContain('/api/v1/holdings/acme/agent/lock-plan');
  expect(lockTimeout).toBe(15000);
  expect(lockInit.headers.host).toBe('acme.jesadakorn.com');
  expect(lockInit.headers['idempotency-key']).toMatch(/^agent-lock-[0-9a-f]{32}$/);
  const body=JSON.parse(lockInit.body) as {kind:string;values:unknown[]};
  expect(body).toEqual({kind:AGENT_LOCK_PRIVATE_SESSION,values:['session-1']});
  nativeRequestMock.request.mockImplementation(async()=>new Response('Not Found',{status:404,headers:{'content-type':'text/plain'}}));
  await expect(lock.run()).rejects.toMatchObject({status:404,code:'AGENT_NATIVE_LOCK_FAILED'});
  nativeRequestMock.request.mockRejectedValue(new Error('connect refused'));
  await expect(lock.run()).rejects.toMatchObject({status:503,code:'AGENT_NATIVE_LOCK_UNAVAILABLE'});
 });
 test('read and lock transports use nativeRequest, never global fetch for the Host-carrying call',async()=>{
  const {readFile}=await import('node:fs/promises');
  const base=new URL('../../../modules/agent/server/src/adapters/',import.meta.url);
  for(const name of ['native-read-plan.ts','native-agent-lock.ts']){
   const source=await readFile(new URL(name,base),'utf8');
   expect(source,name).toContain("from '@erpx/platform-runtime-server/public/native-http'");
   expect(source,name).toContain('nativeRequest(url, {');
   expect(source,name).not.toMatch(/\bfetch\s*\(/);
  }
  const readBridge=await readFile(new URL('native-agent-read.ts',base),'utf8');
  expect(readBridge).toContain('planNativeAgentRead');
  expect(readBridge).not.toMatch(/\bfetch\s*\(/);
 });
});

describe('Agent read-tail r29 native read family',()=>{
 const retired={
  ag_rd_home_ai_name:'SELECT home_ai_name FROM ai_company_settings WHERE company_id=?',
  ag_rd_home_name_history_exists:'SELECT 1 FROM ai_home_name_history WHERE company_id=? AND name=?',
  ag_rd_commercial_earliest_ai_usage:'SELECT MIN(created_at) earliest FROM ai_provider_usage',
  ag_rd_ai_gateway_policy:"SELECT p.platform_enabled,p.monthly_request_limit::bigint monthly_request_limit,p.monthly_spend_cap_satang,p.reservation_satang,p.updated_by,p.updated_at,\n    (SELECT count(*)::bigint FROM ai_gateway_requests r WHERE r.created_at>=? AND r.created_at<?) monthly_requests,\n    (SELECT coalesce(sum(coalesce(e.thb_satang,r.reservation_satang)),0)::bigint FROM ai_gateway_requests r\n      LEFT JOIN ai_provider_cost_evidence e ON e.request_id=r.id\n      WHERE r.funding_source='erpx' AND r.created_at>=? AND r.created_at<?) monthly_reserved_or_verified_satang,\n    (SELECT count(*)::bigint FROM ai_gateway_requests r LEFT JOIN ai_provider_cost_evidence e ON e.request_id=r.id\n      WHERE r.funding_source='erpx' AND r.status='succeeded' AND e.reconciled_at IS NULL\n        AND r.created_at>=? AND r.created_at<?) pending_platform_cost_requests\n    FROM ai_gateway_policies p WHERE p.singleton=1",
  ag_rd_commercial_ai_usage:"SELECT COALESCE(g.id,a.id) id,COALESCE(g.company_id,a.company_id) company_id,\n        CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END branch_id,COALESCE(g.model,a.model) model,\n        COALESCE(g.feature,a.feature) feature,a.status,\n        COALESCE(g.input_tokens,a.input_tokens,0) input_tokens,\n        COALESCE(g.output_tokens,a.output_tokens,0) output_tokens,\n        CASE WHEN g.id IS NULL THEN COALESCE(a.funding_source,'unknown')\n             WHEN a.id IS NULL THEN g.funding_source\n             WHEN a.branch_id IS DISTINCT FROM g.branch_id\n               OR a.model IS DISTINCT FROM g.model\n               OR a.feature IS DISTINCT FROM g.feature THEN 'unknown'\n             WHEN a.funding_source=g.funding_source THEN g.funding_source\n             ELSE 'unknown' END funding_source,\n        COALESCE(g.created_at,a.created_at) created_at,\n        g.status gateway_status,g.provider,g.model gateway_model,g.units_json::text units_json,\n        e.provider_statement_id,e.thb_satang verified_cost_satang,e.verified_at,e.reconciled_at\n      FROM ai_gateway_requests g\n      FULL OUTER JOIN ai_provider_usage a ON a.id=g.usage_id AND a.company_id=g.company_id\n      LEFT JOIN ai_provider_cost_evidence e ON e.request_id=g.id\n      WHERE COALESCE(g.created_at,a.created_at)>=? AND COALESCE(g.created_at,a.created_at)<?\n        AND (g.holding_id IS NULL OR g.holding_id=?)\n        AND (?::text IS NULL OR (CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END)=?)\n      ORDER BY COALESCE(g.created_at,a.created_at) DESC,COALESCE(g.id,a.id) DESC",
 };
 test('the closed registry owns each retired statement byte for byte',async()=>{
  const {readFile}=await import('node:fs/promises');
  const registry=(await readFile(new URL('../../../modules/agent/server/src/adapters/native_read_sql.rs',import.meta.url),'utf8')).replaceAll('\\n','\n');
  for(const [kind,sql] of Object.entries(retired)){
   expect(registry,kind).toContain(kind);
   expect(registry,kind).toContain(sql);
  }
 });
 test('the commercial and gateway callers delegate with unchanged binds and no literal',async()=>{
  const {readFile}=await import('node:fs/promises');
  const read=(name:string)=>readFile(new URL(`../../../modules/agent/server/src/adapters/${name}`,import.meta.url),'utf8');
  const commercial=await read('commercial-usage-facts.ts');
  expect(commercial).toContain("nativeAgentReadAll<AiRow>('ag_rd_commercial_ai_usage',[start,end,binding.id,branchId,branchId],db)");
  expect(commercial).toContain("nativeAgentReadFirst<{ earliest: number | null }>('ag_rd_commercial_earliest_ai_usage',[],db)");
  expect(commercial).not.toContain('FULL OUTER JOIN');
  expect(commercial).not.toContain('SELECT MIN(created_at)');
  const gateway=await read('ai-gateway.ts');
  expect(gateway).toContain("'ag_rd_ai_gateway_policy'");
  expect(gateway).not.toContain('FROM ai_gateway_policies');
  expect(gateway).not.toContain('aiGatewayRequestCountSql');
 });
 test('the lock registry owns all six retired lock statements byte for byte',async()=>{
  const {readFile}=await import('node:fs/promises');
  const registry=await readFile(new URL('../../../modules/agent/server/src/adapters/native_lock_sql.rs',import.meta.url),'utf8');
  for(const [kind,sql] of Object.entries({
   ag_lock_private_session:'SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE',
   ag_lock_approved_assignment:'SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c',
   ag_lock_assigned_pool:'SELECT id FROM agent_pools WHERE id=? FOR SHARE',
   ag_lock_gateway_holding:'SELECT pg_advisory_xact_lock(hashtext(?))',
   ag_lock_request_budget:'SELECT pg_advisory_xact_lock(hashtextextended(?,0))',
   ag_lock_provider_sources:'LOCK TABLE ai_company_settings,ai_connections,ai_connection_revisions IN SHARE ROW EXCLUSIVE MODE',
  })){
   expect(registry,kind).toContain(kind);
   expect(registry,kind).toContain(sql);
  }
 });
 test('the quota and witness registries own the fixed composed statements',async()=>{
  const {readFile}=await import('node:fs/promises');
  const registry=(await readFile(new URL('../../../modules/agent/server/src/adapters/native_read_sql.rs',import.meta.url),'utf8')).replaceAll('\\n','\n');
  for(const kind of ['AG_RD_RECORDS_AI_QUOTA','AG_RD_COLLABORATION_AGENT_QUOTA','AG_GUARD_RECORDS_AI_QUOTA','AG_GUARD_COLLABORATION_AGENT_QUOTA','AG_GUARD_COLLABORATION_AI_QUOTA','AG_GUARD_EXECUTIVE_GENERATION_QUOTA','AG_GUARD_GUIDED_INTAKE_QUOTA','AG_GUARD_WORKSPACE_ASSISTANT_QUOTA','AG_GUARD_WORKSPACE_TRANSLATION_QUOTA','AG_RD_PROVIDER_SOURCE_WITNESS']){
   expect(registry,kind).toContain(kind);
  }
  expect(registry).toContain("SELECT jsonb_build_object('settings',(SELECT to_jsonb(s) FROM ai_company_settings s WHERE s.company_id=?)");
 });
});
