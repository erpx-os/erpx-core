import { randomUUID } from "node:crypto";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { bookRuleSchema, prepareBookRule, decideBookRule } from "@erpx/finance-server/public/finance-books";

/** Pre-migration Company book fixture. Original owner commands prepare and
 * independently approve the mapping before purchase enforcement is enabled. */
export async function reviewedSecondaryBook(database: SqlDatabase, preparer: WorkContext, reviewer: WorkContext, primaryChartId: string, periodId: string, effectiveDate: string) {
  const primary = await database.prepare("SELECT base_currency FROM finance_charts WHERE id=? AND company_id=?").bind(primaryChartId, preparer.companyId).first<{base_currency:string}>();
  if (!primary) throw Error("BOOK_FIXTURE_PRIMARY_REQUIRED");
  // Native finance_setup owns chart creation; seed its persisted chart row.
  const chartId = `chart-${randomUUID()}`;
  await database.prepare("INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES(?,?,?,?,'IFRS',?,0,0)")
    .bind(chartId,preparer.companyId,`Retained Company book ${randomUUID()}`,primary.base_currency,preparer.userId).run();
  const chart = {id:chartId};
  const prefix = `secondary-${randomUUID()}-`;
  await database.prepare(`INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at)
    SELECT ?||id,?,company_id,code,name,category,currency,is_control,control_kind,0,0 FROM finance_accounts WHERE chart_id=? AND company_id=?`)
    .bind(prefix,chart.id,primaryChartId,preparer.companyId).run();
  const accounts = (await database.prepare("SELECT id FROM finance_accounts WHERE chart_id=? AND company_id=? ORDER BY id").bind(primaryChartId,preparer.companyId).all<{id:string}>()).results;
  const rule = await prepareBookRule(preparer,bookRuleSchema.parse({primaryChartId,secondaryChartId:chart.id,effectiveDate,openingPeriodId:periodId,reason:"Retained independently reviewed owner posting book",mappings:accounts.map(account=>({primaryAccountId:account.id,secondaryAccountId:prefix+account.id}))}),randomUUID());
  await decideBookRule(reviewer,String(rule.id),{expectedVersion:1,reason:"Independent review of retained source accounts and opening balances"},"approve",randomUUID());
  return {chartId:chart.id,ruleId:String(rule.id)};
}
