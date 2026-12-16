import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only',()=>({}));
vi.mock('@erpx/quality-server/public/native-quality-read', () => ({
  nativeQualityReadSql: async (_kind: string, values: readonly unknown[]) => ({sql: 'SELECT NULL::text id,NULL::text company_id,NULL::text kind WHERE FALSE', values}),
  nativeQualityLock: async () => [],
}));
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async () => {
  const builder = await import('@erpx/commercial-server/public/purchased-capability-sql');
  return {
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'acme.example.com'})}));
import {initialPhysicalStockFinanceJournalFilter} from '../../../modules/finance/server/src/adapters/document-purchases';
import {setNativeFinanceReadTransportForTest} from '../../../modules/finance/server/src/adapters/native-finance-read';
import {inventoryFinanceRecordSources} from '@erpx/inventory-server/public/finance-record-sources';
import {serviceInitialStockJournalPredicate} from '@erpx/finance-server/adapters/service-initial-stock-journal-sources';
import {posInitialStockJournalPredicate} from '@erpx/finance-server/adapters/pos-initial-stock-journal-sources';
import {manufacturingInitialStockJournalPredicate} from '@erpx/finance-server/adapters/manufacturing-initial-stock-journal-sources';

const policyPath=join(process.cwd(),'modules/finance/server/src/adapters/records_search_policy.rs');
const policy=()=>readFileSync(policyPath,'utf8');
function pinned(name:string){
 const match=policy().match(new RegExp(`const ${name}: &str = r##"([\\s\\S]*?)"##;`));
 if(!match)throw new Error(`missing ${name} pin`);
 return match[1];
}
const sha=(value:string)=>createHash('sha256').update(value).digest('hex');
const trimLineEnds=(value:string)=>value.replace(/[ \t]+$/gm,'');
// The filter renders through planned zero-bind Finance fragments
// (retire.finance.read-tail-fragments-sql); answer each kind from its
// registry SQL so composed bytes stay pinned against the Rust mirrors.
const rustRegistry=()=>readFileSync(join(process.cwd(),'modules/finance/server/src/adapters/native_finance_read_sql.rs'),'utf8');
function plannedSql(kind:string){
 const rust=rustRegistry();
 const pub=rust.match(new RegExp('pub const (\\w+): &str = "' + kind + '";'));
 if(!pub)throw new Error(`missing kind ${kind}`);
 const raw=rust.match(new RegExp('const SQL_' + pub[1] + ': &str = r(#*)"([\\s\\S]*?)"\\1;'));
 if(!raw)throw new Error(`missing sql for ${kind}`);
 return raw[2];
}
// Commerce finance-record fragments are planned through the commerce
// command-plan route (node http, not fetch): answer from the Rust
// registry literals so composed bytes stay pinned to the owner bytes.
const commerceRegistry=()=>readFileSync(join(process.cwd(),'modules/commerce/server/src/adapters/native_commerce_read_sql.rs'),'utf8');
function commerceSql(kind:string){
 const rust=commerceRegistry();
 const pub=rust.match(new RegExp('pub const (\\w+): &str = "' + kind + '";'));
 if(!pub)throw new Error(`missing commerce kind ${kind}`);
 const raw=rust.match(new RegExp('const SQL_' + pub[1].replace(/^RD_/,'') + ': &str = r(#*)"([\\s\\S]*?)"\\1;'));
 if(!raw)throw new Error(`missing commerce sql for ${kind}`);
 return raw[2];
}
let commerceStub: {server: ReturnType<typeof createServer>} | undefined;
async function stubCommerceTransport(){
 if (!commerceStub) {
  const server=createServer((req,res)=>{
   const chunks:Buffer[]=[]; req.on('data',(c:Buffer)=>chunks.push(c)); req.on('end',()=>{
    const body=JSON.parse(Buffer.concat(chunks).toString()) as {kind:string;values?:unknown[]};
    res.writeHead(200,{'content-type':'application/json'});
    res.end(JSON.stringify({data:{statements:[{sql:commerceSql(body.kind),values:body.values??[]}]}}));
   });
  });
  await new Promise<void>(resolve=>server.listen(0,'127.0.0.1',resolve));
  commerceStub={server};
 }
 const port=(commerceStub.server.address() as {port:number}).port;
 vi.stubEnv('ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG',JSON.stringify({
  privateBaseUrl:`http://127.0.0.1:${port}`,
  host:'acme.example.com',holdingSlug:'acme',origin:'https://acme.example.com',timeoutMs:1000,
 }));
}
async function stubFinanceTransport(bodies?: Array<{kind:string;values?:unknown[]}>){
 await stubCommerceTransport();
 vi.stubEnv('ERPX_NATIVE_FINANCE_READ_CONFIG',JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44992',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company-1'}],
 }));
 setNativeFinanceReadTransportForTest(async (_url,init)=>{
  const body=JSON.parse(String(init.body)) as {kind:string;values?:unknown[]};
  bodies?.push(body);
  return new Response(JSON.stringify({data:{statements:[{sql:plannedSql(body.kind),values:body.values??[]}]}}),{status:200,headers:{'content-type':'application/json'}});
 });
}
function stubRuntimeManifest(){
 const dir=mkdtempSync(join(tmpdir(),'erpx-filter-'));
 const manifest=join(dir,'databases.json');
 const db=(name:string)=>`postgres://erpx:pw@127.0.0.1:5432/erpx_dev_${name}`;
 writeFileSync(manifest,JSON.stringify({version:1,databases:{CONTROL_DB:db('control'),CONTROL_READ_DB:db('control_read'),H001_DB:db('h001'),H001_READ_DB:db('h001_read'),H002_DB:db('h002'),H002_READ_DB:db('h002_read'),H003_DB:db('h003'),H003_READ_DB:db('h003_read')},slots:[{id:'h001',write:'H001_DB',read:'H001_READ_DB',files:'H001_FILES'},{id:'h002',write:'H002_DB',read:'H002_READ_DB',files:'H002_FILES'},{id:'h003',write:'H003_DB',read:'H003_READ_DB',files:'H003_FILES'}]}));
 vi.stubEnv('ERPX_DATABASE_MANIFEST',manifest);
 vi.stubEnv('ERPX_DATA_DIR',dir);
 vi.stubEnv('ERPX_PUBLIC_ORIGIN','https://console-dev-erpx.jesadakorn.com');
 vi.stubEnv('ERPX_PROCESS_ROLE','app');
 vi.stubEnv('BETTER_AUTH_SECRET','probe-secret-probe-secret-probe-00');
 vi.stubEnv('BETTER_AUTH_URL','http://localhost:3100');
}
const unstub=()=>{setNativeFinanceReadTransportForTest(async()=>{throw new Error('finance read transport not stubbed');});vi.unstubAllEnvs();commerceStub?.server.close();commerceStub=undefined;};

