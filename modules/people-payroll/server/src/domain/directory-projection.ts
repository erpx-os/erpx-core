import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { HoldingDirectoryNode } from "@erpx/organization-server/public/holding-people-directory";
type CompanyRow = {
    id: string;
    slug: string;
    display_name: string;
};
export type PersonRow = {
    person_id: string;
    user_id: string | null;
    engagement_id: string;
    company_id: string;
    branch_id: string | null;
    department_id: string | null;
    position_id: string | null;
    legal_name: string;
    job_title: string;
    work_email: string | null;
    work_phone: string | null;
};
export type DirectorySelection = {
    kind: "company" | "branch" | "department" | "team" | "position" | "person" | "level" | "unassigned";
    id: string;
};
export type DirectorySelectionRecord = {
    companyId: string;
    person?: {
        id: string;
        personId: string;
        engagementId: string;
        companyId: string;
    };
};
export const archivedScope = (actor: WorkContext) => [actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId];
export type SelectedPersonRow = {
    person_id: string;
    engagement_id: string;
    company_id: string;
};
