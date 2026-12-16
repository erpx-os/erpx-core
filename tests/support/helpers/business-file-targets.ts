import {seedCommerceFulfillment} from "./commerce-fulfillment-seed";
import type {expenseFixture} from "./expense-fixture";
import {isTransactionalSqlDatabase,type SqlDatabase} from "@erpx/platform-runtime-server/adapters/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {prepareAttachmentBinding} from "@erpx/files-server/public/attachments/service";
import {nativeWorkflowCommit,replayCommand} from "@erpx/workflow-server/public/commands";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import type {AttachmentPolicy,AttachmentComponentKind} from "@erpx/files-server/public/attachments/types";
import {expect} from 'vitest';
import {actRfq} from "@erpx/procurement-server/public/procurement-rfqs";
import {requestCommerceReturn,decideCommerceReturn} from '@erpx/commerce-server/public/commerce';
import {transitionCount} from "@erpx/inventory-server/public/inventory-counts";
import {transitionTransfer} from "@erpx/inventory-server/public/inventory-transfers";
import {dispatchTransit,receiveTransit,requestTransitLoss} from "../inventory/legacy-transit-writer";
import {seedNativeQualityEvidence} from "../../../fixtures/quality/evidence";
import {changeManufacturingOrder} from "@erpx/manufacturing-server/public/production";
import {createInvoice,invoiceSchema,postInvoice} from '@erpx/finance-server/public/finance';
import {assignFlowPrimary,resolveFlow} from '@erpx/workflow-server/public/flow-routing';
export const businessFileOwners=[
 'procurement_rfq','purchase_order','purchase_receipt','supplier_bill','supplier_bill_match','landed_cost','stock_count','inventory_stock_count','stock_transfer','inventory_transfer','inventory_transit','product','inventory_lot','quality_hold','inventory_quality_hold','inventory_quality_spec','commerce_order','commerce_order_delivery','commerce_fulfillment','commerce_return','crm_account','crm_opportunity','marketing_campaign','marketing_asset','asset','maintenance_work','field_service_visit','production_run','planning_scenario','manufacturing_spec','project','ecommerce_listing',
] as const;
const modules=['sales','procurement','inventory','quality','assets','maintenance','field_service','manufacturing','planning','projects','crm','marketing','ecommerce'];
async function commitNative<Result>(run:()=>Promise<Result>){try{return await run();}catch(error){const code=(error as {code?:unknown})?.code;if(code==='23514'||/constraint|UNIQUE/i.test(String(error))){const conflict=new ApiError(409,'CONFLICT','The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');conflict.cause=error;throw conflict;}if(error instanceof BusinessRuleError){const native=new ApiError(error.status,error.code,error.message);native.cause=error.cause;throw native;}throw error;}}
type Fixture=Awaited<ReturnType<typeof expenseFixture>>;
type SupplierPromiseSeedReceipt={id:string;promiseId:string;version:number};
/**
 * Test-only seed oracle for the supplier-promise Files action binding. The
 * production write is the native Rust POST command (see
 * tests/integration/procurement/supplier-promises.test.ts); there is no live
 * native server in this DB-direct lane, so this writes the same durable
 * promise rows, order CAS bump, attachment binding and command receipt inside
 * one locked owner transaction (the pattern of fixtures/quality/evidence.ts).
 */
