import { PP_LOCK_HOLDING_TEMPLATE_ROW, PP_LOCK_LIFECYCLE_SETTINGS_ROW, holdingTemplate, holdingTemplatesAdopted, ppLockRows } from './pp-read-tail-r67-native';
import { PP_TX_REPEATABLE_READ_BEGIN, PP_TX_ROLLBACK } from './pp-lock-tail-r68-native';
import { nativePpQuery } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import "server-only";
import { createHash, randomUUID } from "node:crypto";
import { z } from "zod";
import { transactionDatabase, type PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { IamActor } from "@erpx/identity-access-server/public/iam-context";
import { assertCompanyScope } from "@erpx/identity-access-server/public/iam-context";
import { iamCommand } from "@erpx/identity-access-server/public/iam-transactions";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { PoolClient, Pool } from 'pg';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { peopleTemplateAttributes } from '@erpx/identity-access-server/public/people-template-attributes';
import { adoptTemplateInput, type TemplateRow, type SettingsRow } from '@erpx/people-payroll-server/domain/people-templates';
import { createPeopleTemplateApplication, type PeopleTemplateRepository } from '@erpx/people-payroll-server/application/people-templates';
export { adoptTemplateInput } from '@erpx/people-payroll-server/domain/people-templates';
/** Raw pg clients return JSONB columns as text; parse the fields callers consume as objects. */
function parseJsonField(row: Record<string, unknown>, key: string) { const value = row[key]; if (typeof value === 'string') row[key] = JSON.parse(value); }
function parseDefinition<T extends { definition?: unknown }>(rows: T[]): T[] { for (const row of rows) parseJsonField(row, 'definition'); return rows; }
function repository(client: PoolClient | Pool, database: SqlDatabase): PeopleTemplateRepository {
    return { templates(companyId: string, holdingId: string | null) {
            return holdingTemplatesAdopted<TemplateRow>(database, companyId, holdingId).then(result => ({ ...result, rows: parseDefinition(result.rows) }));
        },
        publishedTemplate(id: string, holdingId: string | null) {
            return ppLockRows<TemplateRow>(PP_LOCK_HOLDING_TEMPLATE_ROW, [id, holdingId], database).then(result => ({ rows: parseDefinition(result.rows), rowCount: result.rowCount }));
        },
        updateTemplate(name: string, value: string, now: number, id: string) {
            return nativePpQuery<TemplateRow>('pp_people_templates_stmt_1', [name, value, now, id]);
        },
        insertTemplate(id: string, holdingId: string | null, name: string, value: string, userId: string, now: number) {
            return nativePpQuery<TemplateRow>('pp_people_templates_stmt_2', [
                id,
                holdingId,
                name,
                value,
                userId,
                now,
            ]);
        },
        adoptionTemplate(templateId: string, holdingId: string | null) {
            return holdingTemplate<TemplateRow>(database, templateId, holdingId).then(result => ({ ...result, rows: parseDefinition(result.rows) }));
        },
        settings(companyId: string) {
            return ppLockRows<SettingsRow>(PP_LOCK_LIFECYCLE_SETTINGS_ROW, [companyId], database, companyId).then(result => ({ rows: parseDefinition(result.rows), rowCount: result.rowCount }));
        },
        attributes(...args) { return peopleTemplateAttributes(client as PoolClient).attributes(...args); },
        activeRole(...args) { return peopleTemplateAttributes(client as PoolClient).activeRole(...args); },
        groupReferences(...args) { return peopleTemplateAttributes(client as PoolClient).groupReferences(...args); },
        upsertAttribute(...args) { return peopleTemplateAttributes(client as PoolClient).upsertAttribute(...args); },
        attributeHistory(...args) { return peopleTemplateAttributes(client as PoolClient).attributeHistory(...args); },
        updateSettings(companyId: string, value: string) {
            return nativePpQuery<Record<string, unknown>>('pp_people_templates_stmt_3', [companyId, value]);
        },
        recordAdoption(companyId: string, id: unknown, version: unknown, value: string) {
            return nativePpQuery<Record<string, unknown>>('pp_people_templates_stmt_4', [companyId, id, version, value]);
        } };
}
async function external<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof ApiError)
        throw new BusinessRuleError(error.status, error.code, error.message);
    throw error;
} }
async function exposed<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
function application(db: PostgresDatabase) { return createPeopleTemplateApplication({ repository: repository(db.pool, db), clock: { now: Date.now }, identifiers: { next: randomUUID }, hash: value => createHash('sha256').update(value).digest('hex'), companyScope: assertCompanyScope, authorize: requirePermission, command: (actor, key, operation, input, permission, run) => external(() => iamCommand(db, actor, key, operation, input, permission, c => run(repository(c, transactionDatabase(c))))), preview: async (run) => { const c = await db.pool.connect(); try {
        await ppLockRows(PP_TX_REPEATABLE_READ_BEGIN, [], transactionDatabase(c));
        return await run(repository(c, transactionDatabase(c)));
    }
    finally {
        await ppLockRows(PP_TX_ROLLBACK, [], transactionDatabase(c));
        c.release();
    } } }); }
export async function peopleTemplatesData(db: PostgresDatabase, actor: IamActor) { return exposed(() => application(db).peopleTemplatesData(actor)); }
export async function saveHoldingTemplate(db: PostgresDatabase, actor: IamActor, raw: unknown, key: string) { return exposed(() => application(db).saveHoldingTemplate(actor, raw, key)); }
export async function adoptHoldingTemplate(db: PostgresDatabase, actor: IamActor, input: z.infer<typeof adoptTemplateInput>, key: string, preview: boolean) { return exposed(() => application(db).adoptHoldingTemplate(actor, input, key, preview)); }
