import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { planIdentityStatement } from './native-control-read-plan';
export function projectStructureSources(db: SqlDatabase) {
    return { async currentProjectAuthority(assignmentId: string, companyId: string, userId: string, role: string, now: number, now2: number) { return planIdentityStatement(db, 'pc_project_current_authority', [assignmentId, companyId, userId, role, now, now2]).first(); },
        async currentWorkAuthority(assignmentId: string, companyId: string, userId: string, role: string, now: number, now2: number) { return planIdentityStatement(db, 'pc_project_current_work_authority', [assignmentId, companyId, userId, role, now, now2]).first(); } };
}
