import { lastAuditOwnerProjectionSources as marketingLastAuditProjectionSources } from "@erpx/marketing-server/public/last-audit-owner-projection-sources";
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {nativeFinanceGuard,nativeFinanceReadAll} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
export type MarketingExpenseSource={source_line_id:string;journal_number:string;entry_date:string;currency:string;account_code:string;account_name:string;description:string;debit_minor:string};
export function marketingExpenseSourceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_marketing_expense_journals_share',[],database)];}
export async function marketingExpenseSources(write:SqlDatabase,companyId:string){ return (await nativeFinanceReadAll<MarketingExpenseSource>('finance_rd_marketing_expense_sources',[companyId],write)).results;}
export function prepareMarketingExpenseGuard(write:SqlDatabase,key:string,companyId:string,lineId:string){return nativeFinanceGuard('finance_guard_marketing_posted_expense',key,'posted-expense',[lineId,companyId]);}
