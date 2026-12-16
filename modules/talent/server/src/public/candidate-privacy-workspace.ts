import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { TalentProductPresentationOptions } from "@erpx/talent-server/domain/product-entry";

/** Type-only compatibility for downstream `typeof` projections; no runtime
 * TypeScript reader remains. The mounted native GET
 * `/talent/candidates/{candidate_id}/privacy` route (talent_http) owns the
 * workspace read, purchase gate and action derivation. */
type CandidatePrivacyWorkspaceData = {
  candidate: { id: string; status: string; version: number; retentionUntil: string; privacyHold: boolean };
  actions: { hold: boolean; release: boolean; withdraw: boolean; erase: boolean };
  history: { id: string; action: string; candidate_version: number; created_at: number }[];
  purchase: { newWork: boolean; settleExisting: boolean; history: boolean; revision: string } | undefined;
};
export declare const candidatePrivacyWorkspace: (actor: WorkContext, id: string, options?: TalentProductPresentationOptions) => Promise<CandidatePrivacyWorkspaceData>;
