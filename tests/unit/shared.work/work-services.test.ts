import { expect, it, vi } from "vitest";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { FlowView } from "@erpx/platform-shared-ui/lib/flow";
import { createWorkCapabilities } from "@erpx/work-projection-server/application/work-capabilities";
import { createWorkReports, type WorkReportUnit, type WorkReportProjection, workReportCsv } from "@erpx/work-projection-server/application/work-reports";
import type { WorkReportCandidate } from "@erpx/work-projection-server/domain/work-reports";
const actor: WorkContext = { userId: "reviewer", name: "Reviewer", email: "reviewer@example.test", assignmentId: "assignment", role: "holding_owner", companyId: "company", branchId: null, departmentId: null, holdingId: "H001", holdingSlug: "test", holdingName: "Test", scope: { kind: "holding", holdingId: "H001", holdingSlug: "test", holdingName: "Test", companyId: "company" }, assignmentScope: "holding", inherited: false, modules: ["people_payroll", "collaboration"], assignments: [], workspaces: [] };
const error = (status: number, code: string, message: string) => Object.assign(new Error(message), { status, code });
function repository<T extends object>(operations: Partial<T>): T { return new Proxy(operations as T, { get(target, name) { if (name === "then")
        return undefined; if (name in target)
        return Reflect.get(target, name); return () => { throw new Error(`unexpected operation: ${String(name)}`); }; } }); }
const scope = { kind: "holding" as const, holdingSlug: "test", holdingName: "Test" };
// Role restore/live-context/concurrent-restore assertions moved to native
// rust-work-role-initialization and native_account_role_selection PostgreSQL cases.
it("Work capability failures remain visible and do not grant task or team actions", async () => { const service = createWorkCapabilities({ publicScope: () => scope, canPrepareCounts: () => false, canPrepareTransfers: () => false, errorStatus: () => 503 }); const result = await service.getWorkCapabilities({ activeStaff: async () => { throw error(503, "UNAVAILABLE", "unavailable"); }, coveredTeam: async () => { throw error(503, "UNAVAILABLE", "unavailable"); } }, actor); expect(result.unavailable).toEqual(["Employee setup", "Team coverage"]); expect(result.teamQueue).toBe(false); expect(result.creation.some(c => c.kind === "task")).toBe(false); });
const candidate: WorkReportCandidate = { id: "expense", kind: "expense", type: "expense", title: "Expense", status: "draft", requester: "reviewer", branch: null, department: null, currency: "THB", amount: 100, units: null, submitted_at: null, created_at: 1, updated_at: 1, approval_json: null, items_json: null };
const flow: FlowView = { kind: "expense", recordId: "expense", recordVersion: 1, version: 1, defaultsRevision: 1, state: "draft", steps: [], current: null, next: null, canAct: false, canManage: false, blocker: null, history: [] };
const emptyProjections = { counts: async () => null, money: async () => ({ results: [] }), estimates: async () => ({ results: [] }), stageCounts: async () => ({ results: [] }), page: async <Row>() => ({ results: [] as {
            row: Row;
        }[] }), allRows: async <Row>() => ({ results: [] as {
            row: Row;
        }[] }) };
