import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
vi.mock('server-only',()=>({}));
vi.mock('@erpx/quality-server/public/purchase-sources',()=>({qualityPurchaseSourceReadLocks:()=>[]}));
vi.mock('@erpx/quality-server/public/native-quality-read',()=>({nativeQualityReadSql:async()=>({sql:'SELECT NULL::text id WHERE FALSE',values:[]}),nativeQualityLock:async()=>[]}));
import { schemaReady,inventoryRecordExists } from '../../../modules/inventory/server/src/adapters/native-scoped-field';
import { inventoryAttachmentReadSourceLocks } from '../../../modules/inventory/server/src/adapters/attachment-read-sources';
import { posInitialPhysicalStockSourceLeases } from '../../../modules/inventory/server/src/adapters/pos-initial-physical-stock-count-source';
import { manufacturingInitialPhysicalStockSourceLeases } from '../../../modules/inventory/server/src/adapters/manufacturing-initial-physical-stock-count-source';
import { serviceInitialPhysicalStockSourceLeases } from '../../../modules/inventory/server/src/adapters/service-initial-physical-stock-count-source';
import {commerceEntrypointInventoryFacts} from '../../../modules/inventory/server/src/adapters/commerce-entrypoint-facts';
import {attachmentServiceInventoryFacts} from '../../../modules/inventory/server/src/adapters/attachments-service-facts';
import {qualityDisposalCountSource} from '../../../modules/inventory/server/src/adapters/quality-count-purchases';
import {salesQualityCountProductEntry} from '../../../modules/inventory/server/src/adapters/quality-product-entry';
import {
  INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES,INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES,
  INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES,INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES,
  INVENTORY_LOCK_LANDED_COST_SOURCES,INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES,
  INVENTORY_LOCK_POSTING_STOCK_SOURCES,nativeInventoryLockContract,
} from '../../../modules/inventory/server/src/adapters/native-inventory-lock';
const root=resolve(new URL('.',import.meta.url).pathname,'../../..');
const actor={companyId:'company',branchId:'branch',assignmentId:'assignment',userId:'user',role:'role',departmentId:null} as never;

