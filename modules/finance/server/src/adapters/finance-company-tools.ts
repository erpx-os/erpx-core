import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { createCompanyTools } from '@erpx/finance-server/application/company-tools';
import type { FinanceTool, FinanceToolInput, CompanyTool, SetCompanyToolResult } from '@erpx/finance-server/domain/company-tools';
export { financeToolSchema } from '@erpx/finance-server/domain/company-tools';
export type { FinanceTool } from '@erpx/finance-server/domain/company-tools';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { holdingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { requirePermission } from '@erpx/identity-access-server/public/iam-permissions';
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {nativeFinanceCommit} from '@erpx/finance-ui/public/native/native-finance-owner-envelope';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
export async function financeCompanyTools(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>companyToolService(db).financeCompanyTools(actor),"finance.accounting",true); }
export async function requireFinanceTool(db: SqlDatabase, companyId: string, tool: FinanceTool) { return companyToolService(db).requireFinanceTool(companyId, tool); }
export async function setFinanceCompanyTool(actor: WorkContext, input: FinanceToolInput, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.tool.set",purpose:input.enabled?"new-work":"settle-existing",capability:["instruments","group_reporting"].includes(input.tool)?"finance.advanced":"finance.accounting"},tx=>companyToolService(tx).setFinanceCompanyTool(actor,input,key)); }
function companyToolService(provided?: SqlDatabase) { let pending: Promise<SqlDatabase> | undefined; const db = (actor: WorkContext) => provided ? Promise.resolve(provided) : pending ??= holdingResources(actor.holdingId).then(r => r.write); return createCompanyTools({ error: (...args) => new ApiError(...args), permission: requirePermission, ready: async (actor) => { await db(actor); }, now: Date.now, rows: async (actor) => (await nativeFinanceReadAll<CompanyTool>('finance_rd_company_tool_list',[actor.companyId],await db(actor))).results, enabled: async (companyId, tool) => { if (!provided)
        throw new Error('Company tool eligibility requires its supplied database'); return !!await nativeFinanceReadFirst('finance_rd_company_tool_enabled',[companyId,tool],provided); }, replay: async (actor, key, operation, id, input) => replayCommand<SetCompanyToolResult>(await db(actor), actor, key, operation, id, input), commit: async ({ actor, input, key, id, operation, version, now, result }) => { const write = await db(actor); return nativeFinanceCommit(write, actor, key, operation, input, id, version, result, 'collab_finance_company_tool_set', [actor.companyId, input.tool, input.enabled ? 1 : 0, version, actor.userId, input.reason, now], [nativeFinanceGuard('finance_guard_company_tool_version', key, 'tool-version', [actor.companyId, input.tool, input.expectedVersion])]); } }); }
