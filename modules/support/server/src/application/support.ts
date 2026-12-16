import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SupportRow, SupportMutation, SupportCommandPorts } from "@erpx/support-server/application/command";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { AuthorizedSourceRecord } from "@erpx/records-server/public/source-record-policy";
import { supportWorkItems } from "@erpx/support-server/domain/support";
function supportRead(ports: Pick<SupportCommandPorts, "authorize">, a: WorkContext) { ports.authorize(a, hasPermission(a, "support.read") ? "support.read" : "records.read"); }
interface SupportReadPorts {
    authorize: SupportCommandPorts["authorize"];
    error: SupportCommandPorts["error"];
    ticket(a: WorkContext, id: string): Promise<SupportRow | null>;
    sourceVisible(a: WorkContext, row: SupportRow): Promise<boolean>;
}
export function createGetSupportTicket(ports: SupportReadPorts) { return async (a: WorkContext, id: string) => { supportRead(ports, a); const r = await ports.ticket(a, id); if (!r)
    throw ports.error(hasPermission(a, 'support.read') ? 404 : 403, 'SUPPORT_TICKET_NOT_FOUND', 'Ticket not found in this scope.'); if (!await ports.sourceVisible(a, r))
    throw ports.error(404, 'SUPPORT_TICKET_NOT_FOUND', 'Ticket source is unavailable in this scope.'); return r; }; }
export function createSupportWork(ports: {
    tickets(a: WorkContext): Promise<SupportRow[]>;
    sourceVisible(a: WorkContext, row: SupportRow): Promise<boolean>;
}) { return async (a: WorkContext) => { if (!hasPermission(a, 'records.read') && !hasPermission(a, 'support.read'))
    return []; const candidates = await ports.tickets(a), rows: SupportRow[] = []; for (const row of candidates)
    if (await ports.sourceVisible(a, row))
        rows.push(row); return supportWorkItems(a, rows); }; }
export function createSupportRecipients(ports: Pick<SupportCommandPorts, "authorize"> & {
    recipients(a: WorkContext, id: string): Promise<{
        id: string;
        name: string;
    }[]>;
}) { return async (a: WorkContext, id: string) => { ports.authorize(a, 'support.read'); return ports.recipients(a, id); }; }
export function createSupportTicketSourceGuards(ports: {
    ticket(a: WorkContext, id: string): Promise<SupportRow>;
    current(a: WorkContext, id: string, version: number, key: string, step: string): Promise<SupportMutation>;
    source(a: WorkContext, input: {
        kind: AuthorizedSourceRecord["kind"];
        id: string;
    }): Promise<AuthorizedSourceRecord>;
    origin(a: WorkContext, key: string, source: AuthorizedSourceRecord, step: string): Promise<SupportMutation>;
    combine(current: SupportMutation, origin: SupportMutation): SupportMutation;
}) { return async (a: WorkContext, key: string, id: string, version: number, step: string) => { const row = await ports.ticket(a, id), current = await ports.current(a, id, version, key, step); if (!row.source_record_json)
    return current; const original = JSON.parse(String(row.source_record_json)), source = await ports.source(a, { kind: original.kind, id: original.id }); return ports.combine(current, await ports.origin(a, key, source, `${step}-origin`)); }; }