function reports(unit: WorkReportUnit) { return createWorkReports({ resource: async () => unit, now: () => Date.parse("2026-10-06T00:00:00Z"), error, errorStatus: failure => failure instanceof Error && "status" in failure ? Number(failure.status) : undefined }); }
it("Work reports authorize each record before loading routes, decisions and projecting CSV rows", async () => { const audit = vi.fn(async (_company: string, ids: string) => { expect(ids).toBe("[]"); return { results: [] }; }), unit = repository<WorkReportUnit>({ ...emptyProjections, candidates: async () => [candidate], people: async () => ({ results: [] }), nodes: async () => ({ results: [] }), access: async () => { throw error(404, "NOT_FOUND", "hidden"); }, decisions: audit, events: audit, savedRoutes: async (_company, ids) => { expect(ids).toBe("[]"); return { results: [] }; } }); const result = await reports(unit).workReports(actor, { mode: "drafts" }, true); expect(result.rows).toEqual([]); expect(result.allRows).toEqual([]); expect(result.options.requesters).toEqual([]); expect(audit).toHaveBeenCalledTimes(2); });
it("Work reports propagate an unavailable permission owner and never produce a partial report", async () => { const unit = repository<WorkReportUnit>({ candidates: async () => [candidate], people: async () => ({ results: [] }), nodes: async () => ({ results: [] }), access: async () => { throw error(503, "OWNER_UNAVAILABLE", "unavailable"); } }); await expect(reports(unit).workReports(actor, { mode: "drafts" }, false)).rejects.toMatchObject({ status: 503 }); });
it("Work report dates use the injected clock and CSV preserves formula neutralization", async () => { const unit = repository<WorkReportUnit>({ ...emptyProjections, candidates: async () => [candidate], people: async () => ({ results: [] }), nodes: async () => ({ results: [] }), access: async () => { }, flow: async () => flow, decisions: async () => ({ results: [] }), events: async () => ({ results: [] }), savedRoutes: async () => ({ results: [] }), page: async <Row>(projection:WorkReportProjection) => { const rows = JSON.parse(projection.scoped) as Row[]; return { results: rows.map(row => ({ row })) }; } }); const result = await reports(unit).workReports(actor, { mode: "drafts" }, false); expect(result.query).toMatchObject({ from: "2026-10-01", to: "2026-10-06" }); const csv = workReportCsv(result.rows.map(row => ({ ...row, title: "=SUM(A1:A2)" }))); expect(csv.startsWith("\ufeff")).toBe(true); expect(csv).toContain('"\'=SUM(A1:A2)"'); });

it.each(['approved','posted'] as const)('does not restore legacy Expense %s actions from role and status after settlement access is removed',async status=>{
 const {createDomainWork}=await import('@erpx/work-projection-server/application/domain-work');
 const row={id:'retained-expense',status,workflow_version:1,created_by:'claimant',prepared_by:'preparer',claimant_user_id:'claimant',approved_by:'reviewer',legal_name:'Original claimant',merchant:'Retained merchant',currency:'THB',amount_minor:10000,tax_minor:700,outstanding_minor:10700,updated_at:1,can_post:0,can_pay:0,approval_blocked_reason:'Original independent processing queue is unavailable',expense_purchase_settle_existing:0};
 const unused=async()=>{throw Error('UNEXPECTED_OTHER_DOMAIN_READ');};
 const work=(rows:typeof row[])=>createDomainWork({listExpenses:async()=>rows,canEditExpense:()=>false,canReviewExpense:()=>false,canPostExpenses:()=>true,listTasks:unused,taskWorkState:unused,listCounts:unused,listTransfers:unused,canReadCounts:()=>false,canEditCount:()=>false,canReviewCount:()=>false,canEditTransfer:()=>false,canReviewTransfer:()=>false}).getDomainWork(actor,'expense');
 const retained=await work([row]);expect(retained).toHaveLength(1);expect(retained[0]).toMatchObject({id:row.id,status,canAct:false,queue:'waiting'});expect(retained[0].relationships).not.toContain('approval');expect(retained[0].relationships).not.toContain('assigned');
 // An absent marker is the unchanged original disabled path, not a new gate.
 const legacy={...row};delete (legacy as Partial<typeof row>).expense_purchase_settle_existing;
 expect((await work([legacy]))[0]).toMatchObject({id:row.id,status,canAct:true,queue:'todo'});
});
it('clamps native current Expense Work actions to history-only without changing their original role checks',async()=>{
 const {createDomainWork}=await import('@erpx/work-projection-server/application/domain-work');
 const unused=async()=>{throw Error('UNEXPECTED_OTHER_DOMAIN_READ');};
 const row={id:'current-retained',status:'approved',workflow_version:2,workflow_stage:'gl_posting',created_by:'claimant',prepared_by:'preparer',claimant_user_id:'claimant',approved_by:'reviewer',legal_name:'Claimant',currency:'THB',amount_minor:100,tax_minor:0,updated_at:1,can_post:1,can_pay:1,approval_blocked_reason:'Original route requires current settlement access',expense_purchase_settle_existing:0};
 const ports={listExpenses:async()=>[row],canEditExpense:()=>false,canReviewExpense:()=>false,canPostExpenses:()=>true,listTasks:unused,taskWorkState:unused,listCounts:unused,listTransfers:unused,canReadCounts:()=>false,canEditCount:()=>false,canReviewCount:()=>false,canEditTransfer:()=>false,canReviewTransfer:()=>false};
 expect((await createDomainWork(ports).getDomainWork(actor,'expense'))[0]).toMatchObject({id:row.id,canAct:false,queue:'waiting'});
});

