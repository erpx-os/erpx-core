import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
vi.mock('server-only',()=>({}));
// FU-C3 inventory cutover: live count scope now plans predicates through
// the async native client; answer it with the frozen sync builder so this
// suite keeps asserting byte-identical composition (r72 precedent).
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async () => {
  const builder = await import('@erpx/commercial-server/adapters/purchased-capability-sql');
  return {
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});
import {nativeInventoryGuard,nativeInventoryLock,nativeInventoryReadFirst} from '../../../modules/inventory/server/src/adapters/native-inventory-read';
import {serviceInitialCountExists,nativeServiceCountPersistedMarker} from '../../../modules/inventory/server/src/adapters/native-service-count-source';
import {attachmentLotImage,countAttachmentImage,countAttachmentQualityImage,countRecordExists,stockHistoryExists} from '../../../modules/inventory/server/src/adapters/native-scoped-field';
import {countStatus} from '../../../modules/inventory/server/src/adapters/native-count-status';
import {purchaseReplayExists,commandReplayExists} from '../../../modules/inventory/server/src/adapters/native-replay-probe';
import {transferStatus} from '../../../modules/inventory/server/src/adapters/native-scoped-field';
vi.mock('../../../modules/inventory/server/src/adapters/native-inventory-read', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../modules/inventory/server/src/adapters/native-inventory-read')>();
  return { ...actual, nativeInventoryReadAll: vi.fn(async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } })) };
});
const {qualityKinds} = vi.hoisted(() => ({qualityKinds: [] as string[]}));
vi.mock('@erpx/quality-server/public/native-quality-read', () => ({
  nativeQualityReadSql: async (kind: string, values: readonly unknown[]) => { qualityKinds.push(kind); return {sql: 'SELECT id,company_id,kind,stock_capability,finance_capability,witness FROM quality_rd_purchase_source_rows_oracle', values}; },
  nativeQualityLock: async () => [],
}));

const RETIRED_SQL='SELECT id,company_id,branch_id,warehouse_id FROM inventory_counts WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)';
const root=resolve(new URL('.',import.meta.url).pathname,'../../..');

describe('native Inventory count-purchase source read',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const planned={id:'count-1',company_id:'company',branch_id:null,warehouse_id:'warehouse-1'};
  const fakeDb=()=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;}};},
      async batch(){return [{results:[planned],success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };

  it('sends only the owner read kind and scoped values, never caller SQL',async()=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:RETIRED_SQL,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    const {db,bound}=fakeDb();
    const row=await nativeInventoryReadFirst<typeof planned>('inventory_rd_count_source_row',['count-1','company',null,null],db as never);
    expect(row).toEqual(planned);
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_count_source_row']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','company',null,null]]);
    expect(String(JSON.stringify(bodies))).not.toMatch(/SELECT|FROM inventory_counts/i);
    expect(bound).toEqual([['count-1','company',null,null]]);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb();
    await expect(nativeInventoryReadFirst('inventory_rd_count_source_row',['count-1','company',null,null],db as never)).rejects.toMatchObject({status:503});
  });

  it('deleted the replaced TypeScript SQL and pinned the byte-identical owner plan',()=>{
    const source=readFileSync(`${root}/modules/inventory/server/src/adapters/count-purchases.ts`,'utf8');
    expect(source).not.toContain(RETIRED_SQL);
    expect(source).toContain('inventory_rd_count_source_row');
    expect(source).toContain('nativeInventoryReadFirst');
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain(`"${RETIRED_SQL}"`);
    expect(rust).toContain('pub const RD_COUNT_SOURCE_ROW: &str = "inventory_rd_count_source_row";');
    expect(rust).toMatch(/const READ_COUNT_SOURCE_ROW: NativeStatement = NativeStatement \{[\s\S]*?bind_count: 4,/);
  });
});

const SERVICE_SQL='SELECT 1 FROM inventory_service_initial_physical_sources WHERE count_id=? AND company_id=?';

