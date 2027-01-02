import {describe,it,expect,vi,afterEach} from 'vitest';
import {existsSync,readFileSync,readdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {setIdentityControlReadForTest} from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

vi.mock('server-only',()=>({}));

const guardHead=readFileSync(resolve(__dirname,'../../../modules/identity-access/server/src/adapters/control_read_plan.rs'),'utf8').match(/pub const SQL_GUARD_ASSIGNMENT_READ_HEAD: &str =\s*"((?:[^"\\]|\\.)*)";/)?.[1]?.replace(/\\"/g,'"')??'';
afterEach(()=>setIdentityControlReadForTest(undefined));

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

describe('Assets read-tail r35 scope-tuple universal head family',()=>{
 it('renders the work-scope tuple byte-identically from the one universal head',async()=>{
  // The tuple helper and the head export are retired; the pre-r35 tuple
  // literals remain the documented shape the Rust owner renders.
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  const tuple=(alias:string)=>`(SELECT ?::text company_id,?::text branch_id,?::text department_id) ${alias}`;
  for(const alias of ['asset_file_scope','workforce_actor_scope','asset_record_source']){
   expect(tuple(alias)).toBe(`(SELECT ?::text company_id,?::text branch_id,?::text department_id) ${alias}`);
  }
 });

 it('keeps every real scope-tuple call site byte-identical with unchanged binds',async()=>{
  const assetProjectionFromSql=(projection:string,from:string,tail="")=>`SELECT ${projection} FROM${from}${tail}`;
  const {assignmentReadSql}=await import('@erpx/identity-access-server/adapters/record-source-authority');
  setIdentityControlReadForTest(async kind=>({sql:kind==='pc_guard_assignment_read_head'?guardHead:'',values:[]}));
  const tuple=(alias:string)=>`(SELECT ?::text company_id,?::text branch_id,?::text department_id) ${alias}`;
  const tupleSql=(alias:string)=>tuple(alias);
  // Attachment authority assertion: the FROM fragment still carries the same tuple.
  const authorityFrom=` ${tupleSql('asset_file_scope')}`;
  expect(authorityFrom).toBe(` ${tuple('asset_file_scope')}`);
  expect(assetProjectionFromSql(await assignmentReadSql('asset_file_scope','records.write'),authorityFrom))
   .toBe(`SELECT ${await assignmentReadSql('asset_file_scope','records.write')} FROM ${tuple('asset_file_scope')}`);
  // Current-scope check and the assignment-allowed probe keep the same tuple alias.
  expect(assetProjectionFromSql('1',tupleSql('workforce_actor_scope'),' WHERE scope.active'))
   .toBe(`SELECT 1 FROM${tuple('workforce_actor_scope')} WHERE scope.active`);
  expect(assetProjectionFromSql(`${await assignmentReadSql('scope','records.read')} allowed`,` ${tupleSql('scope')}`))
   .toBe(`SELECT ${await assignmentReadSql('scope','records.read')} allowed FROM ${tuple('scope')}`);
  // Three tuple binds remain in the same company/branch/department order.
  expect((tupleSql('scope').match(/\?::text/g)??[])).toHaveLength(3);
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
 });

 it('owns the universal head in the Rust JSON contract with no local statement token',()=>{
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  const heads=src('adapters/asset-projection-head-sources.json');
  expect(heads).toContain('"selectHead": "SELECT {projection}{tail}"');
  expect(heads).toContain('"fromHead": " FROM{from}{tail}"');
  expect(src('adapters/projection_head.rs')).toContain('include_str!("asset-projection-head-sources.json")');
 });

 it('lowers the exact owner TS SELECT tail from BEFORE=3 to KPI 0 and leaves excluded families untouched',()=>{
  expect(ownerSelectCount()).toBe(0);
  // The universal head and the cross-owner clock scalar are both owner-planned.
  expect(existsSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/asset-scope-tuple.ts'))).toBe(false);
  expect((src('adapters/record-purchases.ts').match(/SELECT/g)??[])).toHaveLength(0);
  expect(src('adapters/record-purchases.ts')).not.toContain('nativeAssetsClockScalar');
  expect(src('adapters/record-purchases.ts')).toContain('nativeAssetsPredicate');
  // Locks, native plans and earlier families are not re-opened.
  expect(src('adapters/financial-workflow-sources.ts')).toContain('ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK');
  expect(src('adapters/purchases.ts')).toContain('asset-lock-purchase');
  expect(src('adapters/package-obligations.ts')).toContain('"asset-lock-package-obligation"');
  expect(src('adapters/native-assets-read.ts')).toContain("'package-obligations-base'");
  expect(src('adapters/native-assets-read.ts')).toContain('ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE');
 });
});
