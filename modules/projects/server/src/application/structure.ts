import { samePerson } from "@erpx/platform-contracts/iam";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { hasModuleAccess } from '@erpx/platform-catalogue/module-access';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { StaffPerson } from '@erpx/operations-server/public/staff-policy';
import { BusinessRuleError, type Clock } from '@erpx/platform-shared-server/index';
import type { Project } from '@erpx/projects-server/domain/graph';
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
export interface ProjectStructureRepository {
    currentProjectAuthority(assignmentId: string, companyId: string, userId: string, role: string, now: number, now2: number): Promise<Record<string, unknown> | null>;
    handoffProject(id: string, companyId: string): Promise<{
        project_id: string;
    } | null>;
    currentWorkAuthority(assignmentId: string, companyId: string, userId: string, role: string, now: number, now2: number): Promise<Record<string, unknown> | null>;
    handoffWork(companyId: string, userId: string, userId2: string, userId3: string, userId4: string): Promise<{
        results: {
            id: string;
            version: number;
            project_id: string;
            recipient_id: string;
            prepared_by: string;
            status: string;
            prepared_at: number;
            decided_at: number | null;
            title: string;
            lifecycle_status: string;
        }[];
    }>;
}
interface ProjectStructurePorts {
    repository: ProjectStructureRepository;
    clock: Clock;
    requirePermission(actor: WorkContext, permission: string): WorkContext;
    activeStaff(companyId: string, userId: string): Promise<StaffPerson>;
    getProject(actor: WorkContext, id: string): Promise<Project>;
}
export function createProjectStructureApplication(ports: ProjectStructurePorts) {
    const r = ports.repository;
    function access(a: WorkContext, write = false) { ports.requirePermission(a, write ? 'records.write' : 'records.read'); if (!hasModuleAccess(a.modules, 'projects'))
        throw new BusinessRuleError(403, 'MODULE_FORBIDDEN', 'Your current role cannot access Projects.'); }
    async function project(a: WorkContext, projectId: string) {
        access(a);
        const current = await r.currentProjectAuthority(a.assignmentId, a.companyId, a.userId, a.role, ports.clock.now(), ports.clock.now());
        if (!current)
            throw new BusinessRuleError(404, 'PROJECT_NOT_FOUND', 'Project not found in the current role.');
        await ports.activeStaff(a.companyId, a.userId);
        return await ports.getProject(a, projectId) as Project;
    }
    async function projectHandoffTarget(a: WorkContext, id: string) {
        const source = await r.handoffProject(id, a.companyId);
        if (!source)
            throw new BusinessRuleError(404, 'PROJECT_HANDOFF_NOT_FOUND', 'Project handoff not found.');
        await project(a, source.project_id);
        return `/projects/${encodeURIComponent(source.project_id)}#project-structure`;
    }
    async function projectHandoffWork(a: WorkContext): Promise<WorkItem[]> {
        if (!hasPermission(a, 'records.read') || !hasModuleAccess(a.modules, 'projects'))
            return [];
        const current = await r.currentWorkAuthority(a.assignmentId, a.companyId, a.userId, a.role, ports.clock.now(), ports.clock.now());
        if (!current)
            return [];
        const rows = (await r.handoffWork(a.companyId, a.userId, a.userId, a.userId, a.userId)).results;
        return rows.map(row => {
            const canAct = row.status === 'pending' && row.lifecycle_status === 'handoff_pending' && samePerson(a, row.recipient_id) && !samePerson(a, row.prepared_by) && hasPermission(a, 'records.write'), href = `/projects/${encodeURIComponent(row.project_id)}#project-structure`;
            return { id: row.id, type: 'project_handoff', source: { kind: 'project_handoff', id: row.id, version: row.version, label: 'Project handoff', href }, title: row.title, detail: `Project handoff · ${row.status}`, href, status: row.status, updatedAt: row.decided_at ?? row.prepared_at, queue: row.status !== 'pending' ? 'completed' : canAct ? 'todo' : 'waiting', canAct, actionKind: 'approval', nextAction: canAct ? 'Review completed project and accept or request correction' : 'Await independent receiving review', responsibleQueue: 'Receiving project member', relationships: [samePerson(a, row.recipient_id) ? 'approval' : 'requested'] };
        });
    }
    return { projectHandoffTarget, projectHandoffWork, access };
}