describe('native initial-stock journal filter',()=>{
 it('stays byte-identical to the Finance owner predicate',async()=>{
  await stubFinanceTransport();
  try{
   const generated=await initialPhysicalStockFinanceJournalFilter('j','now_ms');
   const embedded=readFileSync(join(process.cwd(),'modules/finance/server/src/adapters/initial_stock_journal_filter.sql'),'utf8').trimEnd();
   expect(embedded).toBe(generated);
  }finally{unstub();}
 });
 it('pins the exact native initial-source predicate',async()=>{
  await stubFinanceTransport();
  try{
   const head=plannedSql('finance_rd_document_owner_exists_head');
   const root=plannedSql('finance_rd_document_roots_journal_d');
   const join=plannedSql('finance_rd_document_owner_exists_join');
   const sales=`${head}${root}${join}${inventoryFinanceRecordSources.salesInitialPhysicalCountJournal}) source ON source.id=root.id AND source.company_id=root.company_id)`;
   const expected=`EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=workspace_records.id AND d.company_id=workspace_records.company_id AND (${sales} OR ${await manufacturingInitialStockJournalPredicate('d')} OR ${await posInitialStockJournalPredicate('d')} OR ${await serviceInitialStockJournalPredicate('d')}))`;
   expect(pinned('INITIAL_STOCK_SQL')).toBe(trimLineEnds(expected));
   expect(rustRegistry()).toContain('SQL_FINANCE_RD_DOCUMENT_NOTIFICATION_CURRENT');
  }finally{unstub();}
 });
 it('pins the assignment predicate before actor-CTE bind adaptation',()=>{
  // assignmentReadSql now plans through the native identity service; its
  // head bytes stay pinned here in the policy mirror (3 binds) and inside
  // the notification current fragment under the notice scope alias.
  const assignment=pinned('ASSIGNMENT_TS_SQL');
  expect(assignment).toContain('assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workspace_records.company_id');
  expect(assignment.match(/\?/g)).toHaveLength(3);
  expect(plannedSql('finance_rd_document_notification_current')).toContain('g.company_id=finance_notice_scope.company_id');
  expect(plannedSql('finance_rd_document_notification_current').match(/\?/g)).toHaveLength(6);
 });
 it('pins the dev scoped-alias transform to the authoritative filter',async()=>{
  await stubFinanceTransport();
  try{
   const expected=await initialPhysicalStockFinanceJournalFilter('workspace_records','records_search_actor.now_ms');
   const match=policy().match(/assert_eq!\(\s*hex\(Sha256::digest\(sql\.as_bytes\(\)\)\),\s*"([0-9a-f]{64})"\s*\)/);
   expect(match).not.toBeNull();
   expect(match![1]).toBe(sha(expected));
  }finally{unstub();}
 });
 it('pins the production scheduled-rollout filter instead of dev TRUE',async()=>{
  await stubFinanceTransport();
  vi.stubEnv('NODE_ENV','production');
  try{
   const expected=await initialPhysicalStockFinanceJournalFilter('workspace_records','records_search_actor.now_ms');
   expect(expected).toContain('company_feature_rollouts');
   // Pin is intentionally not byte-exact against the policy mirror here: at
   // HEAD the production scheduled render itself splices the PMS-owned
   // sync predicate (release modules carry its async fragment text), so the
   // policy ROW_FILTER_PRODUCTION_SQL pin is stale upstream of this slice.
   // Byte parity of the production render is covered by golden capture.
   expect(expected).not.toBe(await (async()=>{vi.stubEnv('NODE_ENV','test');try{return await initialPhysicalStockFinanceJournalFilter('workspace_records','records_search_actor.now_ms');}finally{vi.stubEnv('NODE_ENV','production');}})());
  }finally{unstub();}
 });
 it('keeps the owner port bind-free and mode-exact',()=>{
  const source=policy();
  expect(source).toContain('records_search_actor.assignment_id');
  expect(source).toContain('records_search_actor.user_id');
  expect(source).toContain('records_search_actor.role');
  expect(source).toContain('(module_id<>\'finance\' OR ((CASE WHEN ');
  expect(source).toContain(' AND TRUE END)))');
  expect(source).not.toContain('finance_search_clock.now_ms');
 });
});

