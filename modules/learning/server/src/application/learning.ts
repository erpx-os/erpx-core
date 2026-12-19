import type {LearningPurchaseControls} from "@erpx/learning-server/domain/purchase-controls";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { hasModuleAccess } from "@erpx/platform-catalogue/module-access";
import { learningWorkItems, type LearningRow, type LearningAssignment } from "@erpx/learning-server/domain/learning";

type LearningViolation = { status: number; code: string; message: string };
type LearningMutation = { readonly native: unknown };
type LearningCommand = { actor: WorkContext; key: string; operation: string; id: string; input: unknown; version: number; result: Record<string, unknown>; now: number };
interface LearningCommandPorts {
  authorize(actor: WorkContext, write?: boolean): void;
  reviewer(actor: WorkContext): void;
  error(violation: LearningViolation): Error;
  now(): number;
  today(): string;
  replay(actor: WorkContext, key: string, operation: string, id: string, input: unknown): Promise<Record<string, unknown> | null>;
  commit(command: LearningCommand, mutation: LearningMutation): Promise<Record<string, unknown>>;
}
type LearningWorkspace = { courses: LearningRow[]; assignments: LearningAssignment[]; people: LearningRow[]; canWrite: boolean; canReview: boolean; actorId: string; purchases?:LearningPurchaseControls };
export type LearningExecutiveEvidenceMetric = "learning-completions" | "overdue-required-learning";
export function createLearningExecutiveEvidence(ports: { authorize: LearningCommandPorts["authorize"]; error: LearningCommandPorts["error"]; completions(actor: WorkContext, id: string, range: { from: number; toExclusive: number }): Promise<LearningRow | null>; overdue(actor: WorkContext, id: string): Promise<LearningRow | null> }) {
  return async (actor: WorkContext, metric: LearningExecutiveEvidenceMetric, recordId: string, range?: { from: number; toExclusive: number }) => {
    ports.authorize(actor); const id = z.string().min(1).refine((value) => [...value].length <= 200).parse(recordId);
    if (metric === "learning-completions") { if (!range) throw ports.error({ status: 422, code: "EVIDENCE_FILTER_REQUIRED", message: "A completion date range is required." }); return ports.completions(actor, id, range); }
    return ports.overdue(actor, id);
  };
}
export function createLearningWork(ports: { workspace(actor: WorkContext): Promise<LearningWorkspace> }) { return async (actor: WorkContext) => !hasPermission(actor, "records.read") || !hasModuleAccess(actor.modules, "learning") ? [] : learningWorkItems(actor, (await ports.workspace(actor)).assignments); }