describe('native Inventory fixed residual reads',()=>{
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
  const stub=(urls:string[]=[])=>{
    const bodies:{kind:string;values:unknown[];operation?:string}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[];operation?:string};
      bodies.push(body);urls.push(String(url));
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('plans readiness, record existence and attachment images with the owner kinds',async()=>{
    const urls:string[]=[],bodies=stub(urls),{db,bound}=fakeDb([]);
    expect(await schemaReady(db as never,'initial')).toBe(false);
    expect(await schemaReady(db as never,'manufacturing')).toBe(false);
    expect(await schemaReady(db as never,'pos')).toBe(false);
    expect(await inventoryRecordExists(db as never,'transfer','t1')).toBe(false);
    expect(await inventoryRecordExists(db as never,'transit','t1')).toBe(false);
    expect(await inventoryRecordExists(db as never,'landed-cost','t1')).toBe(false);
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/attachment-read-sources.ts`,'utf8')).not.toContain('export async function inventoryAttachmentImage');
    expect(bodies.map(x=>x.kind)).toEqual([
      'inventory_rd_schema_ready_initial','inventory_rd_schema_ready_manufacturing','inventory_rd_schema_ready_pos',
      'inventory_rd_record_exists_transfer','inventory_rd_record_exists_transit','inventory_rd_record_exists_landed_cost',
    ]);
    expect(bodies.map(x=>x.values)).toEqual([
      [],[],[],['t1'],['t1'],['t1'],
    ]);
    expect(bound.reduce((total,values)=>total+values.length,0)).toBe(3);
    expect(bodies.every(x=>!String(x).match(/SELECT|FROM inventory_/i))).toBe(true);
  });

  it('retired the manufacturing source image export to the native registry',()=>{
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/manufacturing-initial-physical-stock-count-source.ts`,'utf8')).not.toContain('export async function manufacturingInitialPhysicalStockCountImage');
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain('RD_MANUFACTURING_COUNT_SOURCE_IMAGE');
    expect(rust).toContain('inventory_rd_manufacturing_count_source_image');
    expect(rust).toContain('(RD_MANUFACTURING_COUNT_SOURCE_IMAGE, 4,');
  });

  it('retired the POS source image export to the native registry',()=>{
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/pos-initial-physical-stock-count-source.ts`,'utf8')).not.toContain('export async function posInitialPhysicalStockCountImage');
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain('INVENTORY_RD_POS_COUNT_SOURCE_IMAGE');
    expect(rust).toContain('inventory_rd_pos_count_source_image');
    expect(rust).toContain('(INVENTORY_RD_POS_COUNT_SOURCE_IMAGE, 4,');
  });

  it('retired the composed initial-entry clock SQL in all four count families',()=>{
    const sites:[string,string,string][]=[
      ['initial-physical-stock-count.ts','inventory_rd_initial_entry_initial_history','inventory_rd_initial_entry_initial_new'],
      ['manufacturing-initial-physical-stock-count.ts','inventory_rd_initial_entry_manufacturing_history','inventory_rd_initial_entry_manufacturing_new'],
      ['pos-initial-physical-stock-count.ts','inventory_rd_initial_entry_pos_history','inventory_rd_initial_entry_pos_new'],
      ['service-initial-physical-stock-count.ts','inventory_rd_initial_entry_service_history','inventory_rd_initial_entry_service_new'],
    ];
    for(const [file,history,created] of sites){
      const text=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}`,'utf8');
      expect(text,file).not.toContain('initialEntryClockAssignmentsSql');
      expect(text,history).toContain(history);
      expect(text,created).toContain(created);
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of sites.flatMap(([,history,created])=>[history,created])) expect(rust,kind).toContain(kind.toLowerCase());
  });

  it('retired the transfer purchase source export to the native registry',()=>{
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/transfer-purchases.ts`,'utf8')).not.toContain('export async function transferPurchaseSource');
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    expect(rust).toContain('inventory_rd_transfer_purchase_source');
    expect(rust).toContain('inventory_rd_transit_purchase_source');
  });

  it('plans the commerce lot records read with the three owner binds',async()=>{
    const bodies=stub([]),{db}=fakeDb([{id:'lot-1'}]);
    const result=await commerceEntrypointInventoryFacts(db as never).lotRecords('company','branch');
    expect(result.results).toEqual([{id:'lot-1'}]);
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_commerce_lot_records']);
    expect(bodies.map(x=>x.values)).toEqual([['company','branch','branch']]);
  });

  it('plans the quality disposal count source with the four original binds',async()=>{
    const row={id:'count-1',quality_hold_id:'hold-1',stock_capability:'inventory.stock-core',finance_capability:'finance.sales-posting',source_witness:'{"id":"count-1"}',source_command_id:'command-1'};
    const bodies=stub([]),{db}=fakeDb([row]);
    const source=await qualityDisposalCountSource(db as never,{companyId:'company',branchId:'branch'},'count-1');
    expect(source?.capabilities).toEqual(['sales.orders','inventory.stock-core']);
    expect(source?.witness).toBe(JSON.stringify(row));
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_quality_count_source']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','company','branch','branch']]);
  });

  it('plans the sales quality product entry with the nine original binds',async()=>{
    const bodies=stub([]),{db}=fakeDb([{exists:true}]);
    const scope={companyId:'company',branchId:'branch',departmentId:null,assignmentId:'assignment',userId:'user',role:'role',assignmentVersion:3};
    expect(await salesQualityCountProductEntry(db as never,scope as never,'count-1')).toEqual({capability:'sales.orders',purchasePurpose:'history'});
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_quality_product_entry']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','company','branch','branch','assignment','user','role','assignment',3]]);
  });

  it('executes the attachment owner guard through the native guard plan',async()=>{
    const urls:string[]=[],bodies=stub(urls),{db}=fakeDb([]);
    const guard=attachmentServiceInventoryFacts(db as never).versionGuard('command-key-1','stock_count','count-1',actor,7,2);
    expect(guard).not.toBeNull();
    await guard!.withContext({db:db as never,companyId:'company'}).run();
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_guard_attachment_owner_counts']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','company',7]]);
    expect(bodies.map(x=>x.operation)).toEqual(['attachment-owner-2']);
    expect(urls[0]).toContain('/guard-plan');
  });

  it('deleted the fixed TS SQL and referenced the owner plans',()=>{
    const tails=readFileSync(`${root}/modules/inventory/server/src/adapters/read-tail-sql.ts`,'utf8');
    for(const retired of ['schemaReadySql','recordIdExistsSql','attachmentOwnerVersionGuardSql','jsonbImageSql','childLineOwnerExistsSql','attachmentLotIdsSql'])
      expect(tails,retired).not.toContain(retired);
    const attachment=readFileSync(`${root}/modules/inventory/server/src/adapters/attachment-read-sources.ts`,'utf8');
    expect(attachment).not.toContain('SELECT jsonb_build_object');
    const quality=readFileSync(`${root}/modules/inventory/server/src/adapters/quality-count-purchases.ts`,'utf8');
    expect(quality).toContain("'inventory_rd_quality_count_source'");
    expect(quality).toContain('nativeQualityReadSql("quality_rd_purchase_source_rows",[])');
    expect(quality).toContain('JOIN (${source.sql}) source');
    expect(quality).not.toContain('qualityPurchaseSourceRows');
    expect(quality).not.toContain('qualityDisposalCountRows}) source WHERE id=?');
    const entry=readFileSync(`${root}/modules/inventory/server/src/adapters/quality-product-entry.ts`,'utf8');
    expect(entry).toContain("'inventory_rd_quality_product_entry'");
    expect(entry).not.toContain('purchasedCapabilityPredicate');
    expect(attachment).not.toContain('database.prepare(statement(target))');
    expect(attachment).not.toContain('manufacturingInitialPhysicalStockSourceImages');
    expect(attachment).toContain('inventory_rd_attachment_manufacturing_count_image');
    const manufacturing=readFileSync(`${root}/modules/inventory/server/src/adapters/manufacturing-initial-physical-stock-count-source.ts`,'utf8');
    expect(manufacturing).not.toContain('initialPhysicalCountImageSql');
    expect(manufacturing).toContain('inventory_rd_manufacturing_count_source_image');
    const serviceSql=readFileSync(`${root}/modules/inventory/server/src/adapters/service-initial-physical-stock-count-source-sql.ts`,'utf8');
    expect(serviceSql).not.toContain('serviceInitialPhysicalStockSourceImages');
    // Fam25: both count-source adapters await the Rust-owned commerce posting
    // fragments; the synchronous template embeds are retired.
    const manufacturingSql=readFileSync(`${root}/modules/inventory/server/src/adapters/manufacturing-initial-physical-stock-count-source-sql.ts`,'utf8');
    expect(manufacturingSql).toContain('export function manufacturingInitialPhysicalStockCountSourceRows():Promise<string>');
    expect(manufacturingSql).toContain('await manufacturingPostingSetupReceiptRows()');
    expect(manufacturingSql).not.toContain('${manufacturingPostingSetupReceiptRows}');
    expect(serviceSql).toContain('export function serviceInitialPhysicalStockCountSourceRows():Promise<string>');
    expect(serviceSql).toContain('await servicePartsPostingSourceRows()');
    expect(serviceSql).not.toContain('${servicePartsPostingSourceRows}');
    expect(tails).not.toContain('sourceImagesHeadSql');
    const transfer=readFileSync(`${root}/modules/inventory/server/src/adapters/transfer-purchases.ts`,'utf8');
    expect(transfer).not.toContain('FROM inventory_transfers\n  WHERE id=?');
    expect(transfer).toContain('inventory_rd_transfer_purchase_source');
    const commerce=readFileSync(`${root}/modules/inventory/server/src/adapters/commerce-entrypoint-facts.ts`,'utf8');
    expect(commerce).not.toContain('SELECT DISTINCT l.id');
    expect(commerce).toContain("'inventory_rd_commerce_lot_records'");
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of [
      'inventory_rd_attachment_image_stock_count','inventory_rd_attachment_image_landed_cost','inventory_rd_attachment_image_lot',
      'inventory_rd_attachment_image_transit','inventory_rd_attachment_image_transfer','inventory_rd_attachment_manufacturing_count_image',
      'inventory_rd_manufacturing_count_source_image','inventory_rd_service_count_source_image','inventory_rd_schema_ready_initial',
      'inventory_rd_schema_ready_manufacturing','inventory_rd_schema_ready_pos','inventory_rd_transfer_purchase_source',
      'inventory_rd_transit_purchase_source','inventory_rd_record_exists_transfer','inventory_rd_record_exists_transit',
      'inventory_rd_record_exists_landed_cost','inventory_rd_commerce_lot_records','inventory_guard_attachment_owner_counts',
      'inventory_guard_attachment_owner_transfers','inventory_guard_attachment_owner_transit',
      'inventory_guard_attachment_owner_lots','inventory_guard_attachment_owner_landed_costs',
      'inventory_rd_quality_count_source','inventory_rd_quality_product_entry',
    ]) expect(rust).toContain(kind);
  });
});

describe('native Inventory caller-unit source locks',()=>{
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
    const db={
      prepare(_sql:string){return {bind(..._values:unknown[]){return this;},async run(){return {results:[],success:true,meta:{changes:0,duration:0}};},async all(){return {results:[],success:true,meta:{changes:0,duration:0}};},async first(){return null;}};},
      async batch(){return [];},
      async exec(){return {count:0,duration:0};},
    };
    return db;
  };
  const stub=()=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'LOCK TABLE inventory_lots IN SHARE MODE',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('plans the four initial-count source leases with the exact owner kinds',async()=>{
    const bodies=stub(),db=fakeDb();
    await posInitialPhysicalStockSourceLeases(db as never);
    await manufacturingInitialPhysicalStockSourceLeases(db as never);
    await serviceInitialPhysicalStockSourceLeases(db as never);
    expect(bodies.map(body=>body.kind)).toEqual([
      'inventory_lock_count_source_receipts','inventory_lock_count_source_inventory_ledger',
      'inventory_lock_count_source_receipts','inventory_lock_count_source_inventory',
      'inventory_lock_count_source_receipts','inventory_lock_count_source_inventory_ledger',
    ]);
    expect(bodies.every(body=>body.values.length===0)).toBe(true);
    expect(readFileSync(`${root}/modules/inventory/server/src/adapters/initial-physical-stock-count-source.ts`,'utf8')).not.toContain('export async function initialPhysicalStockSourceLeases');
  });

  it('plans the attachment source leases as fixed native locks',async()=>{
    const bodies=stub(),db=fakeDb();
    await inventoryAttachmentReadSourceLocks(db as never);
    expect(bodies.map(body=>body.kind)).toEqual([
      'inventory_lock_count_source_receipts','inventory_lock_attachment_read_sources',
    ]);
  });

  it('moved the seven fixed table locks into the owner JSON contract and Rust registry',()=>{
    const plans=JSON.parse(readFileSync(`${root}/modules/inventory/server/src/adapters/inventory-lock-plans.json`,'utf8')) as Record<string,string>;
    expect(plans).toEqual({
      [INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES]:'LOCK TABLE inventory_order_reservations,inventory_fulfillment_lot_allocations,inventory_lots,inventory_lot_balances IN SHARE ROW EXCLUSIVE MODE',
      [INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES]:'LOCK TABLE inventory_order_reservations,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_fulfillment_lot_allocations IN SHARE ROW EXCLUSIVE MODE',
      [INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES]:'LOCK TABLE inventory_counts,inventory_adjustment_moves,inventory_transfers,inventory_transfer_moves,inventory_transit,inventory_transit_lines,inventory_transit_events IN SHARE MODE',
      [INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES]:'LOCK TABLE inventory_transfers,inventory_transit,inventory_transit_lines,inventory_transit_events IN SHARE MODE',
      [INVENTORY_LOCK_LANDED_COST_SOURCES]:'LOCK TABLE inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events IN SHARE MODE',
      [INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES]:'LOCK TABLE operational_inventory_consumptions,operational_inventory_consumption_lots,inventory_lots,inventory_lot_moves,commerce_products,commerce_warehouses IN SHARE MODE',
      [INVENTORY_LOCK_POSTING_STOCK_SOURCES]:'LOCK TABLE inventory_counts,inventory_ledger,inventory_lot_balances IN SHARE MODE',
    });
    const consumers:[string,string][]=[
      ['commerce-attachment-sources.ts',INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES],
      ['commerce-owner-sources.ts',INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES],
      ['commerce-owner-sources.ts',INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES],
      ['finance-record-sources.ts',INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES],
      ['landed-cost-purchases.ts',INVENTORY_LOCK_LANDED_COST_SOURCES],
      ['maintenance-settlement-sources.ts',INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES],
      ['manufacturing-posting-setup-sources.ts',INVENTORY_LOCK_POSTING_STOCK_SOURCES],
      ['pos-startup-sources.ts',INVENTORY_LOCK_POSTING_STOCK_SOURCES],
    ];
    for(const [file,kind] of consumers){
      const text=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}`,'utf8');
      expect(text,file).not.toContain('LOCK TABLE');
      expect(text,kind).toContain(kind.toUpperCase());
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of Object.keys(plans)) expect(rust,kind).toContain(kind);
    const prepared:string[]=[];
    const db={prepare(sql:string){prepared.push(sql);return {bind(){return this;}};}};
    for(const kind of Object.keys(plans)) expect(nativeInventoryLockContract(kind,db as never)).toHaveLength(1);
    expect(prepared).toEqual(Object.values(plans));
  });

  it('deleted the moved table-lock SQL and registered the owner lock kinds',()=>{
    for(const file of ['attachment-read-sources','initial-physical-stock-count-source','pos-initial-physical-stock-count-source',
      'manufacturing-initial-physical-stock-count-source','service-initial-physical-stock-count-source',
      'manufacturing-package-obligations','pos-package-obligations','sales-package-obligations',
      'supply-package-obligations','pms-package-obligations','hospitality-addon-package-obligations']){
      const text=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}.ts`,'utf8');
      expect(text,file).not.toContain('LOCK TABLE');
      expect(text,file).toContain('nativeInventoryLock');
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of [
      'inventory_lock_count_source_receipts','inventory_lock_count_source_inventory',
      'inventory_lock_count_source_inventory_ledger','inventory_lock_attachment_read_sources',
      'inventory_lock_manufacturing_package_obligations','inventory_lock_pos_package_obligations',
      'inventory_lock_sales_package_obligations','inventory_lock_supply_package_obligations',
      'inventory_lock_pms_package_obligations','inventory_lock_hospitality_stock',
    ]) expect(rust).toContain(kind);
  });
});
