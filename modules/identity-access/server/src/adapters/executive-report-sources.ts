import {identitySnapshotSources as peoplepayrollSnapshotSources} from '@erpx/people-payroll-server/public/identity-snapshot-sources';
const peoplepayrollSources=peoplepayrollSnapshotSources();
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { type PreviewAssignmentRow } from '@erpx/platform-runtime-server/public/executive/report-contract';
import { executeNativeAll, executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityAssertion, planIdentityControlRead } from './native-control-read-plan';

export function executiveReportSources(database: SqlDatabase) {
    return { async readRecipientPreviewAssignmentsRows(companyId: string, recipientId: string, now: number, now2: number, now3: number, now4: number) {
            return executeNativeAll<PreviewAssignmentRow>(database, await planIdentityControlRead('pc_exec_recipient_preview_assignments', [companyId, recipientId, now, now2, now3, now4]));
        }, async readRecipientPreviewAssignmentsCurrentRows(companyId: string, recipientId: string, now: number) {
            return executeNativeAll<{ assignment_id: string }>(database, await planIdentityControlRead('pc_exec_recipient_active_contexts', [companyId, recipientId, now]));
        }, async readRecipientPreviewContextActiveContext(companyId: string, recipientId: string, assignmentId: string, now: number) {
            return executeNativeFirst<{ session_id: string; revision: number; assignment_version: number }>(database, await planIdentityControlRead('pc_exec_recipient_context', [companyId, recipientId, assignmentId, now]));
        }, async readOwnershipCandidatesActiveContexts(companyId: string, now: number, value: string[], rows: (PreviewAssignmentRow & {
            user_id: string;
            legal_name: string;
        })[]) {
            return executeNativeAll<{
                assignment_id: string;
            }>(database, await planIdentityControlRead('pc_exec_active_context_assignments_json', [companyId, now, JSON.stringify(value)]));
        }, guard33(key: string, value: "transfer-target", id: string, companyId: string, userId: string, role: string, value2: number, assignmentScope: import("@erpx/identity-access-server/public/authorization").AssignmentScopeKind, scopeNodeId: string | null, now: number, now2: number, now3: number, now4: number, value3: number, value4: number, assignmentScope2: import("@erpx/identity-access-server/public/authorization").AssignmentScopeKind) { return planIdentityAssertion(database, key, value, 'pc_exec_report_target_guard', [id, companyId, userId, role, value2, assignmentScope, scopeNodeId, now, now2, now3, now4, value3, value4, assignmentScope2]); } };
}
