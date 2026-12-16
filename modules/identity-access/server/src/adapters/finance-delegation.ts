import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { loadIamAuthority } from '@erpx/identity-access-server/public/iam-store';
import { planIdentityStatement } from './native-control-read-plan';
type Row = Record<string, string | number | null>;
export async function financeDelegatedAssignment(db: SqlDatabase, actor: WorkContext, now: number) { return planIdentityStatement(db, 'pc_finance_delegated_assignment', [actor.assignmentId, actor.userId, actor.companyId, actor.role, now, now]).first<{
    version: number;
}>(); }
export async function financeDueAssignment(db: SqlDatabase, row: Row, now: number) { return planIdentityStatement(db, 'pc_finance_due_assignment', [row.assignment_id, row.delegated_by, row.company_id, row.role, now, now]).first<{
    version: number;
}>(); }
export async function financeDueAuthority(db: SqlDatabase, row: Row) { return loadIamAuthority(db, String(row.company_id), String(row.delegated_by), String(row.role)); }
