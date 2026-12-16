import type { SupportRow } from "@erpx/support-server/application/command";
import type { SupportContextRow, SupportSessionView } from "@erpx/support-server/domain/support-sessions";

export type SupportSessionWorkspace = {
    actorId: string;
    rows: SupportSessionView[];
    tickets: SupportRow[];
};

export type SupportSessionDetail = {
    row: SupportSessionView;
    capabilities: SupportRow[];
    history: SupportRow[];
    capabilityHistory: SupportRow[];
    context: (Pick<SupportContextRow, "ticket_id" | "order_number" | "order_kind" | "order_state" | "due_date" | "currency_code"> & {
        evidence: SupportRow[];
    }) | null;
};
