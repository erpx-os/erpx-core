import type { namedRoute } from "@erpx/records-server/public/request-preview";
import { samePerson } from "@erpx/platform-contracts/iam";
import { hasWorkflowPermission } from "@erpx/platform-contracts/permissions";
import { z } from "zod";
import { categoryLabel, type RequestItem } from "@erpx/people-payroll-ui/lib/employee-services";
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
import { quantityMilli } from "@erpx/platform-contracts/commerce-math";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { ApprovalRoute } from "@erpx/operations-server/public/staff-policy";
import type { activeStaff } from "@erpx/operations-server/public/staff-policy";
import type { notification } from "@erpx/operations-server/public/staff-policy";
import type { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";
import type { resourceRequestRoute } from "@erpx/people-payroll-server/public/expense-routing";
import type { expenseRoute } from "@erpx/people-payroll-server/public/expense-routing";
import type { spendingStepCandidates } from "@erpx/people-payroll-server/public/expense-routing";
import type { expenseAuthoritySnapshot } from "@erpx/people-payroll-server/public/expense-routing";
import type {departmentRoute} from '@erpx/organization-server/public/department-authority-reads';
import type {departmentStepEligible} from '@erpx/organization-server/public/department-authority-reads';
import type {canOverrideStaffStep} from '@erpx/workflow-server/public/approval-planning';
import type {staffOverrideGuards} from '@erpx/workflow-server/public/approval-planning';
import type { companyMember } from "@erpx/support-server/public/service-access";
import type { inServiceWorkspace } from "@erpx/support-server/public/service-access";
import type { serviceAuthoritySnapshot } from "@erpx/support-server/public/service-access";
import type { serviceMember } from "@erpx/support-server/public/service-access";
import type { serviceOwner } from "@erpx/support-server/public/service-access";
import type { validateServiceScope } from "@erpx/support-server/public/service-access";
import type {resolveServiceTeam} from '@erpx/support-server/public/service-team-reads';
import type {teamHandlers} from '@erpx/support-server/public/service-team-reads';
import { employeeRequestSchema, type EmployeeRequest, type SavedApproval, terminal, editable, requestOwn } from '@erpx/records-server/domain/employee-requests';
import { BusinessRuleError, type Clock, type IdentifierSource } from '@erpx/platform-shared-server/index';
type Tail<Value extends unknown[]> = Value extends [
    unknown,
    ...infer Rest
] ? Rest : never;
type PortResult<Value, Effect> = Value extends Promise<infer Result> ? Promise<PortResult<Result, Effect>> : Value extends {
    bind(...args: never[]): unknown;
    run(): unknown;
} ? Effect : Value extends (...args: infer Args) => infer Result ? (...args: Args) => PortResult<Result, Effect> : Value extends readonly unknown[] ? {
    [Index in keyof Value]: PortResult<Value[Index], Effect>;
} : Value extends object ? {
    [Key in keyof Value]: PortResult<Value[Key], Effect>;
} : Value;
export interface EmployeeRequestsRepository<Effect> {
    guard1(key: string, value: "request-version", id: string, company_id: string, version: number, state: string, evidence_version: number): Effect;
    readReadRequestForOverrideRow(id: string, companyId: string): Promise<EmployeeRequest | null>;
    readReadEmployeeRequestRow(id: string, companyId: string): Promise<EmployeeRequest | null>;
    readRequestAttachmentsEffect(id: string): Promise<{
        results: ({
            id: string;
            original_name: string;
            media_type: string;
            bytes: number;
            checksum_sha256: string;
            purpose: string;
            revision: number;
        })[];
    }>;
    readEmployeeRequestDetailEvents(id: string, companyId: string): Promise<{
        results: ({
            id: string;
            action: string;
            actor_id: string;
            actor_name: string;
            note: string;
            evidence_json: string;
            request_version: number;
            created_at: number;
        })[];
    }>;
    readEmployeeRequestDetailTeam(team_id: string, companyId: string): Promise<{
        name: string;
    } | null>;
    readEmployeeRequestDetailChildren(id: string, companyId: string): Promise<{
        results: ({
            id: string;
            title: string;
            kind: string;
            state: string;
        })[];
    }>;
    stageEventEffect(value: string, company_id: string, id: string, version: number, action: string, userId: string, note: string, value2: string, now: number): Effect;
    readListEmployeeRequestsRows(companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null, value: 0 | 1, userId: string, userId2: string, userId3: string, userId4: string, userId5: string, userId6: string): Promise<{
        results: (EmployeeRequest)[];
    }>;
    readPrepareRequestOrderHandoffQuotation(requestId: string, rfqId: string): Promise<{
        id: string;
    } | null>;
    readPrepareRequestOrderHandoffActiveQuotationCount(requestId: string): Promise<Record<string, unknown> | null>;
    readPrepareRequestOrderHandoffExistingLink(requestId: string, orderId: string): Promise<{
        request_id: string;
    } | null>;
    stagePrepareRequestOrderHandoffEffect(orderId: string, now: number, id: string, company_id: string): Effect;
    stagePrepareRequestOrderHandoffEffect2(id: string, orderId: string, value: string | null, version: number, evidence_version: number, userId: string, now: number): Effect;
    readRequestQuotationSourceAllocated(id: string): Promise<{
        results: ({
            ordinal: number;
            allocated_milli: number;
        })[];
    }>;
}
interface EmployeeRequestsPorts<Effect> {
    repository: EmployeeRequestsRepository<Effect>;
    clock: Clock;
    identifiers: IdentifierSource;
    prepare(holdingId: string): Promise<void>;
    production: boolean;
    batch(effects: Effect[]): Promise<unknown>;
    policyRead<Result>(key: string, read: () => Promise<Result>): Promise<Result>;
    policyNow(): number;
    namedRoute(...args: Tail<Parameters<typeof namedRoute>>): PortResult<ReturnType<typeof namedRoute>, Effect>;
    stageRouteCheck(key: string, step: string, check: NonNullable<ApprovalRoute['checks']>[number]): Effect;
    requirePermission(actor: WorkContext, permission: string): WorkContext;
    activeStaff(...args: Tail<Parameters<typeof activeStaff>>): PortResult<ReturnType<typeof activeStaff>, Effect>;
    notification(...args: Tail<Parameters<typeof notification>>): PortResult<ReturnType<typeof notification>, Effect>;
    prepareAttachmentBinding(...args: Tail<Parameters<typeof prepareAttachmentBinding>>): PortResult<ReturnType<typeof prepareAttachmentBinding>, Effect>;
    resourceRequestRoute(...args: Tail<Parameters<typeof resourceRequestRoute>>): PortResult<ReturnType<typeof resourceRequestRoute>, Effect>;
    expenseRoute(...args: Tail<Parameters<typeof expenseRoute>>): PortResult<ReturnType<typeof expenseRoute>, Effect>;
    spendingStepCandidates(...args: Tail<Parameters<typeof spendingStepCandidates>>): PortResult<ReturnType<typeof spendingStepCandidates>, Effect>;
    expenseAuthoritySnapshot(...args: Tail<Parameters<typeof expenseAuthoritySnapshot>>): PortResult<ReturnType<typeof expenseAuthoritySnapshot>, Effect>;
    departmentRoute(...args: Tail<Parameters<typeof departmentRoute>>): PortResult<ReturnType<typeof departmentRoute>, Effect>;
    departmentStepEligible(...args: Tail<Parameters<typeof departmentStepEligible>>): PortResult<ReturnType<typeof departmentStepEligible>, Effect>;
    canOverrideStaffStep(...args: Tail<Parameters<typeof canOverrideStaffStep>>): PortResult<ReturnType<typeof canOverrideStaffStep>, Effect>;
    staffOverrideGuards(...args: Tail<Parameters<typeof staffOverrideGuards>>): PortResult<ReturnType<typeof staffOverrideGuards>, Effect>;
    companyMember(...args: Tail<Parameters<typeof companyMember>>): PortResult<ReturnType<typeof companyMember>, Effect>;
    inServiceWorkspace(...args: Parameters<typeof inServiceWorkspace>): PortResult<ReturnType<typeof inServiceWorkspace>, Effect>;
    serviceAuthoritySnapshot(...args: Tail<Parameters<typeof serviceAuthoritySnapshot>>): PortResult<ReturnType<typeof serviceAuthoritySnapshot>, Effect>;
    serviceMember(...args: Tail<Parameters<typeof serviceMember>>): PortResult<ReturnType<typeof serviceMember>, Effect>;
    serviceOwner(...args: Tail<Parameters<typeof serviceOwner>>): PortResult<ReturnType<typeof serviceOwner>, Effect>;
    validateServiceScope(...args: Tail<Parameters<typeof validateServiceScope>>): PortResult<ReturnType<typeof validateServiceScope>, Effect>;
    resolveServiceTeam(...args: Tail<Parameters<typeof resolveServiceTeam>>): PortResult<ReturnType<typeof resolveServiceTeam>, Effect>;
    teamHandlers(...args: Tail<Parameters<typeof teamHandlers>>): PortResult<ReturnType<typeof teamHandlers>, Effect>;
}
export function createEmployeeRequestsApplication<Effect>(ports: EmployeeRequestsPorts<Effect>) {
const{requestAccess,getEmployeeRequest,requestAttachments,employeeRequestDetail,employeeRequestUpload}=createEmployeeRequestRead(ports);
    const r = ports.repository;
    function requestVersionGuard(key: string, row: EmployeeRequest) {
        return r.guard1(key, "request-version", row.id, row.company_id, row.version, row.state, row.evidence_version);
    }
    const {canOverrideEmployeeRequest,readRequestForOverride}=createRequestOverrideRead(ports);

    function event(row: EmployeeRequest, actor: WorkContext, action: string, note: string, evidence: unknown = {}) {
        return r.stageEventEffect(ports.identifiers.next(), row.company_id, row.id, row.version, action, actor.userId, note, JSON.stringify(evidence), ports.clock.now());
    }
    async function requestNotice(row: EmployeeRequest, actor: WorkContext, message: string, extra: string[] = []) {
        const recipients = new Set([row.requester_user_id, row.created_by, ...extra]);
        recipients.delete(actor.userId);
        const statements = [];
        for (const user of recipients)
            if (await ports.serviceMember(row, user))
                statements.push(await ports.notification(row, user, "request", row.id, row.version, message));
        return statements;
    }
    async function submittedRoute(row: EmployeeRequest) {
        if (row.title.length < 2 ||
            row.description.length < 2 ||
            !row.location.trim())
            throw new BusinessRuleError(422, "REQUEST_DETAILS_REQUIRED", "Add a title, description or purpose, and location before submitting.");
        if (row.kind === "service")
            return null;
        const items = JSON.parse(row.items_json) as RequestItem[];
        if (!items.length ||
            items.some((i) => !i.description.trim() ||
                !Number.isFinite(Number(i.quantity)) ||
                Number(i.quantity) <= 0) ||
            (row.kind === "equipment" && !row.needed_date))
            throw new BusinessRuleError(422, "RESOURCE_DETAILS_REQUIRED", row.kind === "equipment"
                ? "Add the requested items, positive quantities, and needed date."
                : "Add the requested items and positive quantities.");
        if (items.some((i) => i.estimatedCost) && !row.currency)
            throw new BusinessRuleError(422, "CURRENCY_REQUIRED", "Choose a currency for estimated costs.");
        const staff = await ports.activeStaff(row.company_id, row.requester_user_id);
        if (staff.branch_id !== row.branch_id ||
            staff.department_id !== row.department_id)
            throw new BusinessRuleError(409, "REQUESTER_LOCATION_REQUIRED", "Use the requester’s active branch and department. Review their People profile.");
        return row.kind === "purchase" ? ports.expenseRoute(row.company_id, row.requester_user_id, [row.created_by], false, "purchase") : ports.departmentRoute(row.company_id, row.requester_user_id, [row.created_by]);
    }
    async function listEmployeeRequests(actor: WorkContext) {
        const owner = await ports.serviceOwner(actor);
        const rows = (await r.readListEmployeeRequestsRows(actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, owner ? 1 : 0, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId, actor.userId)).results;
        const visible = [];
        for (const r of rows) {
            try {
                await requestAccess(actor, r);
                visible.push(r);
            }
            catch (e) {
                if (!(e instanceof BusinessRuleError) || e.status !== 404)
                    throw e;
            }
        }
        return visible;
    }
    async function employeeRequestWork(actor: WorkContext): Promise<WorkItem[]> {
        const items: WorkItem[] = [];
        for (const row of await listEmployeeRequests(actor)) {
            const detail = await employeeRequestDetail(actor, row.id, false), r = detail.relationship;
            // Owners see routing exceptions, not every colleague's routine work.
            if (!r.own &&
                !r.assigned &&
                !r.approval &&
                !r.team &&
                !detail.blockedReason)
                continue;
            const actionable = detail.actions.some((a) => !["repair", "resource-request", "link-order", "comment"].includes(a)) ||
                (!!detail.blockedReason && detail.actions.includes("repair"));
            items.push({
                id: row.id,
                type: row.kind === "service"
                    ? "service_request"
                    : row.kind === "equipment"
                        ? "equipment_request"
                        : "purchase_request",
                title: row.title || "Untitled request",
                detail: detail.nextAction,
                href: `/requests/${row.id}`,
                status: row.state,
                updatedAt: row.updated_at,
                canAct: actionable,
                actionKind: detail.actions.includes("approve") && detail.responsibleQueue !== "Accounting preparation" ? "approval" : "work",
                queue: terminal.includes(row.state)
                    ? "completed"
                    : actionable
                        ? "todo"
                        : "waiting",
                responsibleQueue: detail.responsibleQueue,
                nextAction: detail.nextAction,
                blocker: detail.blockedReason,
                dueAt: row.needed_date
                    ? Date.parse(row.needed_date + "T23:59:59Z")
                    : null,
                relationships: [
                    ...(r.own ? ["requested" as const] : []),
                    ...(r.assigned ? ["assigned" as const] : []),
                    ...(r.approval ? ["approval" as const] : []),
                    ...(r.team ? ["team" as const] : []),
                ],
            });
        }
        return items;
    }

    async function prepareRequestOrderHandoff(actor: WorkContext, requestId: string, orderId: string, key: string, expectedVersion?: number, editing = false, rfqId?: string) {
        if (actor.beta)
            throw new BusinessRuleError(403, "BETA_CAPABILITY_UNAVAILABLE", "Purchasing execution is unavailable in beta.");
        actor = ports.requirePermission(actor, "commerce.purchase");
        const snap = await ports.serviceAuthoritySnapshot(actor.companyId), detail = await employeeRequestDetail(actor, requestId), row = detail.request;
        const quotation = rfqId
            ? await r.readPrepareRequestOrderHandoffQuotation(requestId, rfqId)
            : null;
        const activeQuotationCount = !editing ? Number(await r.readPrepareRequestOrderHandoffActiveQuotationCount(requestId)) : 0;
        if (!editing && ((rfqId && !quotation) || (!rfqId && activeQuotationCount > 0)))
            throw new BusinessRuleError(409, "REQUEST_RFQ_REQUIRED", "Continue the active supplier quotation review before creating this request's purchase order.");
        if (row.kind !== "purchase" ||
            JSON.parse(row.approval_json).decision !== "approved" ||
            (!editing && !detail.actions.includes("link-order")))
            throw new BusinessRuleError(403, "PURCHASE_REQUEST_REQUIRED", "An approved purchase request assigned to you and in progress is required for this handoff.");
        if (!editing && row.version !== expectedVersion)
            throw new BusinessRuleError(409, "VERSION_CONFLICT", "The purchase request changed. Reopen it before preparing the order.");
        const existingLink = editing
            ? await r.readPrepareRequestOrderHandoffExistingLink(requestId, orderId)
            : null;
        if (editing && row.purchase_order_id !== orderId && !existingLink)
            throw new BusinessRuleError(409, "ORDER_LINK_CONFLICT", "This order is linked to another request.");
        await ports.validateServiceScope(actor, row);
        return {
            row,
            actor: {
                ...actor,
                branchId: row.branch_id,
                departmentId: row.department_id,
            },
            steps: [
                ...snap(key),
                requestVersionGuard(key, row),
                ...(!editing
                    ? [
                        r.stagePrepareRequestOrderHandoffEffect(orderId, ports.clock.now(), row.id, row.company_id),
                        r.stagePrepareRequestOrderHandoffEffect2(row.id, orderId, rfqId ?? null, row.version, row.evidence_version, actor.userId, ports.clock.now()),
                        event({ ...row, version: row.version + 1 }, actor, "purchase-order-created", "Purchase order prepared from the approved request.", { orderId, reviewedVersion: row.version }),
                        ...(await requestNotice({ ...row, version: row.version + 1 }, actor, `${row.title} · Purchase order prepared`)),
                    ]
                    : []),
            ],
        };
    }
    async function requestQuotationSource(actor: WorkContext, id: string) {
        ports.requirePermission(actor, "commerce.purchase");
        const detail = await employeeRequestDetail(actor, id), row = detail.request;
        if (actor.beta || row.kind !== "purchase" || JSON.parse(row.approval_json).decision !== "approved" || !detail.actions.includes("link-order"))
            throw new BusinessRuleError(403, "PURCHASE_REQUEST_REQUIRED", "An approved purchase request assigned to you and in progress is required for quotations.");
        await ports.validateServiceScope(actor, row);
        const allocated = (await r.readRequestQuotationSourceAllocated(id)).results;
        const byOrdinal = new Map(allocated.map(x => [Number(x.ordinal), Number(x.allocated_milli)]));
        const items = detail.items.map((item, index) => { const requestedMilli = quantityMilli(item.quantity), allocatedMilli = byOrdinal.get(index) ?? 0; return { ...item, unit: item.unit || "each", requestedMilli, allocatedMilli, remainingMilli: Math.max(0, requestedMilli - allocatedMilli) }; });
        return { request: row, items, fullyAllocated: items.every(item => item.remainingMilli === 0) };
    }
    async function previewEmployeeRequest(actor: WorkContext, input: z.infer<typeof employeeRequestSchema>, id?: string) {
        if (!(await ports.companyMember(actor.companyId, actor.userId)))
            throw new BusinessRuleError(403, "MEMBERSHIP_REQUIRED", "Current company membership is required.");
        const current = id ? await getEmployeeRequest(actor, id) : null;
        if (current && (!requestOwn(actor, current) || !editable.includes(current.state)))
            throw new BusinessRuleError(403, "REQUEST_LOCKED", "Only an unsubmitted request can be previewed.");
        if (current && (current.kind !== input.kind || (current.parent_request_id ?? null) !== (input.parentRequestId ?? null)))
            throw new BusinessRuleError(422, "REQUEST_IDENTITY", "Request kind and original service job cannot change.");
        let requester = current?.requester_user_id ?? actor.userId;
        if (input.parentRequestId) {
            const parent = await getEmployeeRequest(actor, input.parentRequestId), access = await requestAccess(actor, parent);
            if (parent.kind !== "service" || input.kind === "service" || (!access.member && !access.own) || terminal.includes(parent.state))
                throw new BusinessRuleError(403, "RESOURCE_LINK_FORBIDDEN", "Open an active service job you handle or requested.");
            requester = parent.requester_user_id;
        }
        const scope = { company_id: actor.companyId, branch_id: input.branchId ?? actor.branchId, department_id: input.departmentId ?? actor.departmentId };
        await ports.validateServiceScope(actor, scope);
        if (!(await ports.serviceMember(scope, requester)))
            throw new BusinessRuleError(403, "REQUEST_SCOPE_FORBIDDEN", "Requester is outside this workspace.");
        const row = { ...scope, kind: input.kind, title: input.title, description: input.description, location: input.location, needed_date: input.neededDate || null, items_json: JSON.stringify(input.items), currency: input.currency, requester_user_id: requester, created_by: current?.created_by ?? actor.userId } as EmployeeRequest;
        try {
            const route = input.kind === "service" ? null : await submittedRoute(row);
            if (route)
                return ports.namedRoute(actor, route);
            const resolved = await ports.resolveServiceTeam(scope, input.category, actor);
            return resolved ? { team: resolved.team.name, steps: [{ label: "Receive and assign", person: resolved.team.name }, { label: "Resolve and request confirmation", person: resolved.team.name }, { label: "Confirm outcome", person: "Requester" }], blockers: [] } : { steps: [], setupPath: "/settings?section=approvals&tab=templates#service-teams", blockers: [`Configure ${categoryLabel(input.category)} coverage for this location in Administration. Contact the Company service administrator.`] };
        }
        catch (error) {
            if (error instanceof BusinessRuleError && [409, 422].includes(error.status))
                return { steps: [], blockers: [error.message] };
            throw error;
        }
    }
    return { requestVersionGuard, requestOwn, canOverrideEmployeeRequest, readRequestForOverride, getEmployeeRequest, requestAttachments, employeeRequestDetail, listEmployeeRequests, employeeRequestWork, employeeRequestUpload, prepareRequestOrderHandoff, requestQuotationSource, previewEmployeeRequest };
}

type RequestOverrideReadPorts<Effect>={repository:Pick<EmployeeRequestsRepository<Effect>,'readReadRequestForOverrideRow'>;canOverrideStaffStep:EmployeeRequestsPorts<Effect>['canOverrideStaffStep']};
function createRequestOverrideRead<Effect>(ports:RequestOverrideReadPorts<Effect>){const r=ports.repository;async function canOverrideEmployeeRequest(actor: Pick<WorkContext, "companyId" | "userId" | "role" | "assignmentId">, row: EmployeeRequest) {
        const saved = JSON.parse(row.approval_json) as SavedApproval, step = saved.route?.steps[saved.currentStep ?? 0];
        if (row.state !== "awaiting_approval" || step?.stage !== "department_approval")
            return false;
        return ports.canOverrideStaffStep({ companyId: row.company_id, branchId: row.branch_id, departmentId: row.department_id,
            requesterUserId: row.requester_user_id, preparerUserId: row.created_by, assignedUserId: step.userId }, actor);
    }
async function readRequestForOverride(companyId: string, id: string) {
        const row = await r.readReadRequestForOverrideRow(id, companyId);
        if (!row)
            throw new BusinessRuleError(404, "REQUEST_NOT_FOUND", "Request not found.");
        return row;
    }return{canOverrideEmployeeRequest,readRequestForOverride};}

type createEmployeeRequestReadPorts<Effect>=Pick<EmployeeRequestsPorts<Effect>,"canOverrideStaffStep"|"departmentStepEligible"|"inServiceWorkspace"|"serviceMember"|"serviceOwner"|"teamHandlers"|"spendingStepCandidates"|"resourceRequestRoute">&{repository:Pick<EmployeeRequestsRepository<Effect>,"readReadRequestForOverrideRow"|"readReadEmployeeRequestRow"|"readRequestAttachmentsEffect"|"readEmployeeRequestDetailEvents"|"readEmployeeRequestDetailTeam"|"readEmployeeRequestDetailChildren">};
export function createEmployeeRequestRead<Effect>(ports:createEmployeeRequestReadPorts<Effect>){const r=ports.repository;const{canOverrideEmployeeRequest}=createRequestOverrideRead(ports);
async function requestAccess(actor: WorkContext, row: EmployeeRequest, override = false) {
        const saved = JSON.parse(row.approval_json) as SavedApproval;
        const current = saved.route?.steps[saved.currentStep ?? 0];
        const designated = !!current?.snapshot?.departmentPolicyVersion && samePerson(actor, current.userId)
            && await ports.departmentStepEligible(row.company_id, actor.userId, current.snapshot);
        const superior = override && await canOverrideEmployeeRequest(actor, row);
        if (!designated && !superior && (!ports.inServiceWorkspace(actor, row) ||
            !(await ports.serviceMember(row, actor.userId))))
            throw new BusinessRuleError(404, "REQUEST_NOT_FOUND", "This request is outside your current workspace.");
        const owner = await ports.serviceOwner(actor), handlers = await ports.teamHandlers(row, row.team_id, actor), member = handlers.find((h) => h.user_id === actor.userId);
        let route: ApprovalRoute | null = null, pool: string[] = [];
        if (row.state === "awaiting_approval") {
            if (saved.route?.steps.some(s => s.snapshot?.spendingPolicy || s.snapshot?.departmentPolicyVersion !== undefined)) {
                route = saved.route;
                const step = route.steps[saved.currentStep ?? 0];
                pool = step ? await ports.spendingStepCandidates(row, row.requester_user_id, [row.created_by], { ...step, candidateUserIds: saved.pool }, (saved.decisions ?? []).map(d => d.userId), actor) : [];
            }
            else {
                route = await ports.resourceRequestRoute(row.company_id, row.requester_user_id, row.created_by);
                pool = (route.steps[0]?.candidateUserIds ?? []).filter(id => saved.pool?.includes(id));
            }
        }
        if (superior)
            pool = [actor.userId];
        const own = requestOwn(actor, row), approver = !!superior || pool.some(id => samePerson(actor, id)) && (route?.steps[saved.currentStep ?? 0]?.snapshot?.departmentPolicyVersion !== undefined || hasWorkflowPermission(actor, route?.steps[saved.currentStep ?? 0]?.requiredRole ?? "people_manager"));
        if (!own &&
            !owner &&
            !member &&
            !approver &&
            !saved.decisions?.some(d => samePerson(actor, d.userId)) && !samePerson(actor, saved.decidedBy))
            throw new BusinessRuleError(404, "REQUEST_NOT_FOUND", "This request is not available to you.");
        return { owner, own, member, handlers, pool, route, approver, saved };
    }
async function readEmployeeRequest(actor: WorkContext, id: string) {
        const row = await r.readReadEmployeeRequestRow(id, actor.companyId);
        if (!row)
            throw new BusinessRuleError(404, "REQUEST_NOT_FOUND", "Request not found.");
        return row;
    }
async function getEmployeeRequest(actor: WorkContext, id: string, override = false) {
        const row = await readEmployeeRequest(actor, id);
        await requestAccess(actor, row, override);
        return row;
    }
async function requestAttachments(id: string) {
        return (await r.readRequestAttachmentsEffect(id)).results;
    }
async function employeeRequestDetail(actor: WorkContext, id: string, includeEvidence = true, override = false) {
        const row = await readEmployeeRequest(actor, id), access = await requestAccess(actor, row, override);
        const blocked = row.state === "awaiting_approval" && !access.pool.length
            ? (access.route?.blockedReason ??
                "The independent approver is unavailable. Resolve the approval issue.")
            : row.team_id &&
                !terminal.includes(row.state) &&
                !editable.includes(row.state) &&
                row.state !== "awaiting_approval" &&
                (!access.handlers.some((h) => h.responsibility === "lead") ||
                    (row.assignee_user_id &&
                        !access.handlers.some((h) => h.user_id === row.assignee_user_id)))
                ? "The assigned team or handler is unavailable. Reassign this request in Administration."
                : row.blocked_reason;
        const actions: string[] = [];
        if (access.own && editable.includes(row.state))
            actions.push("edit", "submit", "cancel");
        if (access.own && row.state === "blocked")
            actions.push("cancel");
        if (access.approver)
            actions.push("approve", "return", "reject");
        if (access.member?.responsibility === "lead" &&
            ["queued", "in_progress", "waiting_requester"].includes(row.state))
            actions.push("assign");
        if (!terminal.includes(row.state) && !editable.includes(row.state))
            actions.push("comment");
        const handler = !!access.member && samePerson(actor, row.assignee_user_id);
        if (handler && row.state === "queued")
            actions.push("start");
        if (handler && row.state === "in_progress")
            actions.push("ask", "resolve", ...(row.kind === "purchase" ? ["link-order"] : []));
        if (access.own && row.state === "waiting_requester")
            actions.push("reply");
        if (actor.userId === row.requester_user_id &&
            ["resolved", "fulfilled"].includes(row.state))
            actions.push("confirm", "reopen");
        if (access.owner &&
            !terminal.includes(row.state) &&
            !editable.includes(row.state))
            actions.push("repair");
        if (access.member && row.kind === "service" && !terminal.includes(row.state))
            actions.push("resource-request");
        const events = includeEvidence
            ? (await r.readEmployeeRequestDetailEvents(id, actor.companyId)).results
            : [];
        const team = row.team_id
            ? await r.readEmployeeRequestDetailTeam(row.team_id, actor.companyId)
            : null;
        const children = includeEvidence
            ? (await r.readEmployeeRequestDetailChildren(id, actor.companyId)).results
            : [];
        const visibleChildren = [];
        for (const child of children) {
            try {
                await getEmployeeRequest(actor, child.id);
                visibleChildren.push(child);
            }
            catch (e) {
                if (!(e instanceof BusinessRuleError) || e.status !== 404)
                    throw e;
            }
        }
        const approvalStage = access.saved.route?.steps[access.saved.currentStep ?? 0]?.stage;
        const approvalLabel = approvalStage === "accounts_review" ? "Accounting preparation" : approvalStage === "accounts_approval" ? "Accounting approval (Level 1–4)" : "Supervisor approval";
        const responsible = row.state === "awaiting_approval"
            ? approvalLabel
            : row.state === "waiting_requester" ||
                ["resolved", "fulfilled"].includes(row.state)
                ? "Requester"
                : editable.includes(row.state)
                    ? "Requester"
                    : (team?.name ?? "Service setup");
        const next = blocked
            ? "Resolve routing issue"
            : row.state === "awaiting_approval"
                ? approvalStage === "accounts_review" ? "Prepare planned spending details" : approvalStage === "accounts_approval" ? "Approve planned spending before ordering" : "Review purpose and requested resources"
                : row.state === "queued"
                    ? row.assignee_user_id
                        ? "Start work"
                        : "Assign a handler"
                    : row.state === "in_progress"
                        ? row.kind === "purchase"
                            ? "Prepare the purchase order and record fulfillment"
                            : row.kind === "equipment"
                                ? "Record the equipment handover"
                                : "Resolve the issue"
                        : row.state === "waiting_requester"
                            ? "Reply to the team"
                            : row.state === "resolved" || row.state === "fulfilled"
                                ? "Confirm completion or reopen"
                                : editable.includes(row.state)
                                    ? "Complete and submit your request"
                                    : terminal.includes(row.state)
                                        ? "No further action"
                                        : "Resolve routing issue";
        return {
            request: row,
            items: JSON.parse(row.items_json) as RequestItem[],
            actions,
            blockedReason: blocked,
            responsibleQueue: responsible,
            assigneeName: row.assignee_user_id
                ? (access.handlers.find((h) => h.user_id === row.assignee_user_id)
                    ?.name ?? "Assigned handler unavailable")
                : null,
            nextAction: next,
            handlers: access.member || access.owner ? access.handlers : [],
            approvers: access.owner ? access.pool : [],
            events,
            attachments: includeEvidence ? await requestAttachments(id) : [],
            children: visibleChildren,
            relationship: {
                own: access.own,
                assigned: handler,
                approval: access.approver,
                team: !!access.member,
            },
        };
    }
async function employeeRequestUpload(actor: WorkContext, id: string, purpose?: string) {
        const row = await getEmployeeRequest(actor, id), detail = await employeeRequestDetail(actor, id);
        const canEdit = detail.actions.includes("edit"), canWork = detail.relationship.assigned &&
            ["queued", "in_progress", "waiting_requester"].includes(row.state), canReply = detail.relationship.own && row.state === "waiting_requester";
        if (!canEdit && !canWork && !canReply)
            throw new BusinessRuleError(403, "REQUEST_EVIDENCE_LOCKED", "Files can be added while preparing the request or carrying out the assigned work.");
        const allowedPurpose = canEdit ? "request_evidence" : "fulfillment";
        const allowedPurposes = canEdit && row.category === "it" ? ["request_evidence", "it_request_evidence"] : [allowedPurpose];
        if (purpose && !allowedPurposes.includes(purpose))
            throw new BusinessRuleError(422, "EVIDENCE_PURPOSE_INVALID", `Use ${allowedPurpose.replaceAll("_", " ")} for this stage.`);
        return row;
    }return{requestAccess,readEmployeeRequest,getEmployeeRequest,requestAttachments,employeeRequestDetail,employeeRequestUpload};}
