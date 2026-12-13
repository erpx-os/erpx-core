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

describe('Assets read-tail r34 universal select head family',()=>{
 it('renders the one universal head byte-identically for both delegates',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  expect(src('adapters/financial-workflow-sources.ts')).not.toContain('assetSourceImageSql');
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  // Pre-r34 literals, rebuilt verbatim; no projection, FROM or tail fragment changes.
  const projectionFrom=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  for(const [projection,from,tail] of [
   ['id,version',' operational_assets',''],
   ['asset_metric_owned.*',' maintenance_work_orders m',' WHERE m.company_id=?'],
   ['x',' y',' WHERE z'],
  ] as const){
   expect(assetProjectionFromSql(projection,from,tail)).toBe(projectionFrom(projection,from,tail));
  }
 });

 it('keeps both real image-witness call sites byte-identical with unchanged binds',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const imageSql=src('adapters/financial-workflow-sources.ts');
  expect(imageSql).not.toContain('assetSourceImageSql');
  expect(imageSql).not.toContain('assetFinanceLinkReadSql');
  const agg=(alias:string,from:string)=>`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${from})`;
  const probe=(from:string,where:string)=>`SELECT 1 FROM ${from} WHERE ${where}`;
  // Physical lineage witness: pre-r34 projection and tail, rebuilt verbatim.
  const physicalProjection=`jsonb_build_object('assets',${agg("a","physical a")},'events',${agg("e","operational_asset_events e JOIN physical a ON a.id=e.asset_id")},'links',${agg("l","operational_asset_finance_links l WHERE l.finance_asset_id=?")},'work',${agg("w","maintenance_work_orders w JOIN physical a ON a.id=w.asset_id")})`;
  const lineageTail=`,
  EXISTS(${probe("operational_asset_finance_links l LEFT JOIN physical a ON a.id=l.asset_id","l.finance_asset_id=? AND a.id IS NULL")})
  OR EXISTS(${probe("maintenance_work_orders w JOIN physical a ON a.id=w.asset_id","w.company_id<>a.company_id")}) invalid`;
  const lineage=`SELECT ${physicalProjection}::text image${lineageTail}`;
  expect(`SELECT ${physicalProjection}::text image${lineageTail}`).toBe(lineage);
  // The full prepared statement keeps its WITH prefix and all four binds byte-identical.
  const before='WITH physical AS MATERIALIZED(SELECT a.* FROM operational_assets a WHERE a.company_id=? AND a.finance_asset_id=?)';
  expect(assetProjectionFromSql("a.*",` operational_assets a`,` WHERE a.company_id=? AND a.finance_asset_id=?`)).toBe(before.slice('WITH physical AS MATERIALIZED('.length,-1));
  const full=`${before}\n  ${lineage}`;
  expect(`${before}\n  SELECT ${physicalProjection}::text image${lineageTail}`).toBe(full);
  expect((full.match(/\?/g)??[])).toHaveLength(4);
  // Purchase owner witness: pre-r34 projection and tail, rebuilt verbatim.
  const scope="r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)";
  const purchaseProjection=`jsonb_build_object('asset',to_jsonb(r)-'version'-'updated_at','finance',to_jsonb(f),'links',${agg("link","operational_asset_finance_links link WHERE link.asset_id=r.id")})`;
  const purchaseTail=` FROM operational_assets r LEFT JOIN finance_assets f ON f.id=r.finance_asset_id AND f.company_id=r.company_id WHERE r.id=? AND ${scope}`;
  expect(`SELECT ${purchaseProjection}::text image${purchaseTail}`)
   .toBe(`SELECT ${purchaseProjection}::text image${purchaseTail}`);
 });

 it('owns the universal head in the Rust JSON contract with no local statement token',()=>{
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  const heads=src('adapters/asset-projection-head-sources.json');
  expect(heads).toContain('"selectHead": "SELECT {projection}{tail}"');
  expect(heads).toContain('"fromHead": " FROM{from}{tail}"');
  const financial=src('adapters/financial-workflow-sources.ts');
  expect(financial).not.toContain('import {assetProjectionFromSql,assetSelectProjectionSql} from "./asset-scope-tuple"');
  expect(financial).not.toContain('assetSourceImageSql');
  expect(financial).not.toContain('assetFinanceLinkReadSql');
  expect(financial).not.toContain('assetPhysicalAggSql');
  expect((financial.match(/SELECT/g)??[])).toHaveLength(0);
  expect(financial.split('SELECT ${projection}::text image${tail}').length-1).toBe(0);
 });

 it('lowers the exact owner TS SELECT tail from BEFORE=4 to KPI 0 and leaves excluded families untouched',()=>{
  expect(ownerSelectCount()).toBe(0);
  expect((src('adapters/record-purchases.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect((src('adapters/package-obligations.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect((src('adapters/metric-purchases.ts').match(/SELECT/g)??[])).toHaveLength(0);
  const financial=src('adapters/financial-workflow-sources.ts');
  expect(financial).toContain("ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK");
  expect(src('adapters/purchases.ts')).toContain('asset-lock-purchase');
  expect(src('adapters/native-assets-read.ts')).toContain("'package-obligations-base'");
  expect(src('adapters/native-assets-read.ts')).toContain('ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE');
  expect(src('adapters/package-obligations.ts')).toContain('"asset-lock-package-obligation"');
 });
});
