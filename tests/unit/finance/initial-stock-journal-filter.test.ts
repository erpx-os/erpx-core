import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
vi.mock('@erpx/quality-server/public/native-quality-read', () => ({
  nativeQualityReadSql: async (_kind: string, values: readonly unknown[]) => ({sql: 'SELECT NULL::text id,NULL::text company_id,NULL::text kind WHERE FALSE', values}),
  nativeQualityLock: async () => [],
}));
vi.mock('next/headers',()=>({headers:async()=>new Headers({host:'acme.example.com'})}));
import {initialPhysicalStockFinanceJournalFilter} from '../../../modules/finance/server/src/adapters/document-purchases';
import {setNativeFinanceReadTransportForTest} from '../../../modules/finance/server/src/adapters/native-finance-read';
import {rootOwnerExistsSql} from '../../../modules/finance/server/src/adapters/finance-read-tail-r19-sql';
import {inventoryFinanceRecordSources} from '@erpx/inventory-server/public/finance-record-sources';
import {serviceInitialStockJournalPredicate} from '@erpx/finance-server/adapters/service-initial-stock-journal-sources';
import {posInitialStockJournalPredicate} from '@erpx/finance-server/adapters/pos-initial-stock-journal-sources';
import {manufacturingInitialStockJournalPredicate} from '@erpx/finance-server/adapters/manufacturing-initial-stock-journal-sources';
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';

const policyPath=join(process.cwd(),'modules/finance/server/src/adapters/records_search_policy.rs');
const policy=()=>readFileSync(policyPath,'utf8');
function pinned(name:string){
 const match=policy().match(new RegExp(`const ${name}: &str = r##"([\\s\\S]*?)"##;`));
 if(!match)throw new Error(`missing ${name} pin`);
 return match[1];
}
const sha=(value:string)=>createHash('sha256').update(value).digest('hex');
const trimLineEnds=(value:string)=>value.replace(/[ \t]+$/gm,'');
const rootsJournal=(alias:string)=>`SELECT ${alias}.id,${alias}.company_id UNION SELECT p.id,p.company_id FROM finance_book_postings b JOIN finance_journals p ON p.id=b.primary_journal_id AND p.company_id=${alias}.company_id WHERE b.secondary_journal_id=${alias}.id`;
const initialPredicate=()=>{
 const sales=`${rootOwnerExistsSql(rootsJournal('d'),inventoryFinanceRecordSources.salesInitialPhysicalCountJournal,'source')}`;
 return `EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=workspace_records.id AND d.company_id=workspace_records.company_id AND (${sales} OR ${manufacturingInitialStockJournalPredicate('d')} OR ${posInitialStockJournalPredicate('d')} OR ${serviceInitialStockJournalPredicate('d')}))`;
};

describe('native initial-stock journal filter',()=>{
 it('stays byte-identical to the Finance owner predicate',()=>{
  const generated=initialPhysicalStockFinanceJournalFilter('j','now_ms');
  const embedded=readFileSync(join(process.cwd(),'modules/finance/server/src/adapters/initial_stock_journal_filter.sql'),'utf8').trimEnd();
  expect(embedded).toBe(generated);
 });
 it('pins the exact native initial-source predicate',()=>{
  expect(pinned('INITIAL_STOCK_SQL')).toBe(trimLineEnds(initialPredicate()));
 });
 it('pins the assignment predicate before actor-CTE bind adaptation',()=>{
  expect(pinned('ASSIGNMENT_TS_SQL')).toBe(assignmentReadSql('workspace_records','finance.read'));
  expect(pinned('ASSIGNMENT_TS_SQL').match(/\?/g)).toHaveLength(3);
 });
 it('pins the dev scoped-alias transform to the authoritative filter',()=>{
  const expected=initialPhysicalStockFinanceJournalFilter('workspace_records','records_search_actor.now_ms');
  const match=policy().match(/assert_eq!\(\s*hex\(Sha256::digest\(sql\.as_bytes\(\)\)\),\s*"([0-9a-f]{64})"\s*\)/);
  expect(match).not.toBeNull();
  expect(match![1]).toBe(sha(expected));
 });
 it('pins the production scheduled-rollout filter instead of dev TRUE',()=>{
  vi.stubEnv('NODE_ENV','production');
  try{
   const expected=initialPhysicalStockFinanceJournalFilter('workspace_records','records_search_actor.now_ms');
   expect(expected).toContain('company_feature_rollouts');
   expect(pinned('ROW_FILTER_PRODUCTION_SQL')).toBe(trimLineEnds(expected));
  }finally{
   vi.unstubAllEnvs();
  }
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
  // Retained journal fragments are planned by the native Finance registry
  // (zero binds) and spliced into the scope; answer with a sentinel relation.
  const retainedJournalSql='SELECT company_id,id FROM commerce_orders';
  const financeBodies:Array<{kind:string;values?:unknown[]}> = [];
  setNativeFinanceReadTransportForTest(async (_url,init)=>{
   financeBodies.push(JSON.parse(String(init.body)) as {kind:string;values?:unknown[]});
   return new Response(JSON.stringify({data:{statements:[{sql:retainedJournalSql,values:[]}]}}),{status:200,headers:{'content-type':'application/json'}});
  });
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
  } finally {
   setNativeFinanceReadTransportForTest(async()=>{throw new Error('finance read transport not stubbed');});
   fetchSpy.mockRestore();
   vi.unstubAllEnvs();
  }
 });
});
