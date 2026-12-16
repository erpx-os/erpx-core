import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { SupportCommandPorts, SupportRow } from "@erpx/support-server/application/command";
import { incidentWorkItems } from "@erpx/support-server/domain/support-incidents";
export function createGetSupportIncident(ports: Pick<SupportCommandPorts, "authorize" | "error"> & {
    incident(a: WorkContext, id: string): Promise<SupportRow | null>;
}) { return async (a: WorkContext, id: string) => { ports.authorize(a, 'support.read'); const r = await ports.incident(a, id); if (!r)
    throw ports.error(404, 'SUPPORT_INCIDENT_NOT_FOUND', 'Incident is not available in this scope.'); return r; }; }
export function createIncidentWork(ports: {
    incidents(a: WorkContext): Promise<SupportRow[]>;
}) { return async (a: WorkContext) => !hasPermission(a, 'support.read') ? [] : incidentWorkItems(a, await ports.incidents(a)); }
