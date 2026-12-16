import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { samePerson } from "@erpx/platform-contracts/iam";
import type { SupportRow as Row } from "@erpx/support-server/domain/support-facts";
const terminal = (s: unknown) => ['closed', 'cancelled'].includes(String(s));
export function incidentWorkItems(a: WorkContext, rows: Row[]): WorkItem[] {
    return rows.map(r => { const done = terminal(r.status), review = r.status === 'mitigated', canAct = !done && (review ? hasPermission(a, 'support.manage') && Number(r.reviewer_eligible) > 0 : hasPermission(a, 'support.work') && samePerson(a, r.owner_id) && Number(r.owner_eligible) > 0); return { id: String(r.id), type: 'support_incident', title: `${r.severity} incident · ${r.title}`, detail: 'Shared cause; each linked customer case retains its own outcome.', href: `/support/incidents/${r.id}`, status: String(r.status), updatedAt: Number(r.updated_at), queue: done ? 'completed' : canAct ? 'todo' : 'waiting', canAct, dueAt: Date.parse(String(r.due_date) + 'T00:00:00Z'), responsibleQueue: review ? 'Independent Support manager' : 'Assigned incident owner', nextAction: review ? 'Review mitigation or request rework' : 'Investigate and record mitigation evidence', blocker: !done && (review ? !Number(r.reviewer_count) : !Number(r.owner_eligible)) ? 'No eligible recipient; Support manager or administrator coverage is required' : null, relationships: [samePerson(a, r.owner_id) ? 'assigned' : samePerson(a, r.created_by) ? 'requested' : canAct ? 'approval' : 'team'] }; });
}
