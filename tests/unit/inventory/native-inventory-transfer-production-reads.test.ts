import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
vi.mock('server-only',()=>({}));
import {productionCommandSources} from '../../../modules/inventory/server/src/adapters/production-command-sources';

const root=resolve(new URL('.',import.meta.url).pathname,'../../..');

describe('native Inventory transfer and production reads',()=>{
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
  const rows=[{id:'row-1'}];
  const fakeDb=()=>{
    const db={
      prepare(_sql:string){return {bind(..._values:unknown[]){return this;},async all(){return {results:rows,success:true,meta:{changes:0,duration:0}};},async first(){return rows[0]??null;},async run(){return {results:[],success:true,meta:{changes:1,duration:0}};}};},
      async batch(statements:readonly unknown[]){return statements.map(()=>({results:rows,success:true,meta:{changes:1,duration:0}}));},
      async exec(){return {count:0,duration:0};},
    };
    return db;
  };
  const stub=(sql:string)=>{
    const bodies:{kind:string;values:unknown[];operation?:string}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[];operation?:string};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('plans the production material-lot read with caller-unit binds',async()=>{
    const bodies=stub('SELECT 1'),db=fakeDb();
    await productionCommandSources(db as never).availableMaterialLots('spec-1','company','w1');
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_production_available_material_lots']);
    expect(bodies.map(x=>x.values)).toEqual([['spec-1','company','w1']]);
  });

  it('plans both production date guards through the fixed owner guard kind',async()=>{
    const bodies=stub('INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (condition) THEN 1 ELSE 0 END)'),db=fakeDb();
    const guards=productionCommandSources(db as never);
    await guards.guardIssueDate('command-key-1','issue-date-0','w1','p1','2026-12-05').withContext({db:db as never}).run();
    await guards.guardOutputDate('command-key-1','output-movement-date','w1','p2','2026-12-06').withContext({db:db as never}).run();
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_guard_no_later_ledger_movement','inventory_guard_no_later_ledger_movement']);
    expect(bodies.map(x=>x.values)).toEqual([
      ['w1','p1','2026-12-05'],
      ['w1','p2','2026-12-06'],
    ]);
  });

  it('deleted the retired SQL and referenced the owner plans',()=>{
    const production=readFileSync(`${root}/modules/inventory/server/src/adapters/production-command-sources.ts`,'utf8');
    expect(production).not.toContain('db.prepare');
    expect(production).not.toContain('noLaterLedgerMovementSql');
    expect(production).not.toContain('activeQualityHoldExistsSql');
    expect(production).toContain('inventory_rd_production_available_material_lots');
    expect(production).toContain('inventory_guard_no_later_ledger_movement');

    const transfers=readFileSync(`${root}/modules/inventory/server/src/adapters/inventory-transfers.ts`,'utf8');
    expect(transfers).not.toContain('lotBalanceRowsHeadSql');
    expect(transfers).not.toContain('countLineStockHeadSql');
    expect(transfers).not.toContain('lotAllocationRowsHeadSql');
    expect(transfers).not.toContain('decisionActorRowsSql');
    expect(transfers).not.toContain('inventorycommerceProjection');
    for(const kind of [
      'inventory_rd_transfer_option_lots','inventory_rd_transfer_detail_lines',
      'inventory_rd_transfer_detail_allocations','inventory_rd_transfer_detail_decisions',
    ]) expect(transfers).toContain(kind);

    const attachments=readFileSync(`${root}/modules/inventory/server/src/adapters/transfer-attachment-purchases.ts`,'utf8');
    expect(attachments).not.toContain("to_jsonb(transfer_file_source)");
    expect(attachments).toContain('inventory_lock_assignment_row');
    for(const kind of [
      'inventory_rd_transfer_attachment_image','inventory_rd_transit_attachment_image',
      'inventory_guard_transfer_file_owner','inventory_guard_transit_file_owner',
      'inventory_guard_transfer_authority','inventory_guard_transit_authority',
    ]) expect(attachments).toContain(kind);

    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of [
      'inventory_rd_transfer_option_lots','inventory_rd_transfer_detail_lines','inventory_rd_transfer_detail_allocations',
      'inventory_rd_transfer_detail_decisions','inventory_rd_production_available_material_lots',
      'inventory_rd_transfer_attachment_image','inventory_rd_transit_attachment_image',
      'inventory_guard_transfer_file_owner','inventory_guard_transit_file_owner',
    ]) expect(rust).toContain(kind);
  });
});
