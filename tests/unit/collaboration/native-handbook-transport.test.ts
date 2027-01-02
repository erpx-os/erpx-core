import {existsSync,readFileSync} from 'node:fs';
import {afterEach,describe,expect,it,vi} from 'vitest';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {
  createNativeHandbookClient,
  type HandbookTransport,
} from '../../../modules/collaboration/ui/src/adapters/server/native-handbook';
import {
  createNativeHandbookReads,
  handbookReads,
  nativeHandbookAvailable,
  nativeHandbookReads,
} from '../../../modules/collaboration/ui/src/adapters/server/native-handbook-page';

const headerState=vi.hoisted(()=>{const holder={current:new Headers()};return {holder,headers:vi.fn(async()=>holder.current)};});
vi.mock('next/headers',()=>({headers:headerState.headers}));

const configuration=JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:3105',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.test',holdingSlug:'acme',holdingId:'h001'}],
});
const objectEnvelope=(value:unknown)=>!!value&&typeof value==='object'&&!Array.isArray(value)&&('error' in value||'data' in value);
const incoming=new Headers({
  host:'acme.example.test',
  cookie:'__Host-erpx-product=session',
  'x-erpx-context-company':'company',
  'x-erpx-context-assignment':'handbook-assignment',
  'x-erpx-context-revision':'7',
  'x-erpx-context-assignment-version':'3',
  'x-erpx-workspace-branch':'bangkok',
  origin:'https://acme.example.test',
});
function transport(body:unknown,status=200){
  const calls:{url?:URL;method?:string;headers?:Headers;body?:string}[]=[];
  const handler:HandbookTransport=async(url,init)=>{
    calls.push({url,method:init.method,headers:init.headers,body:init.body});
    return new Response(typeof body==='string'?body:JSON.stringify(objectEnvelope(body)?body:{data:body}),{
      status,
      headers:{'content-type':'application/json'},
    });
  };
  return {calls,handler};
}
describe('native collaboration handbook transport',()=>{
  it('has no shared Next handbook route left as a TypeScript fallback',()=>{
    expect(existsSync(new URL('../../../products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/handbook/[[...path]]/route.ts',import.meta.url))).toBe(false);
  });
  it('reads the list through the exact registered Host and forwards the selected context',async()=>{
    const fake=transport({access:{editor:true},articles:[],hasMore:false});
    const client=createNativeHandbookClient(configuration,fake.handler);
    const data=await client.list(incoming,'acme',{q:'policy',edit:true,cursor:'1:article',limit:20});
    expect(data).toMatchObject({access:{editor:true}});
    expect(fake.calls).toHaveLength(1);
    expect(fake.calls[0].method).toBe('GET');
    expect(fake.calls[0].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook?q=policy&edit=1&cursor=1%3Aarticle&limit=20');
    expect(fake.calls[0].headers?.get('cookie')).toBe('__Host-erpx-product=session');
    expect(fake.calls[0].headers?.get('x-erpx-context-assignment')).toBe('handbook-assignment');
    expect(fake.calls[0].headers?.get('origin')).toBe('https://acme.example.test');
    expect(fake.calls[0].headers?.get('idempotency-key')).toBeNull();
  });
  it('keeps article, revision and editor selectors on their exact owner paths',async()=>{
    const fake=transport({article:{id:'article-1'}});
    const client=createNativeHandbookClient(configuration,fake.handler);
    await client.article(incoming,'acme','article-1',{edit:true,revision:2});
    expect(fake.calls[0].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook/article-1?edit=1&revision=2');
    await client.editors(incoming,'acme');
    expect(fake.calls[1].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook/editors');
  });
  it('sends the exact retained body and idempotency key for a command',async()=>{
    const fake=transport({id:'article-key',version:1,revision:1,status:'draft'});
    const client=createNativeHandbookClient(configuration,fake.handler);
    const body=JSON.stringify({title:'Policy',category:'policy',body:'Body',expectedVersion:1});
    const data=await client.command(incoming,'acme','',body,'handbook-key-0001');
    expect(data).toMatchObject({id:'article-key',version:1});
    expect(fake.calls[0].method).toBe('POST');
    expect(fake.calls[0].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook');
    expect(fake.calls[0].body).toBe(body);
    expect(fake.calls[0].headers?.get('idempotency-key')).toBe('handbook-key-0001');
    expect(fake.calls[0].headers?.get('content-type')).toBe('application/json');
  });
  it('preserves owner denial and conflict codes across the private boundary',async()=>{
    for(const [status,code] of [[403,'HANDBOOK_EDITOR_REQUIRED'],[409,'VERSION_CONFLICT']] as const){
      const denied=createNativeHandbookClient(configuration,transport({error:{code,message:'denied'}},status).handler);
      const error=await denied.command(incoming,'acme','/article-1','{}', 'handbook-key-0002').catch(value=>value);
      expect(error).toBeInstanceOf(ApiError);
      expect(error).toMatchObject({status,code});
    }
  });
  it('hides the target unless the incoming host and Holding slug match a configured origin',async()=>{
    const fake=transport({});
    const client=createNativeHandbookClient(configuration,fake.handler);
    await expect(client.list(new Headers({host:'northstar.example.test'}),'acme')).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_AUTHORITY_INVALID'});
    await expect(client.list(incoming,'other')).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_AUTHORITY_INVALID'});
    expect(fake.calls).toHaveLength(0);
  });
  it('rejects malformed envelopes and missing keys before transport',async()=>{
    const malformed=createNativeHandbookClient(configuration,transport('{"data":5}').handler);
    await expect(malformed.list(incoming,'acme')).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_RESPONSE_INVALID'});
    const fake=transport({});
    const client=createNativeHandbookClient(configuration,fake.handler);
    await expect(client.command(incoming,'acme','','{}','')).rejects.toMatchObject({status:422,code:'COMMAND_KEY_REQUIRED'});
    expect(fake.calls).toHaveLength(0);
  });
  it('rejects reserved, production and malformed private origins before transport',()=>{
    for(const privateBaseUrl of ['http://127.0.0.1:3100','http://127.0.0.1:3101','http://127.0.0.1:3103','http://127.0.0.1:8080','http://127.0.0.1:3200','https://127.0.0.1:3105']){
      expect(()=>createNativeHandbookClient(JSON.stringify({privateBaseUrl,timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:'acme',holdingId:'h001'}]}))).toThrow();
    }
    expect(()=>createNativeHandbookClient('{}')).toThrow();
    expect(()=>createNativeHandbookClient(JSON.stringify({privateBaseUrl:'http://127.0.0.1:3105',timeoutMs:1000,holdings:[{origin:'https://acme.example.test',holdingSlug:'acme',holdingId:'h001'},{origin:'https://acme.example.test',holdingSlug:'other',holdingId:'h002'}]}))).toThrow();
  });
});

const pageActor={userId:'user',holdingId:'h001',holdingSlug:'acme',companyId:'company'} as WorkContext;
const pageAccess={owner:false,editor:true};
const pageRow={id:'article-1',page_key:'Policy',version:2,archived:0,revision:1,title:'Policy',category:'policy',excerpt:'Body',published_at:10};
const pageRevision={revision:1,title:'Policy',category:'policy',body:'Body',created_by:'user',created_at:10,published_by:'user',published_at:10};
function pageTransport(body:unknown,status=200){
  const calls:{url?:URL;method?:string;headers?:Headers;body?:string}[]=[];
  const handler:HandbookTransport=async(url,init)=>{
    calls.push({url,method:init.method,headers:init.headers,body:init.body});
    return new Response(JSON.stringify(body),{status,headers:{'content-type':'application/json'}});
  };
  return {calls,client:createNativeHandbookClient(configuration,handler)};
}
function nativePage(body:unknown,status=200){
  const fake=pageTransport(status===200?{data:body}:body,status);
  return {...fake,reads:createNativeHandbookReads(fake.client,incoming,'acme','acme')};
}
afterEach(()=>{
  delete process.env.ERPX_NATIVE_HANDBOOK_CONFIG;
  headerState.headers.mockClear();
});
describe('native collaboration handbook page reads',()=>{
  it('resolves access through the bounded native list read',async()=>{
    const fake=nativePage({access:pageAccess,articles:[],previousCursor:null,nextCursor:null,hasMore:false});
    await expect(fake.reads.handbookAccess(pageActor)).resolves.toEqual(pageAccess);
    expect(fake.calls).toHaveLength(1);
    expect(fake.calls[0].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook?limit=1');
    expect(fake.calls[0].headers?.get('cookie')).toBe('__Host-erpx-product=session');
  });
  it('forwards the exact list selectors and validates every row',async()=>{
    const fake=nativePage({access:pageAccess,articles:[pageRow],previousCursor:null,nextCursor:'1:article-1',hasMore:true});
    await expect(fake.reads.handbookList(pageActor,'policy',true,'1:article-0')).resolves.toEqual({access:pageAccess,articles:[pageRow],previousCursor:null,nextCursor:'1:article-1',hasMore:true});
    expect(fake.calls[0].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook?q=policy&edit=1&cursor=1%3Aarticle-0');
  });
  it('keeps the article revision selector and history shape',async()=>{
    const fake=nativePage({access:pageAccess,article:{id:'article-1',version:2,draft_revision:3,published_revision:1,archived:0},revision:pageRevision,history:[pageRevision]});
    const result=await fake.reads.handbookArticle(pageActor,'article-1',true,2);
    expect(result.article).toMatchObject({id:'article-1',version:2});
    expect(result.history).toHaveLength(1);
    expect(fake.calls[0].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook/article-1?edit=1&revision=2');
  });
  it('accepts only the exact editor settings shape',async()=>{
    const fake=nativePage({version:4,editors:[{user_id:'editor',granted_at:10}]});
    await expect(fake.reads.handbookEditorOptions(pageActor)).resolves.toEqual({version:4,editors:[{user_id:'editor',granted_at:10}]});
    expect(fake.calls[0].url?.href).toBe('http://127.0.0.1:3105/api/v1/holdings/acme/handbook/editors');
  });
  it('carries every retired TypeScript payload field through the native reader',async()=>{
    const detail={
      access:{owner:false,editor:true,purchase:{newWork:true,settleExisting:true,history:true,revision:'rev-1'}},
      article:{id:'article-1',version:2,draft_revision:3,published_revision:1,archived:0},
      revision:pageRevision,
      history:[{revision:1,title:'Policy',category:'policy',created_by:'user',created_at:10,published_by:'user',published_at:10}],
    };
    const fake=nativePage(detail);
    await expect(fake.reads.handbookArticle(pageActor,'article-1')).resolves.toEqual(detail);
    const list={access:pageAccess,articles:[pageRow],previousCursor:'0:article-0',nextCursor:'1:article-1',hasMore:true};
    await expect(nativePage(list).reads.handbookList(pageActor)).resolves.toEqual(list);
    const options={version:4,editors:[{user_id:'editor',granted_at:10}]};
    await expect(nativePage(options).reads.handbookEditorOptions(pageActor)).resolves.toEqual(options);
  });
  it('keeps the native owner wire fields identical to the retired TypeScript read shape',()=>{
    const wire=readFileSync(new URL('../../../modules/collaboration/server/src/adapters/handbook.rs',import.meta.url),'utf8');
    for(const field of ['id','page_key','version','archived','revision','title','category','excerpt','published_at','draft_revision','published_revision','body','created_by','created_at','published_by','user_id','granted_at'])
      expect(wire,`native handbook wire is missing ${field}`).toContain(`pub ${field}:`);
  });
  it('rejects a malformed row instead of returning partial owner data',async()=>{
    const fake=nativePage({access:pageAccess,articles:[{...pageRow,version:'2'}],previousCursor:null,nextCursor:null,hasMore:false});
    await expect(fake.reads.handbookList(pageActor)).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_RESPONSE_INVALID'});
  });
  it('rejects malformed access and purchase facts',async()=>{
    const fake=nativePage({access:{owner:false,editor:'yes'},articles:[],previousCursor:null,nextCursor:null,hasMore:false});
    await expect(fake.reads.handbookAccess(pageActor)).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_RESPONSE_INVALID'});
    const purchase=nativePage({access:{owner:false,editor:true,purchase:{newWork:true,settleExisting:false,history:true}},articles:[],previousCursor:null,nextCursor:null,hasMore:false});
    await expect(purchase.reads.handbookAccess(pageActor)).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_RESPONSE_INVALID'});
  });
  it('fails before transport when the Holding context disagrees',async()=>{
    const fake=pageTransport({data:{}});
    const reads=createNativeHandbookReads(fake.client,incoming,'acme','northstar');
    await expect(reads.handbookList(pageActor)).rejects.toMatchObject({status:409,code:'NATIVE_HANDBOOK_CONTEXT_CHANGED'});
    await expect(reads.handbookList({...pageActor,holdingSlug:'northstar'})).rejects.toMatchObject({status:409,code:'NATIVE_HANDBOOK_CONTEXT_CHANGED'});
    expect(fake.calls).toHaveLength(0);
  });
  it('preserves owner denial and hides a foreign host',async()=>{
    const denied=nativePage({error:{code:'HANDBOOK_EDITOR_REQUIRED',message:'denied'}},403);
    await expect(denied.reads.handbookList(pageActor,'',true)).rejects.toMatchObject({status:403,code:'HANDBOOK_EDITOR_REQUIRED'});
    const foreign=createNativeHandbookReads(pageTransport({data:{}}).client,new Headers({host:'northstar.example.test'}),'acme','acme');
    await expect(foreign.handbookList(pageActor)).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_AUTHORITY_INVALID'});
  });
  it('retires the TypeScript handbook presenter to the Dioxus record and editor',()=>{
    for(const path of [
      'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/handbook/[id]/screen.tsx',
      'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/handbook/loading.tsx',
      'products/apps/ui/src/routes/holdings/[holdingSlug]/@record/knowledge/handbook/published/[id]/page.tsx',
      'products/apps/ui/src/routes/holdings/[holdingSlug]/@record/knowledge/handbook/published/[id]/[recordSection]/page.tsx',
      'apps/launcher/src/app/holdings/[holdingSlug]/@record/knowledge/handbook/published/[id]/page.tsx',
      'apps/launcher/src/app/holdings/[holdingSlug]/@record/knowledge/handbook/published/[id]/[recordSection]/page.tsx',
      'modules/records/ui/src/components/loaders/workplace--handbook-controls.tsx',
    ])expect(existsSync(new URL(`../../../${path}`,import.meta.url)),path).toBe(false);
    const record=readFileSync(new URL('../../../products/apps/ui-dioxus/src/handbook.rs',import.meta.url),'utf8');
    expect(record).toContain('pub fn HandbookRecord');
    expect(record).toContain('pub fn HandbookUpdateForm');
    expect(record).toContain('pub fn HandbookCompose');
    expect(record).toMatch(/if !detail\.editor \{/);
  });
});
describe('handbook read selection',()=>{
  it('fails closed when the native configuration is unset',async()=>{
    expect(nativeHandbookAvailable()).toBe(false);
    await expect(handbookReads(pageActor,'acme')).rejects.toMatchObject({status:503,code:'NATIVE_HANDBOOK_UNAVAILABLE'});
    expect(headerState.headers).not.toHaveBeenCalled();
  });
  it('never replaces a configured native failure with a TypeScript reader',async()=>{
    process.env.ERPX_NATIVE_HANDBOOK_CONFIG='{';
    expect(nativeHandbookAvailable()).toBe(true);
    await expect(handbookReads(pageActor,'acme')).rejects.toBeInstanceOf(ApiError);
  });
  it('rejects a mismatched actor before selecting a transport',async()=>{
    process.env.ERPX_NATIVE_HANDBOOK_CONFIG=configuration;
    await expect(nativeHandbookReads({...pageActor,holdingSlug:'northstar'},'acme')).rejects.toMatchObject({status:409,code:'NATIVE_HANDBOOK_CONTEXT_CHANGED'});
    expect(headerState.headers).not.toHaveBeenCalled();
  });
});

const repoFile=(path:string)=>new URL(`../../../${path}`,import.meta.url);
const repoSource=(path:string)=>readFileSync(repoFile(path),'utf8');
describe('collaboration Next API route retirement',()=>{
 const retired=[
  'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/handbook/[[...path]]/route.ts',
  'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/stories/[id]/archive/route.ts',
  'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/executive/connections/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/handbook/[[...path]]/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/stories/[id]/archive/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/executive/connections/route.ts',
  'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/handbook/[[...path]]/route.ts',
  'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/stories/[id]/archive/route.ts',
  'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/executive/connections/route.ts',
 ];
 it('removes the shared handlers and every compat/launcher re-export',()=>{
  for(const path of retired)expect(existsSync(repoFile(path)),path).toBe(false);
 });
 it('retires the stories list/create route to the native handler',()=>{
  for(const root of ['products/apps/ui/src/routes','apps/compat/src/app','apps/launcher/src/app'])
   expect(existsSync(repoFile(`${root}/api/v1/holdings/[holdingSlug]/stories/route.ts`)),root).toBe(false);
  const social=repoSource('modules/collaboration/server/src/adapters/social_http.rs');
  expect(social).toContain('"/api/v1/holdings/{holding_slug}/stories"');
  expect(social).toContain('get(read_stories).post(create_story)');
 });
 it('keeps the checked-in development-gateway entries for all three capabilities',()=>{
  const gateway=JSON.parse(repoSource('scripts/local/native-api-paths.json')) as {holdingPrefixes:string[];holdingPaths:{method:string;path:string}[]};
  expect(gateway.holdingPrefixes).toContain('handbook');
  expect(gateway.holdingPaths).toContainEqual({method:'POST',path:'stories/{id}/archive'});
  for(const method of ['GET','POST'])expect(gateway.holdingPaths).toContainEqual({method,path:'executive/connections'});
 });
 it('pins the exact native route strings and transport methods',()=>{
  const handbook=repoSource('modules/collaboration/server/src/adapters/handbook_http.rs');
  for(const path of [
   '/api/v1/holdings/{holding_slug}/handbook',
   '/api/v1/holdings/{holding_slug}/handbook/editors',
   '/api/v1/holdings/{holding_slug}/handbook/{record_id}',
   '/api/v1/holdings/{holding_slug}/handbook/{record_id}/actions',
  ])expect(handbook,`native handbook route ${path}`).toContain(`"${path}"`);
  expect(handbook).toContain('get(read_list).post(create_article)');
  const social=repoSource('modules/collaboration/server/src/adapters/social_http.rs');
  expect(social).toContain('"/api/v1/holdings/{holding_slug}/stories/{story_id}/archive"');
  expect(social).toContain('post(archive_story)');
  expect(social).toContain('"social.story.archive"');
  const executive=repoSource('platform/runtime/server/src/adapters/executive_connections_http.rs');
  expect(executive.split('"/api/v1/holdings/{holding_slug}/executive/connections"')).toHaveLength(3);
  expect(executive).toContain('get(read_connections)');
  expect(executive).toContain('post(command_connections)');
 });
 it('pins native SQL execution and the owner data/error envelope',()=>{
  const handbook=repoSource('modules/collaboration/server/src/adapters/handbook.rs');
  expect(handbook).toContain('INSERT INTO handbook_articles');
  expect(handbook).toContain('UPDATE handbook_articles');
  expect(handbook).toContain('INSERT INTO handbook_revisions');
  const social=repoSource('modules/collaboration/server/src/adapters/social.rs');
  expect(social).toContain("UPDATE social_stories SET state='archived'");
  expect(social).toContain('INSERT INTO command_receipts');
  const tokens=repoSource('platform/runtime/server/src/adapters/executive_connections_postgres.rs');
  expect(tokens).toContain('INSERT INTO executive_external_tokens');
  expect(tokens).toContain('UPDATE executive_external_tokens SET revoked_at=');
  const ingress=repoSource('modules/collaboration/server/src/adapters/http_ingress.rs');
  expect(ingress).toContain('Json(json!({ "data": body }))');
  expect(ingress).toContain('Json(json!({"error":{"code":error.code,"message":error.message}}))');
  const executive=repoSource('platform/runtime/server/src/adapters/executive_connections_http.rs');
  expect(executive).toContain('Json(json!({"data": data}))');
  expect(executive).toContain('Json(json!({"error":{"code":error.code,"message":error.message}}))');
  expect(repoSource('modules/collaboration/server/src/adapters/social_http.rs')).toContain('Ok(receipt) => bounded(receipt)');
 });
 it('keeps native transport coverage for handbook, story archive and executive connections',()=>{
  for(const url of [
   '/api/v1/holdings/acme/handbook?',
   '/api/v1/holdings/acme/handbook/article-1?edit=1&revision=2',
   '/api/v1/holdings/acme/handbook/editors',
  ])expect(repoSource('tests/unit/collaboration/native-handbook-transport.test.ts'),`handbook transport ${url}`).toContain(url);
  expect(repoSource('tests/integration/collaboration/rust-social-postgres.test.rs')).toContain('story_publish_and_archive_round_trip_with_replay_and_author_guard');
  expect(repoSource('platform/runtime/server/src/public/executive/native-connections.ts')).toContain('/api/v1/holdings/${encodeURIComponent(slug)}/executive/connections');
  expect(repoSource('tests/integration/shared.executive/executive-mcp.test.ts')).toContain('ERPX_NATIVE_EXECUTIVE_CONNECTIONS_CONFIG');
});

describe('post revisions Next API cutover',()=>{
 const retired=[
  'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/posts/[id]/revisions/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/posts/[id]/revisions/route.ts',
  'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/posts/[id]/revisions/route.ts',
 ];
 it('removes the shared revisions handler and every compat/launcher re-export',()=>{
  for(const path of retired)expect(existsSync(repoFile(path)),path).toBe(false);
 });
 it('keeps the client revisions read on the cutover public path',()=>{
  expect(repoSource('modules/collaboration/ui/src/components/social-post.tsx')).toContain('betaFetch(`${api}/posts/${post.id}/revisions`)');
 });
 it('pins the exact native revisions route and author-only SQL read',()=>{
  const http=repoSource('modules/collaboration/server/src/adapters/social_http.rs');
  expect(http).toContain('"/api/v1/holdings/{holding_slug}/feed/{post_id}/revisions"');
  expect(http).toContain('get(read_post_revisions)');
  const sql=repoSource('modules/collaboration/server/src/adapters/social.rs');
  expect(sql).toContain('SELECT prior_version,action,body,created_at FROM social_post_revisions');
  expect(sql).toContain('post.author_id != actor.user_id');
 });
 it('keeps the native data envelope and the client beta envelope compatible',()=>{
  expect(repoSource('modules/collaboration/server/src/adapters/http_ingress.rs')).toContain('Json(json!({ "data": body }))');
  expect(repoSource('platform/shared/ui/src/lib/beta-client.ts')).toContain('return body.data');
 });
 it('needs no client destination-link move because the revisions payload has no href fields',()=>{
  const sql=repoSource('modules/collaboration/server/src/adapters/social.rs');
  expect(sql).toContain('SELECT prior_version,action,body,created_at FROM social_post_revisions');
  expect(sql).not.toContain('href FROM social_post_revisions');
 });
});
});