describe('native Inventory service physical-count source probe',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const fakeDb=(rows:unknown[])=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;}};},
      async batch(){return [{results:rows,success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };
  const stubRead=(rows:unknown[])=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:SERVICE_SQL,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('sends only the owner probe kind and scoped binds, returning row presence',async()=>{
    const bodies=stubRead([{1:1}]);
    const {db,bound}=fakeDb([{1:1}]);
    expect(await serviceInitialCountExists(db as never,'count-1','company')).toBe(true);
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_service_initial_count_row']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','company']]);
    expect(bound).toEqual([['count-1','company']]);
    expect(bodies.every(x=>!Object.values(x).some(v=>String(v).match(/SELECT|FROM inventory_/i)))).toBe(true);
    const empty=stubRead([]),{db:emptyDb}=fakeDb([]);
    expect(await serviceInitialCountExists(emptyDb as never,'count-2','company')).toBe(false);
    expect(empty.map(x=>x.kind)).toEqual(['inventory_rd_service_initial_count_row']);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb([]);
    await expect(serviceInitialCountExists(db as never,'count-1','company')).rejects.toMatchObject({status:503});
  });

  it('deleted the TS probe literal from both consumers and pinned the Rust plan',()=>{
    const tails=readFileSync(`${root}/modules/inventory/server/src/adapters/read-tail-sql.ts`,'utf8');
    expect(tails).not.toContain(SERVICE_SQL);
    for(const file of ['service-initial-physical-stock-count-source.ts','count-attachment-purchases.ts']){
      const source=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}`,'utf8');
      expect(source).not.toContain('serviceInitialPhysicalNativeRowSql');
      expect(source).toContain('serviceInitialCountExists');
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain(`"${SERVICE_SQL}"`);
    expect(rust).toContain('pub const RD_SERVICE_INITIAL_COUNT_ROW: &str = "inventory_rd_service_initial_count_row";');
    expect(rust).toMatch(/const READ_SERVICE_INITIAL_COUNT_ROW: NativeStatement = NativeStatement \{[\s\S]*?bind_count: 2,/);
  });
});

const STATUS_SQL='SELECT status FROM inventory_counts WHERE id=? AND company_id=?';

describe('native Inventory canonical count-status read',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const fakeDb=()=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;}};},
      async batch(){return [{results:[{status:'posted'}],success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };

  it('plans the status read in Rust and binds only the scoped identities',async()=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:STATUS_SQL,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    const {db,bound}=fakeDb();
    expect(await countStatus(db as never,'count-1','company')).toEqual({status:'posted'});
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_count_status']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','company']]);
    expect(bound).toEqual([['count-1','company']]);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb();
    await expect(countStatus(db as never,'count-1','company')).rejects.toMatchObject({status:503});
  });

  it('deleted the canonical TS literal from all four callers and pinned the Rust plan',()=>{
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/inventory-read-projections.ts`,'utf8')).not.toContain(STATUS_SQL);
    for(const file of ['count-purchases.ts','initial-physical-stock-count-source.ts','manufacturing-initial-physical-stock-count-source.ts','pos-initial-physical-stock-count-source.ts']){
      const source=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}`,'utf8');
      expect(source).not.toContain('inventoryCountStatusSql');
      expect(source).toContain('countStatus');
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain(`"${STATUS_SQL}"`);
    expect(rust).toContain('pub const RD_COUNT_STATUS: &str = "inventory_rd_count_status";');
  });
});

const MARKER_SQL="SELECT EXISTS(SELECT 1 FROM command_receipts r WHERE r.operation='inventory.count.create' AND r.record_id=? AND (r.result_json IS NULL OR jsonb_typeof(r.result_json::jsonb)<>'object' OR jsonb_exists(r.result_json::jsonb,'_serviceInitialPhysicalStockCount'))) OR EXISTS(SELECT 1 FROM inventory_service_initial_physical_sources WHERE count_id=?) AS marked";

describe('native Inventory service-count persisted marker probe',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const fakeDb=(marked:boolean)=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;}};},
      async batch(){return [{results:[{marked}],success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };

  it('plans the marker probe in Rust with the same two binds and no caller SQL',async()=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:MARKER_SQL,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    const {db,bound}=fakeDb(true);
    expect(await nativeServiceCountPersistedMarker(db as never,'count-1')).toBe(true);
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_service_count_persisted']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','count-1']]);
    expect(bound).toEqual([['count-1','count-1']]);
    expect(bodies.every(x=>!String(x.kind).includes('SELECT'))).toBe(true);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb(false);
    await expect(nativeServiceCountPersistedMarker(db as never,'count-1')).rejects.toMatchObject({status:503});
  });

  it('deleted the marker SQL literal from the owner adapter and pinned the Rust plan',()=>{
    const source=readFileSync(`${root}/modules/inventory/server/src/adapters/service-initial-physical-stock-count-source.ts`,'utf8');
    expect(source).not.toContain(MARKER_SQL);
    expect(source).toContain('nativeServiceCountPersistedMarker');
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain(`"${MARKER_SQL}"`);
    expect(rust).toContain('pub const RD_SERVICE_COUNT_PERSISTED: &str = "inventory_rd_service_count_persisted";');
  });
});

const PURCHASE_REPLAY='SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>\'companyId\'=?';
const COMMAND_REPLAY='SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>\'companyId\'=?';

describe('native Inventory command-receipt replay probes',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const fakeDb=()=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;}};},
      async batch(){return [{results:[{1:1}],success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };
  const stub=(sql:string)=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('plans both replay probes in Rust with the original bind order',async()=>{
    const purchase=stub(PURCHASE_REPLAY),{db:purchaseDb,bound:purchaseBound}=fakeDb();
    expect(await purchaseReplayExists(purchaseDb as never,'key-1','inventory.count.update','count-1','user-1','company')).toBe(true);
    expect(purchase.map(x=>x.kind)).toEqual(['inventory_rd_purchase_replay']);
    expect(purchase.map(x=>x.values)).toEqual([['key-1','inventory.count.update','count-1','user-1','company']]);
    expect(purchaseBound).toEqual([['key-1','inventory.count.update','count-1','user-1','company']]);
    const command=stub(COMMAND_REPLAY),{db:commandDb,bound:commandBound}=fakeDb();
    expect(await commandReplayExists(commandDb as never,'key-2','inventory.count.create','user-1','company')).toBe(true);
    expect(command.map(x=>x.kind)).toEqual(['inventory_rd_command_replay']);
    expect(command.map(x=>x.values)).toEqual([['key-2','inventory.count.create','user-1','company']]);
    expect(commandBound).toEqual([['key-2','inventory.count.create','user-1','company']]);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb();
    await expect(purchaseReplayExists(db as never,'key-1','op','count-1','user-1','company')).rejects.toMatchObject({status:503});
    await expect(commandReplayExists(db as never,'key-1','op','user-1','company')).rejects.toMatchObject({status:503});
  });

  it('deleted the TS replay literals from all six callers and pinned the Rust plans',()=>{
    for(const file of ['count-purchases.ts','transfer-purchases.ts']){
      const source=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}`,'utf8');
      expect(source).not.toContain('inventoryPurchaseReplaySql');
      expect(source).toContain('purchaseReplayExists');
    }
    for(const file of ['initial-physical-stock-count-source.ts','pos-initial-physical-stock-count-source.ts','manufacturing-initial-physical-stock-count-source.ts']){
      const source=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}`,'utf8');
      expect(source).not.toContain('inventoryCommandReplaySql');
      expect(source).toContain('commandReplayExists');
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain(`"${PURCHASE_REPLAY}"`);
    expect(rust).toContain(`"${COMMAND_REPLAY}"`);
  });
});

const LOT_VERSION='SELECT version FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?';
const TRANSFER_STATUS='SELECT status FROM inventory_transfers WHERE id=? AND company_id=?';

describe('native Inventory scoped-field point reads',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const fakeDb=(row:unknown)=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;}};},
      async batch(){return [{results:row?[row]:[],success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };
  const stub=(sql:string)=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('plans the transfer scoped-field read in Rust with the original two binds',async()=>{
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/native-scoped-field.ts`,'utf8')).not.toContain('lotBalanceVersion');
    const transfer=stub(TRANSFER_STATUS),{db:transferDb,bound:transferBound}=fakeDb({status:'posted'});
    expect(await transferStatus(transferDb as never,'count-1','company')).toEqual({status:'posted'});
    expect(transfer.map(x=>x.kind)).toEqual(['inventory_rd_transfer_status']);
    expect(transfer.map(x=>x.values)).toEqual([['count-1','company']]);
    expect(transferBound).toEqual([['count-1','company']]);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb(null);
    await expect(transferStatus(db as never,'count-1','company')).rejects.toMatchObject({status:503});
  });

  it('deleted the r33 helper and both call sites, and pinned the Rust plans',()=>{
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/read-tail-sql.ts`,'utf8')).not.toContain('scopedFieldSql');
    for(const file of ['inventory-transit.ts','transfer-purchases.ts']){
      const source=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}`,'utf8');
      expect(source).not.toContain('scopedFieldSql');
      if(file==='inventory-transit.ts') expect(source).not.toContain('lotBalanceVersion');
      else expect(source).toContain('transferStatus');
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain(`"${LOT_VERSION}"`);
    expect(rust).toContain(`"${TRANSFER_STATUS}"`);
  });
});

