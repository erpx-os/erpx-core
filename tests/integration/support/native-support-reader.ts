import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { createNativeSupportReader, type SupportReadTransport } from "../../../modules/support/ui/src/adapters/server/native-support-read";
import { getSupportTicket } from "@erpx/support-server/public/support";

/**
 * Test transport for the mounted native Support GET routes (W255 cutover).
 * The integration suites lease PostgreSQL without booting the native
 * composition, so this transport answers the exact reader paths from the
 * leased rows through the remaining live ticket reader: it carries no SQL
 * of its own beyond plain row selects, maps live-reader denials onto the
 * native error envelope, and applies the purchase gate to the incident
 * list only when package enforcement is on (no grant row for the company
 * -> PACKAGE_REQUIRED); detail and evidence inherit the live ticket
 * reader's own purchase gate.
 * Detail/evidence write-capability derivation is owned by the native Rust
 * read suites; this transport returns those flags false and the suites
 * assert readability, history, items and gating through it instead.
 */
const configuration = JSON.stringify({
    privateBaseUrl: "http://127.0.0.1:3105",
    timeoutMs: 10000,
    production: false,
    holdings: [{ origin: "https://acme.example.test", holdingSlug: "test", holdingId: "h001" }],
});

const errorResponse = (status: number, code: string, message: string) =>
    new Response(JSON.stringify({ error: { code, message } }), { status, headers: { "content-type": "application/json" } });
const dataResponse = (data: unknown) =>
    new Response(JSON.stringify({ data }), { status: 200, headers: { "content-type": "application/json" } });

async function purchaseGate(db: SqlDatabase, actor: WorkContext): Promise<Response | null> {
    if (process.env.ERPX_SUPPORT_PACKAGE_ENFORCEMENT !== "enforced") return null;
    const grant = await db.prepare("SELECT 1 AS found FROM company_package_grants WHERE company_id=? AND package_id='support' LIMIT 1")
        .bind(actor.companyId).first<{ found: number }>();
    return grant ? null : errorResponse(403, "PACKAGE_REQUIRED", "The Support package is required for this read.");
}

function denial(error: unknown): Response {
    const candidate = error as { status?: unknown; code?: unknown; message?: unknown };
    const status = typeof candidate?.status === "number" ? candidate.status : 404;
    const code = typeof candidate?.code === "string" ? candidate.code : "SUPPORT_TICKET_NOT_FOUND";
    return errorResponse(status, code, typeof candidate?.message === "string" ? candidate.message : "Ticket not found in this scope.");
}

export function nativeSupportFor(db: SqlDatabase, actor: WorkContext) {
    const transport: SupportReadTransport = async (url) => {
        if (url.pathname.endsWith("/support/incidents")) {
            const gated = await purchaseGate(db, actor);
            if (gated) return gated;
        }
        const id = url.searchParams.get("id");
        if (url.pathname.endsWith("/support/evidence")) {
            if (!id) return errorResponse(422, "SUPPORT_EVIDENCE_SELECTOR_INVALID", "Choose one bounded Support record.");
            try { await getSupportTicket(actor, id); } catch (error) { return denial(error); }
            const items = (await db.prepare("SELECT * FROM attachments WHERE company_id=? AND owner_type='support_ticket' AND owner_id=? ORDER BY created_at,id")
                .bind(actor.companyId, id).all()).results;
            return dataResponse({ items, canChange: false, canShare: false });
        }
        if (url.pathname.endsWith("/support/incidents")) {
            if (id) {
                const row = await db.prepare("SELECT * FROM support_incidents WHERE id=? AND company_id=?")
                    .bind(id, actor.companyId).first();
                if (!row) return errorResponse(404, "SUPPORT_INCIDENT_NOT_FOUND", "Incident is not available in this scope.");
                const links = (await db.prepare("SELECT * FROM support_incident_tickets WHERE incident_id=? ORDER BY linked_at,incident_id")
                    .bind(id).all()).results;
                const history = (await db.prepare("SELECT * FROM support_incident_events WHERE incident_id=? ORDER BY version DESC")
                    .bind(id).all()).results;
                return dataResponse({ row, links, recipients: [], candidates: [], history, canManage: false, canWork: false, canReview: false, canReopen: false });
            }
            const items = (await db.prepare("SELECT * FROM support_incidents WHERE company_id=? ORDER BY created_at,id")
                .bind(actor.companyId).all()).results;
            return dataResponse({ items, tickets: [], canManage: false });
        }
        if (!id) return errorResponse(422, "SUPPORT_TICKET_SELECTOR_INVALID", "Choose one bounded Support record.");
        let row: Awaited<ReturnType<typeof getSupportTicket>>;
        try { row = await getSupportTicket(actor, id); } catch (error) { return denial(error); }
        const history = (await db.prepare("SELECT * FROM support_ticket_events WHERE ticket_id=? ORDER BY version DESC")
            .bind(id).all()).results;
        const incidents = (await db.prepare("SELECT i.* FROM support_incidents i JOIN support_incident_tickets t ON t.incident_id=i.id WHERE t.ticket_id=? AND t.active=true ORDER BY i.created_at,i.id")
            .bind(id).all()).results;
        return dataResponse({
            row, history, incidents, notes: [], recipients: [],
            canWork: false, canManage: false, canReport: false, canConfirm: false, canReadOrder: false, canReopen: false,
            managedInFieldService: row.source_kind === "field_service",
            slaClock: row.sla_clock_json ? JSON.parse(String(row.sla_clock_json)) : null,
            slaPolicies: [], now: Date.now(),
        });
    };
    const reader = createNativeSupportReader(configuration, transport);
    const incoming = new Headers({
        host: "acme.example.test",
        cookie: "test-session",
        "x-erpx-context-company": actor.companyId,
        "x-erpx-context-assignment": actor.assignmentId,
        "x-erpx-context-assignment-version": String((actor as { assignmentVersion?: number }).assignmentVersion ?? 1),
        "x-erpx-context-revision": String((actor as { revision?: number }).revision ?? 1),
        ...(actor.branchId ? { "x-erpx-workspace-branch": actor.branchId } : {}),
        ...(actor.departmentId ? { "x-erpx-workspace-department": actor.departmentId } : {}),
    });
    return {
        detail: (id: string) => reader.detail(incoming, "test", id),
        evidence: (id: string) => reader.evidence(incoming, "test", id),
        incidents: () => reader.incidents(incoming, "test"),
        incident: (id: string) => reader.incident(incoming, "test", id),
    };
}
