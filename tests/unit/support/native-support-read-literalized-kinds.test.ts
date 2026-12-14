import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const bridge = src('adapters/native-support-read.ts');
const portalSources = src('adapters/ticket-portal-sources.ts');
const sourcePolicy = src('adapters/ticket-source-read-policy.ts');
const evidence = src('adapters/support-evidence.ts');
const portalUnit = src('adapters/ticket-portal-unit.ts');
const ticketRead = src('adapters/support-ticket-read.ts');
const calendar = src('adapters/calendar-support-facts.ts');
const sales = src('adapters/sales-projection.ts');
const serviceTeamReads = src('adapters/service-team-reads.ts');
const preview = src('adapters/portal-preview-sources.ts');
const flowSettings = src('adapters/flow-settings-facts.ts');
const workflowFlowRouting = src('adapters/workflow-flow-routing-facts.ts');
const recordsEmployee = src('adapters/records-employee-requests-owned-facts.ts');
const attachmentMigration = src('adapters/attachment-migration-owner.ts');
const slaAlerts = src('adapters/support-sla-alerts.ts');
const workTeam = src('adapters/work-team-coverage-facts.ts');
const ticketPortalCustomer = src('adapters/ticket-portal-customer.ts');
const attachmentsPortal = src('adapters/attachments-portal-facts.ts');
const incidentRead = src('adapters/support-incident-read.ts');
const serviceAccess = src('adapters/service-access.ts');

