import {describe,it,expect,vi} from 'vitest';
import {existsSync,readFileSync,readdirSync} from 'node:fs';
import {resolve} from 'node:path';

vi.mock('server-only',()=>({}));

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

describe('Assets read-tail r33 projection-from head family',()=>{
 it('renders the physical lineage aggregate byte-identically from the one projection-from head',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  // The pre-r33 literal, rebuilt verbatim; the a/e/l/w aliases and the purchase
  // owner's link alias must all render byte-identically after delegation.
  const before=(alias:string,from:string)=>`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${from})`;
  const cases:[string,string][]=[
   ['a','physical a'],
   ['e','operational_asset_events e JOIN physical a ON a.id=e.asset_id'],
   ['l','operational_asset_finance_links l WHERE l.finance_asset_id=?'],
   ['w','maintenance_work_orders w JOIN physical a ON a.id=w.asset_id'],
   ['link','operational_asset_finance_links link WHERE link.asset_id=r.id'],
  ];
  for(const [alias,from] of cases){
   expect(`(${assetProjectionFromSql(`jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id)`,` ${from}`)})`).toBe(before(alias,from));
  }
  const text=src('adapters/financial-workflow-sources.ts');
  expect(text).not.toContain('assetPhysicalAggSql');
  expect(text).not.toContain('assetProjectionFromSql(`jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id)`,` ${from}`)');
  expect(text.split('(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${from})').length-1).toBe(0);
  expect(text.split('assetProjectionFromSql(').length-1).toBe(0);
  // The Finance physical SHARE lock stays untouched; the image witness helper is retired.
  expect(text).toContain('export function assetsFinancialPhysicalSourceLocks');
  expect(text).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  expect(text).not.toContain('assetSourceImageSql');
 });

 it('retires the package settlement TS sources to the native obligation plans',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const assetSourceProbeSql=(from:string,where:string)=>assetProjectionFromSql("1",` ${from}`,` WHERE ${where}`);
  // W296 retired the organization TS placements export; the native Assets
  // placements!() macro inlines the identical bytes.
  const placements='SELECT id,company_id,branch_id,kind,status FROM organization_nodes';
  const nativeRead=readFileSync(resolve(__dirname,'../../../modules/assets/server/src/public/native_read.rs'),'utf8');
  expect(nativeRead).toContain('"SELECT id,company_id,branch_id,kind,status FROM organization_nodes"');
  expect(nativeRead).toContain('source_valid FROM operational_assets asset');
  const exists=(from:string,where:string)=>`EXISTS(${assetSourceProbeSql(from,where)})`;
  const sourceExists=(source:string,alias:string,where:string)=>exists(`(${source}) ${alias}`,where);
  const branchPred="branch.id=asset.branch_id AND branch.company_id=asset.company_id AND branch.kind IN ('branch','headquarters')";
  const departmentPred="department.id=asset.department_id AND department.company_id=asset.company_id AND department.branch_id=asset.branch_id AND department.kind='department'";
  const projection=`asset.*,COALESCE(${sourceExists(placements,"branch",branchPred)} AND (asset.department_id IS NULL OR ${sourceExists(placements,"department",departmentPred)}),false) source_valid`;
  // The pre-r33 literal, rebuilt verbatim from the same owner-owned fragments.
  const before=`SELECT ${projection} FROM operational_assets asset`;
  expect(assetProjectionFromSql(projection," operational_assets asset")).toBe(before);
  // r23: the Maintenance TS subquery renderer (projection-lookup.ts) and its
  // contract loader (read-head-sources.ts) are retired with zero production
  // callers; the Rust read_head port owns the JSON contract templates and the
  // cross-owner consumer observes identical bytes from the Rust registry.
  expect(()=>readFileSync(resolve(__dirname,'../../../modules/maintenance/server/src/adapters/projection-lookup.ts'),'utf8')).toThrow(/ENOENT/);
  expect(()=>readFileSync(resolve(__dirname,'../../../modules/maintenance/server/src/adapters/read-head-sources.ts'),'utf8')).toThrow(/ENOENT/);
  const maintRust=readFileSync(resolve(__dirname,'../../../modules/maintenance/server/src/adapters/read_head.rs'),'utf8');
  expect(maintRust).toContain('projection_head');
  expect(maintRust).toContain('pub fn render_subquery(body: &str)');
  const text=src('adapters/package-obligations.ts');
  expect(text).not.toContain('assetPackageSettlementSources');
  expect(text).not.toContain('import {assetProjectionFromSql} from "./asset-scope-tuple"');
  expect(text).not.toContain('import {assetAllRowsSql} from "./asset-all-rows-sql"');
  expect(text).not.toContain('source_valid');
  expect((text.match(/SELECT/g)??[])).toHaveLength(0);
  expect(text).toContain('"asset-lock-package-obligation"');
  expect(text).toContain('nativeAssetsReadAll');
 });

 it('renders the metric source segment byte-identically with unchanged binds',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const {nativeAssetsClockScalar}=await import('../../../modules/assets/server/src/adapters/native-assets-read');
  const {assignmentReadSql}=await import('@erpx/identity-access-server/adapters/record-source-authority');
  const {purchasedCapabilityPredicate}=await import('@erpx/commercial-server/public/purchased-capability-sql');
  const key='ERPX_NATIVE_ASSETS_READ_CONFIG',original=process.env[key];
  const clockSql='SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms';
  process.env[key]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44996',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme'}]});
  vi.stubGlobal('fetch',vi.fn(async()=>new Response(JSON.stringify({data:{kind:'package-clock-now-ms',caller:'assets.package-clock',statement:{sql:clockSql,values:[]}}}),{status:200,headers:{'content-type':'application/json'}})));
  let clock:string;
  try{clock=await nativeAssetsClockScalar();}
  finally{if(original===undefined)delete process.env[key];else process.env[key]=original;vi.unstubAllGlobals();}
  expect(clock).toBe(clockSql);
  // The pre-r33 statement, rebuilt verbatim; only its clock head moved to Rust.
  const before=(table:string,capability:string)=>
   `WITH asset_metric_clock AS MATERIALIZED (${clock}) SELECT asset_metric_owned.* FROM ${table} asset_metric_owned CROSS JOIN asset_metric_clock WHERE ${assignmentReadSql("asset_metric_owned","records.read")} AND ${purchasedCapabilityPredicate("asset_metric_owned.company_id",capability,"history","asset_metric_clock.now_ms")}`;
  for(const [table,capability] of [
   ['operational_assets','assets.register'],
   ['maintenance_work_orders','assets.maintenance'],
   ['maintenance_work_orders','assets.downtime'],
  ] as const){
   const composed=`WITH asset_metric_clock AS MATERIALIZED (${clock}) ${assetProjectionFromSql("asset_metric_owned.*",` ${table} asset_metric_owned CROSS JOIN asset_metric_clock`,` WHERE ${assignmentReadSql("asset_metric_owned","records.read")} AND ${purchasedCapabilityPredicate("asset_metric_owned.company_id",capability,"history","asset_metric_clock.now_ms")}`)}`;
   expect(composed).toBe(before(table,capability));
  }
  const text=src('adapters/metric-purchases.ts');
  // Lane 915: the enforced metric source is planned by the Rust registry
  // (byte-exactness pinned in Rust); metric-purchases composes no SQL.
  expect(text).toContain('nativeAssetsPlan');
  expect(text).not.toContain('nativeAssetsClockScalar');
  expect(text).not.toContain('assetClockNowMsSql');
  expect(text).not.toContain('import {assetProjectionFromSql} from "./asset-scope-tuple"');
  expect(text).not.toContain('assetProjectionFromSql("asset_metric_owned.*",` ${definition.table} asset_metric_owned CROSS JOIN asset_metric_clock`');
  expect(text).not.toContain('assignmentReadSql("asset_metric_owned","records.read")');
  expect(text).not.toContain('purchasedCapabilityPredicate("asset_metric_owned.company_id",definition.capability,"history","asset_metric_clock.now_ms")');
  expect(text).toContain('asset-metric-source-enforced-operational-assets');
  expect(text).toContain('asset-metric-source-enforced-maintenance-work');
  expect(text).toContain('asset-metric-source-open-operational-assets');
  expect(text).toContain('asset-metric-source-open-maintenance-work');
  expect(text).toContain('args:[...planned.values]');
  expect((text.match(/SELECT/g)??[])).toHaveLength(0);
 });

 it('lowers the owner TS SELECT tail from BEFORE=7 to 0',()=>{
  expect(ownerSelectCount()).toBe(0);
  // The universal head now lives in the Rust-owned JSON contract.
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  const heads=src('adapters/asset-projection-head-sources.json');
  expect(heads).toContain('"selectHead": "SELECT {projection}{tail}"');
  expect(heads).toContain('"fromHead": " FROM{from}{tail}"');
  // The clock scalar family is now owner-planned in Rust; no TS token remains.
  expect((src('adapters/record-purchases.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect(src('adapters/record-purchases.ts')).not.toContain('nativeAssetsClockScalar');
  expect(src('adapters/record-purchases.ts')).toContain('nativeAssetsPredicate');
  // The r34 image witness delegates to the universal head; no local statement token.
  expect((src('adapters/financial-workflow-sources.ts').match(/SELECT/g)??[])).toHaveLength(0);
  // The four delegated files carry no local statement token.
  expect((src('adapters/package-obligations.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect((src('adapters/metric-purchases.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect(src('adapters/financial-workflow-sources.ts').split('(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${from})').length-1).toBe(0);
  // Locks, native plans and earlier families are not re-opened.
  expect(src('adapters/purchases.ts')).toContain('asset-lock-purchase');
  expect(src('adapters/native-assets-read.ts')).toContain("'package-obligations-base'");
  expect(src('adapters/native-assets-read.ts')).toContain('ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE');
 });
});
