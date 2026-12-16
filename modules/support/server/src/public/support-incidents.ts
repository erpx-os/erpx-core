/** Compatibility entry; its legacy implementation is tracked in ownership.json. */
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SupportRow } from "@erpx/support-server/application/command";

/** Type-only compatibility for downstream `typeof` projections; no runtime TypeScript reader remains. */
type SupportIncidentWorkspaceData = {
  items: SupportRow[];
  tickets: SupportRow[];
  canManage: boolean;
};
type SupportIncidentDetailData = {
  row: SupportRow;
  links: SupportRow[];
  recipients: { id: string; name: string }[];
  candidates: SupportRow[];
  history: SupportRow[];
  canManage: boolean;
  canWork: boolean;
  canReview: boolean;
  canReopen: boolean;
};
export declare const incidentWorkspace: (a: WorkContext) => Promise<SupportIncidentWorkspaceData>;
export declare const incidentDetail: (a: WorkContext, id: string) => Promise<SupportIncidentDetailData>;

export { incidentWork } from "@erpx/support-server/adapters/support-incidents";
