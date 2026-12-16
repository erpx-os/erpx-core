import {z} from "zod";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {decimalToMinor} from "@erpx/platform-contracts/money";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
export type SupplierPaymentRow=Record<string,string|number|null>;
const version = z.number().int().positive();
const reason = z.string().trim().min(3).max(1000);
export const supplierBatchSchema = z.object({
 bankAccountId: z.string().min(1), plannedDate: z.iso.date(),
 items: z.array(z.object({invoiceId:z.string().min(1),expectedVersion:version,amount:z.string().regex(/^\d+(\.\d{1,2})?$/),beneficiaryName:z.string().trim().min(2).max(160),beneficiaryAccount:z.string().trim().min(3).max(160)})).min(1).max(50),
});
export const supplierDecisionSchema = z.object({expectedVersion:version,reason});
export const supplierExportSchema = z.object({expectedVersion:version});
export const supplierResultSchema = z.object({expectedVersion:version,outcome:z.enum(['unknown','failed']),evidence:reason});
export const supplierConfirmSchema = z.object({expectedVersion:version,bankTransactionId:z.string().min(1),bankVersion:version,periodId:z.string().min(1),bankReference:z.string().trim().min(2).max(160),evidence:reason,attachmentSetIds:z.array(z.string().min(1)).max(20).default([])});

type BatchInput=z.infer<typeof supplierBatchSchema>;type BatchDecision=z.infer<typeof supplierDecisionSchema>;type BatchExport=z.infer<typeof supplierExportSchema>;type InstructionResult=z.infer<typeof supplierResultSchema>;
type PreparedBatchItem={index:number;item:BatchInput['items'][number];amount:number};
export function assertCompanyTreasury(branchId:string|null,departmentId:string|null){if(branchId||departmentId)throw new BusinessRuleError(403,'COMPANY_TREASURY_REQUIRED','Use a Company finance assignment for supplier bank batches.');}
export function assertSupplierBatchUnique(input:BatchInput){if(new Set(input.items.map(x=>x.invoiceId)).size!==input.items.length)throw new BusinessRuleError(422,'DUPLICATE_INVOICE','Select each invoice once.');}
export function prepareSupplierBatchItems(input:BatchInput){return input.items.map((item,index)=>{const amount=decimalToMinor(item.amount);if(amount<=0)throw new BusinessRuleError(422,'INVALID_AMOUNT','Use a positive payment amount.');return {index,item,amount};});}
export function supplierBatchWorkItems(rows:SupplierPaymentRow[],authority:{canWrite:boolean;canApprove:boolean;canPay:boolean;samePerson(id:unknown):boolean}):WorkItem[]{
 return rows.map(b=>{
  const needsRetry=Number(b.failed_count)>0;
  const completed=b.status==='cancelled'||b.status==='exported'&&Number(b.pending_count)===0&&!needsRetry;
  const canAct=!completed&&(needsRetry&&authority.canWrite|| (b.status==='draft'?authority.canApprove&&!authority.samePerson(b.created_by):authority.canPay&&!authority.samePerson(b.created_by)&&!authority.samePerson(b.approved_by)||b.status==='exported'&&authority.canApprove&&!authority.samePerson(b.exported_by)));
  return {id:String(b.id),type:'supplier_batch',actionKind:b.status==='draft'&&!needsRetry&&canAct?'approval':'work',title:'Supplier payment batch',detail:`${b.planned_date} · ${b.currency} · ${b.pending_count} pending · ${b.failed_count} failed with an unpaid source${Number(b.unknown_count)?' · Bank result uncertain':''}`,href:`/finance/supplier-batches/${b.id}`,status:completed?'completed':String(b.status),updatedAt:Number(b.updated_at),queue:completed?'completed':canAct?'todo':'waiting',canAct,responsibleQueue:needsRetry?'Company Finance preparer':b.status==='draft'?'Independent Finance approver':'Company Treasury / Finance review',nextAction:needsRetry?'Review failed instructions and prepare payment for the remaining source balance':b.status==='draft'?'Review invoices, amounts and beneficiary details':'Review export and each bank result',relationships:[canAct?'approval':'team']};
 });
}