const ATTACHMENT_IMAGE='SELECT jsonb_build_object(\'count\',to_jsonb(count_file_source)-\'version\'-\'updated_at\')::text image FROM inventory_counts count_file_source WHERE id=? AND company_id=?';
const ATTACHMENT_QUALITY_IMAGE='SELECT to_jsonb(disposal)::text image FROM (quality_rows) disposal WHERE id=? AND company_id=? AND kind=\'customer-return\'';
const LOTS_IMAGE='SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id)::text image FROM inventory_lots lot WHERE lot.company_id=? AND lot.id IN (SELECT jsonb_array_elements_text(?::jsonb))';
const STOCK_HISTORY='SELECT false history';
const COUNT_RECORD='SELECT 1 FROM inventory_counts WHERE id=?';
const PACKAGE_GRANT_LOCK='LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE';

describe('native Inventory count-attachment reads, guards and locks',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const fakeDb=(rows:unknown[])=>{
    const prepared:{sql:string;values:unknown[]}[]=[];
    const db={
      prepare(sql:string){return {bind(...values:unknown[]){prepared.push({sql,values});return this;},async first(){return rows[0]??null;},async all(){return {results:rows,success:true,meta:{changes:0,duration:0}};},async run(){return {results:[],success:true,meta:{changes:1,duration:0}};},async raw(){return [];}};},
      async batch(){return [{results:rows,success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,prepared};
  };
  const stub=(sql:string,captured:{kind:string;values:unknown[];operation?:string}[]=[])=>{
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[];operation?:string};
      captured.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql,values:body.operation?['key-1',body.operation,...body.values]:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return captured;
  };

  it('plans each owner image/probe read in Rust and executes it on the caller unit',async()=>{
    const image=stub(ATTACHMENT_IMAGE),{db:imageDb,prepared:imagePrepared}=fakeDb([{image:'count-image'}]);
    expect(await countAttachmentImage(imageDb as never,'count-1','company')).toBe('count-image');
    expect(image.map(x=>x.kind)).toEqual(['inventory_rd_count_attachment_image']);
    expect(image.map(x=>x.values)).toEqual([['count-1','company']]);
    expect(imagePrepared).toEqual([{sql:ATTACHMENT_IMAGE,values:['count-1','company']}]);

    const quality=stub(ATTACHMENT_QUALITY_IMAGE),{db:qualityDb}=fakeDb([{image:'quality-image'}]);
    expect(await countAttachmentQualityImage(qualityDb as never,'count-1','company')).toBe('quality-image');
    expect(quality.map(x=>x.kind)).toEqual(['inventory_rd_count_attachment_quality_image']);

    const lots=stub(LOTS_IMAGE),{db:lotsDb,prepared:lotsPrepared}=fakeDb([{image:'lots-image'}]);
    expect(await attachmentLotImage(lotsDb as never,'company',['lot-1','lot-2'])).toBe('lots-image');
    expect(lots.map(x=>x.kind)).toEqual(['inventory_rd_attachment_lot_image']);
    expect(lots.map(x=>x.values)).toEqual([['company',JSON.stringify(['lot-1','lot-2'])]]);
    expect(lotsPrepared).toEqual([{sql:LOTS_IMAGE,values:['company',JSON.stringify(['lot-1','lot-2'])]}]);

    const history=stub(STOCK_HISTORY),{db:historyDb}=fakeDb([{history:true}]);
    expect(await stockHistoryExists(historyDb as never,'w1','p1','count-x')).toBe(true);
    expect(history.map(x=>x.kind)).toEqual(['inventory_rd_stock_history_exists']);
    expect(history.map(x=>x.values)).toEqual([['w1','p1','w1','p1','w1','p1','w1','p1','w1','p1','w1','p1','count-x','count-x']]);

    const record=stub(COUNT_RECORD),{db:recordDb}=fakeDb([{1:1}]);
    expect(await countRecordExists(recordDb as never,'count-1')).toBe(true);
    expect(record.map(x=>x.kind)).toEqual(['inventory_rd_count_record_exists']);
    expect(record.map(x=>x.values)).toEqual([['count-1']]);
  });

  it('plans the owner assertion and lock in Rust and runs them on the caller unit',async()=>{
    const guard=stub('INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (owner_image)=? THEN 1 ELSE 0 END)');
    const {db:guardDb,prepared:guardPrepared}=fakeDb([]);
    await nativeInventoryGuard('inventory_guard_count_file_owner','count-file-before:key-1','count-file-owner',['count-1','company','witness']).withContext({db:guardDb as never,companyId:'company'}).run();
    expect(guard.map(x=>x.kind)).toEqual(['inventory_guard_count_file_owner']);
    expect(guard.map(x=>x.operation)).toEqual(['count-file-owner']);
    expect(guard.map(x=>x.values)).toEqual([['count-1','company','witness']]);
    expect(guardPrepared).toEqual([{sql:'INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (owner_image)=? THEN 1 ELSE 0 END)',values:['key-1','count-file-owner','count-1','company','witness']}]);

    const lock=stub(PACKAGE_GRANT_LOCK);
    const {db:lockDb,prepared:lockPrepared}=fakeDb([]);
    expect((await nativeInventoryLock('inventory_lock_company_package_grants',[],lockDb as never)).length).toBe(1);
    expect(lock.map(x=>x.kind)).toEqual(['inventory_lock_company_package_grants']);
    expect(lockPrepared).toEqual([{sql:PACKAGE_GRANT_LOCK,values:[]}]);
  });

  it('fails closed when the native guard or lock plan is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb([]);
    await expect(nativeInventoryLock('inventory_lock_company_package_grants',[],db as never)).rejects.toMatchObject({status:503});
    await expect(nativeInventoryGuard('inventory_guard_count_file_owner','count-file-before:key-1','count-file-owner',['count-1','company','witness']).run()).rejects.toMatchObject({status:503});
  });

  it('deleted the retired SQL and pinned the Rust plans and guard/lock kinds',()=>{
    const source=readFileSync(`${root}/modules/inventory/server/src/adapters/count-attachment-purchases.ts`,'utf8');
    expect(source).not.toContain('const image="SELECT jsonb_build_object');
    expect(source).not.toContain('disposalImage');
    expect(source).not.toContain('LOCK TABLE company_package_grants');
    expect(source).toContain("nativeInventoryLock('inventory_lock_company_package_grants'");
    expect(source).toContain("nativeInventoryGuard('inventory_guard_count_file_owner'");
    expect(source).toContain("nativeInventoryGuard('inventory_guard_count_file_quality_source'");
    const attachment=readFileSync(`${root}/modules/inventory/server/src/adapters/attachment-read-sources.ts`,'utf8');
    expect(attachment).toContain('attachmentLotImage(database,companyId,native.lot_ids)');
    expect(attachment).toContain('attachmentQualityImage(database,id,companyId)');
    const formals=readFileSync(`${root}/modules/inventory/server/src/adapters/initial-physical-stock-count.ts`,'utf8');
    expect(formals).not.toContain('stockHistoryExistsSql');
    expect(formals).toContain('stockHistoryExists(database,warehouseId,productId,except)');
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/read-tail-sql.ts`,'utf8')).not.toContain('stockHistoryExistsSql');
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of [
      'inventory_rd_count_attachment_image','inventory_rd_count_attachment_quality_image',
      'inventory_rd_attachment_quality_image','inventory_rd_attachment_lot_image',
      'inventory_rd_stock_history_exists','inventory_rd_count_record_exists',
      'inventory_guard_count_file_quality_source','inventory_guard_count_file_owner',
      'inventory_lock_company_package_grants',
    ]) expect(rust).toContain(`"${kind}"`);
    expect(rust).toContain('LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE');
    expect(rust).toContain("SELECT to_jsonb(disposal)::text image FROM (");
    expect(rust).toContain('SELECT 1 FROM inventory_counts WHERE id=?');
  });
});

describe('count notification scope per-kind alternatives',()=>{
 it('splits the count predicate into bounded, bind-exact alternatives',async()=>{
  const { countSourceReadScope } = await import('../../../modules/inventory/server/src/adapters/count-record-purchases');
  vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');
  vi.stubEnv('ERPX_ENVIRONMENT','local');
  const actor = { userId:'u1', assignmentId:'a1', role:'warehouse_manager', companyId:'company-1', branchId:null, departmentId:null, holdingId:'h001', holdingSlug:'test', permissions:['inventory.read'] } as never;
  qualityKinds.length = 0;
  const scope = await countSourceReadScope(null as never, actor, 'staff');
  expect(qualityKinds).toEqual(['quality_rd_purchase_source_rows','quality_rd_purchase_source_rows','quality_rd_purchase_source_rows']);
  const alternatives = (scope as { alternatives?: Array<{where:string,args:unknown[]}> }).alternatives;
  expect(Array.isArray(alternatives)).toBe(true);
  const alts = alternatives!;
  expect(alts.length).toBeGreaterThanOrEqual(6);
  for (const alt of alts) {
    expect(alt.where.length).toBeLessThan(32_000);
    expect(alt.where.match(/\?/g)?.length ?? 0).toBe(alt.args.length);
  }
  expect(alts[0].args).toEqual([]);
  expect(alts[0].where).toContain("record_type IN ('stock_count','inventory_stock_count')");
  expect(alts.slice(1).every(alt=>alt.args.length===5)).toBe(true);
  const joined = alts.map(alt=>alt.where).join(' ');
  for (const marker of ['service','pos','manufacturing']) expect(joined.toLowerCase()).toContain(marker);
 });
});

describe('stock effect descriptors execute on the caller unit',()=>{
 it('brands statements and plans onto withContext db instead of HTTP-executing',async()=>{
  const { commerceInventoryTransitSourcesStockEffects } = await import('../../../modules/inventory/server/src/adapters/commerce-stock-owner-effects');
  const { nativeInventoryReadAll } = await import('../../../modules/inventory/server/src/adapters/native-inventory-read');
  const descriptor = commerceInventoryTransitSourcesStockEffects(null as never).prepareReceiveStock(3000, 1000, 'wh-target', 'prod-1') as unknown as Record<string, unknown>;
  expect(descriptor.__nativeWrite).toBe(true);
  expect(descriptor.kind).toBe('inventory_stmt_9');
  const txDb = { marker: 'tx' };
  const contextual = (descriptor.withContext as (ctx: unknown) => any)({ db: txDb, companyId: 'company-1' });
  const result = await contextual.run();
  expect(result).toEqual({ results: [], success: true, meta: { changes: 1, duration: 0 } });
  expect(nativeInventoryReadAll).toHaveBeenCalledWith('inventory_stmt_9', [3000, 1000, 'wh-target', 'prod-1'], txDb);
 });
});
