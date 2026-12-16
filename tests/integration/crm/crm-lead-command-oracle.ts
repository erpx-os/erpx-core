/**
 * Native-seeding oracle for retained CRM lead qualification, quotation and PMS win reads.
 *
 * The TypeScript `qualify` and `win-pms` writers were retired with the native
 * CRM lead command (`modules/crm/server/src/adapters/leads_native.rs` + the
 * composition `CrmLeadCommand` effects). This helper is test-only. It writes
 * the same `crm_leads`, `crm_opportunities` and immutable `crm_case_events`
 * rows as the native owner adapter so the retained CRM detail, Work, forecast
 * and analytics assertions remain meaningful.
 *
 * It also re-reads the owner witnesses the native composition supplies:
 * Finance customer status through the reviewed account link, Commerce
 * company currency, current Sales recipient eligibility and the confirmed PMS
 * reservation/property/guest-sharing source. It intentionally does not
 * emulate Workflow receipts, package purchase enforcement, Account session
 * resolution or collaboration notifications; those native command paths are
 * covered by the Rust owner and composition tests. Do not import this module
 * outside tests.
 */
import type {SqlDatabase,TransactionalSqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import { commercialOwnerProjectionSources as identity_accessProjectionSources } from "@erpx/identity-access-server/public/commercial-owner-projection-sources";
import { commercialOwnerProjectionSources as people_payrollProjectionSources } from "@erpx/people-payroll-server/public/commercial-owner-projection-sources";
// Lane 264: prod salesRecipientEligibility retired; local copy is the byte
// oracle for the native eligibility statements.
const salesRecipientEligibility = (scopeAlias: 'o' | 'c' | 'l' = 'o', ownerColumn: 'c.owner_id' | 'l.owner_id' | 'a.user_id' = 'c.owner_id') =>
  `EXISTS(SELECT 1 FROM (${identity_accessProjectionSources.assignments}) a JOIN (${people_payrollProjectionSources.hr_people}) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (${people_payrollProjectionSources.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))`.replaceAll('o.', `${scopeAlias}.`).replaceAll('c.owner_id', ownerColumn);

/** Seed the native link-quote after-image for retained CRM consumers. */
export async function linkNativeQuote(
  db: TransactionalSqlDatabase,
  input: {leadId: string; quoteId: string; key: string; reason: string; scope: NativeLeadScope},
) {
  const {leadId, quoteId, key, reason, scope} = input;
  await db.transaction(async (tx) => {
    const lead = await leadForUpdate(tx, leadId, scope);
    const source = await tx.prepare(
      "SELECT o.id,o.version,q.version quote_version,q.subtotal_minor FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id JOIN commerce_orders q ON q.id=? AND q.kind='quote' AND q.state='confirmed' AND q.company_id=l.company_id AND q.branch_id=l.branch_id AND q.department_id IS NOT DISTINCT FROM l.department_id AND q.party_id=o.customer_id AND q.currency=o.currency WHERE o.lead_id=? AND o.stage='discovery' FOR UPDATE OF o",
    ).bind(quoteId, leadId).first<{id:string; version:number; quote_version:number; subtotal_minor:number}>();
    if (!lead || lead.owner_id !== scope.actorId || !source)
      failure("CRM_SOURCE_CHANGED", 409);
    const now = scope.now ?? Date.now(), expectedVersion = Number(source.version), leadVersion = Number(lead.version);
    const command = {action:"link-quote", expectedVersion, leadVersion, quoteId, quoteVersion:Number(source.quote_version), reason};
    await tx.prepare(
      "UPDATE crm_opportunities SET quote_id=?,quote_version=?,expected_minor=?,stage='proposal',version=version+1,updated_at=? WHERE id=?",
    ).bind(quoteId, source.quote_version, source.subtotal_minor, now, source.id).run();
    await tx.prepare(
      "UPDATE crm_leads SET version=version+1,updated_at=? WHERE id=?",
    ).bind(now, leadId).run();
    for (const [suffix, opportunityId, version, action, snapshot] of [
      ["lead", null, leadVersion+1, "opportunity-link-quote", command],
      ["deal", source.id, expectedVersion+1, "link-quote", {...command, stage:"proposal"}],
    ] as const) {
      await tx.prepare(
        "INSERT INTO crm_case_events(id,lead_id,opportunity_id,version,action,actor_id,reason,snapshot_json,created_at) VALUES(?,?,?,?,?,?,?,?,?)",
      ).bind(`crm-event-${key}-${suffix}`, leadId, opportunityId, version, action, scope.actorId, reason, JSON.stringify(snapshot), now).run();
    }
  });
}

function failure(code: string, status: number): never {
  throw Object.assign(new Error(code), {code, status});
}

type LeadRow = Readonly<{
  id: string;
  owner_id: string;
  status: string;
  version: number;
  branch_id: string;
  department_id: string | null;
}>;

type OpportunityRow = Readonly<{
  id: string;
  stage: string;
  version: number;
}>;

export type NativeLeadScope = Readonly<{
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  actorId: string;
  now?: number;
}>;

const leadForUpdate = (
  tx: SqlDatabase,
  leadId: string,
  scope: NativeLeadScope,
): Promise<LeadRow | null> =>
  tx
    .prepare(
      "SELECT l.id,l.owner_id,l.status,l.version,l.branch_id,l.department_id FROM crm_leads l WHERE l.id=? AND l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) FOR UPDATE OF l",
    )
    .bind(leadId, scope.companyId, scope.branchId, scope.branchId, scope.departmentId, scope.departmentId)
    .first<LeadRow>();

const requireRecipient = async (
  tx: SqlDatabase,
  leadId: string,
): Promise<void> => {
  const eligible = await tx
    .prepare(
      `SELECT EXISTS(SELECT 1 FROM crm_leads l WHERE l.id=? AND ${salesRecipientEligibility("l", "l.owner_id")}) eligible`,
    )
    .bind(leadId)
    .first<{eligible: boolean}>();
  if (!eligible?.eligible) failure("CRM_RECIPIENT_REQUIRED", 403);
};

export type NativeQualify = Readonly<{
  key: string;
  leadId: string;
  customerId: string;
  expectedVersion: number;
  expectedValue: string;
  closeDate: string;
  reason: string;
  scope: NativeLeadScope;
}>;

/**
 * Write the native qualification after-image: one opportunity, the qualified
 * lead and both immutable case events. The opportunity id is the native
 * deterministic `opportunity-${key}`.
 */
export async function qualifyNativeLead(
  db: TransactionalSqlDatabase,
  input: NativeQualify,
): Promise<{id: string; version: number; opportunityId: string}> {
  return db.transaction(async (tx) => {
    const {scope} = input;
    const opportunityId = `opportunity-${input.key}`;
    const dealEvent = `crm-event-${input.key}-deal`;
    const leadEvent = `crm-event-${input.key}-lead`;
    const lead = await leadForUpdate(tx, input.leadId, scope);
    if (!lead) failure("CRM_LEAD_NOT_FOUND", 404);
    const prior = await tx
      .prepare("SELECT 1 FROM crm_case_events WHERE id=?")
      .bind(dealEvent)
      .first();
    if (prior)
      return {
        id: input.leadId,
        version: Number(lead.version),
        opportunityId,
      };
    if (Number(lead.version) !== input.expectedVersion)
      failure("CRM_LEAD_VERSION_CHANGED", 409);
    if (lead.owner_id !== scope.actorId) failure("CRM_OWNER_REQUIRED", 403);
    if (lead.status !== "open") failure("CRM_STATE_CHANGED", 409);
    await requireRecipient(tx, input.leadId);
    const customer = await tx
      .prepare(
        "SELECT p.id FROM crm_leads l JOIN crm_accounts a ON a.id=l.account_id AND a.company_id=l.company_id JOIN finance_parties p ON p.id=a.finance_party_id AND p.company_id=l.company_id WHERE l.id=? AND l.company_id=? AND p.id=? AND p.kind='customer' AND p.status='active' AND a.reviewed_by IS NOT NULL",
      )
      .bind(input.leadId, scope.companyId, input.customerId)
      .first<{id: string}>();
    if (!customer) failure("CRM_SOURCE_CHANGED", 409);
    const settings = await tx
      .prepare("SELECT currency FROM commerce_settings WHERE company_id=?")
      .bind(scope.companyId)
      .first<{currency: string}>();
    if (!settings?.currency) failure("CRM_CURRENCY_REQUIRED", 409);
    const [whole, fraction = ""] = input.expectedValue.split(".");
    const expectedMinor =
      Number(whole) * 100 + Number((fraction + "00").slice(0, 2));
    const now = scope.now ?? Date.now();
    const reason = input.reason.trim();
    await tx
      .prepare(
        "INSERT INTO crm_opportunities(id,lead_id,customer_id,expected_minor,currency,close_date,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?)",
      )
      .bind(
        opportunityId,
        input.leadId,
        input.customerId,
        expectedMinor,
        settings.currency,
        input.closeDate,
        scope.actorId,
        now,
        now,
      )
      .run();
    const updated = await tx
      .prepare(
        "UPDATE crm_leads SET status='qualified',version=version+1,updated_at=? WHERE id=? AND company_id=? AND owner_id=? AND status='open' AND version=?",
      )
      .bind(now, input.leadId, scope.companyId, scope.actorId, input.expectedVersion)
      .run();
    if (updated.meta.changes !== 1) failure("CRM_SOURCE_CHANGED", 409);
    const snapshot = JSON.stringify({
      action: "qualify",
      expectedVersion: input.expectedVersion,
      customerId: input.customerId,
      expectedValue: input.expectedValue,
      closeDate: input.closeDate,
      reason,
    });
    await tx
      .prepare(
        "INSERT INTO crm_case_events(id,lead_id,opportunity_id,version,action,actor_id,reason,snapshot_json,created_at) VALUES(?,?,?,1,'qualify',?,?,?,?)",
      )
      .bind(
        dealEvent,
        input.leadId,
        opportunityId,
        scope.actorId,
        reason,
        snapshot,
        now,
      )
      .run();
    await tx
      .prepare(
        "INSERT INTO crm_case_events(id,lead_id,opportunity_id,version,action,actor_id,reason,snapshot_json,created_at) VALUES(?,?,NULL,?,'qualify',?,?,?,?)",
      )
      .bind(
        leadEvent,
        input.leadId,
        input.expectedVersion + 1,
        scope.actorId,
        reason,
        snapshot,
        now,
      )
      .run();
    return {
      id: input.leadId,
      version: input.expectedVersion + 1,
      opportunityId,
    };
  });
}

export type NativeWinPms = Readonly<{
  key: string;
  leadId: string;
  reservationId: string;
  propertyId: string;
  expectedVersion: number;
  leadVersion: number;
  reason: string;
  scope: NativeLeadScope;
}>;

/**
 * Write the native PMS win after-image, including the reservation total from
 * the PMS stay records and both immutable case events.
 */
export async function winNativePmsLead(
  db: TransactionalSqlDatabase,
  input: NativeWinPms,
): Promise<{
  id: string;
  version: number;
  leadVersion: number;
  stage: string;
}> {
  return db.transaction(async (tx) => {
    const {scope} = input;
    const lead = await leadForUpdate(tx, input.leadId, scope);
    if (!lead) failure("CRM_LEAD_NOT_FOUND", 404);
    const opportunity = await tx
      .prepare(
        "SELECT id,stage,version FROM crm_opportunities WHERE lead_id=? FOR UPDATE OF crm_opportunities",
      )
      .bind(input.leadId)
      .first<OpportunityRow>();
    if (!opportunity) failure("CRM_OPPORTUNITY_NOT_FOUND", 404);
    const dealEvent = `crm-event-${input.key}-deal`;
    const leadEvent = `crm-event-${input.key}-lead`;
    const prior = await tx
      .prepare("SELECT 1 FROM crm_case_events WHERE id=?")
      .bind(dealEvent)
      .first();
    if (prior)
      return {
        id: input.leadId,
        version: Number(opportunity.version),
        leadVersion: Number(lead.version),
        stage: "won",
      };
    if (Number(lead.version) !== input.leadVersion)
      failure("CRM_LEAD_VERSION_CHANGED", 409);
    if (lead.status !== "qualified") failure("CRM_STATE_CHANGED", 409);
    if (Number(opportunity.version) !== input.expectedVersion)
      failure("CRM_OPPORTUNITY_VERSION_CHANGED", 409);
    if (lead.owner_id !== scope.actorId) failure("CRM_OWNER_REQUIRED", 403);
    if (!["discovery", "proposal", "negotiation"].includes(opportunity.stage))
      failure("CRM_STATE_CHANGED", 409);
    await requireRecipient(tx, input.leadId);
    const contact = await tx
      .prepare("SELECT contact_id FROM crm_leads WHERE id=? AND company_id=?")
      .bind(input.leadId, scope.companyId)
      .first<{contact_id: string | null}>();
    if (!contact?.contact_id) failure("CRM_SOURCE_CHANGED", 409);
    const reservation = await tx
      .prepare(
        "SELECT r.id,COALESCE((SELECT SUM((price->>'net')::bigint) FROM pms_records s CROSS JOIN LATERAL jsonb_array_elements(s.data_json::jsonb->'prices') price WHERE s.kind='stay' AND s.property_id=p.id AND s.data_json::jsonb->>'reservationId'=r.id),0)::bigint expected_minor FROM pms_records r JOIN pms_properties p ON p.id=r.property_id JOIN crm_guest_links g ON g.guest_id=r.data_json::jsonb->>'guestId' AND g.property_id=p.id AND g.company_id=p.company_id WHERE r.id=? AND r.kind='reservation' AND r.property_id=? AND r.data_json::jsonb->>'state'='confirmed' AND p.company_id=? AND p.branch_id=? AND g.sharing_state='granted' AND g.contact_id=?",
      )
      .bind(
        input.reservationId,
        input.propertyId,
        scope.companyId,
        lead.branch_id,
        contact.contact_id,
      )
      .first<{id: string; expected_minor: number}>();
    if (!reservation) failure("CRM_SOURCE_CHANGED", 409);
    const now = Date.now();
    const reason = input.reason.trim();
    const updated = await tx
      .prepare(
        "UPDATE crm_opportunities SET reservation_id=?,win_source='pms',won_at=?,expected_minor=?,stage='won',version=version+1,updated_at=? WHERE id=? AND version=? AND stage IN ('discovery','proposal','negotiation')",
      )
      .bind(
        input.reservationId,
        now,
        Number(reservation.expected_minor),
        now,
        opportunity.id,
        input.expectedVersion,
      )
      .run();
    if (updated.meta.changes !== 1) failure("CRM_SOURCE_CHANGED", 409);
    const leadUpdated = await tx
      .prepare(
        "UPDATE crm_leads SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?",
      )
      .bind(now, input.leadId, scope.companyId, input.leadVersion)
      .run();
    if (leadUpdated.meta.changes !== 1) failure("CRM_LEAD_STATE_CHANGED", 409);
    const snapshot = JSON.stringify({
      action: "win-pms",
      expectedVersion: input.expectedVersion,
      leadVersion: input.leadVersion,
      reservationId: input.reservationId,
      propertyId: input.propertyId,
      reason,
      stage: "won",
    });
    await tx
      .prepare(
        "INSERT INTO crm_case_events(id,lead_id,opportunity_id,version,action,actor_id,reason,snapshot_json,created_at) VALUES(?,?,NULL,?,'opportunity-win-pms',?,?,?,?)",
      )
      .bind(
        leadEvent,
        input.leadId,
        input.leadVersion + 1,
        scope.actorId,
        reason,
        snapshot,
        now,
      )
      .run();
    await tx
      .prepare(
        "INSERT INTO crm_case_events(id,lead_id,opportunity_id,version,action,actor_id,reason,snapshot_json,created_at) VALUES(?,?,?,?,'win-pms',?,?,?,?)",
      )
      .bind(
        dealEvent,
        input.leadId,
        opportunity.id,
        input.expectedVersion + 1,
        scope.actorId,
        reason,
        snapshot,
        now,
      )
      .run();
    return {
      id: input.leadId,
      version: input.expectedVersion + 1,
      leadVersion: input.leadVersion + 1,
      stage: "won",
    };
  });
}
