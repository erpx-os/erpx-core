import "server-only";
import { createHash } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { previewLifecycle, saveLifecycle } from "@erpx/people-payroll-server/adapters/people-lifecycle";
import { replayCommand } from "@erpx/workflow-server/public/commands";
import { nativePpLedgerCommit } from './native-people-payroll-commit';
import { isTransactionalSqlDatabase, type SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { peoplePlacementBatchFacts } from '@erpx/organization-server/public/people-placement-batch-facts';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import { type PlacementBatchInput } from '@erpx/people-payroll-server/domain/people-placement-batch';
import { createPeoplePlacementBatchApplication, type PeoplePlacementBatchPorts } from '@erpx/people-payroll-server/application/people-placement-batch';
export {placementBatchInput} from "@erpx/people-payroll-server/domain/people-placement-batch";
function context(database: SqlDatabase): PeoplePlacementBatchPorts<SqlStatement> {
    return { repository: { currentEmployees(companyId: string) {
                return nativePeoplePayrollReadAll<{
                    engagement_id: string;
                    person_id: string;
                    status: string;
                    position_id: string | null;
                }>('people_payroll_rd_placement_current_employees', [companyId], database);
            }, activePositions(...args) { return peoplePlacementBatchFacts(database).activePositions(...args); } }, authorize: requirePermission, hash: value => createHash('sha256').update(value).digest('hex'), commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpLedgerCommit(database, ...args) }, preview: (...args) => fromNative(() => previewLifecycle(database, ...args)), save: (...args) => fromNative(() => saveLifecycle(database, ...args)), transaction: run => {
            if (!isTransactionalSqlDatabase(database))
                throw new Error('PAYROLL_TRANSACTION_REQUIRED');
            return database.transaction(tx => run(context(tx)));
        } };
}
async function fromNative<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function previewPlacementBatch(db: SqlDatabase, actor: WorkContext, input: PlacementBatchInput) { return invoke(() => createPeoplePlacementBatchApplication(context(db)).previewPlacementBatch(actor, input)); }
export async function submitPlacementBatch(db: PostgresDatabase, actor: WorkContext, input: PlacementBatchInput, token: string, key: string) { return invoke(() => createPeoplePlacementBatchApplication(context(db)).submitPlacementBatch(actor, input, token, key)); }
