/** Compatibility entry; its legacy implementation is tracked in ownership.json. */
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SupportRow } from "@erpx/support-server/application/command";
import type { SupportClock } from "@erpx/support-server/domain/support-clock";

/** Type-only compatibility for downstream `typeof` projections; no runtime TypeScript reader remains. */
type SupportWorkspaceData = {
  items: SupportRow[];
  sources: SupportRow[];
  canCreate: boolean;
  canCreateOrder: boolean;
  ownReportsOnly: boolean;
};
type SupportRecipient = { id: string; name: string };
export declare const supportWorkspace: (a: WorkContext) => Promise<SupportWorkspaceData>;
export declare const supportRecipients: (a: WorkContext, orderId: string) => Promise<SupportRecipient[]>;
type SupportDetailData = {
  incidents: SupportRow[];
  now: number;
  row: SupportRow;
  recipients: SupportRecipient[];
  history: SupportRow[];
  notes: SupportRow[];
  canWork: boolean;
  canManage: boolean;
  canReport: boolean;
  canConfirm: boolean;
  canReadOrder: boolean;
  slaClock: SupportClock | null;
  slaPolicies: { id: string; name: string; version: number }[];
  managedInFieldService: boolean;
  canReopen: boolean;
};
export declare const supportDetail: (a: WorkContext, id: string) => Promise<SupportDetailData>;

export { getSupportTicket, supportWorkspacePurchaseAccess, supportWork } from "@erpx/support-server/adapters/support";