async function seedSupplierPromise(db:SqlDatabase,actor:WorkContext,input:{orderId:string;orderLineId:string;supplierId:string;expectedVersion:number;setId:string;commandId:string}):Promise<SupplierPromiseSeedReceipt>{
 if(!isTransactionalSqlDatabase(db))throw new Error('SUPPLIER_PROMISE_SEED_REQUIRES_TRANSACTION');
 const promiseId=`supplier-promise-${input.commandId}`;
 const command={expectedVersion:input.expectedVersion,kind:'confirmed',confirmationDate:'2026-09-12',supplierReference:'FIXTURE-SUPPLIER-PROMISE',evidence:'Actual scanned supplier confirmation',attachmentSetIds:[input.setId],lines:[{orderLineId:input.orderLineId,quantity:'1',promisedDate:'2026-09-20'}]};
 return db.transaction(async tx=>{
  const prior=await replayCommand<SupplierPromiseSeedReceipt>(tx,actor,input.commandId,'procurement.promise.record',input.orderId,command);
  if(prior)return prior;
  const binding=await prepareAttachmentBinding(tx,actor,{attachmentSetIds:[input.setId],bindingContract:{targetType:'purchase_order',bindingType:'supplier_promise',contexts:[{purposeKey:'supplier_promise',componentKind:'action',componentRef:'supplier-promise'}]},targetId:input.orderId,expectedTargetVersion:input.expectedVersion,commandId:input.commandId,bindingId:promiseId});
  const order=await tx.prepare('SELECT currency,due_date,version FROM commerce_orders WHERE id=? AND company_id=? FOR UPDATE').bind(input.orderId,actor.companyId).first<{currency:string;due_date:string;version:number}>();
  if(!order||Number(order.version)!==input.expectedVersion)throw new Error('SUPPLIER_PROMISE_SEED_ORDER_CHANGED');
  const line=await tx.prepare('SELECT fulfilled_milli FROM commerce_order_lines WHERE id=? AND order_id=?').bind(input.orderLineId,input.orderId).first<{fulfilled_milli:number}>();
  if(!line)throw new Error('SUPPLIER_PROMISE_SEED_LINE_NOT_FOUND');
  const result:SupplierPromiseSeedReceipt={id:input.orderId,promiseId,version:input.expectedVersion+1};
  return commitNative(()=>nativeWorkflowCommit(tx,actor,input.commandId,'procurement.promise.record',command,input.orderId,input.expectedVersion+1,result,[
   ...(binding?.guards??[]),
   tx.prepare("INSERT INTO procurement_delivery_promises(id,order_id,company_id,order_version,supplier_id,currency,required_date,kind,confirmation_date,supplier_reference,evidence,recorded_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(promiseId,input.orderId,actor.companyId,input.expectedVersion,input.supplierId,order.currency,order.due_date,'confirmed','2026-09-12','FIXTURE-SUPPLIER-PROMISE','Actual scanned supplier confirmation',actor.userId,Date.now()),
   tx.prepare("INSERT INTO procurement_delivery_promise_lines(id,promise_id,order_line_id,ordinal,quantity_milli,fulfilled_snapshot_milli,promised_date) VALUES(?,?,?,?,?,?,?)").bind(`${promiseId}-0`,promiseId,input.orderLineId,0,1000,Number(line.fulfilled_milli),'2026-09-20'),
   tx.prepare('UPDATE commerce_orders SET version=version+1,updated_at=? WHERE id=? AND version=?').bind(Date.now(),input.orderId,input.expectedVersion),
   ...(binding?.steps??[]),
  ]));
 });
}
/** Fictional native owner rows; every file operation uses the real File Sources service. */
export async function businessFileTarget(db:SqlDatabase,f:Fixture,policy:AttachmentPolicy,componentKind:AttachmentComponentKind='record'){
 let actor={...f.owner,modules};const now=Date.now(),id=()=>`business-file-${crypto.randomUUID()}`;
 await db.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(modules),actor.assignmentId).run();
 async function insert(table:string,row:Record<string,unknown>){
  if(!/^[a-z_]+$/.test(table)||Object.keys(row).some(column=>!/^[a-z_]+$/.test(column)))throw new Error('STATIC_FILE_OWNER_FIXTURE_REQUIRED');
  const fields=Object.keys(row);await db.prepare(`INSERT INTO ${table}(${fields.join(',')}) VALUES(${fields.map(()=>'?').join(',')})`).bind(...fields.map(field=>row[field])).run();return String(row.id);
 }
 const common={company_id:f.company,created_by:actor.userId,created_at:now,updated_at:now},placement={branch_id:f.branch,department_id:f.department};
 const warehouse=await insert('commerce_warehouses',{id:id(),company_id:f.company,branch_id:f.branch,code:id(),name:'Fixture source warehouse'}),targetWarehouse=await insert('commerce_warehouses',{id:id(),company_id:f.company,branch_id:f.branch,code:id(),name:'Fixture receiving warehouse'}),product=await insert('commerce_products',{id:id(),company_id:f.company,sku:id(),name:'Fixture real catalogue product',price_minor:100});
 await db.prepare('INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor) VALUES(?,?,10000,1000)').bind(warehouse,product).run();
 const party=await insert('finance_parties',{id:id(),company_id:f.company,kind:'customer',code:id(),name:'Fictional customer','currency':'THB',created_at:now,updated_at:now}),supplier=await insert('finance_parties',{id:id(),company_id:f.company,kind:'supplier',code:id(),name:'Fictional supplier',currency:'THB',created_at:now,updated_at:now});
 let bindingType='record_document',componentRef:string|null=null,version=1,bindAction:undefined|((setId:string,command:string)=>Promise<unknown>),assertNative:undefined|(()=>Promise<void>),orderLine:string|undefined;
 let order:string|undefined,fulfillment:string|undefined,invoice:string|undefined,asset:string|undefined,spec:string|undefined,plan:string|undefined;
 async function sourceOrder(purchase=false){if(!order){order=await insert('commerce_orders',{id:id(),...common,...placement,kind:purchase?'purchase':'sales',number:id(),party_id:purchase?supplier:party,warehouse_id:warehouse,currency:'THB',order_date:'2026-09-12',due_date:'2026-09-20',state:'confirmed',subtotal_minor:100,tax_minor:0});orderLine=await insert('commerce_order_lines',{id:id(),order_id:order,product_id:product,description:'Fictional current source product',quantity_milli:1000,price_minor:100,tax_bps:0,subtotal_minor:100,tax_minor:0,ordinal:0});}return order;}
 async function receipt(){if(!fulfillment)fulfillment=await insert('commerce_fulfillments',{id:id(),order_id:await sourceOrder(true),number:id(),fulfillment_date:'2026-09-12',created_by:actor.userId,created_at:now});return fulfillment;}
 async function bill(){
  if(!invoice){
   const created=await createInvoice(f.reviewer,invoiceSchema.parse({partyId:supplier,kind:'payable',invoiceNumber:id(),invoiceDate:'2026-09-12',dueDate:'2026-09-30',currency:'THB',subtotal:'1.00',tax:'0',debitAccountId:f.accounts.expense,creditAccountId:f.accounts.payable}),crypto.randomUUID());
   invoice=String(created.id);
   expect(await db.prepare('SELECT invoice_id,source_version,subtotal_minor,tax_minor FROM finance_invoice_line_versions WHERE invoice_id=?').bind(invoice).first()).toMatchObject({invoice_id:invoice,source_version:1,subtotal_minor:100,tax_minor:0});
  }
  return invoice;
 }
 async function physical(){if(!asset)asset=await insert('operational_assets',{id:id(),...common,...placement,code:id(),name:'Fictional zero-cost service fixture',category:'Engineering fixture',currency:'THB',cost_minor:0,acquired_date:'2026-01-01'});return asset;}
 async function specification(){if(!spec)spec=await insert('manufacturing_specifications',{id:id(),...common,name:'Fictional manufacturing specification',mode:'bom',output_product_id:product,batch_quantity_milli:1000,expected_yield_bps:10000});return spec;}
 async function scenario(){if(!plan)plan=await insert('planning_scenarios',{id:id(),...common,branch_id:f.branch,warehouse_id:warehouse,specification_id:await specification(),specification_version:1,demand_quantity_milli:1000,due_date:'2026-09-30',capacity_minutes:60,shortages_json:'[]'});return plan;}
 let targetId:string,table:string;
 switch(policy.targetType){
  case 'product':targetId=product;table='commerce_products';break;
  case 'purchase_order':case 'purchase_receipt':targetId=await sourceOrder(true);table='commerce_orders';break;
  case 'commerce_order':case 'commerce_order_delivery':targetId=await sourceOrder(policy.purposeKey==='purchase_receipt');table='commerce_orders';break;
  case 'commerce_fulfillment':targetId=await receipt();table='commerce_fulfillments';break;
  case 'supplier_bill':targetId=await bill();table='finance_invoices';break;
  case 'supplier_bill_match':table='procurement_bill_matches';targetId=await insert(table,{id:id(),...common,...placement,order_id:await sourceOrder(true),fulfillment_id:await receipt(),supplier_id:party,currency:'THB',chart_id:f.chart,clearing_account_id:f.accounts.cash,payable_account_id:f.accounts.payable,tax_account_id:f.accounts.tax,reference:id(),invoice_date:'2026-09-12',due_date:'2026-09-30',evidence:'Fictional supplier bill source',expected_subtotal_minor:100,subtotal_minor:100,tax_minor:0,quantity_matches:true,status:'review'});break;
  case 'procurement_rfq':table='procurement_rfqs';targetId=await insert(table,{id:id(),...common,...placement,warehouse_id:warehouse,currency:'THB',title:'Fictional supplier RFQ',demand_evidence:'Fictional demand source',needed_date:'2026-09-30',status:'collecting'});break;
  case 'landed_cost':table='inventory_landed_costs';targetId=await insert(table,{id:id(),...common,branch_id:f.branch,fulfillment_id:await receipt(),number:id(),cost_date:'2026-09-12',description:'Fictional freight evidence',allocation_method:'quantity',amount_minor:100,currency:'THB',credit_account_id:f.accounts.payable});break;
  case 'stock_count':case 'inventory_stock_count':table='inventory_counts';targetId=await insert(table,{id:id(),...common,branch_id:f.branch,warehouse_id:warehouse,number:id(),count_date:'2026-09-12',reason:'Fictional counted stock',prepared_by:actor.userId});break;
  case 'stock_transfer':case 'inventory_transfer':case 'inventory_transit':{
   const direct=policy.purposeKey==='direct_receipt_evidence',transfer=await insert('inventory_transfers',{id:id(),...common,source_warehouse_id:warehouse,target_warehouse_id:targetWarehouse,source_branch_id:f.branch,target_branch_id:f.branch,source_warehouse_version:1,target_warehouse_version:1,number:id(),transfer_date:'2026-09-12',arrival_due_date:'2026-09-20',delivery_mode:direct?'direct':'transit',reason:'Fictional stock transfer source',status:direct?'submitted':'posted',total_value_minor:100,created_by:f.claimant.userId,prepared_by:f.claimant.userId,approved_by:direct?null:f.head.userId});
   const line=await insert('inventory_transfer_lines',{id:id(),transfer_id:transfer,product_id:product,product_version:1,description:'Fictional current warehouse stock',unit:'each',quantity_milli:1000,value_minor:100,source_quantity_milli:10000,source_value_minor:1000,source_version:1,ordinal:0});
   if(direct){actor={...actor,role:'warehouse_manager',assignmentId:await f.grant(actor,'warehouse_manager')};await db.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(modules),actor.assignmentId).run();const flow=await resolveFlow(db,f.owner,'transfer',transfer);await assignFlowPrimary(db,f.owner,'transfer',transfer,{stepKey:'submitted',userId:actor.userId,expectedVersion:flow.version,recordVersion:1,reason:'Fictional independent receiving reviewer chosen through normal routing',saveDefault:false},crypto.randomUUID());table='inventory_transfers';targetId=transfer;componentRef='direct-receipt';bindingType='direct_transfer_receipt';bindAction=(set,command)=>transitionTransfer(actor,targetId,'post',{expectedVersion:version,reason:'Independent receiving reviewer confirms the real stock quantity',attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT status FROM inventory_transfers WHERE id=?').bind(targetId).first('status')).toBe('posted');expect(await db.prepare('SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id=? AND product_id=?').bind(targetWarehouse,product).first()).toEqual({quantity_milli:1000,value_minor:100});};break;}
   const transit=await insert('inventory_transit',{id:id(),...common,created_by:f.claimant.userId,transfer_id:transfer,source_warehouse_id:warehouse,target_warehouse_id:targetWarehouse,source_branch_id:f.branch,target_branch_id:f.branch,due_date:'2026-09-20',currency:'THB',chart_id:f.chart,inventory_account_id:f.accounts.cash,approved_by:f.head.userId}),transitLine=await insert('inventory_transit_lines',{id:id(),transit_id:transit,source_line_id:line,product_id:product,quantity_milli:1000,value_minor:100});
   const dispatch=policy.purposeKey==='dispatch_evidence',loss=policy.purposeKey==='loss_evidence';
   if(!dispatch){const dispatcher={...f.claimant,role:'holding_owner',branchId:null,departmentId:null};dispatcher.assignmentId=await f.grant(dispatcher,'holding_owner');await dispatchTransit(dispatcher,transit,{expectedVersion:1,date:'2026-09-12',trackingReference:'FIXTURE-CARRIER',evidence:'Fictional carrier acknowledged one actual source unit',attachmentSetIds:[]},crypto.randomUUID());}
   table=policy.targetType==='inventory_transit'?'inventory_transit':'inventory_transfers';targetId=policy.targetType==='inventory_transit'?transit:transfer;version=table==='inventory_transit'&&!dispatch?2:1;componentRef=dispatch?'dispatch':`${loss?'loss':'receive'}:${transitLine}`;bindingType=`inventory_transit_${dispatch?'dispatch':loss?'loss':'receipt'}`;
   bindAction=(set,command)=>dispatch?dispatchTransit(actor,transit,{expectedVersion:1,expectedTransferVersion:1,date:'2026-09-12',trackingReference:'FIXTURE-SCANNED-CARRIER',evidence:'Scanned dispatch source independently checked',attachmentSetIds:[set]},command):loss?requestTransitLoss(actor,transit,{expectedVersion:2,expectedTransferVersion:1,date:'2026-09-12',lineId:transitLine,quantity:'1',allocations:[],evidence:'Receiving operator reports a missing unit with actual scanned evidence',attachmentSetIds:[set]},command):receiveTransit(actor,transit,{expectedVersion:2,expectedTransferVersion:1,date:'2026-09-12',lines:[{lineId:transitLine,quantity:'1',allocations:[]}],evidence:'Independent receiver counted the actual dispatched source unit',attachmentSetIds:[set]},command);
   assertNative=async()=>{expect(await db.prepare('SELECT count(*) n FROM inventory_transit_events WHERE transit_id=? AND kind=?').bind(transit,dispatch?'dispatch':loss?'loss_requested':'receipt').first('n')).toBe(1);if(!dispatch&&!loss)expect(await db.prepare('SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id=? AND product_id=?').bind(targetWarehouse,product).first()).toEqual({quantity_milli:1000,value_minor:100});if(loss)expect(await db.prepare('SELECT received_milli,lost_milli FROM inventory_transit_lines WHERE id=?').bind(transitLine).first()).toEqual({received_milli:0,lost_milli:0});};break;
  }
  case 'inventory_lot':table='inventory_lots';targetId=await insert(table,{id:id(),company_id:f.company,product_id:product,tracking_mode:'lot',lot_code:id(),created_by:actor.userId,created_at:now});break;
  case 'quality_hold':case 'inventory_quality_hold':table='inventory_quality_holds';targetId=await insert(table,{id:id(),...common,created_by:f.claimant.userId,branch_id:f.branch,warehouse_id:warehouse,product_id:product,reason:'Fictional inspection source',due_date:'2026-09-30',held_quantity_milli:1000,quantity_scope:'partial',...(policy.purposeKey==='disposition_evidence'?{last_result:'fail',last_inspector:f.reviewer.userId}:{})});break;
  case 'inventory_quality_spec':table='inventory_quality_specs';targetId=await insert(table,{id:id(),...common,product_id:product,name:'Fictional controlled quality specification'});break;
  case 'commerce_return':table='commerce_returns';targetId=await insert(table,{id:id(),company_id:f.company,requested_by:f.claimant.userId,created_at:now,updated_at:now,branch_id:f.branch,order_id:await sourceOrder(true),fulfillment_id:await receipt(),invoice_id:await bill(),kind:'supplier_return',number:id(),return_date:'2026-09-12',reason:'Fictional source return condition',subtotal_minor:100,total_minor:100});break;
  case 'crm_account':case 'crm_opportunity':{
   const account=await insert('crm_accounts',{id:id(),...common,kind:'business',name:'Fictional scoped CRM account'});
   if(policy.targetType==='crm_account'){table='crm_accounts';targetId=account;}else{
    const lead=await insert('crm_leads',{id:id(),...common,...placement,title:'Fictional scoped opportunity',contact_name:'Fictional customer',contact_detail:'fixture@example.invalid',source:'Declared engineering fixture',brief:'Controlled customer brief',owner_id:actor.userId,due_date:'2026-09-30',status:'qualified',account_id:account});
    table='crm_opportunities';targetId=await insert(table,{id:id(),lead_id:lead,customer_id:party,expected_minor:100,currency:'THB',close_date:'2026-09-30',created_by:actor.userId,created_at:now,updated_at:now});
   }break;
  }
  case 'marketing_campaign':table='marketing_campaigns';targetId=await insert(table,{id:id(),company_id:f.company,code:id(),name:'Fictional rights-cleared campaign',created_by:actor.userId,created_at:now});break;
  case 'marketing_asset':table='marketing_assets';targetId=await insert(table,{id:id(),...common,kind:'content',name:'Fictional rights-cleared content',configuration_json:'{}',preview_json:'{}'});break;
  case 'asset':table='operational_assets';targetId=await physical();break;
  case 'maintenance_work':table='maintenance_work_orders';targetId=await insert(table,{id:id(),...common,...placement,asset_id:await physical(),title:'Fictional preventive inspection',priority:'normal',owner_id:actor.userId});break;
  case 'field_service_visit':{
   const source=await sourceOrder(),ticket=await insert('support_tickets',{id:id(),...common,...placement,order_id:source,customer_id:party,title:'Fictional service ticket',issue:'Fictional service issue',owner_id:actor.userId,due_date:'2026-09-30'}),agreement=await insert('field_service_agreements',{id:id(),...common,...placement,customer_id:party,title:'Fictional service agreement',start_date:'2026-01-01',end_date:'2026-12-31',currency:'THB',visit_rate_minor:100});
   table='field_service_orders';targetId=await insert(table,{id:id(),...common,...placement,ticket_id:ticket,ticket_version:1,agreement_id:agreement,agreement_version:1,issue:'Fictional dispatched service source',site:'Engineering fixture site',technician_id:actor.userId});break;
  }
  case 'manufacturing_spec':table='manufacturing_specifications';targetId=await specification();break;
  case 'planning_scenario':table='planning_scenarios';targetId=await scenario();break;
  case 'production_run':{
   const rec=await insert('planning_recommendations',{id:id(),scenario_id:await scenario(),scenario_version:1,recommended_quantity_milli:1000,required_minutes:60,feasible_date:'2026-09-30',created_by:actor.userId,created_at:now,updated_at:now});
   table='manufacturing_orders';targetId=await insert(table,{id:id(),...common,branch_id:f.branch,warehouse_id:warehouse,recommendation_id:rec,specification_id:await specification(),specification_version:1,planned_quantity_milli:1000});break;
  }
  case 'project':table='staff_projects';targetId=await insert(table,{id:id(),company_id:f.company,created_at:now,updated_at:now,...placement,title:'Fictional current-member project',description:'File owner fixture',owner_user_id:actor.userId});break;
  case 'ecommerce_listing':{
   const channel=await insert('ecommerce_channels',{id:id(),...common,name:'Fictional catalog channel',channel_type:'web',configuration_json:'{}'});table='ecommerce_listings';targetId=await insert(table,{id:id(),channel_id:channel,product_id:product,title:'Fictional published listing source',currency:'THB',price_minor:100,created_by:actor.userId,created_at:now,updated_at:now});break;
  }
  default:throw new Error(`Unmapped business file owner ${policy.targetType}`);
 }
 if(componentKind==='action'&&componentRef===null){
  if(['purchase_order','purchase_receipt','commerce_order','commerce_order_delivery'].includes(policy.targetType)){
   if(policy.purposeKey==='supplier_promise'){componentRef='supplier-promise';bindingType='supplier_promise';bindAction=(set,command)=>seedSupplierPromise(db,actor,{orderId:targetId,orderLineId:orderLine!,supplierId:supplier,expectedVersion:version,setId:set,commandId:command});assertNative=async()=>{expect(await db.prepare('SELECT count(*) n FROM procurement_delivery_promises WHERE order_id=?').bind(targetId).first('n')).toBe(1);};}
   else{const incoming=policy.targetType!=='commerce_order_delivery';componentRef=incoming?'goods-receipt':'delivery';bindingType=incoming?'purchase_receipt':'commerce_fulfillment';bindAction=(set,command)=>seedCommerceFulfillment(db, actor,targetId,{expectedVersion:version,date:'2026-09-12',lines:[{lineId:orderLine!,quantity:'1',allocations:[]}],evidenceNote:incoming?'': 'Independent customer receiver signed the actual scanned delivery evidence',evidenceIds:[],attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT fulfilled_milli FROM commerce_order_lines WHERE id=?').bind(orderLine).first('fulfilled_milli')).toBe(1000);expect(await db.prepare('SELECT count(*) n FROM commerce_fulfillments WHERE order_id=?').bind(targetId).first('n')).toBe(1);};}
  }else if(policy.targetType==='procurement_rfq'){
   const line=await insert('procurement_rfq_lines',{id:id(),rfq_id:targetId,product_id:product,description:'Fictional complete supplier demand',unit:'each',quantity_milli:1000,ordinal:0});componentRef='supplier-offer';bindingType='procurement_rfq_offer';bindAction=(set,command)=>actRfq(actor,targetId,{action:'offer',expectedVersion:version,supplierId:supplier,reference:'FIXTURE-QUOTATION',evidence:'Actual scanned supplier quotation source',arrivalDate:'2026-09-20',validUntil:'2030-12-31',lines:[{lineId:line,price:'1',taxBps:0}],attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT subtotal_minor FROM procurement_rfq_offers WHERE rfq_id=?').bind(targetId).first('subtotal_minor')).toBe(100);};
  }else if(['stock_count','inventory_stock_count'].includes(policy.targetType)){
   await insert('inventory_count_lines',{id:id(),count_id:targetId,product_id:product,product_version:1,description:'Fictional physical count',unit:'each',snapshot_quantity_milli:10000,snapshot_value_minor:1000,snapshot_version:1,counted_quantity_milli:10000,counted_value_minor:1000,ordinal:0});componentRef='submit';bindingType='stock_count_submission';bindAction=(set,command)=>transitionCount(actor,targetId,'submit',{expectedVersion:version,attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT status FROM inventory_counts WHERE id=?').bind(targetId).first('status')).toBe('submitted');};
  }else if(['quality_hold','inventory_quality_hold'].includes(policy.targetType)){
   const scrap=policy.purposeKey==='disposition_evidence';componentRef=scrap?'disposition':'inspection';bindingType=scrap?'quality_disposition':'quality_inspection';bindAction=(set,command)=>seedNativeQualityEvidence(db,{companyId:actor.companyId,holdId:targetId,actor,setId:set,command,purposeKey:policy.purposeKey,componentRef:componentRef!,kind:scrap?'disposition':'inspection',expectedVersion:version,reason:scrap?'Independent manager reviewed the failed inspection and actual scanned disposal evidence':'Independent inspector reviewed the actual scanned physical inspection'});assertNative=async()=>{expect(await db.prepare('SELECT status FROM inventory_quality_holds WHERE id=?').bind(targetId).first('status')).toBe(scrap?'disposition_pending':'awaiting_release');expect(await db.prepare(`SELECT count(*) n FROM ${scrap?'inventory_quality_disposition_events':'inventory_quality_inspections'} WHERE hold_id=?`).bind(targetId).first('n')).toBe(1);};
  }else if(policy.targetType==='commerce_return'){
   componentRef='return-review';bindingType='commerce_return_decision';bindAction=(set,command)=>decideCommerceReturn(actor,targetId,'reject',{expectedVersion:version,reason:'Independent manager rejects the unsupported return after reviewing the actual scanned source',attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT status FROM commerce_returns WHERE id=?').bind(targetId).first('status')).toBe('rejected');};
  }else if(policy.targetType==='commerce_fulfillment'){
   const billId=await bill(),flow=await resolveFlow(db,f.owner,'invoice',billId);
   await assignFlowPrimary(db,f.owner,'invoice',billId,{stepKey:'draft',userId:f.manager.userId,expectedVersion:flow.version,recordVersion:1,reason:'Independent Finance approver reviews the actual native supplier invoice before its supplier return',saveDefault:false},crypto.randomUUID());
   await postInvoice(f.manager,billId,{expectedVersion:1,periodId:f.period,entryDate:'2026-09-12'},crypto.randomUUID());
   expect(await db.prepare("SELECT i.status,i.line_revision,j.status journal_status FROM finance_invoices i JOIN finance_journals j ON j.id=i.journal_id WHERE i.id=?").bind(billId).first()).toEqual({status:'posted',line_revision:1,journal_status:'posted'});
   await db.prepare('UPDATE commerce_fulfillments SET invoice_id=? WHERE id=?').bind(billId,targetId).run();const line=await insert('commerce_fulfillment_lines',{id:id(),fulfillment_id:targetId,order_line_id:orderLine!,quantity_milli:1000,value_minor:100,subtotal_minor:100,tax_minor:0});componentRef='return-request';bindingType='commerce_return';bindAction=(set,command)=>requestCommerceReturn(actor,targetId,{expectedVersion:version,date:'2026-09-12',reason:'Physical supplier return request with actual scanned condition evidence',lines:[{lineId:line,quantity:'1',allocations:[],condition:'unknown',conditionNote:'',qualityDueDate:''}],attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT status FROM commerce_returns WHERE fulfillment_id=?').bind(targetId).first('status')).toBe('requested');};
  }else if(policy.targetType==='production_run'){
   const report=policy.purposeKey==='run_report_evidence',qc=policy.purposeKey==='qc_evidence',status=report?'in_progress':qc?'awaiting_qc':'qc_failed';await db.prepare('UPDATE manufacturing_orders SET status=?,reported_output_milli=1000,reported_scrap_milli=0 WHERE id=?').bind(status,targetId).run();
   if(qc)await insert('manufacturing_order_events',{id:id(),order_id:targetId,version:1,action:'report',actor_id:f.claimant.userId,reason:'Fictional earlier output source',status:'awaiting_qc',details_json:'{}',created_at:now});
   if(report)await insert('manufacturing_accounting_profiles',{id:id(),company_id:f.company,chart_id:f.chart,currency:'THB',inventory_account_id:f.accounts.cash,wip_account_id:f.accounts.tax,labor_account_id:f.accounts.payable,overhead_account_id:f.accounts.payable,scrap_account_id:f.accounts.expense,status:'approved',created_by:f.claimant.userId,reviewed_by:f.owner.userId,created_at:now,updated_at:now});
   componentRef=report?'output-report':qc?'qc-review':'rework';bindingType=`manufacturing_${report?'report':qc?'fail-qc':'rework'}`;bindAction=(set,command)=>changeManufacturingOrder(actor,targetId,report?{action:'report',expectedVersion:version,outputQuantity:'1',scrapQuantity:'0',laborCost:'0',overheadCost:'0',reason:'Actual scanned run output source',entryDate:'2026-09-12',attachmentSetIds:[set]}:{action:qc?'fail-qc':'rework',expectedVersion:version,reason:qc?'Independent quality review recorded actual scanned failure evidence':'Reviewed rework instruction with actual scanned source',entryDate:'2026-09-12',attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT status FROM manufacturing_orders WHERE id=?').bind(targetId).first('status')).toBe(report?'awaiting_qc':qc?'qc_failed':'in_progress');expect(await db.prepare('SELECT count(*) n FROM manufacturing_order_events WHERE order_id=? AND version=2').bind(targetId).first('n')).toBe(1);};
  }else if(policy.targetType==='supplier_bill'){
   const flow=await resolveFlow(db,f.owner,'invoice',targetId);await assignFlowPrimary(db,f.owner,'invoice',targetId,{stepKey:'draft',userId:actor.userId,expectedVersion:flow.version,recordVersion:version,reason:'Fictional independent supplier invoice approver selected through normal routing',saveDefault:false},crypto.randomUUID());
   componentRef='invoice-review';bindingType='supplier_bill_posting';bindAction=(set,command)=>postInvoice(actor,targetId,{expectedVersion:version,periodId:f.period,entryDate:'2026-09-12',attachmentSetIds:[set]},command);assertNative=async()=>{expect(await db.prepare('SELECT status FROM finance_invoices WHERE id=?').bind(targetId).first('status')).toBe('posted');};
  }
 }
 return {actor,targetId,table,version,bindingType,componentRef,bindAction,assertNative};
}
