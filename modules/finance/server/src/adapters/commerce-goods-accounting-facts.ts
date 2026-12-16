import {financeOwnedSnapshotSources as commerceSnapshotSources} from "@erpx/commerce-server/public/finance-owned-snapshot-sources";
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceGuard} from './native-finance-read';
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
export function CommerceGoodsFinanceFacts(db:SqlDatabase){return {
readFinanceAccounts1:(facts:{id:string;companyId:string;chartId:string;currency:string;category:"other_income" | "other_expense";})=>nativeFinanceReadFirst<Record<string, unknown>>('finance_rd_active_account_category_probe',[facts.id,facts.companyId,facts.chartId,facts.currency,facts.category],db),
readFinanceAccounts2:(facts:{debit_account_id:string | number | null;companyId:string;})=>nativeFinanceReadFirst<{chart_id:string}>('finance_rd_active_account_chart_id',[facts.debit_account_id,facts.companyId],db),
readFinanceJournalLines1:(facts:{debit_account_id:string | number | null;debit_account_id2:string | number | null;id:string | number | null;companyId:string;chartId:string;branchId:string | null;branchId2:string | null;departmentId:string | null;departmentId2:string | null;})=>nativeFinanceReadAll<Row>('finance_rd_commerce_goods_journal_lines',[facts.debit_account_id,facts.debit_account_id2,facts.id,facts.companyId,facts.chartId,facts.branchId,facts.branchId2,facts.departmentId,facts.departmentId2],db),
guardRule2:(facts:{key:string;guardId:string;values:string[];})=>nativeFinanceGuard('finance_guard_goods_account_category',facts.key,facts.guardId,facts.values)
};}
