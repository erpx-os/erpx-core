import { samePerson } from "@erpx/platform-contracts/iam";
import { z } from "zod";
import type { TaskSource } from "@erpx/collaboration-server/public/social-task";
import type { RecordScope, StaffActor } from "@erpx/operations-server/public/staff-policy";
import type { getProject } from "@erpx/projects-server/public/staff-projects";
import type {readablePost} from '@erpx/collaboration-server/public/social-source';
import type { taskSourceStatements } from "@erpx/collaboration-server/public/social-task";
import type {approvalView} from '@erpx/workflow-server/public/approval-planning';
import type {closeApprovals} from '@erpx/workflow-server/public/approval-planning';
import type {taskRoute} from '@erpx/workflow-server/public/approval-planning';
import type { activeStaff } from "@erpx/operations-server/public/staff-policy";
import type { staffGuard } from "@erpx/operations-server/public/staff-policy";
import type { notification } from "@erpx/operations-server/public/staff-policy";
import { taskFieldsSchema, taskSchema, type TaskRow, isOrdinaryTask, type TaskDetail, canConfigureTask, canAttachTask, isActiveDelegate, type TaskWorkState } from '@erpx/operations-server/domain/staff-tasks';
import { BusinessRuleError, type Clock, type IdentifierSource } from '@erpx/platform-shared-server/index';
import type { OperationsCommands } from '@erpx/operations-server/domain/commands';
type Tail<Value extends unknown[]> = Value extends [
    unknown,
    ...infer Rest
] ? Rest : never;
type PortResult<Value, Effect> = Value extends Promise<infer Result> ? Promise<PortResult<Result, Effect>> : Value extends {
    bind(...args: never[]): unknown;
    run(): unknown;
} ? Effect : Value extends (...args: never[]) => unknown ? Value : Value extends readonly unknown[] ? {
    [Index in keyof Value]: PortResult<Value[Index], Effect>;
} : Value extends object ? {
    [Key in keyof Value]: PortResult<Value[Key], Effect>;
} : Value;
export interface StaffTasksRepository<Effect> {
    readListTasksRows(companyId: string, userId: string, userId2: string, userId3: string, userId4: string, userId5: string, userId6: string, userId7: string, userId8: string, value: string | null, value2: string | null): Promise<{
        results: (TaskRow)[];
    }>;
    readGetTaskRow(id: string, companyId: string, userId: string, userId2: string, userId3: string, userId4: string, userId5: string, userId6: string, userId7: string, userId8: string): Promise<TaskRow | null>;
    guard3(key: string, step: string, id: string, version: number, companyId: string, value: string[]): Effect;
    guard11(key: string, value: "task-configure", id: string, companyId: string, userId: string, userId2: string): Effect;
    guard12(key: string, value: "task-version", id: string, version: number, states: string[]): Effect;
    guard13(key: string, value: "task-project", projectId: string, companyId: string, userId: string, userId2: string): Effect;
    stageSaveTaskEffect(title: string, description: string, assigneeUserId: string, dueAt: number | null, projectId: string | null, value: string, value2: string, nextState: "ready" | "draft", value3: 0 | 1, now: number, recordId: string): Effect;
    stageSaveTaskEffect2(recordId: string, companyId: string, branch_id: string | null, department_id: string | null, title: string, description: string, userId: string, assigneeUserId: string, dueAt: number | null, projectId: string | null, value: string, value2: string, nextState: "ready" | "draft", now: number, now2: number): Effect;
    readTaskDetailAttachments(id: string): Promise<{
        results: (TaskDetail["attachments"][number])[];
    }>;
    readTaskDetailDelegationHistory(companyId: string, id: string): Promise<{
        results: (TaskDetail["delegationHistory"][number])[];
    }>;
}
interface StaffTasksPorts<Effect> {
    repository: StaffTasksRepository<Effect>;
    clock: Clock;
    identifiers: IdentifierSource;
    commands: OperationsCommands<Effect>;
    prepare(holdingId: string): Promise<void>;
    production: boolean;
    batch(effects: Effect[]): Promise<unknown>;
    policyRead<Result>(key: string, read: () => Promise<Result>): Promise<Result>;
    policyNow(): number;
    getProject(...args: Tail<Parameters<typeof getProject>>): PortResult<ReturnType<typeof getProject>, Effect>;
    readablePost(...args: Tail<Parameters<typeof readablePost>>): PortResult<ReturnType<typeof readablePost>, Effect>;
    taskSourceStatements(...args: Tail<Parameters<typeof taskSourceStatements>>): PortResult<ReturnType<typeof taskSourceStatements>, Effect>;
    approvalView(...args: Tail<Parameters<typeof approvalView>>): PortResult<ReturnType<typeof approvalView>, Effect>;
    closeApprovals(...args: Tail<Parameters<typeof closeApprovals>>): PortResult<ReturnType<typeof closeApprovals>, Effect>;
    taskRoute(...args: Tail<Parameters<typeof taskRoute>>): PortResult<ReturnType<typeof taskRoute>, Effect>;
    activeStaff(...args: Tail<Parameters<typeof activeStaff>>): PortResult<ReturnType<typeof activeStaff>, Effect>;
    staffGuard(...args: Tail<Parameters<typeof staffGuard>>): PortResult<ReturnType<typeof staffGuard>, Effect>;
    notification(...args: Tail<Parameters<typeof notification>>): PortResult<ReturnType<typeof notification>, Effect>;
}
export function createStaffTasksApplication<Effect>(ports: StaffTasksPorts<Effect>) {
    const r = ports.repository;
    const scope = (record: RecordScope) => ({ companyId: record.company_id, branchId: record.branch_id, departmentId: record.department_id });
    async function listTasks(actor: StaffActor, projectId?: string) {
        const rows = await r.readListTasksRows(actor.companyId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, projectId ?? null, projectId ?? null);
        const visible: TaskRow[] = [];
        for (const row of rows.results) {
            try {
                if (row.source_post_id)
                    await ports.readablePost(actor, row.source_post_id);
                visible.push(row);
            }
            catch (e) {
                if (!(e instanceof BusinessRuleError) || e.status !== 404)
                    throw e;
            }
        }
        return visible;
    }
    const{getTask,taskSourceReadGuard,taskWorkState}=createStaffTaskRead(ports);

    function configurationGuard(key: string, actor: StaffActor, task: TaskRow) {
        return r.guard11(key, "task-configure", task.id, actor.companyId, actor.userId, actor.userId);
    }
    function taskVersionGuard(key: string, id: string, version: number, states: string[]) {
        return r.guard12(key, "task-version", id, version, states);
    }
    async function validateTaskConfiguration(actor: StaffActor, input: z.infer<typeof taskFieldsSchema>, creator = actor.userId, serviceTask = false) {
        const staff = await ports.activeStaff(actor.companyId, input.assigneeUserId);
        if (input.projectId)
            await ports.getProject(actor, input.projectId);
        const recordScope: RecordScope = {
            company_id: actor.companyId,
            branch_id: staff.branch_id,
            department_id: staff.department_id,
        };
        for (const [phase, list] of [
            ["start", input.startApprovers],
            ["completion", input.completionApprovers],
        ] as const) {
            const route = await ports.taskRoute(recordScope, creator, input.assigneeUserId, phase, list, serviceTask);
            if (route.blockedReason)
                throw new BusinessRuleError(422, "TASK_ROUTE_INVALID", route.blockedReason);
        }
    }
    function configGuards(key: string, actor: StaffActor, input: z.infer<typeof taskFieldsSchema>) {
        return [
            ...[
                ...new Set([
                    input.assigneeUserId,
                    ...input.startApprovers,
                    ...input.completionApprovers,
                ]),
            ].map((user, i) => ports.staffGuard(key, actor.companyId, user, `config-user-${i}`)),
            ...(input.projectId
                ? [
                    r.guard13(key, "task-project", input.projectId, actor.companyId, actor.userId, actor.userId),
                ]
                : []),
        ];
    }
    async function saveTask(actor: StaffActor, id: string | null, input: z.infer<typeof taskSchema>, key: string, revision = false, source?: TaskSource) {
        const recordId = id ?? (source ? `task-post-${source.postId}` : `task-${key}`), operation = revision ? "task.revise" : id ? "task.update" : "task.create";
        const commandInput = source ? { ...input, source } : input;
        const prior = await ports.commands.replay<{
            id: string;
            state: string;
            version: number;
        }>(actor, key, operation, recordId, commandInput);
        if (prior)
            return prior;
        const sourceSteps = await ports.taskSourceStatements(actor, key, recordId, [input.assigneeUserId, ...input.startApprovers, ...input.completionApprovers], source, input.projectId);
        const staff = await ports.activeStaff(actor.companyId, actor.userId), current = id ? await getTask(actor, id) : null;
        if (current && !canConfigureTask(actor, current))
            throw new BusinessRuleError(403, "TASK_CREATOR_REQUIRED", "The creator or project owner manages task configuration.");
        const ordinary = input.startApprovers.length + input.completionApprovers.length === 0;
        const wasReviewed = current &&
            (JSON.parse(current.start_approvers_json) as string[]).length +
                (JSON.parse(current.completion_approvers_json) as string[]).length > 0;
        if (wasReviewed && ordinary)
            throw new BusinessRuleError(422, "TASK_REVIEW_REQUIRED", "A reviewed task must keep at least one approval step.");
        if (revision && !ordinary && !input.reason.trim())
            throw new BusinessRuleError(422, "REVISION_REASON_REQUIRED", "Explain the material revision; approvals will restart.");
        await validateTaskConfiguration(actor, input, current?.creator_user_id ?? actor.userId, !!(source || current?.source_post_id));
        const nextState = ordinary ? "ready" : "draft";
        const dueAt = input.dueAt ? Date.parse(input.dueAt) : null;
        const now = ports.clock.now(), version = current ? input.expectedVersion + 1 : 1;
        return ports.commands.commit(actor, key, operation, commandInput, recordId, version, { id: recordId, state: nextState, version }, await Promise.all([
            ports.staffGuard(key, actor.companyId, actor.userId),
            ...configGuards(key, actor, input),
            ...(current
                ? [
                    configurationGuard(key, actor, current),
                    taskVersionGuard(key, recordId, input.expectedVersion, revision
                        ? [
                            "draft",
                            "start_approval",
                            "ready",
                            "in_progress",
                            "completion_approval",
                            "rework",
                        ]
                        : ["draft"]),
                ]
                : []),
            ...(revision
                ? ports.closeApprovals(key, "task", recordId, actor.userId, "revise", input.reason, input.expectedVersion)
                : []),
            current
                ? r.stageSaveTaskEffect(input.title, input.description, input.assigneeUserId, dueAt, input.projectId, JSON.stringify(input.startApprovers), JSON.stringify(input.completionApprovers), nextState, revision ? 1 : 0, now, recordId)
                : r.stageSaveTaskEffect2(recordId, actor.companyId, staff.branch_id, staff.department_id, input.title, input.description, actor.userId, input.assigneeUserId, dueAt, input.projectId, JSON.stringify(input.startApprovers), JSON.stringify(input.completionApprovers), nextState, now, now),
            ...sourceSteps,
            await ports.notification(current ?? staff, input.assigneeUserId, "task", recordId, version, revision ? "Task revised; approvals restart" : "Task assigned to you"),
        ]), scope(current ?? staff));
    }

    async function taskDetail(actor: StaffActor, id: string): Promise<TaskDetail> {
        const task = await getTask(actor, id), work = await taskWorkState(actor, task);
        const attachments = (await r.readTaskDetailAttachments(id)).results;
        const delegation = task.active_delegation_id
            ? {
                id: task.active_delegation_id,
                delegate_user_id: task.active_delegate_user_id!,
                delegate_name: task.active_delegate_name ?? task.active_delegate_user_id!,
                expires_at: Number(task.active_delegate_expires_at),
                reason: task.active_delegate_reason ?? "",
                version: Number(task.active_delegate_version ?? 1),
            }
            : null;
        const delegationHistory = (await r.readTaskDetailDelegationHistory(actor.companyId, id)).results;
        return { task, ...work, delegation, delegationHistory, attachments };
    }
    return { listTasks, getTask, taskSourceReadGuard, canConfigureTask, taskVersionGuard, validateTaskConfiguration, configGuards, saveTask, taskWorkState, taskDetail, canAttachTask };
}

