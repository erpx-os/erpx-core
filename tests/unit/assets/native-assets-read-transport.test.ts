import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import {readFileSync,readdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {audit} from '../../../scripts/testing/ts-sql-execution-audit';
vi.mock('server-only', () => ({}));
import {
  nativeAssetsPlan,
  nativeAssetsGuard,
  nativeAssetsLock,
  nativeAssetsReadAll,
} from '../../../modules/assets/server/src/adapters/native-assets-read';

// Closed kinds whose TS constants are no longer exported; the transport
// KINDS allowlist still carries the same literals internally.
const ASSETS_RD_OBLIGATIONS_BASE = 'package-obligations-base';
const ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE = 'field-service-asset-attachment-image';
const ASSETS_RD_PKG_LINKS = 'package-finance-links';
const ASSETS_GD_OWNER_SOURCE = 'asset-owner-source-guard';
const ASSETS_LK_FINANCE_ASSET = 'asset-lock-finance-asset';
const ASSETS_RD_RECORD_ASSET_SOURCE = 'asset-record-source-read';

const CONFIG_KEY = 'ERPX_NATIVE_ASSETS_READ_CONFIG';
const FALLBACK_KEY = 'ERPX_NATIVE_ASSETS_CONFIG';
const originals = new Map([CONFIG_KEY, FALLBACK_KEY].map((key) => [key, process.env[key]]));
const ok = (value: unknown) => new Response(JSON.stringify(value), {
  status: 200,
  headers: { 'content-type': 'application/json' },
});

const statement = { sql: 'SELECT to_jsonb(source)::text image FROM operational_assets source WHERE source.id=? AND source.company_id=?', values: ['asset-1', 'company-1'] };
const cteStatement = {
  sql: 'WITH scope AS(SELECT ?::text company_id,?::boolean is_base) SELECT * FROM scope',
  values: ['company-1', 'true'],
};

describe('native Assets read-plan transport', () => {
  beforeEach(() => {
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44995',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    });
  });
  afterEach(() => {
    for (const [key, value] of originals) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    vi.unstubAllGlobals();
  });

  it('posts the closed kind and bounded scope to the exact Holding route', async () => {
    let url = '';
    let init: RequestInit | undefined;
    vi.stubGlobal('fetch', vi.fn(async (u: URL, i: RequestInit) => {
      url = String(u);
      init = i;
      return ok({ data: { kind: ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE, caller: 'field_service.attachment-source', statement } });
    }));
    const planned = await nativeAssetsPlan(ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE, {
      assetId: 'asset-1', companyId: 'company-1',
    });
    expect(planned.sql).toBe(statement.sql);
    expect(planned.values).toEqual(['asset-1', 'company-1']);
    expect(url).toBe('http://127.0.0.1:44995/api/v1/holdings/acme/assets/read-plan');
    expect(init?.method).toBe('POST');
    expect((init?.headers as Headers).get('host')).toBe('acme.example.com');
    expect((init?.headers as Headers).get('origin')).toBe('https://acme.example.com');
    expect(JSON.parse(String(init?.body))).toEqual({
      kind: ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE,
      scope: { assetId: 'asset-1', companyId: 'company-1' },
    });
  });

  it('executes the owner statement on the caller unit, not on the transport', async () => {
    const prepares: string[] = [];
    const binds: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepares.push(sql);
        return {
          bind(...values: unknown[]) {
            binds.push(values);
            return { sql, values };
          },
        };
      },
      batch: async () => [{ results: [{ id: 'asset-1' }], success: true }],
    } as never;
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: ASSETS_RD_OBLIGATIONS_BASE, caller: 'assets.package-obligations', statement: cteStatement },
    })));
    const result = await nativeAssetsReadAll<{ id: string }>(ASSETS_RD_OBLIGATIONS_BASE, {
      companyId: 'company-1', isBase: true,
    }, db);
    expect(result.results).toEqual([{ id: 'asset-1' }]);
    expect(prepares).toEqual([cteStatement.sql]);
    expect(binds).toEqual([['company-1', 'true']]);
  });

  it('accepts a CTE-led owner statement', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: ASSETS_RD_OBLIGATIONS_BASE, caller: 'assets.package-obligations', statement: cteStatement },
    })));
    const planned = await nativeAssetsPlan(ASSETS_RD_OBLIGATIONS_BASE, { companyId: 'company-1', isBase: true });
    expect(planned.sql).toBe(cteStatement.sql);
    expect(planned.values).toEqual(['company-1', 'true']);
  });

  it('fails closed for unknown kinds, absent config and rejected or malformed responses', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeAssetsPlan('bogus.read')).rejects.toMatchObject({
      code: 'ASSETS_READ_PLAN_INVALID',
    });
    await expect(nativeAssetsPlan(ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE, { assetId: 'x'.repeat(201) }))
      .rejects.toMatchObject({ code: 'ASSETS_READ_PLAN_INVALID' });
    delete process.env[CONFIG_KEY];
    delete process.env[FALLBACK_KEY];
    await expect(nativeAssetsPlan(ASSETS_RD_PKG_LINKS))
      .rejects.toMatchObject({ code: 'ASSETS_NATIVE_READ_UNAVAILABLE', status: 503 });
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44995',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({
      error: { code: 'ORIGIN_FORBIDDEN', message: 'Use the registered application origin.' },
    }), { status: 403 })));
    await expect(nativeAssetsPlan(ASSETS_RD_PKG_LINKS))
      .rejects.toMatchObject({ code: 'ORIGIN_FORBIDDEN', status: 403 });
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: ASSETS_RD_PKG_LINKS, caller: 'assets.package-obligations',
        statement: { sql: 'SELECT id FROM operational_assets WHERE id=?', values: [] } },
    })));
    await expect(nativeAssetsPlan(ASSETS_RD_PKG_LINKS))
      .rejects.toMatchObject({ code: 'ASSETS_NATIVE_READ_UNAVAILABLE' });
  });

  it('plans guards and locks on their exact owner routes', async () => {
    const guard = { sql: "(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_file_scope.company_id) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) asset_file_scope)", values: ['assignment-1', 'user-1', 'owner', 'company-1', 'branch-1', 'department-1'] };
    const lock = { sql: 'SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE', values: ['assignment-1', 'company-1'] };
    const urls: string[] = [];
    vi.stubGlobal('fetch', vi.fn(async (u: URL) => {
      urls.push(String(u));
      const kind = String(u).endsWith('/guard-plan') ? ASSETS_GD_OWNER_SOURCE : ASSETS_LK_FINANCE_ASSET;
      return ok({ data: { kind, caller: 'assets.test', statement: kind === ASSETS_GD_OWNER_SOURCE ? guard : lock } });
    }));
    const guardPlan = await nativeAssetsGuard(ASSETS_GD_OWNER_SOURCE, {
      targetId: 'asset-1', companyId: 'company-1', branchId: null, departmentId: 'department-1', witness: 'w',
    });
    expect(guardPlan.sql).toBe(guard.sql);
    expect(guardPlan.values).toEqual(guard.values);
    const prepares: string[] = [];
    const db = {
      prepare(sql: string) {
        prepares.push(sql);
        return { bind: () => ({ sql, values: [] }) };
      },
    } as never;
    const statement = await nativeAssetsLock(ASSETS_LK_FINANCE_ASSET, {}, db);
    expect((statement as unknown as { sql: string }).sql).toBe(lock.sql);
    expect(urls).toEqual([
      'http://127.0.0.1:44995/api/v1/holdings/acme/assets/guard-plan',
      'http://127.0.0.1:44995/api/v1/holdings/acme/assets/lock-plan',
    ]);
    expect(prepares).toEqual([lock.sql]);
  });

  it('rejects out-of-route kinds before any fetch', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeAssetsGuard(ASSETS_LK_FINANCE_ASSET))
      .rejects.toMatchObject({ code: 'ASSETS_READ_PLAN_INVALID' });
    await expect(nativeAssetsLock(ASSETS_RD_OBLIGATIONS_BASE, {}, {} as never))
      .rejects.toMatchObject({ code: 'ASSETS_READ_PLAN_INVALID' });
  });

  it('rejects malformed configuration before any fetch', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3100', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(nativeAssetsPlan(ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE))
      .rejects.toMatchObject({ code: 'ASSETS_NATIVE_READ_CONFIG_INVALID' });
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44995', timeoutMs: 1000,
      holdings: [{ origin: 'http://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(nativeAssetsPlan(ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE))
      .rejects.toMatchObject({ code: 'ASSETS_NATIVE_READ_CONFIG_INVALID' });
  });

  it('retires the Assets fixed reads, guards and locks to the native registry', () => {
    const root = resolve(__dirname, '../../..');
    const assets = resolve(root, 'modules/assets/server/src');
    const rust = readFileSync(resolve(assets, 'public/native_read.rs'), 'utf8');
    for (const kind of [
      'asset-attachment-descriptor', 'asset-financial-physical-source', 'asset-financial-physical-links',
      'asset-metric-permission', 'asset-purchase-permission-read', 'asset-purchase-permission-write',
      'asset-source-exists', 'maintenance-work-source-exists', 'maintenance-plan-source-exists',
      'asset-record-source-read', 'maintenance-work-record-source-read', 'maintenance-plan-record-source-read',
      'asset-owner-source', 'asset-owner-file-source', 'asset-file-authority-guard',
      'asset-owner-source-guard', 'asset-owner-file-source-guard', 'asset-lock-assignment',
      'maintenance-work-owner-source', 'maintenance-work-owner-file-source',
      'maintenance-plan-owner-source', 'maintenance-plan-owner-file-source',
      'maintenance-work-owner-source-guard', 'maintenance-work-owner-file-source-guard',
      'maintenance-plan-owner-source-guard', 'maintenance-plan-owner-file-source-guard',
      'asset-lock-attachment-read', 'asset-lock-package-obligation', 'asset-lock-purchase',
      'asset-lock-finance-asset',
    ]) expect(rust).toContain(`"${kind}"`);
    for (const sql of [
      'SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE',
      'LOCK TABLE operational_assets,operational_asset_finance_links IN SHARE ROW EXCLUSIVE MODE',
      'LOCK TABLE operational_assets,operational_asset_events,operational_asset_finance_links IN SHARE MODE',
      'LOCK TABLE finance_assets IN SHARE MODE',
      'SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM operational_assets WHERE id=? AND company_id=?',
    ]) expect(rust).toContain(sql);
    const http = readFileSync(resolve(assets, 'adapters/native_read_http.rs'), 'utf8');
    expect(http).toContain('/assets/guard-plan');
    expect(http).toContain('/assets/lock-plan');
    expect(http).toContain('is_owner_guard');
    expect(http).toContain('is_owner_lock');
  });

  it('removes every retired execution site from the Assets TypeScript tail', () => {
    const root = resolve(__dirname, '../../..');
    const assets = resolve(root, 'modules/assets/server/src');
    const rows: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) rows.push(readFileSync(path, 'utf8'));
      }
    };
    walk(assets);
    const text = rows.join('\n');
    for (const retired of [
      'assetIdCompanyReadSql("id","assignments"," FOR SHARE")',
      'LOCK TABLE operational_assets,operational_asset_finance_links IN SHARE ROW EXCLUSIVE MODE',
      'LOCK TABLE operational_assets,operational_asset_events,operational_asset_finance_links IN SHARE MODE',
      'LOCK TABLE finance_assets IN SHARE MODE',
      'assetAttachmentDescriptorSql(',
      'assetPermissionProbeSql("asset_metric_scope"',
      'assetPermissionProbeSql("assets_scope"',
      'database.prepare(assetSourceReadSql(definition.table,"id"))',
      'assetFinanceLinkReadSql("id,code,name,lifecycle_status status,version"',
      'WITH physical AS MATERIALIZED(${assetFinanceLinkReadSql("a.*","a")})',
      'export const ASSETS_RD_FS_ASSET_SOURCE_ROWS',
      'export const ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE',
      'export const ASSETS_RD_PKG_ASSET_SOURCES',
      'export const ASSETS_RD_PKG_LINKS',
      'export const ASSETS_RD_PACKAGE_CLOCK',
      'export const ASSETS_RD_OBLIGATIONS_BASE',
      'export const ASSETS_RD_OBLIGATIONS_PREVENTIVE',
      'export const ASSETS_RD_OBLIGATIONS_PARTS',
      'export const ASSETS_RD_ATTACHMENT_DESCRIPTOR',
      'export const ASSETS_RD_FINANCIAL_PHYSICAL_SOURCE',
      'export const ASSETS_RD_FINANCIAL_PHYSICAL_LINKS',
      'export const ASSETS_RD_METRIC_PERMISSION',
      'export const ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_BASE',
      'export const ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY',
      'export const ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_HR',
      'export const ASSETS_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR',
      'export const ASSETS_GD_FILE_AUTHORITY',
      'export const ASSETS_LK_ASSIGNMENT',
      'export const ASSETS_LK_ATTACHMENT_READ',
      'export const ASSETS_LK_PACKAGE_OBLIGATION',
      'export const assetSelectProjectionSql',
      'export type NativeAssetsPlan',
      'export function nativeAssetsReadConfigured',
      'assetScopeTupleSql',
      'assetCurrentScopeProbeSql',
      'assetPhysicalAggSql',
      'assetSourceImageSql',
      'assetFinanceLinkReadSql',
      'assetPermissionProbeSql',
      'assetOperationalRowsSql',
      'assetNodeDisplayNameLabel',
      'assetMetricBreakdownProjectionSql',
      'assetBranchDisplayNameLabel',
    ]) expect(text).not.toContain(retired);
    const transport = readFileSync(resolve(assets, 'adapters/native-assets-read.ts'), 'utf8');
    expect(transport).toContain('export async function nativeAssetsGuard');
    expect(transport).toContain('export async function nativeAssetsLock');
    expect(transport).toContain("read: { path: 'read-plan'");
    expect(transport).toContain("guard: { path: 'guard-plan'");
    expect(transport).toContain("lock: { path: 'lock-plan'");
  });

  it('leaves no owner findings after the retirements and actor-current retirements', () => {
    const findings = audit().filter(finding => finding.path.startsWith('modules/assets/'));
    expect(findings).toHaveLength(0);
    expect([...new Set(findings.map(finding => finding.path))].sort()).toEqual([]);
  });
});

