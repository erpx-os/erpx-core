import type {SqlDatabase,SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CommandActor} from '@erpx/workflow-server/domain/commands';
import {invoiceCommandFlowTarget} from '@erpx/commerce-server/public/invoice-command-policy';
import {expensePaymentCommandFlowTarget} from '@erpx/people-payroll-server/public/expense-command-policy';
import {requireLegacyFinanceInvoiceFlow} from '@erpx/finance-server/public/document-purchases';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import type {FlowKind,FlowView} from '@erpx/platform-shared-ui/lib/flow';
import {createFlowPlanningApplication} from '@erpx/workflow-server/application/flow-routing';
import {nativeFlowPlanningPorts} from '@erpx/workflow-server/adapters/flow-planning-ports';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {ApiError as NativeApiError} from '@erpx/platform-runtime-server/public/http';
import {createCommandPolicyApplication} from '@erpx/workflow-server/application/command-policies';
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new NativeApiError(error.status, error.code, error.message);
    throw error;
} }
async function prepareFlowCommand(db: SqlDatabase, actor: StaffActor, key: string, kind: FlowKind, id: string, action: string, input: unknown, version: number): Promise<{
    before: SqlStatement[];
    after: SqlStatement[];
    view: FlowView;
}> { if(kind==='invoice')await requireLegacyFinanceInvoiceFlow(db,actor,id);return invoke(() => createFlowPlanningApplication(nativeFlowPlanningPorts(db)).prepareFlowCommand(actor, key, kind, id, action, input, version)); }
export function prepareOwnerCommandStatements(db:SqlDatabase,actor:CommandActor,key:string,operation:string,input:unknown,recordId:string,version:number,statements:SqlStatement[]){return createCommandPolicyApplication<SqlStatement>({financeReview:async(...args)=>(await import('@erpx/finance-server/public/finance-expansion-evidence')).financeExpansionReviewFileSteps(db,...args),invoiceTarget:(...args)=>invoiceCommandFlowTarget(db,...args),expensePaymentTarget:(...args)=>expensePaymentCommandFlowTarget(db,...args),flow:(...args)=>prepareFlowCommand(db,...args)}).prepareOwnerCommandStatements(actor,key,operation,input,recordId,version,statements);}