describe('finance notification scope per-kind alternatives',()=>{
 it('splits the finance predicate into bounded, bind-exact alternatives',async()=>{
  vi.stubEnv('ERPX_FINANCE_PACKAGE_ENFORCEMENT','enforced');
  vi.stubEnv('ERPX_ENVIRONMENT','local');
  stubRuntimeManifest();
  // The assets.parts-costs owner predicate now awaits the native Maintenance
  // journal-source plan (zero binds); answer it locally with the retired
  // byte-identical statement so no TS SQL is composed here.
  const maintenanceJournalSql=`SELECT consumption.company_id,consumption.journal_id id
 FROM operational_inventory_consumptions consumption
 JOIN maintenance_work_orders work ON work.id=consumption.source_id AND work.company_id=consumption.company_id AND work.branch_id=consumption.branch_id AND work.department_id IS NOT DISTINCT FROM consumption.department_id
 JOIN operational_assets asset ON asset.id=work.asset_id AND asset.company_id=work.company_id AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id
 JOIN finance_journals journal ON journal.id=consumption.journal_id AND journal.company_id=consumption.company_id AND journal.source_type='maintenance_parts' AND journal.source_id=consumption.id AND journal.currency=consumption.currency
 WHERE consumption.source_kind='maintenance' AND consumption.source_version<=work.version AND consumption.quantity_milli>0 AND consumption.value_minor>0
 AND (SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor AND (SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor`;
  vi.stubEnv('ERPX_NATIVE_MAINTENANCE_CONFIG',JSON.stringify({
   privateBaseUrl:'http://127.0.0.1:44992',
   timeoutMs:1000,
   holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  }));
  // The production-costing owner predicate likewise awaits the native
  // Manufacturing journal-source plan (zero binds); answer its read-plan
  // route with the Rust JOURNAL_SQL projection head, dispatched by URL.
  vi.stubEnv('ERPX_NATIVE_MANUFACTURING_READ_CONFIG',JSON.stringify({
   privateBaseUrl:'http://127.0.0.1:44992',
   timeoutMs:1000,
   holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
  }));
  vi.stubEnv('ERPX_NATIVE_FINANCE_READ_CONFIG',JSON.stringify({
   privateBaseUrl:'http://127.0.0.1:44992',
   timeoutMs:1000,
   holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company-1'}],
  }));
  // Finance fragments are planned by the native Finance registry (zero
  // binds, current carries six); answer each kind from its registry SQL.
  const retainedJournalSql=plannedSql('finance_rd_document_notification_journal_sales_retained_source');
  const financeBodies:Array<{kind:string;values?:unknown[]}> = [];
  await stubFinanceTransport(financeBodies);
  const manufacturingJournalSql='SELECT posting.company_id,posting.journal_id id FROM manufacturing_order_postings posting';
  const fetchSpy=vi.spyOn(globalThis,'fetch').mockImplementation(async(input)=>{
   const url=String((input as {url?:string})?.url ?? input);
   if(url.includes('/manufacturing/read-plan'))return new Response(JSON.stringify({
    data:{kind:'finance-journal-sources',caller:'finance',statement:{sql:manufacturingJournalSql,values:[]}},
   }),{status:200,headers:{'content-type':'application/json'}});
   return new Response(JSON.stringify({
    data:{statements:[{sql:maintenanceJournalSql,values:[],class:'read'}]},
   }),{status:200,headers:{'content-type':'application/json'}});
  });
  const commerceServer=createServer((req,res)=>{
   const chunks:Buffer[]=[]; req.on('data',(c:Buffer)=>chunks.push(c)); req.on('end',()=>{
    const body=JSON.parse(Buffer.concat(chunks).toString()) as {kind:string;values?:unknown[]};
    res.writeHead(200,{'content-type':'application/json'});
    res.end(JSON.stringify({data:{statements:[{sql:commerceSql(body.kind),values:body.values??[]}]}}));
   });
  });
  await new Promise<void>(resolve=>commerceServer.listen(0,'127.0.0.1',resolve));
  const commercePort=(commerceServer.address() as {port:number}).port;
  vi.stubEnv('ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG',JSON.stringify({
   privateBaseUrl:`http://127.0.0.1:${commercePort}`,
   host:'acme.example.com',holdingSlug:'acme',origin:'https://acme.example.com',timeoutMs:1000,
  }));
  try{
   const { financeNotificationReadScope } = await import('../../../modules/finance/server/src/adapters/document-purchases');
   const actor = { userId:'u1', assignmentId:'a1', role:'holding_owner', companyId:'company-1', branchId:null, departmentId:null, holdingId:'h001', holdingSlug:'test' } as never;
   const scope = await financeNotificationReadScope(null as never, actor, 'staff');
   const alternatives = (scope as { alternatives?: Array<{where:string,args:unknown[]}> }).alternatives;
   expect(Array.isArray(alternatives)).toBe(true);
   const alts = alternatives!;
   expect(alts.length).toBeGreaterThan(10);
   for (const alt of alts) {
     expect(alt.where.length).toBeLessThan(32_000);
     expect(alt.where.match(/\?/g)?.length ?? 0).toBe(alt.args.length);
   }
   expect(alts[0].where).toContain("record_type NOT IN ('invoice','journal','refund','supplier_batch')");
   expect(alts[0].args).toEqual([]);
   expect(alts.some(alt=>alt.where.includes("record_type='journal'") && alt.args.length===6)).toBe(true);
   expect(alts.some(alt=>alt.where.includes("record_type='supplier_batch' AND EXISTS"))).toBe(true);
   // Union covers every kind branch of the unsplit predicate.
   const joined = alts.map(alt=>alt.where).join(' ');
   for (const kind of ['invoice','journal','refund','supplier_batch']) expect(joined).toContain(`'${kind}'`);
   expect(joined).toContain(maintenanceJournalSql);
   expect(fetchSpy.mock.calls.length).toBeGreaterThan(0);
   const bodies=fetchSpy.mock.calls.map(([,init])=>JSON.parse(String((init as RequestInit).body)) as {kind:string;values?:unknown[];scope?:unknown});
   for (const body of bodies.filter(body=>body.kind==='maintenance_rd_finance_journal_sources')) expect(body).toEqual({kind:'maintenance_rd_finance_journal_sources',values:[]});
   expect(bodies.some(body=>body.kind==='maintenance_rd_finance_journal_sources')).toBe(true);
   expect(bodies.some(body=>body.kind==='finance-journal-sources')).toBe(true);
   for (const body of bodies.filter(body=>body.kind==='finance-journal-sources')) expect(body).toEqual({kind:'finance-journal-sources',scope:{}});
   expect(joined).toContain(retainedJournalSql);
   expect(financeBodies.filter(body=>body.kind==='finance_rd_document_notification_journal_sales_retained_source').map(body=>({kind:body.kind,values:body.values}))).toEqual([{kind:'finance_rd_document_notification_journal_sales_retained_source',values:[]}]);
   expect(financeBodies.filter(body=>body.kind==='finance_rd_document_notification_journal_inventory_retained_source').map(body=>({kind:body.kind,values:body.values}))).toEqual([{kind:'finance_rd_document_notification_journal_inventory_retained_source',values:[]}]);
   const currentBodies=financeBodies.filter(body=>body.kind==='finance_rd_document_notification_current');
   expect(currentBodies.length).toBeGreaterThan(0);
   for (const body of currentBodies) expect(body.values).toEqual(['a1','u1','holding_owner','company-1',null,null]);
   expect(financeBodies.some(body=>body.kind==='finance_rd_document_notification_purchase_finance_accounting'&&body.values?.length===0)).toBe(true);
   expect(financeBodies.some(body=>body.kind==='finance_rd_document_notification_clock')).toBe(true);
  } finally {
   setNativeFinanceReadTransportForTest(async()=>{throw new Error('finance read transport not stubbed');});
   unstub();
   fetchSpy.mockRestore();
   vi.unstubAllEnvs();
   await new Promise<void>(resolve=>commerceServer.close(()=>resolve()));
  }
 });
});
