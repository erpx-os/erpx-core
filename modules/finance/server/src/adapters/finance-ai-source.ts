import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {sha256} from '@erpx/platform-runtime-server/public/crypto';
import {getInvoice} from '@erpx/finance-server/public/finance-invoice-read';
import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {statements} from '@erpx/finance-server/public/finance';
import {closeWorkspace,financeWorkbench} from '@erpx/finance-server/public/finance-workspace';
import {vatWorkspace} from '@erpx/finance-server/public/finance-tax-register';
import {financeAiDate} from "@erpx/finance-ui/lib/finance-ai";
import {financeAiScope,validateFinanceAiResult as validate,type FinanceAiInput,type FinanceAiSnapshot} from '@erpx/finance-server/domain/ai-source';
import {createFinanceAiSource} from '@erpx/finance-server/application/ai-source';
export type {FinanceAiInput,FinanceAiSource,FinanceAiSnapshot} from '@erpx/finance-server/domain/ai-source';
type Row=Record<string,string|number|null>;
export const requireFinanceAiScope=(actor:WorkContext)=>financeAiScope(actor,requirePermission,(...args)=>new ApiError(...args));
export const validateFinanceAiResult=(raw:unknown,snapshot:FinanceAiSnapshot)=>validate(raw,snapshot,(...args)=>new ApiError(...args));
// Owner commands write their source changes and authority-stamped receipt together.
// This also invalidates aggregate explanations after an upstream PMS/Commerce change.
export {financeSourceRevisionSql as financeRevisionSql,financeSourceRevision as financeAiRevision} from '@erpx/workflow-server/public/finance-ai-revision-sources';
import {financeSourceRevision as financeAiRevision} from '@erpx/workflow-server/public/finance-ai-revision-sources';


export function financeAiSnapshot(db:SqlDatabase,actor:WorkContext,raw:FinanceAiInput,timezone:string){return createFinanceAiSource({error:(...args)=>new ApiError(...args),permission:requirePermission,hash:sha256,businessDate:financeAiDate,revision:companyId=>financeAiRevision(db,companyId),workbench:(a,day)=>financeWorkbench(a,day,db),invoice:(a,id)=>getInvoice(a,id,db),closeWorkspace:a=>closeWorkspace(a,db),vatWorkspace,statements:(a,period,chart,dates)=>statements(a,period,chart,dates,db),invoiceChart:async(actor,accountId)=>nativeFinanceReadFirst<Row>('finance_rd_ai_source_invoice_chart',[accountId,actor.companyId],db),
invoiceAccounts:async(actor,chartId,currency)=>(await nativeFinanceReadAll<Row>('finance_rd_ai_source_invoice_accounts',[actor.companyId,chartId,currency],db)).results,
bankMovement:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_bank_transaction_statement',[id,actor.companyId],db),
compatiblePayments:async(actor,transaction)=>(await nativeFinanceReadAll<Row>('finance_rd_ai_source_compatible_payments',[actor.companyId,transaction.currency,transaction.bank_account,transaction.amount_minor],db)).results,
periodVersion:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_ai_source_period_version',[actor.companyId,id],db),
reportChart:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_ai_source_report_chart',[id,actor.companyId],db)}).financeAiSnapshot(actor,raw,timezone);}