export type StaffTaskReadPorts<Effect>=Pick<StaffTasksPorts<Effect>,'readablePost'|'approvalView'|'taskRoute'>&{repository:Pick<StaffTasksRepository<Effect>,'readGetTaskRow'|'guard3'>};
export function createStaffTaskRead<Effect>(ports:StaffTaskReadPorts<Effect>){const r=ports.repository;async function getTask(actor: StaffActor, id: string) {
        const row = await r.readGetTaskRow(id, actor.companyId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId);
        if (!row)
            throw new BusinessRuleError(404, "TASK_NOT_FOUND", "Task not found.");
        if (row.source_post_id)
            await ports.readablePost(actor, row.source_post_id);
        return row;
    }
function taskSourceReadGuard(actor: StaffActor, id: string, version: number, key: string, step: string) {
        return r.guard3(key, step, id, version, actor.companyId, Array.from({ length: 8 }, () => actor.userId));
    }async function taskWorkState(actor: StaffActor, task: TaskRow): Promise<TaskWorkState> {
        const approval = await ports.approvalView("task", task.id, actor), manage = canConfigureTask(actor, task), assigned = samePerson(actor, task.assignee_user_id) || isActiveDelegate(actor, task);
        let blockedReason = approval.blockedReason ?? task.blocked_reason;
        if (!["completed", "cancelled"].includes(task.state)) {
            const phases: ("start" | "completion")[] = task.state === "draft"
                ? ["start", "completion"]
                : ["ready", "in_progress", "rework", "start_approval"].includes(task.state)
                    ? ["completion"]
                    : [];
            for (const phase of phases) {
                const route = await ports.taskRoute(task, task.creator_user_id, task.assignee_user_id, phase, JSON.parse(phase === "start"
                    ? task.start_approvers_json
                    : task.completion_approvers_json), !!task.source_post_id);
                blockedReason ??= route.blockedReason;
            }
        }
        const permittedActions = [
            ...(assigned && task.state === "ready" && isOrdinaryTask(task) && !blockedReason
                ? ["complete"] : []),
            ...(manage && task.state === "draft"
                ? ["edit", ...(!blockedReason ? ["submit"] : [])]
                : []),
            ...(manage && !["completed", "cancelled"].includes(task.state)
                ? ["revise", "cancel"]
                : []),
            ...(manage && !["completed", "cancelled"].includes(task.state)
                ? ["delegate"]
                : []),
            ...(assigned && task.state === "ready" && !blockedReason ? ["start"] : []),
            ...(assigned && ["in_progress", "rework"].includes(task.state)
                ? ["save-progress", ...(!blockedReason ? ["complete"] : [])]
                : []),
            ...(approval.canDecide ? ["approve", "reject"] : []),
        ];
        return { approval, permittedActions, blockedReason };
    }return{getTask,taskSourceReadGuard,taskWorkState};}
