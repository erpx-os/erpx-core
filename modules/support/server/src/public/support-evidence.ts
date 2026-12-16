import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SupportRow } from "@erpx/support-server/application/command";

/** Type-only compatibility for downstream `typeof` projections; no runtime TypeScript reader remains. */
type SupportEvidenceData = {
  items: SupportRow[];
  canChange: boolean;
  canShare: boolean;
};
export declare const supportEvidence: (a: WorkContext, id: string) => Promise<SupportEvidenceData>;

export { supportEvidenceGuard } from "@erpx/support-server/adapters/support-evidence";
