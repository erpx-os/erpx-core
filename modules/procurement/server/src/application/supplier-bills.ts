import type {Clock} from "@erpx/platform-shared-server/index";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {assertBillInvoiceHandoff,assertMatchedInvoice,matchedBillLines,billWorkItem,type BillRow,type BillWorkFacts} from "@erpx/procurement-server/domain/supplier-bills";
export interface BillPorts<Stage>{
 clock:Clock;companyId:string;userId:string;canRead:boolean;canWrite:boolean;canApprove:boolean;canCommerceRead:boolean;samePerson(id:unknown):boolean;
 authorizeRead():Promise<void>;authorizeWrite():Promise<void>;authorizeCommerceRead():Promise<void>;
 bill(id:string):Promise<BillRow|null>;workspace():Promise<BillRow[]>;captureOptions():Promise<{fulfillments:BillRow[];lines:BillRow[];currency:string|null}>;
 detail(bill:BillRow):Promise<{lines:BillRow[];receipts:BillRow[];events:BillRow[];accounts:BillRow[];invoicingUserId:string|null}>;
 receiptHistory(id:string):Promise<BillRow|null>;matchingRequired():Promise<boolean>;billReceipts(id:string):Promise<BillRow[]>;
 stageInvoice(input:{bill:BillRow;receipts:BillRow[];fulfillment:BillRow;matchVersion:number;invoiceId:string;key:string;now:number}):Promise<Stage[]>;
 billByInvoice(id:string):Promise<BillRow|null>;stagePosting(input:{bill:BillRow;invoice:BillRow;key:string;now:number}):Promise<Stage[]>;
 workFacts(row:BillRow):Promise<BillWorkFacts>;
}
export function createSupplierBillApplication<Stage>(ports:BillPorts<Stage>){
 const get=async(id:string)=>{await ports.authorizeRead();const bill=await ports.bill(id);if(!bill)throw new BusinessRuleError(404,'SUPPLIER_BILL_NOT_FOUND','Supplier invoice review not found in this scope.');return bill;};
 const workspace=async()=>{await ports.authorizeRead();return ports.workspace();};
 return {
 get,workspace,
 async captureOptions(){await ports.authorizeWrite();await ports.authorizeCommerceRead();return ports.captureOptions();},
 async detail(id:string){const bill=await get(id),data=await ports.detail(bill);return {bill,lines:data.lines,receipts:data.receipts,events:data.events,accounts:data.accounts,canReview:ports.canApprove&&ports.canWrite&&!ports.samePerson(bill.created_by)&&(bill.status!=='invoiced'||bill.invoice_status==='draft'&&!ports.samePerson(bill.invoice_created_by)),canPrepare:ports.canWrite&&data.invoicingUserId===ports.userId};},
 async invoiceHandoff(fulfillment:BillRow,input:{matchId?:string;matchVersion?:number;date:string;dueDate:string},invoiceId:string,key:string){const history=await ports.receiptHistory(String(fulfillment.id)),required=await ports.matchingRequired();if(!history&&!input.matchId&&!required)return null;if(!input.matchId)throw new BusinessRuleError(409,'SUPPLIER_BILL_MATCH_REQUIRED',required?'Company policy requires an independently approved supplier invoice match before AP can be prepared.':'Use the approved supplier invoice review for this receipt.');const bill=await get(input.matchId),receipts=await ports.billReceipts(String(bill.id));assertBillInvoiceHandoff(bill,receipts,fulfillment,input);return {bill,steps:await ports.stageInvoice({bill,receipts,fulfillment,matchVersion:input.matchVersion??0,invoiceId,key,now:ports.clock.now()})};},
 async invoicePosting(invoice:BillRow,key:string){const bill=await ports.billByInvoice(String(invoice.id));if(!bill)return null;assertMatchedInvoice(bill,invoice);return {lines:matchedBillLines(bill),steps:await ports.stagePosting({bill,invoice,key,now:ports.clock.now()})};},
 async work(){if(!ports.canRead)return [];const rows=(await workspace()).filter(x=>['review','approved','returned'].includes(String(x.status))),items=[];for(const row of rows){const item=billWorkItem(row,await ports.workFacts(row),ports);if(item)items.push(item);}return items;},
 };
}