function recordedDb(){
  const prepares:string[]=[],binds:unknown[][]=[];
  const db={
    prepare(sql:string){
      prepares.push(sql);
      return {bind(...values:unknown[]){binds.push(values);return {sql,values};}};
    },
    batch:async()=>[{results:[{id:'target'}],success:true,meta:{changes:0,duration:0}}],
  };
  return {db:db as never,prepares,binds};
}

describe('Assets read-tail r16 native retirement',()=>{
  it('builds closed native-write descriptors for the attachment guard, CAS step and Finance lock',async()=>{
    const {assetCallerUnitAssertion,assetCallerUnitStatement,ASSET_PLAN_ATTACHMENT_VERSION_GUARD,ASSET_PLAN_ATTACHMENT_VERSION_STEP,ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK,ASSET_FINANCIAL_PHYSICAL_LOCK_TOKEN}=await import('../../../modules/assets/server/src/adapters/native-caller-unit');
    const {db,prepares,binds}=recordedDb();
    const guard=assetCallerUnitAssertion(db,'command','attachment-owner-2',['target','company',7]) as unknown as {kind:string;values:unknown[];__nativeWrite:boolean};
    expect(guard.__nativeWrite).toBe(true);
    expect(guard.kind).toBe(ASSET_PLAN_ATTACHMENT_VERSION_GUARD);
    expect(guard.kind).toBe('wf_native_asset_attachment_assertion');
    expect(guard.values).toEqual(['command','attachment-owner-2','target','company',7,'asset-attachment-owner-version']);
    const step=assetCallerUnitStatement(db,ASSET_PLAN_ATTACHMENT_VERSION_STEP,[11,'target',7]) as unknown as {kind:string;values:unknown[]};
    expect(step.kind).toBe('wf_native_asset_attachment_version_step');
    expect(step.values).toEqual([11,'target',7]);
    const lock=assetCallerUnitStatement(db,ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK,[ASSET_FINANCIAL_PHYSICAL_LOCK_TOKEN]) as unknown as {kind:string;values:unknown[]};
    expect(lock.kind).toBe('wf_native_asset_financial_physical_lock');
    expect(lock.values).toEqual(['asset-financial-physical']);
    // Construction never prepares; exact arity is enforced by the planner
    // at resolution, while the descriptor constructor still rejects an
    // empty value list synchronously.
    expect(prepares).toEqual([]);
    expect(binds).toEqual([]);
    let caught:unknown;
    try{assetCallerUnitStatement(db,ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK);}catch(error){caught=error;}
    expect(caught).toMatchObject({status:422,code:'WORKFLOW_WAVE3_WRITE_INVALID'});
  });

  it('keeps the attachment service guard and CAS step bind order on the caller unit',async()=>{
    const {attachmentServiceAssetsFacts}=await import('../../../modules/assets/server/src/adapters/attachments-service-facts');
    const {db,prepares,binds}=recordedDb();
    const facts=attachmentServiceAssetsFacts(db);
    const guard=facts.versionGuard('command','asset','target',{companyId:'company'} as never,7,2) as unknown as {kind:string;values:unknown[]};
    expect(guard.kind).toBe('wf_native_asset_attachment_assertion');
    expect(guard.values).toEqual(['command','attachment-owner-2','target','company',7,'asset-attachment-owner-version']);
    expect(facts.versionGuard('command','maintenance_work','target',{companyId:'company'} as never,7,0)).toBeNull();
    const step=facts.versionStep('asset','target',7,11) as unknown as {kind:string;values:unknown[]}|null;
    expect(step).not.toBeNull();
    expect(step?.kind).toBe('wf_native_asset_attachment_version_step');
    expect(step?.values).toEqual([11,'target',7]);
    // Descriptor construction prepares nothing; the step runs on the
    // caller unit when the native-effects boundary resolves it.
    expect(prepares).toEqual([]);
    expect(binds).toEqual([]);
    expect(facts.versionStep('maintenance_work','target',7,11)).toBeNull();
  });

  it('retires the operational fallback to a closed empty target list with null shapes',async()=>{
    const {OperationalAttachmentAssetsFacts}=await import('../../../modules/assets/server/src/adapters/attachments-operational-facts');
    const {db,prepares}=recordedDb();
    const facts=OperationalAttachmentAssetsFacts(db);
    expect(facts.versionGuard('command','asset','target','company',7,0)).toBeNull();
    expect(facts.versionStep('asset','target',7,11)).toBeNull();
    expect(prepares).toEqual([]);
    const text=readFileSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/attachments-operational-facts.ts'),'utf8');
    expect(text).not.toContain('EXISTS(SELECT');
    expect(text).not.toContain('UPDATE ');
    expect(text).toContain('allowedTargets=new Set<string>([])');
  });

  it('returns the Finance physical lock as the one caller-unit descriptor',async()=>{
    const {assetsFinancialPhysicalSourceLocks}=await import('../../../modules/assets/server/src/adapters/financial-workflow-sources');
    const {db,prepares,binds}=recordedDb();
    const locks=assetsFinancialPhysicalSourceLocks(db) as unknown as {kind:string;values:unknown[]}[];
    expect(locks).toHaveLength(1);
    expect(locks[0]?.kind).toBe('wf_native_asset_financial_physical_lock');
    expect(locks[0]?.values).toEqual(['asset-financial-physical']);
    expect(prepares).toEqual([]);
    expect(binds).toEqual([]);
    const text=readFileSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/financial-workflow-sources.ts'),'utf8');
    expect(text).toContain('ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK');
    expect(text).not.toContain('LOCK TABLE');
  });

  it('runs the closed record-source reads on the caller unit with unchanged bind order',async()=>{
    const {nativeAssetsReadFirst}=await import('../../../modules/assets/server/src/adapters/native-assets-read');
    const {assignmentReadSql}=await import('@erpx/identity-access-server/adapters/record-source-authority');
    const sql=`SELECT 1 FROM operational_assets asset_record_source WHERE id=? AND asset_record_source.company_id=? AND (?::text IS NULL OR asset_record_source.branch_id=?) AND (?::text IS NULL OR asset_record_source.department_id=?) AND ${assignmentReadSql('asset_record_source','records.read')} AND TRUE`;
    const key='ERPX_NATIVE_ASSETS_READ_CONFIG',original=process.env[key];
    process.env[key]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44993',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme'}]});
    vi.stubGlobal('fetch',vi.fn(async()=>ok({data:{kind:ASSETS_RD_RECORD_ASSET_SOURCE,caller:'records.asset-record-source',statement:{sql,values:['target','company',null,null,null,null,'assignment','user','role']}}})));
    const {db,prepares,binds}=recordedDb();
    try{
      expect(await nativeAssetsReadFirst(ASSETS_RD_RECORD_ASSET_SOURCE,{targetId:'target',companyId:'company',branchId:null,departmentId:null,assignmentId:'assignment',userId:'user',role:'role'},db))
        .toEqual({id:'target'});
      const [url,init]=(vi.mocked(globalThis.fetch).mock.calls[0]??[]) as unknown as [URL,RequestInit];
      expect(String(url)).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/assets/read-plan');
      expect(JSON.parse(String(init.body))).toEqual({kind:ASSETS_RD_RECORD_ASSET_SOURCE,scope:{targetId:'target',companyId:'company',branchId:null,departmentId:null,assignmentId:'assignment',userId:'user',role:'role'}});
      expect(prepares).toEqual([sql]);
      expect(binds).toEqual([['target','company',null,null,null,null,'assignment','user','role']]);
    }finally{
      if(original===undefined)delete process.env[key];
      else process.env[key]=original;
      vi.unstubAllGlobals();
    }
    const text=readFileSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/record-purchases.ts'),'utf8');
    expect(text).not.toContain('assetSourceReadSql');
    expect(text).not.toContain('database.prepare(');
    expect(text).not.toMatch(/SELECT|UPDATE |INSERT|DELETE|LOCK TABLE/);
    expect(text).toContain('record:"asset-record-source-read"');
    expect(text).toContain('record:"maintenance-work-record-source-read"');
    expect(text).toContain('record:"maintenance-plan-record-source-read"');
    const rust=readFileSync(resolve(__dirname,'../../../modules/assets/server/src/public/native_read.rs'),'utf8');
    for(const kind of ['asset-record-source-read','maintenance-work-record-source-read','maintenance-plan-record-source-read'])expect(rust).toContain(`"${kind}"`);
    expect(rust).toContain('"SELECT 1 FROM "');
    expect(rust).toContain('" asset_record_source WHERE id=? AND asset_record_source.company_id=?');
  });
});