// [const name, literal kind, consumer source]
const literalized: ReadonlyArray<readonly [string, string, string]> = [
    ['SUPPORT_RD_TICKET_PORTAL_TICKET_IMAGE', 'support_rd_ticket_portal_ticket_image', portalSources],
    ['SUPPORT_RD_TICKET_PORTAL_INSTALLED', 'support_rd_ticket_portal_installed', portalSources],
    ['SUPPORT_RD_TICKET_PORTAL_IMAGE_FULL', 'support_rd_ticket_portal_image_full', portalSources],
    ['SUPPORT_RD_TICKET_SOURCE_POS_IDS', 'support_rd_ticket_source_pos_ids', sourcePolicy],
    ['SUPPORT_RD_TICKET_SOURCE_POS_IDS_ENFORCED', 'support_rd_ticket_source_pos_ids_enforced', sourcePolicy],
    ['SUPPORT_RD_TICKET_SOURCE_PMS_IDS', 'support_rd_ticket_source_pms_ids', sourcePolicy],
    ['SUPPORT_RD_TICKET_SOURCE_PMS_IDS_ENFORCED', 'support_rd_ticket_source_pms_ids_enforced', sourcePolicy],
    ['SUPPORT_RD_EVIDENCE_ELIGIBILITY', 'support_rd_evidence_eligibility', evidence],
    ['SUPPORT_GD_EVIDENCE_MANAGER', 'support_gd_evidence_manager', evidence],
    ['SUPPORT_GD_EVIDENCE_OWNER', 'support_gd_evidence_owner', evidence],
    // Round 4 (lane542): next-largest consumers, by kinds per file.
    ['SUPPORT_LOCK_TICKET_PORTAL_UNIT', 'support_lock_ticket_portal_unit', portalUnit],
    ['SUPPORT_LOCK_TICKET_PORTAL_COMPANY', 'support_lock_ticket_portal_company', portalUnit],
    ['SUPPORT_LOCK_TICKET_PORTAL_SOURCES', 'support_lock_ticket_portal_sources', portalUnit],
    ['SUPPORT_LOCK_TICKET_SOURCE_ROW', 'support_lock_ticket_source_row', ticketRead],
    ['SUPPORT_GD_TICKET_VERSION_ACCESS', 'support_gd_ticket_version_access', ticketRead],
    ['SUPPORT_RD_TICKET_BY_ID', 'support_rd_ticket_by_id', ticketRead],
    ['SUPPORT_RD_CALENDAR_SUPPORT_TICKETS', 'support_rd_calendar_support_tickets', calendar],
    ['SUPPORT_RD_CALENDAR_SUPPORT_INCIDENTS', 'support_rd_calendar_support_incidents', calendar],
    ['SUPPORT_RD_SALES_SUPPORT_COUNTS', 'support_rd_sales_support_counts', sales],
    ['SUPPORT_RD_SALES_OPEN_SUPPORT_CASES', 'support_rd_sales_open_support_cases', sales],
    ['SUPPORT_RD_SERVICE_TEAM_COVERAGE', 'support_rd_service_team_coverage', serviceTeamReads],
    ['SUPPORT_RD_SERVICE_TEAM_MEMBERS_NAMED', 'support_rd_service_team_members_named', serviceTeamReads],
    ['SUPPORT_RD_TICKET_SOURCE_IMAGE', 'support_rd_ticket_source_image', preview],
    ['SUPPORT_LOCK_PORTAL_PREVIEW_SOURCE', 'support_lock_portal_preview_source', preview],
    // Round 5 (lane556): the final eight exported const kinds.
    ['SUPPORT_RD_SERVICE_COVERAGE_HISTORY', 'support_rd_service_coverage_history', flowSettings],
    ['SUPPORT_RD_SERVICE_TEAM_NAME', 'support_rd_service_team_name', workflowFlowRouting],
    ['SUPPORT_RD_SERVICE_TEAM_NAME', 'support_rd_service_team_name', recordsEmployee],
    ['SUPPORT_RD_ATTACHMENT_MIGRATION_SCOPE', 'support_rd_attachment_migration_scope', attachmentMigration],
    ['SUPPORT_RD_SLA_ALERTS', 'support_rd_sla_alerts', slaAlerts],
    ['SUPPORT_RD_WORK_TEAM_COVERAGE', 'support_rd_work_team_coverage', workTeam],
    ['SUPPORT_RD_TICKET_PORTAL_CUSTOMER_BINDING', 'support_rd_ticket_portal_customer_binding', ticketPortalCustomer],
    ['SUPPORT_RD_TICKET_PORTAL_CUSTOMER_BINDING_PROD', 'support_rd_ticket_portal_customer_binding_prod', ticketPortalCustomer],
    ['SUPPORT_RD_TICKET_PORTAL_CUSTOMER_BINDING_ENG', 'support_rd_ticket_portal_customer_binding_eng', ticketPortalCustomer],
    ['SUPPORT_GD_ATTACHMENT_INCIDENT_VERSION', 'support_gd_attachment_incident_version', attachmentsPortal],
    // retire.support.next-read-family-4: the Workflow service-team authority
    // guard (`GD_SERVICE_TEAM_AUTHORITY`, bind_count 5) was registered in Rust
    // and consumed via `nativeSupportGuardPlan` but missing from the TS
    // arity mirror, so every TS call 422'd before planning.
    ['SUPPORT_GD_SERVICE_TEAM_AUTHORITY', 'support_gd_service_team_authority', serviceAccess],
    ['SUPPORT_RD_INCIDENT_BY_ID', 'support_rd_incident_by_id', incidentRead],
];

describe('native Support read kinds literalized at the largest remaining consumers', () => {
    test('the literalized const exports are gone and consumers pass literals', () => {
        for (const [name, literal, consumer] of literalized) {
            expect(bridge, name).not.toContain(name);
            expect(consumer, name).not.toContain(name);
            expect(consumer, literal).toContain(`'${literal}'`);
        }
    });

    test('the bridge carries no bind-count keys for any literalized kind', () => {
        for (const [name, literal] of literalized) {
            expect(bridge, name).not.toContain(`'${literal}':`);
            expect(bridge.match(new RegExp(`'${literal}'`, 'g')) ?? []).toHaveLength(0);
        }
        // The valid-bindings kind is planned as a fragment, not a counted read.
        expect(bridge).not.toContain("'support_rd_ticket_portal_valid_bindings':");
        expect(bridge).not.toContain("'support_rd_ticket_portal_customer_purchase':");
        // 34 exported const kinds before the lane536 cutover, minus the twelve
        // above, minus the fourteen round-4 kinds, minus the eight round-5 kinds,
        // plus the family-4 service-team authority guard row (never a const export).
        expect(bridge.match(/^export const /gm) ?? []).toHaveLength(0);
    });
});
