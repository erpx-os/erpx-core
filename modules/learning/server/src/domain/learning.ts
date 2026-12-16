import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
import { hasPermission } from "@erpx/platform-contracts/permissions";

export type LearningRow = Record<string, string | number | null>;
export type LearningAssignment = LearningRow & { id: string; version: number; status: string; learner_id: string; created_by: string; updated_at: number; learner_eligible: number };
export function learningWorkItems(a: WorkContext, assignments: LearningAssignment[]): WorkItem[] {
  return assignments.map(x => {
    const terminal = ["completed", "waived", "cancelled"].includes(x.status), own = x.learner_id === a.userId && Number(x.learner_eligible) > 0, review = hasPermission(a, "records.review");
    return { id: String(x.id), type: "learning_assignment", title: `Learning · ${x.course_title}`, detail: `${x.learner_name} · due ${x.due_date}`, href: `/learning/${x.id}`, status: String(x.status), updatedAt: Number(x.updated_at), dueAt: Date.parse(String(x.due_date) + "T00:00:00Z"), queue: terminal ? "completed" : own || review ? "todo" : "waiting", canAct: !terminal && (own || review), responsibleQueue: "Assigned learner", blocker: Number(x.learner_eligible) ? null : "Assigned learner is no longer eligible; People reviewer must waive or cancel", relationships: [own ? "assigned" : x.created_by === a.userId ? "requested" : "team"] };
  });
}
