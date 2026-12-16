import 'server-only';
import {nativeFinanceLockEffect} from './native-finance-lock';
import { randomUUID } from 'node:crypto';
import { z } from 'zod';
import { pmsAccountKeys, type Snapshot } from "@erpx/pms-server/public/rules/pms-model";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { financeHotelAccount } from '@erpx/collaboration-server/public/native/native-finance-hotel-account';

export const pmsAccountCategory = (key: string) => ['revenue','service'].includes(key) ? 'revenue' : ['advance','deposit','tax'].includes(key) ? 'liability' : ['consumption','commission','cashDifference'].includes(key) ? 'expense' : 'asset';
export const pmsAccountCode = (key: string) => `PMS-${key.replace(/[A-Z]/g, c => `-${c}`).toUpperCase()}`;
const schema = z.object({
  chartId: z.string().min(1), accounts: z.record(z.string(),z.string()).default({}),
  taxBps: z.number().int().min(0).max(10000), serviceBps: z.number().int().min(0).max(10000),
  taxInclusive: z.boolean(), advanceTax: z.boolean(), financeReviewed: z.literal(true),
}).strict();
/** Called inside the PMS owner transaction; approval remains a separate command. */
export async function preparePmsAccounting(db: SqlDatabase, actor: WorkContext, s: Snapshot, input: unknown) {
  const v = schema.parse(input);
  if (!await nativeFinanceLockEffect('finance_lock_charts_thb_rows', [v.chartId,actor.companyId], db).first())
    throw new ApiError(422,'PMS_CHART_INVALID',"Select this company's active THB chart.");
  if (Object.keys(v.accounts).some(k => !pmsAccountKeys.includes(k as typeof pmsAccountKeys[number])))
    throw new ApiError(422,'PMS_ACCOUNT_INVALID','Choose known PMS account categories.');
  const accounts = {} as Snapshot['property']['config']['accounts'];
  for (const key of pmsAccountKeys) {
    const category = pmsAccountCategory(key), code = pmsAccountCode(key);
    const selected = v.accounts[key];
    const existing = await nativeFinanceLockEffect(selected?'finance_lock_accounts_id_rows':'finance_lock_accounts_code_rows', [selected || code,v.chartId,actor.companyId], db).first<{id:string;category:string;currency:string;status:string}>();
    if (selected || existing) {
      if (!existing || existing.category !== category || existing.currency !== 'THB' || existing.status !== 'active')
        throw new ApiError(422,'PMS_ACCOUNT_INVALID',`Review the ${key} mapping in Finance; its category and currency must match.`);
      accounts[key] = existing.id;
    } else {
      const id = randomUUID(), now = Date.now();
      await financeHotelAccount(db).create({ id, companyId: actor.companyId, chartId: v.chartId, code, name: `Hotel ${key}`, category, isControl: key==='bank'?1:0, controlKind: key==='bank'?'bank':'none', now });
      accounts[key] = id;
    }
  }
  void s;
  return {chartId:v.chartId,accounts,taxBps:v.taxBps,serviceBps:v.serviceBps,taxInclusive:v.taxInclusive,advanceTax:v.advanceTax};
}