describe('Assets read-tail r18 Work/Plan purchase owner source',()=>{
  const key='ERPX_NATIVE_ASSETS_READ_CONFIG';
  it('retires the Work/Plan TS image and guard execution sites',()=>{
    const text=readFileSync(resolve(__dirname,'../../../modules/assets/server/src/adapters/purchases.ts'),'utf8');
    expect(text).not.toContain('maintenancePurchaseSourceQuery');
    expect(text).not.toContain('sourceQuery(');
    expect(text).not.toContain('database.prepare(');
    expect(text).not.toContain('assertion(database');
    for(const name of ['maintenance-work-owner-source','maintenance-work-owner-file-source','maintenance-plan-owner-source','maintenance-plan-owner-file-source','maintenance-work-owner-source-guard','maintenance-work-owner-file-source-guard','maintenance-plan-owner-source-guard','maintenance-plan-owner-file-source-guard'])expect(text).toContain(name);
    expect(text).toContain('nativeAssetsGuard(ownerGuardKind(target,file)');
    expect(text).toContain('maintenancePurchaseSourceReadLocks(database)');
  });

  it('routes Work/Plan owner images through native kinds with unchanged scope',async()=>{
    const original=process.env[key];
    process.env[key]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,holdings:[{origin:'https://acme.example.com',holdingSlug:'acme'}]});
    const bodies:{kind:string;scope:Record<string,unknown>}[]=[];
    const urls:string[]=[];
    vi.stubGlobal('fetch',vi.fn(async(u:unknown,i:RequestInit)=>{
      urls.push(String(u));
      const body=JSON.parse(String(i.body)) as {kind:string;scope:Record<string,unknown>};
      bodies.push(body);
      return ok({data:{kind:body.kind,caller:'assets.test',statement:{sql:'SELECT to_jsonb(r)::text image FROM t r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)',values:['t','company','branch','branch','department','department']}}});
    }));
    const prepares:string[]=[],binds:unknown[][]=[];
    const db={
      prepare(sql:string){prepares.push(sql);return {bind(...values:unknown[]){binds.push(values);return {sql,values};}};},
      batch:async()=>[{results:[{image:'owner-image'}],success:true,meta:{changes:0,duration:0}}],
    } as never;
    try{
      const {assetOwnerSourceImage}=await import('../../../modules/assets/server/src/adapters/purchases');
      const actor={companyId:'company',branchId:'branch',departmentId:'department'} as never;
      const cases:[{kind:'work'|'plan';id:string},boolean,string][]=[
        [{kind:'work',id:'work-1'},false,'maintenance-work-owner-source'],
        [{kind:'work',id:'work-1'},true,'maintenance-work-owner-file-source'],
        [{kind:'plan',id:'plan-1'},false,'maintenance-plan-owner-source'],
        [{kind:'plan',id:'plan-1'},true,'maintenance-plan-owner-file-source'],
      ];
      for(const [target,file,kind] of cases){
        expect(await assetOwnerSourceImage(db,actor,target,file)).toBe('owner-image');
        const seen=bodies[bodies.length-1]!;
        expect(seen.kind).toBe(kind);
        expect(seen.scope).toEqual({targetId:target.id,companyId:'company',branchId:'branch',departmentId:'department'});
      }
      expect(urls.every(url=>url.endsWith('/assets/read-plan'))).toBe(true);
      expect(prepares.length).toBeGreaterThan(0);
    }finally{
      if(original===undefined)delete process.env[key];
      else process.env[key]=original;
      vi.unstubAllGlobals();
    }
  });
});
