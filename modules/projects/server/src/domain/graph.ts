import type { ProjectRow } from "@erpx/projects-server/domain/staff-projects";
import type { ProjectMilestoneRow } from "@erpx/projects-server/domain/milestones";
export type Project = ProjectRow & {
    lifecycle_status: 'active' | 'handoff_pending' | 'completed' | 'cancelled';
};
export type GraphTask = {
    id: string;
    title: string;
    state: string;
    version: number;
    assignee_user_id: string;
    milestone_id: string | null;
    binding_version: number | null;
};
type Actual = {
    id: string;
    milestone_id: string;
    source_kind: 'work_log' | 'cost_allocation';
    source_id: string;
    source_version: number;
    minutes: number | null;
    amount_minor: number | null;
    currency: string | null;
    user_id: string | null;
    current_source_version: number;
    source_state: string;
    journal_status: string | null;
    journal_id: string | null;
};
type GraphPackage = ProjectMilestoneRow & {
    wbs: string;
    depth: number;
    tasks: GraphTask[];
    approvedMinutes: number;
    costByCurrency: Record<string, string>;
};
export type ProjectGraph = {
    project: Project;
    packages: GraphPackage[];
    tasks: GraphTask[];
    actuals: Actual[];
    edges: {
        from: string;
        to: string;
        kind: 'contains' | 'requires' | 'task';
    }[];
    unassignedTasks: GraphTask[];
    canReadCosts: boolean;
    isProjectOwner: boolean;
    totals: {
        approvedMinutes: number;
        costByCurrency: Record<string, string>;
    };
};
