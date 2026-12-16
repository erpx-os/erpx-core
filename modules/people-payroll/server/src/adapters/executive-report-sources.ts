import {peoplePayrollFinalOwnerProjections as identityaccessFinalOwnerProjections} from "@erpx/identity-access-server/public/people-payroll-final-owner-projections";
const identityaccessFinalSources=identityaccessFinalOwnerProjections();
import {peoplePayrollFinalOwnerProjections as organizationFinalOwnerProjections} from "@erpx/organization-server/public/people-payroll-final-owner-projections";
const organizationFinalSources=organizationFinalOwnerProjections();
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import { type PreviewAssignmentRow } from '@erpx/platform-runtime-server/public/executive/report-contract';
import { execPreviewAssignment, execReportAccess } from './pp-read-tail-r69-native';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
export function executiveReportSources(database: SqlDatabase) {
    return { readReportAccessEffect(companyId: string, userId: string) { return execReportAccess(database, companyId, userId); }, readReportLibraryAccessSetup(now: number, now2: number, now3: number, companyId: string) { return nativePeoplePayrollReadAll<{ id: string; name: string; level: number; ready: boolean }>('people_payroll_rd_exec_library_access',[now,now2,now3,companyId],database);
        }, readRecipientsEffect(companyId: string, userId: string, q: string, now: number, now2: number, now3: number, now4: number) { return nativePeoplePayrollReadAll<{ id: string; name: string }>('people_payroll_rd_exec_recipients',[companyId,userId,q,now,now2,now3,now4],database);
        }, readActiveShareRecipientEffect(companyId: string, recipientId: string, now: number, now2: number, now3: number, now4: number) { return nativePeoplePayrollReadAll<{ legal_name: string }>('people_payroll_rd_exec_active_share',[companyId,recipientId,now,now2,now3,now4],database).then(result=>result.results[0]);
        }, guard21(key: string, value: "share-recipient", recipientId: string, companyId: string, now: number, companyId2: string, recipientId2: string, now2: number, now3: number, now4: number) { return nativePpGuard("pp_guard_exec_share_recipient", key, value, [recipientId, companyId, now, companyId2, recipientId2, now2, now3, now4 ]); }, readRecipientPreviewAssignmentsEffect(companyId: string, recipientId: string, now: number) {
            return execPreviewAssignment(database, companyId, recipientId, now);
        }, readRecipientPreviewContextRecipient(companyId: string, recipientId: string) { return nativePeoplePayrollReadAll<{ legal_name: string }>('people_payroll_rd_exec_active_person',[companyId,recipientId],database).then(result=>result.results[0]);
        }, readOwnershipCandidatesRows(companyId: string, userId: string, now: number, now2: number, now3: number, now4: number) { return nativePeoplePayrollReadAll<PreviewAssignmentRow & { user_id: string; legal_name: string }>('people_payroll_rd_exec_ownership_candidates',[companyId,userId,now,now2,now3,now4],database);
        } };
}
