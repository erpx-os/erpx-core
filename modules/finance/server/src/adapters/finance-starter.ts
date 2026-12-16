import { withFinanceConfigurationCommand } from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceStarter } from '@erpx/collaboration-server/public/native/native-finance-starter';
import 'server-only';
import {nativeFinanceGuard,nativeFinanceReadFirst} from './native-finance-read';
import { z } from 'zod';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { requirePermission } from '@erpx/identity-access-server/public/iam-permissions';
import { financeSetupCandidates, financeSetupIndependent } from '@erpx/identity-access-server/public/finance-setup-sources';
import { lockFinanceStarterCompany, financeStarterOrganizationNodes } from '@erpx/organization-server/public/finance-starter-sources';
import { holdingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { financeTransaction } from '@erpx/finance-server/public/finance-transactions';
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {nativeFinanceCommandCommit} from '@erpx/finance-ui/public/native/native-finance-owner-envelope';
import { requireFinanceMoneyScale } from '@erpx/finance-server/public/finance-money-policy';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { createFinanceStarterService } from '@erpx/finance-server/application/starter';
import { financeStarterSchema } from '@erpx/finance-server/domain/starter';
export { financeStarterSchema } from '@erpx/finance-server/domain/starter';
export async function financeSetupAuthority(db: SqlDatabase, companyId: string) { return nativeStarter(db).financeSetupAuthority(companyId); }
export async function createFinanceStarter(actor: WorkContext, raw: z.input<typeof financeStarterSchema>, key: string) { return withFinanceConfigurationCommand(actor,{key,operation:"finance.starter.create",purpose:"new-work"},tx=>nativeStarter(tx).createFinanceStarter(actor,raw,key)); }
function nativeStarter(provided?: SqlDatabase) { let pending: Promise<SqlDatabase> | undefined, owned: SqlDatabase | undefined; const database = () => owned ? Promise.resolve(owned) : provided ? Promise.resolve(provided) : pending!; return createFinanceStarterService({ error: (...args) => new ApiError(...args), permission: requirePermission, ready: async (actor) => { if (!provided)
        await (pending ??= holdingResources(actor.holdingId).then(r => r.write)); }, now: Date.now, transaction: async <Result>(work: () => Promise<Result>) => provided ? work() : financeTransaction(await database(), async (tx) => { owned = tx; try {
        return await work();
    }
    finally {
        owned = undefined;
    } }), uniqueConflict: error => { const databaseError = error instanceof ApiError ? error.cause : error; return databaseError instanceof Error && 'code' in databaseError && databaseError.code === '23505'; }, replay: async (actor, key, op, id, input) => replayCommand(await database(), actor, key, op, id, input), requireMoneyScale: async (actor) => { await requireFinanceMoneyScale(await database(), actor.companyId, 'THB'); }, company: async (actor) => lockFinanceStarterCompany(await database(), actor.companyId), existingChart: async (actor) => !!await nativeFinanceReadFirst('finance_rd_starter_chart_exists',[actor.companyId],await database()), overlappingPeriod: async (actor, start, end) => !!await nativeFinanceReadFirst('finance_rd_starter_overlapping_period',[actor.companyId,end,start],await database()), organizationNodes: async (actor) => financeStarterOrganizationNodes(await database(), actor.companyId), candidates: async (company, now) => financeSetupCandidates(await database(), company, now), independent: async (company, preparers, approvers) => financeSetupIndependent(await database(), company, preparers, approvers), commit: async ({ actor, input, key, id, op, plan, now }) => { const db = await database(), statements = [nativeFinanceGuard('finance_guard_starter_chart_absent', key, 'no-existing-chart', [actor.companyId]), await nativeFinanceStarter(db, actor.companyId).chart([id, actor.companyId, input.name, actor.userId, now, now]), ...await Promise.all(plan.accounts.map(async a => await nativeFinanceStarter(db, actor.companyId).account([a.id, id, actor.companyId, a.code, a.name, a.category, a.isControl, a.controlKind, now, now]))), await nativeFinanceStarter(db, actor.companyId).period([plan.periodId, actor.companyId, input.firstMonth, plan.start, plan.end, now])]; for (const dimension of plan.dimensions) {
        statements.push(await nativeFinanceStarter(db, actor.companyId).dimension([dimension.id, actor.companyId, dimension.code, dimension.name, actor.userId, now]));
        for (const value of dimension.values)
            statements.push(await nativeFinanceStarter(db, actor.companyId).dimensionValue([value.id, actor.companyId, dimension.id, value.code, value.name, now]));
    } return nativeFinanceCommandCommit(db, actor, key, op, input, id, 1, { id, periodId: plan.periodId, currency: 'THB', preset: input.preset, version: 1, accountCount: plan.accounts.length, policyReviewRequired: true }, statements); } }); }
