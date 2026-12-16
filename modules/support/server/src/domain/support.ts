import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { samePerson } from "@erpx/platform-contracts/iam";
import type { SupportRow as Row } from "@erpx/support-server/domain/support-facts";
import type { SupportClock } from "@erpx/support-server/domain/support-clock";
const supportClosed = (status: unknown) => ['closed', 'cancelled'].includes(String(status));
export function supportWorkItems(a: WorkContext, rows: Row[]): WorkItem[] {
    return rows.map(r => {
        const c = r.sla_clock_json ? JSON.parse(String(r.sla_clock_json)) as SupportClock : null, terminal = supportClosed(r.status), triage = r.status === 'triage', review = r.status === 'resolved';
        const canAct = !terminal && (triage ? hasPermission(a, 'support.manage') : review ? hasPermission(a, 'support.manage') && r.owner_id !== a.userId && !samePerson(a, r.resolved_by) : r.owner_id === a.userId && hasPermission(a, 'support.work') && Number(r.owner_eligible) > 0);
        return { id: String(r.id), type: 'support_ticket', title: String(r.title), detail: r.source_kind !== 'sales_order' ? 'Issue reported for Support triage' : 'Customer support case', href: `/support/${r.id}`, status: String(r.status), updatedAt: Number(r.updated_at), queue: terminal ? 'completed' : canAct ? 'todo' : 'waiting', canAct, responsibleQueue: triage ? 'Support triage' : review ? 'Independent Support manager' : 'Assigned support colleague', nextAction: triage ? 'Choose an owner and follow-up date' : review ? r.source_kind !== 'sales_order' ? 'Confirm outcome or return for further work' : 'Review customer confirmation or reject the proposed resolution' : r.status === 'waiting_customer' ? 'Follow up for information' : 'Accept and work the issue', dueAt: c?.state === 'running' && c.dueAt !== null ? c.dueAt : r.due_date ? Date.parse(String(r.due_date) + 'T00:00:00Z') : null, blocker: review && !Number(r.reviewer_count) ? 'No independent eligible Support manager; an administrator must assign authorized coverage' : !triage && !terminal && !Number(r.owner_eligible) ? 'Assigned support colleague is no longer eligible; manager reassignment is required' : r.blocked_reason ? String(r.blocked_reason) : null, relationships: [r.owner_id === a.userId ? 'assigned' : r.created_by === a.userId ? 'requested' : 'team'] };
    });
}
