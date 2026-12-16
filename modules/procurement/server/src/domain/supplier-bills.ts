import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {minorToDecimal} from "@erpx/platform-contracts/money";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
export type BillRow=Record<string,string|number|null>;
type BillJournalLine={accountId:string;debit:string;credit:string};
export type BillWorkFacts={latest:BillRow|null;eligible:number;primary:{userId:string;name:string}|null;flowBlocker:string|null};
export function assertBillInvoiceHandoff(bill:BillRow,receipts:BillRow[],fulfillment:BillRow,input:{date:string;dueDate:string}){if(bill.fulfillment_id!==fulfillment.id||bill.status!=='approved'||!Number(bill.quantity_matches)||input.date!==bill.invoice_date||input.dueDate!==bill.due_date||!receipts.length)throw new BusinessRuleError(409,'SUPPLIER_BILL_MATCH_REQUIRED','Use the approved review, its primary receipt and its invoice dates.');}
export function assertMatchedInvoice(bill:BillRow,invoice:BillRow){if(bill.status!=='invoiced'||invoice.currency!==bill.currency||invoice.kind!=='payable'||invoice.party_id!==bill.supplier_id||invoice.invoice_date!==bill.invoice_date||invoice.due_date!==bill.due_date||invoice.debit_account_id!==bill.clearing_account_id||invoice.credit_account_id!==bill.payable_account_id||invoice.tax_account_id!==bill.tax_account_id||Number(invoice.total_minor)!==Number(bill.subtotal_minor)+Number(bill.tax_minor)||Number(invoice.subtotal_minor)!==Number(bill.subtotal_minor)||Number(invoice.tax_minor)!==Number(bill.tax_minor))throw new BusinessRuleError(409,'SUPPLIER_BILL_SOURCE_CHANGED','Review the matched invoice source before posting.');}
export function matchedBillLines(bill: BillRow): BillJournalLine[] {
 const expected = Number(bill.expected_subtotal_minor), subtotal = Number(bill.subtotal_minor), tax = Number(bill.tax_minor), variance = subtotal - expected;
 const lines: BillJournalLine[] = [];
 if (expected) lines.push({ accountId: String(bill.clearing_account_id), debit: minorToDecimal(expected), credit: "0" });
 if (variance) lines.push({ accountId: String(bill.variance_account_id), debit: variance > 0 ? minorToDecimal(variance) : "0", credit: variance < 0 ? minorToDecimal(-variance) : "0" });
 if (tax) lines.push({ accountId: String(bill.tax_account_id), debit: minorToDecimal(tax), credit: "0" });
 lines.push({ accountId: String(bill.payable_account_id), debit: "0", credit: minorToDecimal(subtotal + tax) });
 return lines;
}


export function billWorkItem(row:BillRow,facts:BillWorkFacts,authority:{userId:string;canWrite:boolean;canApprove:boolean;canCommerceRead:boolean;samePerson(id:unknown):boolean}):WorkItem|null{
 const correction=row.status==='returned';if(correction&&(facts.latest?.id!==row.id||facts.latest.status!=='returned'))return null;const review=row.status==='review';let canAct=authority.canWrite&&authority.canApprove&&!authority.samePerson(row.created_by),blocker:string|null=null,responsible='Independent Finance reviewer';
 if(review){if(!facts.eligible)blocker='No independent Finance reviewer; Company administrator must repair role coverage';}else{blocker=correction?facts.primary?null:'The purchase order invoicing owner is missing or no longer eligible. Reassign with a reason.':facts.flowBlocker;canAct=authority.canWrite&&(!correction||authority.canCommerceRead)&&!blocker&&facts.primary?.userId===authority.userId;responsible=facts.primary?.name??'Assigned purchase order invoicing owner';}
 return {id:String(row.id),type:'supplier_bill',actionKind:review&&canAct?'approval':'work',title:`Supplier invoice · ${row.reference}`,detail:`${row.order_number} · ${row.receipt_count} receipt(s) · ${row.currency} ${minorToDecimal(Number(row.subtotal_minor)+Number(row.tax_minor))}`,href:correction?`/commerce/orders/${row.order_id}`:`/supplier-bills/${row.id}`,status:String(row.status),updatedAt:Number(row.updated_at),queue:canAct?'todo':'waiting',canAct,blocker,responsibleQueue:responsible,nextAction:review?Number(row.quantity_matches)?'Review invoice and purchase price variance':'Return invoice with quantity discrepancy':correction?'Obtain corrected supplier invoice and resubmit from the receipt':'Prepare matched AP invoice',dueAt:Date.parse(String(row.due_date)+'T00:00:00Z'),relationships:[canAct?'assigned':'team']};
}
