import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { HoldingDirectoryPerson } from '@erpx/organization-server/public/holding-people-directory';
import { type PersonRow, type DirectorySelection, type DirectorySelectionRecord,type SelectedPersonRow, archivedScope } from '@erpx/people-payroll-server/domain/directory-projection';
import type { Clock } from '@erpx/platform-shared-server/index';
export interface DirectoryProjectionRepository {
    readDirectoryFacts1(assignmentId: string, userId: string, role: string, companyId: string, assignmentScope: WorkContext["assignmentScope"], now: number, now2: number): Promise<Record<string, unknown> | null>;
    readDirectoryFacts7(value: (string | null)[]): Promise<{
        results: (PersonRow)[];
    }>;
    readDirectoryFacts8(id: string): Promise<SelectedPersonRow | null>;
    readDirectoryFacts9(value: (string | null)[], id: string): Promise<SelectedPersonRow | null>;
    readDirectoryFacts10(id: string): Promise<DirectorySelectionRecord | null>;
    readDirectoryFacts11(id: string): Promise<DirectorySelectionRecord | null>;
    readDirectoryFacts12(id: string): Promise<DirectorySelectionRecord | null>;
    readDirectoryFacts13(id: string, kind: "branch" | "department" | "team", kind2: "branch" | "department" | "team"): Promise<DirectorySelectionRecord | null>;
}
export function createDirectoryProjectionApplication(ports: {
    repository: DirectoryProjectionRepository;
    clock: Clock;
}) {
    const repository = ports.repository;
    async function directoryAssignmentActive(actor: WorkContext) {
        const now = ports.clock.now();
        return !!await repository.readDirectoryFacts1(actor.assignmentId, actor.userId, actor.role, actor.companyId, actor.assignmentScope, now, now);
    }
    async function readArchivedPeopleDirectory(actor: WorkContext): Promise<HoldingDirectoryPerson[]> {
        const result = await repository.readDirectoryFacts7(archivedScope(actor));
        return result.results.map(row => ({
            id: row.engagement_id || `archived:${row.person_id}`, userId: row.user_id,
            personId: row.person_id, engagementId: row.engagement_id,
            companyId: row.company_id, branchId: row.branch_id, departmentId: row.department_id,
            positionId: row.position_id, legalName: row.legal_name, jobTitle: row.job_title,
            workEmail: row.work_email, workPhone: row.work_phone,
        }));
    }
    async function readDirectorySelection(actor: WorkContext, selection: DirectorySelection, includeArchived: boolean): Promise<DirectorySelectionRecord | null> {
        if (selection.kind === "person") {
            let person = await repository.readDirectoryFacts8(selection.id);
            if (!person && includeArchived) {
                person = await repository.readDirectoryFacts9(archivedScope(actor), selection.id);
            }
            return person ? { companyId: person.company_id, person: {
                    id: person.engagement_id, personId: person.person_id,
                    engagementId: person.engagement_id, companyId: person.company_id,
                } } : null;
        }
        if (selection.kind === "company" || selection.kind === "unassigned") {
            return repository.readDirectoryFacts10(selection.id);
        }
        if (selection.kind === "position") {
            return repository.readDirectoryFacts11(selection.id);
        }
        if (selection.kind === "level") {
            return repository.readDirectoryFacts12(selection.id);
        }
        return repository.readDirectoryFacts13(selection.id, selection.kind, selection.kind);
    }
    return { directoryAssignmentActive, readArchivedPeopleDirectory, readDirectorySelection };
}
