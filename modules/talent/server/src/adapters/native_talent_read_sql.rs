//! Owner-owned caller-unit read plans for Talent. Generated from the retired
//! TypeScript SELECT literals with the exact positional payloads; the mounted
//! `talent/command-plan` route resolves the kind here and returns the statement
//! for the caller to prepare and execute on its own already-open unit.
//!
//! Reads carry no receipt/audit/outbox ledger: the caller executes them on the
//! same unit as the surrounding command. No SQL is ever accepted from the wire
//! and no TypeScript SQL remains for these kinds.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound and `bind_count` the number
/// of positional arguments the caller must send.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeTalentReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the TypeScript `nativeTalentDetail` application-event
/// history read. The caller binds `[application_id]` on its open unit.
pub const RD_APPLICATION_EVENTS: &str = "talent_rd_application_events";
const SQL_RD_APPLICATION_EVENTS: &str =
    "SELECT * FROM talent_application_events WHERE application_id=? ORDER BY version";
const READ_APPLICATION_EVENTS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_APPLICATION_EVENTS,
    sql: SQL_RD_APPLICATION_EVENTS,
    bind_count: 1,
};

/// Native successor of the TypeScript `nativeTalentDetail` proposal read.
pub const RD_PROPOSALS: &str = "talent_rd_proposals";
const SQL_RD_PROPOSALS: &str = "SELECT * FROM talent_proposals WHERE application_id=?";
const READ_PROPOSALS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PROPOSALS,
    sql: SQL_RD_PROPOSALS,
    bind_count: 1,
};

/// Native successor of the TypeScript `nativeTalentDetail` offer read.
pub const RD_OFFERS: &str = "talent_rd_offers";
const SQL_RD_OFFERS: &str = "SELECT * FROM talent_offers WHERE application_id=?";
const READ_OFFERS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_OFFERS,
    sql: SQL_RD_OFFERS,
    bind_count: 1,
};

/// Native successor of the TypeScript `nativeTalentDetail` accepted-hire
/// handoff read.
pub const RD_HIRE_HANDOFFS: &str = "talent_rd_hire_handoffs";
const SQL_RD_HIRE_HANDOFFS: &str = "SELECT * FROM talent_hire_handoffs WHERE offer_id=?";
const READ_HIRE_HANDOFFS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_HIRE_HANDOFFS,
    sql: SQL_RD_HIRE_HANDOFFS,
    bind_count: 1,
};

/// Native successor of the TypeScript `candidatePrivacyWorkspace` candidate
/// privacy-event history read. The caller binds `[candidate_id, company_id]`
/// on its open unit.
pub const RD_PRIVACY_HISTORY: &str = "talent_rd_privacy_history";
const SQL_RD_PRIVACY_HISTORY: &str = "SELECT id,action,candidate_version,created_at FROM talent_candidate_privacy_events WHERE candidate_id=? AND company_id=? ORDER BY candidate_version,id";
const READ_PRIVACY_HISTORY: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PRIVACY_HISTORY,
    sql: SQL_RD_PRIVACY_HISTORY,
    bind_count: 2,
};

/// Native successor of the TypeScript `peopleHireHandoffFacts`
/// hire-consumption receipt read. The caller binds `[handoff_id, company_id]`
/// on its open unit.
pub const RD_CONSUME_HIRE_HANDOFF_RECEIPT: &str = "talent_rd_consume_hire_handoff_receipt";
const SQL_RD_CONSUME_HIRE_HANDOFF_RECEIPT: &str =
    "SELECT id FROM talent_hire_consumption_receipts WHERE handoff_id=? AND company_id=?";
const READ_CONSUME_HIRE_HANDOFF_RECEIPT: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_CONSUME_HIRE_HANDOFF_RECEIPT,
    sql: SQL_RD_CONSUME_HIRE_HANDOFF_RECEIPT,
    bind_count: 2,
};

/// Native successors of the TypeScript `nativeTalentWorkspace` list reads. The
/// caller binds `[company_id, branch_id, branch_id, department_id,
/// department_id]` (requisitions) or `[company_id]` (candidates) on its unit.
pub const RD_WORKSPACE_REQUISITIONS: &str = "talent_rd_workspace_requisitions";
const SQL_RD_WORKSPACE_REQUISITIONS: &str = "SELECT * FROM talent_requisitions WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY updated_at DESC";
const READ_WORKSPACE_REQUISITIONS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKSPACE_REQUISITIONS,
    sql: SQL_RD_WORKSPACE_REQUISITIONS,
    bind_count: 5,
};

pub const RD_WORKSPACE_CANDIDATES: &str = "talent_rd_workspace_candidates";
const SQL_RD_WORKSPACE_CANDIDATES: &str = "SELECT id,legal_name,email,phone,retention_until,status,version,updated_at FROM talent_candidates WHERE company_id=? ORDER BY updated_at DESC";
const READ_WORKSPACE_CANDIDATES: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKSPACE_CANDIDATES,
    sql: SQL_RD_WORKSPACE_CANDIDATES,
    bind_count: 1,
};

/// Native successor of the TypeScript `SensitiveAttachmentTalentFacts`
/// offer row read. The caller binds `[offer_id, company_id]` on its unit.
pub const RD_SENSITIVE_OFFER: &str = "talent_rd_sensitive_offer";
const SQL_RD_SENSITIVE_OFFER: &str = "SELECT o.company_id,o.version,r.branch_id,r.department_id,a.owner_id,CASE WHEN (o.status<>'accepted' OR EXISTS(SELECT 1 FROM talent_hire_handoffs handoff JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=handoff.id AND receipt.company_id=handoff.company_id AND receipt.source_offer_version=handoff.source_offer_version WHERE handoff.offer_id=o.id AND handoff.company_id=o.company_id)) THEN 0 ELSE 1 END pending_hire_delivery FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE o.id=? AND o.company_id=?";
const READ_SENSITIVE_OFFER: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SENSITIVE_OFFER,
    sql: SQL_RD_SENSITIVE_OFFER,
    bind_count: 2,
};

/// Native successor of the TypeScript `SensitiveAttachmentTalentFacts`
/// application row read. The caller binds `[user_id, user_id, user_id,
/// target_id, company_id]` on its unit.
pub const RD_SENSITIVE_APPLICATIONS: &str = "talent_rd_sensitive_applications";
const SQL_RD_SENSITIVE_APPLICATIONS: &str = "SELECT c.company_id,c.version,min(r.branch_id) FILTER (WHERE a.owner_id=?) owner_branch_id,min(r.department_id) FILTER (WHERE a.owner_id=?) owner_department_id,CASE WHEN EXISTS(SELECT 1 FROM talent_applications owned WHERE owned.candidate_id=c.id AND owned.company_id=c.company_id AND owned.owner_id=?) THEN 1 ELSE 0 END is_owner FROM talent_candidates c LEFT JOIN talent_applications a ON a.candidate_id=c.id AND a.company_id=c.company_id LEFT JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE c.id=? AND c.company_id=? GROUP BY c.id,c.company_id,c.version";
const READ_SENSITIVE_APPLICATIONS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SENSITIVE_APPLICATIONS,
    sql: SQL_RD_SENSITIVE_APPLICATIONS,
    bind_count: 5,
};

/// Native successor of the TypeScript `peopleHireHandoffFacts` accepted hire
/// source row read. The caller binds `[handoff_id, company_id]` on its unit.
pub const RD_HIRE_SOURCE_ROW: &str = "talent_rd_hire_source_row";
const SQL_RD_HIRE_SOURCE_ROW: &str = "SELECT h.*,o.version offer_version,o.status offer_status,o.start_date,o.currency,o.base_amount_minor,o.accepted_evidence,r.job_title,c.version candidate_version,c.status candidate_status,c.retention_until,c.legal_name,c.email,c.phone,c.privacy_hold,c.consent_evidence FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id JOIN talent_candidates c ON c.id=h.candidate_id AND c.id=a.candidate_id AND c.company_id=h.company_id WHERE h.id=? AND h.company_id=?";
const READ_HIRE_SOURCE_ROW: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_HIRE_SOURCE_ROW,
    sql: SQL_RD_HIRE_SOURCE_ROW,
    bind_count: 2,
};

/// Native successor of the TypeScript `peopleHireHandoffFacts` hire queue read.
/// The caller binds `[company_id]` on its unit.
pub const RD_HIRE_HANDOFF_QUEUE: &str = "talent_rd_hire_handoff_queue";
const SQL_RD_HIRE_HANDOFF_QUEUE: &str = "SELECT h.*,o.application_id,o.currency,o.base_amount_minor,o.start_date,o.version offer_version,c.legal_name,c.version candidate_version,c.status candidate_status,r.job_title,x.id receipt_id,x.person_id,x.engagement_id FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id JOIN talent_candidates c ON c.id=h.candidate_id AND c.company_id=h.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id AND a.candidate_id=c.id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id LEFT JOIN talent_hire_consumption_receipts x ON x.handoff_id=h.id AND x.company_id=h.company_id WHERE h.company_id=? ORDER BY h.created_at,h.id";
const READ_HIRE_HANDOFF_QUEUE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_HIRE_HANDOFF_QUEUE,
    sql: SQL_RD_HIRE_HANDOFF_QUEUE,
    bind_count: 1,
};

/// Native successors of the TypeScript `talentOwnerSourceQuery` candidate
/// image reads in `adapters/purchases.ts`. The caller binds `[id, company_id]`
/// on its open unit. The file variant strips the private version/updated_at
/// columns, byte-for-byte matching the retired TS literal.
pub const RD_CANDIDATE_SOURCE_IMAGE: &str = "talent_rd_candidate_source_image";
const SQL_RD_CANDIDATE_SOURCE_IMAGE: &str =
    "SELECT to_jsonb(c)::text image FROM talent_candidates c WHERE c.id=? AND c.company_id=?";
const READ_CANDIDATE_SOURCE_IMAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_CANDIDATE_SOURCE_IMAGE,
    sql: SQL_RD_CANDIDATE_SOURCE_IMAGE,
    bind_count: 2,
};

pub const RD_CANDIDATE_SOURCE_IMAGE_FILE: &str = "talent_rd_candidate_source_image_file";
const SQL_RD_CANDIDATE_SOURCE_IMAGE_FILE: &str = "SELECT (to_jsonb(c)-'version'-'updated_at')::text image FROM talent_candidates c WHERE c.id=? AND c.company_id=?";
const READ_CANDIDATE_SOURCE_IMAGE_FILE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_CANDIDATE_SOURCE_IMAGE_FILE,
    sql: SQL_RD_CANDIDATE_SOURCE_IMAGE_FILE,
    bind_count: 2,
};

/// Native successors of the TypeScript `talentOwnerSourceQuery` requisition
/// image reads in `adapters/purchases.ts`. The caller binds
/// `[id, company_id, branch_id, branch_id, department_id, department_id]` on
/// its open unit. The file variant strips version/updated_at byte-for-byte.
pub const RD_REQUISITION_SOURCE_IMAGE: &str = "talent_rd_requisition_source_image";
const SQL_RD_REQUISITION_SOURCE_IMAGE: &str = "SELECT to_jsonb(r)::text image FROM talent_requisitions r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)";
const READ_REQUISITION_SOURCE_IMAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_REQUISITION_SOURCE_IMAGE,
    sql: SQL_RD_REQUISITION_SOURCE_IMAGE,
    bind_count: 6,
};

pub const RD_REQUISITION_SOURCE_IMAGE_FILE: &str = "talent_rd_requisition_source_image_file";
const SQL_RD_REQUISITION_SOURCE_IMAGE_FILE: &str = "SELECT (to_jsonb(r)-'version'-'updated_at')::text image FROM talent_requisitions r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)";
const READ_REQUISITION_SOURCE_IMAGE_FILE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_REQUISITION_SOURCE_IMAGE_FILE,
    sql: SQL_RD_REQUISITION_SOURCE_IMAGE_FILE,
    bind_count: 6,
};

/// Native successors of the TypeScript `talentOwnerSourceQuery` offer and
/// hire-handoff composite image reads. The caller binds the same six
/// positional values as every other owner-source image. The file variants
/// strip version/updated_at from the record only, byte-for-byte matching the
/// retired TS literals. The handoff plan retains the read-only People/Payroll
/// consumption subquery that the retired literal embedded; the owner-unit
/// source locks for those tables stay with the caller.
pub const RD_OFFER_SOURCE_IMAGE: &str = "talent_rd_offer_source_image";
const SQL_RD_OFFER_SOURCE_IMAGE: &str = "SELECT jsonb_build_object('record',to_jsonb(t),'application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_offers t JOIN talent_applications a ON a.id=t.application_id AND a.company_id=t.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.application_version<=a.version";
const READ_OFFER_SOURCE_IMAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_OFFER_SOURCE_IMAGE,
    sql: SQL_RD_OFFER_SOURCE_IMAGE,
    bind_count: 6,
};

pub const RD_OFFER_SOURCE_IMAGE_FILE: &str = "talent_rd_offer_source_image_file";
const SQL_RD_OFFER_SOURCE_IMAGE_FILE: &str = "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at','application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_offers t JOIN talent_applications a ON a.id=t.application_id AND a.company_id=t.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.application_version<=a.version";
const READ_OFFER_SOURCE_IMAGE_FILE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_OFFER_SOURCE_IMAGE_FILE,
    sql: SQL_RD_OFFER_SOURCE_IMAGE_FILE,
    bind_count: 6,
};

pub const RD_HANDOFF_SOURCE_IMAGE: &str = "talent_rd_handoff_source_image";
const SQL_RD_HANDOFF_SOURCE_IMAGE: &str = "SELECT jsonb_build_object('record',to_jsonb(t),'application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)),'offer',to_jsonb(o),'receipt',to_jsonb(receipt),'people',hired.image)::text image FROM talent_hire_handoffs t JOIN talent_offers o ON o.id=t.offer_id AND o.company_id=t.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id LEFT JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=t.id AND receipt.company_id=t.company_id LEFT JOIN (SELECT receipt.company_id,receipt.handoff_id,jsonb_build_object('person',to_jsonb(person),'engagement',to_jsonb(engagement),'compensation',to_jsonb(compensation),'payGroup',to_jsonb(pay_group)) image FROM talent_hire_consumption_receipts receipt JOIN hr_people person ON person.id=receipt.person_id AND person.company_id=receipt.company_id JOIN hr_engagements engagement ON engagement.id=receipt.engagement_id AND engagement.person_id=person.id AND engagement.company_id=receipt.company_id JOIN hr_compensation_revisions compensation ON compensation.id=receipt.compensation_id AND compensation.engagement_id=engagement.id JOIN hr_pay_groups pay_group ON pay_group.id=engagement.pay_group_id AND pay_group.company_id=receipt.company_id) hired ON hired.handoff_id=t.id AND hired.company_id=t.company_id WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.candidate_id=c.id AND t.branch_id=r.branch_id AND t.department_id IS NOT DISTINCT FROM r.department_id AND t.source_offer_version<=o.version";
const READ_HANDOFF_SOURCE_IMAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_HANDOFF_SOURCE_IMAGE,
    sql: SQL_RD_HANDOFF_SOURCE_IMAGE,
    bind_count: 6,
};

pub const RD_HANDOFF_SOURCE_IMAGE_FILE: &str = "talent_rd_handoff_source_image_file";
const SQL_RD_HANDOFF_SOURCE_IMAGE_FILE: &str = "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at','application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)),'offer',to_jsonb(o),'receipt',to_jsonb(receipt),'people',hired.image)::text image FROM talent_hire_handoffs t JOIN talent_offers o ON o.id=t.offer_id AND o.company_id=t.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id LEFT JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=t.id AND receipt.company_id=t.company_id LEFT JOIN (SELECT receipt.company_id,receipt.handoff_id,jsonb_build_object('person',to_jsonb(person),'engagement',to_jsonb(engagement),'compensation',to_jsonb(compensation),'payGroup',to_jsonb(pay_group)) image FROM talent_hire_consumption_receipts receipt JOIN hr_people person ON person.id=receipt.person_id AND person.company_id=receipt.company_id JOIN hr_engagements engagement ON engagement.id=receipt.engagement_id AND engagement.person_id=person.id AND engagement.company_id=receipt.company_id JOIN hr_compensation_revisions compensation ON compensation.id=receipt.compensation_id AND compensation.engagement_id=engagement.id JOIN hr_pay_groups pay_group ON pay_group.id=engagement.pay_group_id AND pay_group.company_id=receipt.company_id) hired ON hired.handoff_id=t.id AND hired.company_id=t.company_id WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.candidate_id=c.id AND t.branch_id=r.branch_id AND t.department_id IS NOT DISTINCT FROM r.department_id AND t.source_offer_version<=o.version";
const READ_HANDOFF_SOURCE_IMAGE_FILE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_HANDOFF_SOURCE_IMAGE_FILE,
    sql: SQL_RD_HANDOFF_SOURCE_IMAGE_FILE,
    bind_count: 6,
};

/// Owner event-history plans for the candidate and offer read families. They
/// mirror the existing `talent_rd_application_events` shape; the caller binds
/// `[candidate_id]` or `[offer_id]` on its open unit. Rows are immutable and
/// ordered by version so a read observes its own unit's uncommitted history.
/// Native successors of the final TypeScript `talentOwnerSourceQuery`
/// application and proposal composites. Six positional binds as for every
/// owner-source image; file variants strip version/updated_at from the record.
pub const RD_APPLICATION_SOURCE_IMAGE: &str = "talent_rd_application_source_image";
const SQL_RD_APPLICATION_SOURCE_IMAGE: &str = "SELECT jsonb_build_object('record',to_jsonb(t),'application',to_jsonb(t),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=t.company_id AND owner_assignment.user_id=t.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_applications t JOIN talent_requisitions r ON r.id=t.requisition_id AND r.company_id=t.company_id JOIN talent_candidates c ON c.id=t.candidate_id AND c.company_id=t.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.requisition_version<=r.version";
const READ_APPLICATION_SOURCE_IMAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_APPLICATION_SOURCE_IMAGE,
    sql: SQL_RD_APPLICATION_SOURCE_IMAGE,
    bind_count: 6,
};

pub const RD_APPLICATION_SOURCE_IMAGE_FILE: &str = "talent_rd_application_source_image_file";
const SQL_RD_APPLICATION_SOURCE_IMAGE_FILE: &str = "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at','application',to_jsonb(t),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=t.company_id AND owner_assignment.user_id=t.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_applications t JOIN talent_requisitions r ON r.id=t.requisition_id AND r.company_id=t.company_id JOIN talent_candidates c ON c.id=t.candidate_id AND c.company_id=t.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.requisition_version<=r.version";
const READ_APPLICATION_SOURCE_IMAGE_FILE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_APPLICATION_SOURCE_IMAGE_FILE,
    sql: SQL_RD_APPLICATION_SOURCE_IMAGE_FILE,
    bind_count: 6,
};

pub const RD_PROPOSAL_SOURCE_IMAGE: &str = "talent_rd_proposal_source_image";
const SQL_RD_PROPOSAL_SOURCE_IMAGE: &str = "SELECT jsonb_build_object('record',to_jsonb(t),'application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_proposals t JOIN talent_applications a ON a.id=t.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.application_version<=a.version";
const READ_PROPOSAL_SOURCE_IMAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PROPOSAL_SOURCE_IMAGE,
    sql: SQL_RD_PROPOSAL_SOURCE_IMAGE,
    bind_count: 6,
};

pub const RD_PROPOSAL_SOURCE_IMAGE_FILE: &str = "talent_rd_proposal_source_image_file";
const SQL_RD_PROPOSAL_SOURCE_IMAGE_FILE: &str = "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at','application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_proposals t JOIN talent_applications a ON a.id=t.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.application_version<=a.version";
const READ_PROPOSAL_SOURCE_IMAGE_FILE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PROPOSAL_SOURCE_IMAGE_FILE,
    sql: SQL_RD_PROPOSAL_SOURCE_IMAGE_FILE,
    bind_count: 6,
};

pub const RD_CANDIDATE_EVENTS: &str = "talent_rd_candidate_events";
const SQL_RD_CANDIDATE_EVENTS: &str =
    "SELECT * FROM talent_candidate_events WHERE candidate_id=? ORDER BY version";
const READ_CANDIDATE_EVENTS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_CANDIDATE_EVENTS,
    sql: SQL_RD_CANDIDATE_EVENTS,
    bind_count: 1,
};

pub const RD_OFFER_EVENTS: &str = "talent_rd_offer_events";
const SQL_RD_OFFER_EVENTS: &str =
    "SELECT * FROM talent_offer_events WHERE offer_id=? ORDER BY version";
const READ_OFFER_EVENTS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_OFFER_EVENTS,
    sql: SQL_RD_OFFER_EVENTS,
    bind_count: 1,
};

/// Native successor of the TypeScript `requireTalentWorkspaceRecordRead`
/// actual-source point read. The five Recruitment owner source rows are the
/// exact `record-purchases.ts` `sources` union; the caller binds `[id]` on its
/// open unit. Locks, IAM/commercial predicates and the r20-r30 helpers stay in
/// TypeScript and are unchanged.
pub const RD_WORKSPACE_RECORD_SOURCE: &str = "talent_rd_workspace_record_source";
const SQL_RD_WORKSPACE_RECORD_SOURCE: &str = concat!(
    "SELECT capability,company_id FROM (SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r\n ",
    "UNION ALL SELECT c.id,c.company_id,NULL,NULL,'candidate','recruit.candidates' FROM talent_candidates c\n ",
    "UNION ALL SELECT a.id,a.company_id,r.branch_id,r.department_id,'application','recruit.applications' FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id\n ",
    "UNION ALL SELECT p.id,a.company_id,r.branch_id,r.department_id,'proposal','recruit.applications' FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id\n ",
    "UNION ALL SELECT o.id,o.company_id,r.branch_id,r.department_id,'offer','recruit.offers' FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) actual_talent_source WHERE id=? LIMIT 1",
);
const READ_WORKSPACE_RECORD_SOURCE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKSPACE_RECORD_SOURCE,
    sql: SQL_RD_WORKSPACE_RECORD_SOURCE,
    bind_count: 1,
};

/// Native successor of the TypeScript `candidatePrivacyWorkspace` candidate
/// privacy workspace row read. The caller binds the Company scope, the four
/// fixed privacy-permission assignment triplets and the candidate id on its
/// open unit: `[company_id, (assignment_id,user_id,role) x4, candidate_id]`.
pub const RD_CANDIDATE_PRIVACY_WORKSPACE: &str = "talent_rd_candidate_privacy_workspace";
const SQL_RD_CANDIDATE_PRIVACY_WORKSPACE: &str = "WITH privacy_viewer AS (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id)\n SELECT c.id,c.status,c.version,c.retention_until,c.privacy_hold,c.privacy_requested_by,EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=privacy_viewer.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'legal.hold')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=privacy_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=privacy_viewer.department_id)) can_hold,EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=privacy_viewer.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'legal.hold.release')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=privacy_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=privacy_viewer.department_id)) can_release,EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=privacy_viewer.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'legal.destroy')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=privacy_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=privacy_viewer.department_id)) can_erase,EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=privacy_viewer.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'people.manage')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=privacy_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=privacy_viewer.department_id)) can_withdraw\n FROM talent_candidates c CROSS JOIN privacy_viewer WHERE c.id=? AND c.company_id=privacy_viewer.company_id";
const READ_CANDIDATE_PRIVACY_WORKSPACE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_CANDIDATE_PRIVACY_WORKSPACE,
    sql: SQL_RD_CANDIDATE_PRIVACY_WORKSPACE,
    bind_count: 14,
};

/// Native successors of the fixed Talent caller-unit locks. These are
/// executable statements, never writes: the planned lock runs on the caller's
/// already-open owner transaction exactly as the retired literals did.
/// Owner-source SHARE ROW EXCLUSIVE fence used by purchase commands and attachment purchases.
pub const RD_OWNER_SOURCE_LOCKS: &str = "talent_rd_owner_source_locks";
const SQL_RD_OWNER_SOURCE_LOCKS: &str = "LOCK TABLE talent_requisitions,talent_candidates,talent_applications,talent_proposals,talent_offers,talent_hire_handoffs,talent_hire_consumption_receipts IN SHARE ROW EXCLUSIVE MODE";
const READ_OWNER_SOURCE_LOCKS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_OWNER_SOURCE_LOCKS,
    sql: SQL_RD_OWNER_SOURCE_LOCKS,
    bind_count: 0,
};
/// Attachment-read SHARE ROW EXCLUSIVE fence including candidate privacy events.
pub const RD_ATTACHMENT_SOURCE_LOCKS: &str = "talent_rd_attachment_source_locks";
const SQL_RD_ATTACHMENT_SOURCE_LOCKS: &str = "LOCK TABLE talent_requisitions,talent_candidates,talent_applications,talent_proposals,talent_offers,talent_hire_handoffs,talent_hire_consumption_receipts,talent_candidate_privacy_events IN SHARE ROW EXCLUSIVE MODE";
const READ_ATTACHMENT_SOURCE_LOCKS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_ATTACHMENT_SOURCE_LOCKS,
    sql: SQL_RD_ATTACHMENT_SOURCE_LOCKS,
    bind_count: 0,
};
/// Package-settlement SHARE fence over the obligation source rows.
pub const RD_PACKAGE_OBLIGATION_LOCKS: &str = "talent_rd_package_obligation_locks";
const SQL_RD_PACKAGE_OBLIGATION_LOCKS: &str = "LOCK TABLE talent_requisitions,talent_candidates,talent_applications,talent_proposals,talent_offers,talent_hire_handoffs,talent_hire_consumption_receipts,talent_requisition_events,talent_candidate_events,talent_application_events,talent_offer_events,talent_candidate_privacy_events IN SHARE MODE";
const READ_PACKAGE_OBLIGATION_LOCKS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PACKAGE_OBLIGATION_LOCKS,
    sql: SQL_RD_PACKAGE_OBLIGATION_LOCKS,
    bind_count: 0,
};
/// Consume-hire candidate row fence. The caller binds `[candidate_id]`.
pub const RD_CONSUME_HIRE_CANDIDATE_LOCK: &str = "talent_rd_consume_hire_candidate_lock";
const SQL_RD_CONSUME_HIRE_CANDIDATE_LOCK: &str =
    "SELECT id FROM talent_candidates WHERE id=? FOR SHARE";
const READ_CONSUME_HIRE_CANDIDATE_LOCK: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_CONSUME_HIRE_CANDIDATE_LOCK,
    sql: SQL_RD_CONSUME_HIRE_CANDIDATE_LOCK,
    bind_count: 1,
};
/// Attachment-purchase assignment row fence. Binds `[assignment_id, company_id]`.
pub const RD_ASSIGNMENT_SHARE_LOCK: &str = "talent_rd_assignment_share_lock";
const SQL_RD_ASSIGNMENT_SHARE_LOCK: &str =
    "SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE";
const READ_ASSIGNMENT_SHARE_LOCK: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_ASSIGNMENT_SHARE_LOCK,
    sql: SQL_RD_ASSIGNMENT_SHARE_LOCK,
    bind_count: 2,
};

/// Native successors of fixed Talent caller-unit reads. Each caller binds the
/// listed positional values on its open unit; no SQL is accepted from the wire.
/// Purchase-command receipt probe. Binds `[command_id, operation, actor_id, company_id]`.
pub const RD_COMMAND_RECEIPT: &str = "talent_rd_command_receipt";
const SQL_RD_COMMAND_RECEIPT: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_COMMAND_RECEIPT: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_COMMAND_RECEIPT,
    sql: SQL_RD_COMMAND_RECEIPT,
    bind_count: 4,
};
/// Assignment version read. Binds `[assignment_id, user_id, company_id, role]`.
pub const RD_ASSIGNMENT_VERSION: &str = "talent_rd_assignment_version";
const SQL_RD_ASSIGNMENT_VERSION: &str =
    "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?";
const READ_ASSIGNMENT_VERSION: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_ASSIGNMENT_VERSION,
    sql: SQL_RD_ASSIGNMENT_VERSION,
    bind_count: 4,
};
/// Workspace application list. Binds `[company_id, branch_id, branch_id, department_id, department_id]`.
pub const RD_WORKSPACE_APPLICATIONS: &str = "talent_rd_workspace_applications";
const SQL_RD_WORKSPACE_APPLICATIONS: &str = "SELECT a.*,r.job_title,c.legal_name candidate_name,c.status candidate_status,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\", \"user_id\", \"role\", \"modules_json\", \"company_id\", \"branch_id\", \"valid_from\", \"valid_until\", \"revoked_at\", \"version\", \"scope_kind\", \"scope_node_id\", \"parent_id\", \"source\", \"source_id\" FROM assignments) x WHERE x.company_id=a.company_id AND x.user_id=a.owner_id AND iam_assignment_active(x.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(x.user_id,x.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=r.branch_id) OR (x.scope_kind='department' AND x.scope_node_id=r.department_id))) THEN 1 ELSE 0 END owner_eligible FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id WHERE a.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) ORDER BY a.updated_at DESC";
const READ_WORKSPACE_APPLICATIONS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKSPACE_APPLICATIONS,
    sql: SQL_RD_WORKSPACE_APPLICATIONS,
    bind_count: 5,
};
/// Open Talent work list. Binds `[company_id, branch_id, branch_id, department_id, department_id]`.
pub const RD_WORK_APPLICATIONS: &str = "talent_rd_work_applications";
const SQL_RD_WORK_APPLICATIONS: &str = "SELECT a.*,r.job_title,c.legal_name candidate_name,c.status candidate_status,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\", \"user_id\", \"role\", \"modules_json\", \"company_id\", \"branch_id\", \"valid_from\", \"valid_until\", \"revoked_at\", \"version\", \"scope_kind\", \"scope_node_id\", \"parent_id\", \"source\", \"source_id\" FROM assignments) x WHERE x.company_id=a.company_id AND x.user_id=a.owner_id AND iam_assignment_active(x.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(x.user_id,x.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=r.branch_id) OR (x.scope_kind='department' AND x.scope_node_id=r.department_id))) THEN 1 ELSE 0 END owner_eligible FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id WHERE a.company_id=? AND a.status NOT IN ('accepted','rejected','withdrawn') AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) ORDER BY a.updated_at DESC";
const READ_WORK_APPLICATIONS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORK_APPLICATIONS,
    sql: SQL_RD_WORK_APPLICATIONS,
    bind_count: 5,
};
/// Current recruiter reference list. Binds `[company_id, now_ms, now_ms]`.
pub const RD_RECRUITER_REFERENCES: &str = "talent_rd_recruiter_references";
const SQL_RD_RECRUITER_REFERENCES: &str = "SELECT DISTINCT x.user_id id,COALESCE(p.legal_name,x.user_id) name FROM (SELECT \"id\", \"user_id\", \"role\", \"modules_json\", \"company_id\", \"branch_id\", \"valid_from\", \"valid_until\", \"revoked_at\", \"version\", \"scope_kind\", \"scope_node_id\", \"parent_id\", \"source\", \"source_id\" FROM assignments) x LEFT JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.company_id=x.company_id AND p.user_id=x.user_id AND p.merged_into_id IS NULL WHERE x.company_id=? AND iam_assignment_active(x.id,?) AND iam_principal_active(x.user_id,x.company_id,?) ORDER BY 2";
const READ_RECRUITER_REFERENCES: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_RECRUITER_REFERENCES,
    sql: SQL_RD_RECRUITER_REFERENCES,
    bind_count: 3,
};
/// Talent package-settlement facts. Binds `[company_id]`.
pub const RD_PACKAGE_OBLIGATION_FACTS: &str = "talent_rd_package_obligation_facts";
const SQL_RD_PACKAGE_OBLIGATION_FACTS: &str = "WITH scope AS(SELECT ?::text company_id),requisitions AS MATERIALIZED(SELECT r.* FROM (SELECT r.*,EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) branch WHERE branch.id=r.branch_id AND branch.company_id=r.company_id AND branch.kind IN ('branch','headquarters')) AND (r.department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) department WHERE department.id=r.department_id AND department.company_id=r.company_id AND department.branch_id=r.branch_id AND department.kind='department')) source_valid FROM talent_requisitions r) r,scope WHERE r.company_id=scope.company_id),applications AS MATERIALIZED(SELECT a.* FROM (SELECT a.*,COALESCE(r.source_valid AND a.requisition_version<=r.version AND c.id IS NOT NULL,false) source_valid FROM talent_applications a LEFT JOIN (SELECT r.*,EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) branch WHERE branch.id=r.branch_id AND branch.company_id=r.company_id AND branch.kind IN ('branch','headquarters')) AND (r.department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) department WHERE department.id=r.department_id AND department.company_id=r.company_id AND department.branch_id=r.branch_id AND department.kind='department')) source_valid FROM talent_requisitions r) r ON r.id=a.requisition_id AND r.company_id=a.company_id LEFT JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a,scope WHERE a.company_id=scope.company_id),offers AS MATERIALIZED(SELECT o.* FROM (SELECT o.*,COALESCE(a.source_valid AND o.application_version<=a.version,false) source_valid,EXISTS(SELECT 1 FROM talent_offer_events event WHERE event.offer_id=o.id AND event.version<=o.version AND event.status=o.status AND event.action=CASE o.status WHEN 'declined' THEN 'decline' WHEN 'withdrawn' THEN 'withdraw' WHEN 'accepted' THEN 'accept-offer' ELSE '' END) terminal_evidence FROM talent_offers o LEFT JOIN (SELECT a.*,COALESCE(r.source_valid AND a.requisition_version<=r.version AND c.id IS NOT NULL,false) source_valid FROM talent_applications a LEFT JOIN (SELECT r.*,EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) branch WHERE branch.id=r.branch_id AND branch.company_id=r.company_id AND branch.kind IN ('branch','headquarters')) AND (r.department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) department WHERE department.id=r.department_id AND department.company_id=r.company_id AND department.branch_id=r.branch_id AND department.kind='department')) source_valid FROM talent_requisitions r) r ON r.id=a.requisition_id AND r.company_id=a.company_id LEFT JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a ON a.id=o.application_id AND a.company_id=o.company_id) o,scope WHERE o.company_id=scope.company_id)\n SELECT 'requisition' kind,r.id,r.version,r.status state,NOT r.source_valid OR r.status NOT IN ('closed','cancelled','rejected') pending FROM requisitions r\n UNION ALL SELECT 'candidate',c.id,c.version,c.status||CASE WHEN c.privacy_hold THEN ':held' ELSE '' END,c.status='active' FROM talent_candidates c,scope WHERE c.company_id=scope.company_id\n UNION ALL SELECT 'application',a.id,a.version,a.status,NOT a.source_valid OR CASE a.status WHEN 'rejected' THEN false WHEN 'withdrawn' THEN false WHEN 'offered' THEN NOT EXISTS(SELECT 1 FROM offers o WHERE o.application_id=a.id AND o.source_valid AND o.status IN ('declined','withdrawn') AND o.terminal_evidence) WHEN 'accepted' THEN NOT EXISTS(SELECT 1 FROM offers o JOIN talent_hire_handoffs h ON h.offer_id=o.id AND h.company_id=o.company_id WHERE o.application_id=a.id AND o.source_valid AND o.status='accepted' AND o.terminal_evidence) ELSE true END FROM applications a\n UNION ALL SELECT 'proposal',p.id,p.version,p.status,NOT a.source_valid OR p.application_version>a.version OR p.status='submitted' FROM talent_proposals p JOIN applications a ON a.id=p.application_id\n UNION ALL SELECT 'offer',o.id,o.version,o.status,NOT o.source_valid OR o.status NOT IN ('withdrawn','declined','accepted') OR NOT o.terminal_evidence OR o.status='accepted' AND NOT EXISTS(SELECT 1 FROM talent_hire_handoffs h WHERE h.offer_id=o.id AND h.company_id=o.company_id) FROM offers o\n ORDER BY kind,id";
const READ_PACKAGE_OBLIGATION_FACTS: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PACKAGE_OBLIGATION_FACTS,
    sql: SQL_RD_PACKAGE_OBLIGATION_FACTS,
    bind_count: 1,
};
/// Current Talent authority for `records.read`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_RECORDS_READ: &str = "talent_rd_scope_records_read";
const SQL_RD_SCOPE_RECORDS_READ: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_RECORDS_READ: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_RECORDS_READ,
    sql: SQL_RD_SCOPE_RECORDS_READ,
    bind_count: 6,
};
/// Current Talent authority for `records.review`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_RECORDS_REVIEW: &str = "talent_rd_scope_records_review";
const SQL_RD_SCOPE_RECORDS_REVIEW: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.review')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_RECORDS_REVIEW: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_RECORDS_REVIEW,
    sql: SQL_RD_SCOPE_RECORDS_REVIEW,
    bind_count: 6,
};
/// Current Talent authority for `records.write`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_RECORDS_WRITE: &str = "talent_rd_scope_records_write";
const SQL_RD_SCOPE_RECORDS_WRITE: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_RECORDS_WRITE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_RECORDS_WRITE,
    sql: SQL_RD_SCOPE_RECORDS_WRITE,
    bind_count: 6,
};
/// Current Talent authority for `talent.documents.read`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_TALENT_DOCUMENTS_READ: &str = "talent_rd_scope_talent_documents_read";
const SQL_RD_SCOPE_TALENT_DOCUMENTS_READ: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'talent.documents.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_TALENT_DOCUMENTS_READ: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_TALENT_DOCUMENTS_READ,
    sql: SQL_RD_SCOPE_TALENT_DOCUMENTS_READ,
    bind_count: 6,
};
/// Current Talent authority for `talent.documents.manage`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_TALENT_DOCUMENTS_MANAGE: &str = "talent_rd_scope_talent_documents_manage";
const SQL_RD_SCOPE_TALENT_DOCUMENTS_MANAGE: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'talent.documents.manage')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_TALENT_DOCUMENTS_MANAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_TALENT_DOCUMENTS_MANAGE,
    sql: SQL_RD_SCOPE_TALENT_DOCUMENTS_MANAGE,
    bind_count: 6,
};
/// Current Talent authority for `people.manage`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_PEOPLE_MANAGE: &str = "talent_rd_scope_people_manage";
const SQL_RD_SCOPE_PEOPLE_MANAGE: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'people.manage')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_PEOPLE_MANAGE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_PEOPLE_MANAGE,
    sql: SQL_RD_SCOPE_PEOPLE_MANAGE,
    bind_count: 6,
};
/// Current Talent authority for `legal.hold`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_LEGAL_HOLD: &str = "talent_rd_scope_legal_hold";
const SQL_RD_SCOPE_LEGAL_HOLD: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'legal.hold')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_LEGAL_HOLD: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_LEGAL_HOLD,
    sql: SQL_RD_SCOPE_LEGAL_HOLD,
    bind_count: 6,
};
/// Current Talent authority for `legal.hold.release`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_LEGAL_HOLD_RELEASE: &str = "talent_rd_scope_legal_hold_release";
const SQL_RD_SCOPE_LEGAL_HOLD_RELEASE: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'legal.hold.release')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_LEGAL_HOLD_RELEASE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_LEGAL_HOLD_RELEASE,
    sql: SQL_RD_SCOPE_LEGAL_HOLD_RELEASE,
    bind_count: 6,
};
/// Current Talent authority for `legal.destroy`. Binds the assignment triple then the Company scope triple.
pub const RD_SCOPE_LEGAL_DESTROY: &str = "talent_rd_scope_legal_destroy";
const SQL_RD_SCOPE_LEGAL_DESTROY: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'legal.destroy')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_scope";
const READ_SCOPE_LEGAL_DESTROY: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_SCOPE_LEGAL_DESTROY,
    sql: SQL_RD_SCOPE_LEGAL_DESTROY,
    bind_count: 6,
};
/// Current Talent metric authority. Binds two assignment triples then the Company scope triple.
pub const RD_METRIC_AUTHORITY: &str = "talent_rd_metric_authority";
const SQL_RD_METRIC_AUTHORITY: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.review')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_metric_scope";
const READ_METRIC_AUTHORITY: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_METRIC_AUTHORITY,
    sql: SQL_RD_METRIC_AUTHORITY,
    bind_count: 9,
};
/// Purchased Recruitment history verdict for the two executive metric
/// capabilities. Binds `[company_id]` and projects one row with
/// `positions_history` (`recruit.positions`) and `applications_history`
/// (`recruit.applications`): the `recruit` v1 purchase predicate already
/// carried by the enforced `RD_EXEC_*` variants (started non-inactive
/// grants union retained history rights). Both capabilities exist only
/// in that dep-free package, so the predicates are identical; they are
/// still projected per capability to keep the caller verdict shape.
pub const RD_METRIC_HISTORY: &str = "talent_rd_metric_history";
const SQL_RD_METRIC_HISTORY: &str = "SELECT EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_history_scope.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive'\n    UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_history_scope.company_id AND retained_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1) positions_history, EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_history_scope.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive'\n    UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_history_scope.company_id AND retained_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1) applications_history FROM (SELECT ?::text company_id) talent_metric_history_scope";
const READ_METRIC_HISTORY: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_METRIC_HISTORY,
    sql: SQL_RD_METRIC_HISTORY,
    bind_count: 1,
};
/// Purchased Recruitment verdict for the candidate privacy workspace
/// (`recruit.candidates`). Binds `[company_id]` and projects one row with
/// `new_work`, `settle_existing` and `history` booleans plus the raw Company
/// grant/history facts (`grants`, `history_rights`) the caller hashes into
/// the retained presentation revision. The booleans are the exact
/// `purchasedCapability` outcomes for this capability: only the dep-free
/// `recruit` v1 package carries it, so `new_work` requires a started active
/// grant inside its period, `settle_existing` any started non-inactive
/// grant, and `history` a started non-inactive grant unioned with the
/// retained history rights — the same predicate `RD_METRIC_HISTORY`
/// carries for the `recruit` capabilities. Enforcement-mode semantics
/// (disabled admits with no purchase, shadow admits every purpose,
/// enforced refuses on `history`) stay with the caller, exactly as the
/// metric gate keeps them.
pub const RD_PRIVACY_PURCHASE: &str = "talent_rd_privacy_purchase";
const SQL_RD_PRIVACY_PURCHASE: &str = "SELECT EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=talent_privacy_purchase_scope.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state='active' AND (ends_at IS NULL OR ends_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND package_id='recruit' AND package_version=1) new_work, EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=talent_privacy_purchase_scope.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive' AND package_id='recruit' AND package_version=1) settle_existing, EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_privacy_purchase_scope.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive'\n    UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_privacy_purchase_scope.company_id AND retained_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1) history, (SELECT coalesce(jsonb_agg(to_jsonb(g)),'[]'::jsonb) FROM company_package_grants g WHERE g.company_id=talent_privacy_purchase_scope.company_id) grants, (SELECT coalesce(jsonb_agg(to_jsonb(r)),'[]'::jsonb) FROM company_package_history_rights r WHERE r.company_id=talent_privacy_purchase_scope.company_id) history_rights FROM (SELECT ?::text company_id) talent_privacy_purchase_scope";
const READ_PRIVACY_PURCHASE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PRIVACY_PURCHASE,
    sql: SQL_RD_PRIVACY_PURCHASE,
    bind_count: 1,
};

/// Current purchased Recruitment workspace-record guard. Binds [record_id, company_id, branch_id, department_id, assignment_id, user_id, role, assignment_id, user_id, role].
pub const RD_WORKSPACE_RECORD_READ: &str = "talent_rd_workspace_record_read";
const SQL_RD_WORKSPACE_RECORD_READ: &str = r#"SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(WITH talent_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r
 UNION ALL SELECT c.id,c.company_id,NULL,NULL,'candidate','recruit.candidates' FROM talent_candidates c
 UNION ALL SELECT a.id,a.company_id,r.branch_id,r.department_id,'application','recruit.applications' FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT p.id,a.company_id,r.branch_id,r.department_id,'proposal','recruit.applications' FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT o.id,o.company_id,r.branch_id,r.department_id,'offer','recruit.offers' FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_source CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_viewer CROSS JOIN talent_source_clock WHERE talent_source.id=workspace_records.id AND talent_source.company_id=workspace_records.company_id AND talent_source.company_id=talent_viewer.company_id AND TRUE AND (talent_source.kind='candidate' OR (talent_viewer.branch_id IS NULL OR talent_source.branch_id=talent_viewer.branch_id) AND (talent_viewer.department_id IS NULL OR talent_source.department_id=talent_viewer.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_viewer.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_viewer.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_viewer.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_viewer.department_id)) AND ((talent_source.capability='recruit.positions' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) OR (talent_source.capability='recruit.candidates' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) OR (talent_source.capability='recruit.applications' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) OR (talent_source.capability='recruit.offers' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1))))))"#;
const READ_WORKSPACE_RECORD_READ: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKSPACE_RECORD_READ,
    sql: SQL_RD_WORKSPACE_RECORD_READ,
    bind_count: 10,
};
/// Current purchased Recruitment workspace-record guard. Binds [record_id, company_id, branch_id, department_id, assignment_id, user_id, role, assignment_id, user_id, role].
pub const RD_WORKSPACE_RECORD_READ_UNPERMITTED: &str =
    "talent_rd_workspace_record_read_unpermitted";
const SQL_RD_WORKSPACE_RECORD_READ_UNPERMITTED: &str = r#"SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(WITH talent_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r
 UNION ALL SELECT c.id,c.company_id,NULL,NULL,'candidate','recruit.candidates' FROM talent_candidates c
 UNION ALL SELECT a.id,a.company_id,r.branch_id,r.department_id,'application','recruit.applications' FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT p.id,a.company_id,r.branch_id,r.department_id,'proposal','recruit.applications' FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT o.id,o.company_id,r.branch_id,r.department_id,'offer','recruit.offers' FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_source CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_viewer CROSS JOIN talent_source_clock WHERE talent_source.id=workspace_records.id AND talent_source.company_id=workspace_records.company_id AND talent_source.company_id=talent_viewer.company_id AND FALSE AND (talent_source.kind='candidate' OR (talent_viewer.branch_id IS NULL OR talent_source.branch_id=talent_viewer.branch_id) AND (talent_viewer.department_id IS NULL OR talent_source.department_id=talent_viewer.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_viewer.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_viewer.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_viewer.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_viewer.department_id)) AND ((talent_source.capability='recruit.positions' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) OR (talent_source.capability='recruit.candidates' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) OR (talent_source.capability='recruit.applications' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) OR (talent_source.capability='recruit.offers' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1))))))"#;
const READ_WORKSPACE_RECORD_READ_UNPERMITTED: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_WORKSPACE_RECORD_READ_UNPERMITTED,
        sql: SQL_RD_WORKSPACE_RECORD_READ_UNPERMITTED,
        bind_count: 10,
    };
/// Current workforce actor-scope witness (base). Binds the Company scope triple then the scope helper values.
pub const RD_WORKFORCE_ACTOR_SCOPE_BASE: &str = "talent_rd_workforce_actor_scope_base";
pub const SQL_RD_WORKFORCE_ACTOR_SCOPE_BASE: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_WORKFORCE_ACTOR_SCOPE_BASE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKFORCE_ACTOR_SCOPE_BASE,
    sql: SQL_RD_WORKFORCE_ACTOR_SCOPE_BASE,
    bind_count: 19,
};
/// Current workforce actor-scope witness (authority). Binds the Company scope triple then the scope helper values.
pub const RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY: &str = "talent_rd_workforce_actor_scope_authority";
pub const SQL_RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_WORKFORCE_ACTOR_SCOPE_AUTHORITY: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
    sql: SQL_RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
    bind_count: 25,
};
/// Current workforce actor-scope witness (hr). Binds the Company scope triple then the scope helper values.
pub const RD_WORKFORCE_ACTOR_SCOPE_HR: &str = "talent_rd_workforce_actor_scope_hr";
pub const SQL_RD_WORKFORCE_ACTOR_SCOPE_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_WORKFORCE_ACTOR_SCOPE_HR: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_WORKFORCE_ACTOR_SCOPE_HR,
    sql: SQL_RD_WORKFORCE_ACTOR_SCOPE_HR,
    bind_count: 23,
};
/// Current workforce actor-scope witness (both). Binds the Company scope triple then the scope helper values.
pub const RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR: &str =
    "talent_rd_workforce_actor_scope_authority_hr";
pub const SQL_RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
        sql: SQL_RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
        bind_count: 29,
    };

/// Native successors of the Talent product source entry reads.
pub const RD_PRODUCT_HIRE_ENTRY: &str = "talent_rd_product_hire_entry";
const SQL_RD_PRODUCT_HIRE_ENTRY: &str = r#"WITH hire_entry_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT h.id FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id
 JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id
 JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id
 JOIN talent_candidates c ON c.id=h.candidate_id AND c.id=a.candidate_id AND c.company_id=h.company_id
 CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) hire_entry CROSS JOIN hire_entry_clock
 WHERE h.id=? AND h.company_id=hire_entry.company_id AND o.status='accepted' AND h.source_offer_version<=o.version
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=hire_entry.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'people.manage')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=hire_entry.branch_id OR g.scope_kind='department' AND g.scope_node_id=hire_entry.department_id)) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND version=?)
 AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=h.company_id AND starts_at<=hire_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=h.company_id AND retained_at<=hire_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))"#;
const READ_PRODUCT_HIRE_ENTRY: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PRODUCT_HIRE_ENTRY,
    sql: SQL_RD_PRODUCT_HIRE_ENTRY,
    bind_count: 7,
};
pub const RD_PRODUCT_CANDIDATE_PRIVACY: &str = "talent_rd_product_candidate_privacy";
const SQL_RD_PRODUCT_CANDIDATE_PRIVACY: &str = r#"WITH candidate_privacy_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT c.id FROM talent_candidates c CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) candidate_privacy_entry CROSS JOIN candidate_privacy_clock
 WHERE c.id=? AND c.company_id=candidate_privacy_entry.company_id AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=candidate_privacy_entry.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'legal.hold')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=candidate_privacy_entry.branch_id OR g.scope_kind='department' AND g.scope_node_id=candidate_privacy_entry.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=candidate_privacy_entry.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'legal.hold.release')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=candidate_privacy_entry.branch_id OR g.scope_kind='department' AND g.scope_node_id=candidate_privacy_entry.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=candidate_privacy_entry.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'legal.destroy')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=candidate_privacy_entry.branch_id OR g.scope_kind='department' AND g.scope_node_id=candidate_privacy_entry.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=candidate_privacy_entry.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'people.manage')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=candidate_privacy_entry.branch_id OR g.scope_kind='department' AND g.scope_node_id=candidate_privacy_entry.department_id))) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND version=?)
 AND TRUE
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=c.company_id AND starts_at<=candidate_privacy_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=c.company_id AND retained_at<=candidate_privacy_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))"#;
const READ_PRODUCT_CANDIDATE_PRIVACY: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_PRODUCT_CANDIDATE_PRIVACY,
    sql: SQL_RD_PRODUCT_CANDIDATE_PRIVACY,
    bind_count: 16,
};

/// Native successors of the TypeScript `readExecutiveMetricProjection`
/// statements in `adapters/executive-metric-projections.ts`. The open
/// variants are the disabled/shadow source (`talentMetricSource` returns
/// the bare owner rows); the enforced variants wrap those rows in the
/// metric clock CTE with the records.read/review assignment witnesses and
/// the purchased-capability history predicate. The caller binds the six
/// assignment values in enforced mode, then `[company_id, branch_id,
/// branch_id, department_id, department_id]` scope (plus the from/to
/// millisecond bounds for application-stage-counts) on its open unit.
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT: &str =
    "talent_rd_exec_metric_open_requisitions_open_default";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT: &str = r#"SELECT r.job_title label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT,
        bind_count: 5,
    };

pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS: &str =
    "talent_rd_exec_metric_open_requisitions_open_status";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS: &str = r#"SELECT r.status label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS,
        bind_count: 5,
    };

pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH: &str =
    "talent_rd_exec_metric_open_requisitions_open_branch";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH,
        bind_count: 5,
    };

pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT: &str =
    "talent_rd_exec_metric_open_requisitions_open_department";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT,
        bind_count: 5,
    };

pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT: &str =
    "talent_rd_exec_metric_open_requisitions_enforced_default";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT: &str = r#"SELECT r.job_title label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
        bind_count: 11,
    };

pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS: &str =
    "talent_rd_exec_metric_open_requisitions_enforced_status";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS: &str = r#"SELECT r.status label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS,
        bind_count: 11,
    };

pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH: &str =
    "talent_rd_exec_metric_open_requisitions_enforced_branch";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH,
        bind_count: 11,
    };

pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT: &str =
    "talent_rd_exec_metric_open_requisitions_enforced_department";
const SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT,
        sql: SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT,
        bind_count: 11,
    };

pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT: &str =
    "talent_rd_exec_metric_application_stage_counts_open_default";
const SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT: &str = r#"SELECT a.status label,count(*)::text value FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
        sql: SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
        bind_count: 7,
    };

pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH: &str =
    "talent_rd_exec_metric_application_stage_counts_open_branch";
const SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH,
        sql: SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH,
        bind_count: 7,
    };

pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT: &str =
    "talent_rd_exec_metric_application_stage_counts_open_department";
const SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT,
        sql: SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT,
        bind_count: 7,
    };

pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT: &str =
    "talent_rd_exec_metric_application_stage_counts_enforced_default";
const SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT: &str = r#"SELECT a.status label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
        sql: SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
        bind_count: 13,
    };

pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH: &str =
    "talent_rd_exec_metric_application_stage_counts_enforced_branch";
const SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH,
        sql: SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH,
        bind_count: 13,
    };

pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT: &str =
    "talent_rd_exec_metric_application_stage_counts_enforced_department";
const SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT,
        sql: SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT,
        bind_count: 13,
    };

/// Native successors of the TypeScript `executiveEvidenceSources`
/// search-rows statements in `adapters/executive-evidence-sources.ts`.
/// The open variants are the disabled/shadow source (`talentMetricSource`
/// returns the bare owner rows, args empty); the enforced variants wrap
/// those rows in the metric clock CTE with the records.read/review
/// assignment witnesses and the purchased-capability history predicate.
/// Query and cursor presence fragment the WHERE tail, so each site has
/// four variants per mode group. The caller binds the six assignment
/// values in enforced mode, then `[company_id, branch_id, branch_id,
/// department_id, department_id]` scope, then the range/query/cursor
/// values in the original order, then `limit + 1`, on its open unit.
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT: &str =
    "talent_rd_exec_evidence_open_requisitions_open_default";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open'
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT,
        bind_count: 6,
    };

pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR: &str =
    "talent_rd_exec_evidence_open_requisitions_open_cursor";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' AND (r.job_title>? OR (r.job_title=? AND r.id>?))
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR,
        bind_count: 9,
    };

pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY: &str =
    "talent_rd_exec_evidence_open_requisitions_open_query";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(r.status))>0
        OR position(lower(?) in r.target_start_date)>0)
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY,
        bind_count: 9,
    };

pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR: &str =
    "talent_rd_exec_evidence_open_requisitions_open_query_cursor";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(r.status))>0
        OR position(lower(?) in r.target_start_date)>0) AND (r.job_title>? OR (r.job_title=? AND r.id>?))
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR,
        bind_count: 12,
    };

pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT: &str =
    "talent_rd_exec_evidence_open_requisitions_enforced_default";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open'
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
        bind_count: 12,
    };

pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR: &str =
    "talent_rd_exec_evidence_open_requisitions_enforced_cursor";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' AND (r.job_title>? OR (r.job_title=? AND r.id>?))
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR,
        bind_count: 15,
    };

pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY: &str =
    "talent_rd_exec_evidence_open_requisitions_enforced_query";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(r.status))>0
        OR position(lower(?) in r.target_start_date)>0)
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY,
        bind_count: 15,
    };

pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR: &str =
    "talent_rd_exec_evidence_open_requisitions_enforced_query_cursor";
const SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(r.status))>0
        OR position(lower(?) in r.target_start_date)>0) AND (r.job_title>? OR (r.job_title=? AND r.id>?))
      ORDER BY r.job_title,r.id LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR,
        sql: SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR,
        bind_count: 18,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT: &str =
    "talent_rd_exec_evidence_application_stage_counts_open_default";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<?
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
        sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
        bind_count: 8,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR: &str =
    "talent_rd_exec_evidence_application_stage_counts_open_cursor";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? AND (a.updated_at<? OR (a.updated_at=? AND a.id<?))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR,
        sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR,
        bind_count: 11,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY: &str =
    "talent_rd_exec_evidence_application_stage_counts_open_query";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(a.status))>0
        OR position(lower(?) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY,
        sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY,
        bind_count: 11,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR: &str =
    "talent_rd_exec_evidence_application_stage_counts_open_query_cursor";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(a.status))>0
        OR position(lower(?) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0) AND (a.updated_at<? OR (a.updated_at=? AND a.id<?))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR,
        sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR,
        bind_count: 14,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT: &str =
    "talent_rd_exec_evidence_application_stage_counts_enforced_default";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<?
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
        sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
        bind_count: 14,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR: &str =
    "talent_rd_exec_evidence_application_stage_counts_enforced_cursor";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? AND (a.updated_at<? OR (a.updated_at=? AND a.id<?))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR,
        sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR,
        bind_count: 17,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY: &str =
    "talent_rd_exec_evidence_application_stage_counts_enforced_query";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(a.status))>0
        OR position(lower(?) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY: NativeTalentReadStatement =
    NativeTalentReadStatement {
        kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY,
        sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY,
        bind_count: 17,
    };

pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR: &str =
    "talent_rd_exec_evidence_application_stage_counts_enforced_query_cursor";
const SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND a.updated_at>=? AND a.updated_at<? AND (position(lower(?) in lower(r.job_title))>0 OR position(lower(?) in lower(a.status))>0
        OR position(lower(?) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0) AND (a.updated_at<? OR (a.updated_at=? AND a.id<?))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT ?"#;
const READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR:
    NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR,
    sql: SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR,
    bind_count: 20,
};

/// Native successors of the TypeScript `talentAttachmentReadSourceImage`
/// read in `adapters/attachment-read-sources.ts`. The candidate variant
/// predicates on `c.id=?`; the offer variant predicates through the
/// EXISTS offer-to-application witness. Both bind `[id, company_id]`
/// and project the same candidate/privacy/applications `image` text,
/// including the fixed hired-people receipt subquery. The caller-unit
/// `talent_rd_attachment_source_locks` fence stays with the caller.
pub const RD_ATTACHMENT_READ_CANDIDATE: &str = "talent_rd_attachment_read_candidate";
pub const SQL_RD_ATTACHMENT_READ_CANDIDATE: &str = r#"SELECT jsonb_build_object('candidate',to_jsonb(c),
 'privacy',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM talent_candidate_privacy_events event WHERE event.candidate_id=c.id AND event.company_id=c.company_id),
 'applications',(SELECT jsonb_agg(a.image ORDER BY a.id) FROM (SELECT a.id,a.candidate_id,a.company_id,jsonb_build_object('application',to_jsonb(a),'requisition',to_jsonb(r),
 'proposals',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM talent_proposals p WHERE p.application_id=a.id),
 'offers',(SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM talent_offers o WHERE o.application_id=a.id AND o.company_id=a.company_id),
 'handoffs',(SELECT jsonb_agg(jsonb_build_object('handoff',to_jsonb(h),'receipt',to_jsonb(receipt),'people',hired.image) ORDER BY h.id) FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id LEFT JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=h.id AND receipt.company_id=h.company_id LEFT JOIN (SELECT receipt.company_id,receipt.handoff_id,jsonb_build_object('person',to_jsonb(person),'engagement',to_jsonb(engagement),'compensation',to_jsonb(compensation),'payGroup',to_jsonb(pay_group)) image FROM talent_hire_consumption_receipts receipt JOIN hr_people person ON person.id=receipt.person_id AND person.company_id=receipt.company_id JOIN hr_engagements engagement ON engagement.id=receipt.engagement_id AND engagement.person_id=person.id AND engagement.company_id=receipt.company_id JOIN hr_compensation_revisions compensation ON compensation.id=receipt.compensation_id AND compensation.engagement_id=engagement.id JOIN hr_pay_groups pay_group ON pay_group.id=engagement.pay_group_id AND pay_group.company_id=receipt.company_id) hired ON hired.handoff_id=h.id AND hired.company_id=h.company_id WHERE o.application_id=a.id AND o.company_id=a.company_id)) image
 FROM talent_applications a LEFT JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id) a WHERE a.candidate_id=c.id AND a.company_id=c.company_id))::text image
 FROM talent_candidates c WHERE c.id=? AND c.company_id=?"#;
const READ_RD_ATTACHMENT_READ_CANDIDATE: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_ATTACHMENT_READ_CANDIDATE,
    sql: SQL_RD_ATTACHMENT_READ_CANDIDATE,
    bind_count: 2,
};

pub const RD_ATTACHMENT_READ_OFFER: &str = "talent_rd_attachment_read_offer";
pub const SQL_RD_ATTACHMENT_READ_OFFER: &str = r#"SELECT jsonb_build_object('candidate',to_jsonb(c),
 'privacy',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM talent_candidate_privacy_events event WHERE event.candidate_id=c.id AND event.company_id=c.company_id),
 'applications',(SELECT jsonb_agg(a.image ORDER BY a.id) FROM (SELECT a.id,a.candidate_id,a.company_id,jsonb_build_object('application',to_jsonb(a),'requisition',to_jsonb(r),
 'proposals',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM talent_proposals p WHERE p.application_id=a.id),
 'offers',(SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM talent_offers o WHERE o.application_id=a.id AND o.company_id=a.company_id),
 'handoffs',(SELECT jsonb_agg(jsonb_build_object('handoff',to_jsonb(h),'receipt',to_jsonb(receipt),'people',hired.image) ORDER BY h.id) FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id LEFT JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=h.id AND receipt.company_id=h.company_id LEFT JOIN (SELECT receipt.company_id,receipt.handoff_id,jsonb_build_object('person',to_jsonb(person),'engagement',to_jsonb(engagement),'compensation',to_jsonb(compensation),'payGroup',to_jsonb(pay_group)) image FROM talent_hire_consumption_receipts receipt JOIN hr_people person ON person.id=receipt.person_id AND person.company_id=receipt.company_id JOIN hr_engagements engagement ON engagement.id=receipt.engagement_id AND engagement.person_id=person.id AND engagement.company_id=receipt.company_id JOIN hr_compensation_revisions compensation ON compensation.id=receipt.compensation_id AND compensation.engagement_id=engagement.id JOIN hr_pay_groups pay_group ON pay_group.id=engagement.pay_group_id AND pay_group.company_id=receipt.company_id) hired ON hired.handoff_id=h.id AND hired.company_id=h.company_id WHERE o.application_id=a.id AND o.company_id=a.company_id)) image
 FROM talent_applications a LEFT JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id) a WHERE a.candidate_id=c.id AND a.company_id=c.company_id))::text image
 FROM talent_candidates c WHERE EXISTS(SELECT 1 FROM talent_offers selected JOIN talent_applications a ON a.id=selected.application_id AND a.company_id=selected.company_id WHERE selected.id=? AND selected.company_id=c.company_id AND a.candidate_id=c.id) AND c.company_id=?"#;
const READ_RD_ATTACHMENT_READ_OFFER: NativeTalentReadStatement = NativeTalentReadStatement {
    kind: RD_ATTACHMENT_READ_OFFER,
    sql: SQL_RD_ATTACHMENT_READ_OFFER,
    bind_count: 2,
};

const STATEMENTS: &[NativeTalentReadStatement] = &[
    READ_PRODUCT_HIRE_ENTRY,
    READ_PRODUCT_CANDIDATE_PRIVACY,
    READ_APPLICATION_EVENTS,
    READ_PROPOSALS,
    READ_OFFERS,
    READ_HIRE_HANDOFFS,
    READ_PRIVACY_HISTORY,
    READ_CONSUME_HIRE_HANDOFF_RECEIPT,
    READ_WORKSPACE_REQUISITIONS,
    READ_WORKSPACE_CANDIDATES,
    READ_SENSITIVE_OFFER,
    READ_SENSITIVE_APPLICATIONS,
    READ_HIRE_SOURCE_ROW,
    READ_HIRE_HANDOFF_QUEUE,
    READ_CANDIDATE_SOURCE_IMAGE,
    READ_CANDIDATE_SOURCE_IMAGE_FILE,
    READ_REQUISITION_SOURCE_IMAGE,
    READ_REQUISITION_SOURCE_IMAGE_FILE,
    READ_OFFER_SOURCE_IMAGE,
    READ_OFFER_SOURCE_IMAGE_FILE,
    READ_HANDOFF_SOURCE_IMAGE,
    READ_HANDOFF_SOURCE_IMAGE_FILE,
    READ_APPLICATION_SOURCE_IMAGE,
    READ_APPLICATION_SOURCE_IMAGE_FILE,
    READ_PROPOSAL_SOURCE_IMAGE,
    READ_PROPOSAL_SOURCE_IMAGE_FILE,
    READ_CANDIDATE_EVENTS,
    READ_OFFER_EVENTS,
    READ_WORKSPACE_RECORD_SOURCE,
    READ_CANDIDATE_PRIVACY_WORKSPACE,
    READ_OWNER_SOURCE_LOCKS,
    READ_ATTACHMENT_SOURCE_LOCKS,
    READ_PACKAGE_OBLIGATION_LOCKS,
    READ_CONSUME_HIRE_CANDIDATE_LOCK,
    READ_ASSIGNMENT_SHARE_LOCK,
    READ_COMMAND_RECEIPT,
    READ_ASSIGNMENT_VERSION,
    READ_WORKSPACE_APPLICATIONS,
    READ_WORK_APPLICATIONS,
    READ_RECRUITER_REFERENCES,
    READ_PACKAGE_OBLIGATION_FACTS,
    READ_SCOPE_RECORDS_READ,
    READ_SCOPE_RECORDS_REVIEW,
    READ_SCOPE_RECORDS_WRITE,
    READ_SCOPE_TALENT_DOCUMENTS_READ,
    READ_SCOPE_TALENT_DOCUMENTS_MANAGE,
    READ_SCOPE_PEOPLE_MANAGE,
    READ_SCOPE_LEGAL_HOLD,
    READ_SCOPE_LEGAL_HOLD_RELEASE,
    READ_SCOPE_LEGAL_DESTROY,
    READ_METRIC_AUTHORITY,
    READ_METRIC_HISTORY,
    READ_PRIVACY_PURCHASE,
    READ_WORKSPACE_RECORD_READ,
    READ_WORKSPACE_RECORD_READ_UNPERMITTED,
    READ_WORKFORCE_ACTOR_SCOPE_BASE,
    READ_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
    READ_WORKFORCE_ACTOR_SCOPE_HR,
    READ_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH,
    READ_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT,
    READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
    READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH,
    READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT,
    READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
    READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH,
    READ_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY,
    READ_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY,
    READ_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR,
    READ_RD_ATTACHMENT_READ_CANDIDATE,
    READ_RD_ATTACHMENT_READ_OFFER,
];

/// Resolve an allow-listed owner read kind. Any unregistered kind fails closed.
pub fn read_statement(kind: &str) -> Option<&'static NativeTalentReadStatement> {
    STATEMENTS.iter().find(|statement| statement.kind == kind)
}

/// Native caller-unit assertions for Talent attachment and hire guards. The
/// axum plan route returns the fixed boolean condition; the caller hands it to
/// the unchanged Workflow assertion writer on its own open unit. No SQL is
/// accepted.
pub struct NativeTalentGuard {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}
pub const GD_FILE_AUTHORITY: &str = "talent_gd_file_authority";
const GUARD_GD_FILE_AUTHORITY: NativeTalentGuard = NativeTalentGuard {
    kind: GD_FILE_AUTHORITY,
    condition: "(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'talent.documents.manage')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_file_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_file_scope)",
    bind_count: 6,
};
pub const GD_SENSITIVE_CANDIDATE_VERSION: &str = "talent_gd_sensitive_candidate_version";
const GUARD_GD_SENSITIVE_CANDIDATE_VERSION: NativeTalentGuard = NativeTalentGuard {
    kind: GD_SENSITIVE_CANDIDATE_VERSION,
    condition: "EXISTS(SELECT 1 FROM talent_candidates WHERE id=? AND company_id=? AND version=?)",
    bind_count: 3,
};
pub const GD_SENSITIVE_OFFER_VERSION: &str = "talent_gd_sensitive_offer_version";
const GUARD_GD_SENSITIVE_OFFER_VERSION: NativeTalentGuard = NativeTalentGuard {
    kind: GD_SENSITIVE_OFFER_VERSION,
    condition: "EXISTS(SELECT 1 FROM talent_offers WHERE id=? AND company_id=? AND version=? AND (talent_offers.status<>'accepted' OR EXISTS(SELECT 1 FROM talent_hire_handoffs handoff JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=handoff.id AND receipt.company_id=handoff.company_id AND receipt.source_offer_version=handoff.source_offer_version WHERE handoff.offer_id=talent_offers.id AND handoff.company_id=talent_offers.company_id)))",
    bind_count: 3,
};
pub const GD_HIRE_SOURCE: &str = "talent_gd_hire_source";
const GUARD_GD_HIRE_SOURCE: NativeTalentGuard = NativeTalentGuard {
    kind: GD_HIRE_SOURCE,
    condition: "EXISTS(SELECT 1 FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id JOIN talent_candidates c ON c.id=h.candidate_id WHERE h.id=? AND h.company_id=? AND o.status='accepted' AND o.version=? AND h.source_offer_version=o.version AND c.version=? AND c.status='active' AND c.retention_until>=?)",
    bind_count: 5,
};
pub const GD_HIRE_NOT_CONSUMED: &str = "talent_gd_hire_not_consumed";
const GUARD_GD_HIRE_NOT_CONSUMED: NativeTalentGuard = NativeTalentGuard {
    kind: GD_HIRE_NOT_CONSUMED,
    condition: "NOT EXISTS(SELECT 1 FROM talent_hire_consumption_receipts WHERE handoff_id=?)",
    bind_count: 1,
};

const GUARDS: &[NativeTalentGuard] = &[
    GUARD_GD_FILE_AUTHORITY,
    GUARD_GD_SENSITIVE_CANDIDATE_VERSION,
    GUARD_GD_SENSITIVE_OFFER_VERSION,
    GUARD_GD_HIRE_SOURCE,
    GUARD_GD_HIRE_NOT_CONSUMED,
];

/// Resolve an allow-listed owner guard kind. Any unregistered kind fails closed.
pub fn guard_condition(kind: &str) -> Option<&'static NativeTalentGuard> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

/// Owner-source witness guards: the caller-unit deferred assertion that the
/// owner-source image still equals the witness captured before the command
/// writes. Each kind wraps its allow-listed image read in the fixed `=?`
/// comparison, planned owner-side so no caller composes SQL; the binds are
/// the image binds plus the trailing witness. The file variants witness the
/// version-stripped image, byte-for-byte as the retired TS composition did.
pub const GD_CANDIDATE_SOURCE_IMAGE: &str = "talent_gd_candidate_source_image";
pub const GD_CANDIDATE_SOURCE_IMAGE_FILE: &str = "talent_gd_candidate_source_image_file";
pub const GD_REQUISITION_SOURCE_IMAGE: &str = "talent_gd_requisition_source_image";
pub const GD_REQUISITION_SOURCE_IMAGE_FILE: &str = "talent_gd_requisition_source_image_file";
pub const GD_OFFER_SOURCE_IMAGE: &str = "talent_gd_offer_source_image";
pub const GD_OFFER_SOURCE_IMAGE_FILE: &str = "talent_gd_offer_source_image_file";
pub const GD_HANDOFF_SOURCE_IMAGE: &str = "talent_gd_handoff_source_image";
pub const GD_HANDOFF_SOURCE_IMAGE_FILE: &str = "talent_gd_handoff_source_image_file";
pub const GD_APPLICATION_SOURCE_IMAGE: &str = "talent_gd_application_source_image";
pub const GD_APPLICATION_SOURCE_IMAGE_FILE: &str = "talent_gd_application_source_image_file";
pub const GD_PROPOSAL_SOURCE_IMAGE: &str = "talent_gd_proposal_source_image";
pub const GD_PROPOSAL_SOURCE_IMAGE_FILE: &str = "talent_gd_proposal_source_image_file";

const WITNESS_GUARDS: &[(&str, &str)] = &[
    (GD_CANDIDATE_SOURCE_IMAGE, RD_CANDIDATE_SOURCE_IMAGE),
    (
        GD_CANDIDATE_SOURCE_IMAGE_FILE,
        RD_CANDIDATE_SOURCE_IMAGE_FILE,
    ),
    (GD_REQUISITION_SOURCE_IMAGE, RD_REQUISITION_SOURCE_IMAGE),
    (
        GD_REQUISITION_SOURCE_IMAGE_FILE,
        RD_REQUISITION_SOURCE_IMAGE_FILE,
    ),
    (GD_OFFER_SOURCE_IMAGE, RD_OFFER_SOURCE_IMAGE),
    (GD_OFFER_SOURCE_IMAGE_FILE, RD_OFFER_SOURCE_IMAGE_FILE),
    (GD_HANDOFF_SOURCE_IMAGE, RD_HANDOFF_SOURCE_IMAGE),
    (GD_HANDOFF_SOURCE_IMAGE_FILE, RD_HANDOFF_SOURCE_IMAGE_FILE),
    (GD_APPLICATION_SOURCE_IMAGE, RD_APPLICATION_SOURCE_IMAGE),
    (
        GD_APPLICATION_SOURCE_IMAGE_FILE,
        RD_APPLICATION_SOURCE_IMAGE_FILE,
    ),
    (GD_PROPOSAL_SOURCE_IMAGE, RD_PROPOSAL_SOURCE_IMAGE),
    (GD_PROPOSAL_SOURCE_IMAGE_FILE, RD_PROPOSAL_SOURCE_IMAGE_FILE),
];

/// Resolve an allow-listed owner-source witness guard to its condition and
/// bind count (image binds plus the witness). Any other kind — including
/// the bare image reads and the boolean guards above — fails closed here.
pub fn witness_guard_condition(kind: &str) -> Option<(String, usize)> {
    let (_, read_kind) = WITNESS_GUARDS.iter().find(|(guard, _)| *guard == kind)?;
    let statement = read_statement(read_kind)?;
    Some((format!("({})=?", statement.sql), statement.bind_count + 1))
}

pub(crate) fn all_read_statements() -> &'static [NativeTalentReadStatement] {
    STATEMENTS
}

pub(crate) fn all_guards() -> &'static [NativeTalentGuard] {
    GUARDS
}

pub(crate) fn all_witness_guards() -> &'static [(&'static str, &'static str)] {
    WITNESS_GUARDS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_image_witness_guards_wrap_the_image_reads() {
        for (guard_kind, read_kind) in WITNESS_GUARDS {
            let statement = read_statement(read_kind).expect("registered image read");
            let (condition, binds) =
                witness_guard_condition(guard_kind).expect("registered witness guard");
            assert_eq!(condition, format!("({})=?", statement.sql), "{guard_kind}");
            assert_eq!(binds, statement.bind_count + 1, "{guard_kind}");
            assert_eq!(condition.matches('?').count(), binds, "{guard_kind}");
            assert!(
                condition.starts_with("(SELECT "),
                "{guard_kind}: {condition}"
            );
            assert!(condition.ends_with(")=?"), "{guard_kind}: {condition}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
                assert!(
                    !condition.contains(forbidden),
                    "{guard_kind} must not mutate: {forbidden}"
                );
            }
            // The registries stay disjoint: witness kinds are not boolean
            // guards and bare image reads are not witness guards.
            assert!(guard_condition(guard_kind).is_none(), "{guard_kind}");
            assert!(witness_guard_condition(read_kind).is_none(), "{read_kind}");
            assert!(read_statement(guard_kind).is_none(), "{guard_kind}");
        }
        assert_eq!(WITNESS_GUARDS.len(), 12);
        for forged in [
            "talent_gd_candidate_source_image_missing",
            "talent_gd_offer_source_image_file_missing",
            "talent_rd_candidate_source_image",
            "talent_gd_file_authority",
            "",
        ] {
            assert!(
                witness_guard_condition(forged).is_none(),
                "forged witness kind must fail closed: {forged}"
            );
        }
    }

    #[test]
    fn detail_reads_are_owner_authored_select_only_and_single_bound() {
        let expected = [
            (RD_APPLICATION_EVENTS, SQL_RD_APPLICATION_EVENTS),
            (RD_PROPOSALS, SQL_RD_PROPOSALS),
            (RD_OFFERS, SQL_RD_OFFERS),
            (RD_HIRE_HANDOFFS, SQL_RD_HIRE_HANDOFFS),
        ];
        for (kind, sql) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 1);
            assert!(
                sql.starts_with("SELECT "),
                "owner read must be SELECT-only: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "owner read must not mutate: {forbidden}"
                );
            }
            assert!(
                sql.contains("talent_"),
                "owner read must stay on owner-local Talent tables: {sql}"
            );
            assert_eq!(sql.matches('?').count(), 1);
        }
        assert_eq!(STATEMENTS.len(), 91);
    }

    #[test]
    fn candidate_and_offer_read_families_are_owner_authored_select_only() {
        let expected = [
            (
                RD_CANDIDATE_SOURCE_IMAGE,
                SQL_RD_CANDIDATE_SOURCE_IMAGE,
                2usize,
                "talent_candidates",
            ),
            (
                RD_CANDIDATE_SOURCE_IMAGE_FILE,
                SQL_RD_CANDIDATE_SOURCE_IMAGE_FILE,
                2usize,
                "talent_candidates",
            ),
            (
                RD_CANDIDATE_EVENTS,
                SQL_RD_CANDIDATE_EVENTS,
                1usize,
                "talent_candidate_events",
            ),
            (
                RD_OFFER_EVENTS,
                SQL_RD_OFFER_EVENTS,
                1usize,
                "talent_offer_events",
            ),
        ];
        for (kind, sql, binds, table) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert!(
                sql.starts_with("SELECT "),
                "owner read must be SELECT-only: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "owner read must not mutate: {forbidden}"
                );
            }
            assert!(
                sql.contains(table),
                "candidate/offer read must stay on owner-local Talent table {table}: {sql}"
            );
            assert_eq!(sql.matches('?').count(), binds);
        }
        // The candidate image reads are byte-exact mirrors of the two retired
        // TypeScript `talentOwnerSourceQuery` literals (purchases.ts candidate).
        assert_eq!(
            SQL_RD_CANDIDATE_SOURCE_IMAGE,
            "SELECT to_jsonb(c)::text image FROM talent_candidates c WHERE c.id=? AND c.company_id=?"
        );
        assert_eq!(
            SQL_RD_CANDIDATE_SOURCE_IMAGE_FILE,
            "SELECT (to_jsonb(c)-'version'-'updated_at')::text image FROM talent_candidates c WHERE c.id=? AND c.company_id=?"
        );
        assert!(read_statement("talent_rd_candidate_events").is_some());
        assert!(read_statement("talent_rd_offer_events").is_some());
    }

    #[test]
    fn workspace_list_reads_are_owner_authored_select_only() {
        let expected = [
            (
                RD_WORKSPACE_REQUISITIONS,
                SQL_RD_WORKSPACE_REQUISITIONS,
                5usize,
            ),
            (RD_WORKSPACE_CANDIDATES, SQL_RD_WORKSPACE_CANDIDATES, 1usize),
        ];
        for (kind, sql, binds) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert!(
                sql.starts_with("SELECT "),
                "owner read must be SELECT-only: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "owner read must not mutate: {forbidden}"
                );
            }
            assert!(
                sql.contains("talent_"),
                "owner read must stay on owner-local Talent tables: {sql}"
            );
            assert_eq!(sql.matches('?').count(), binds);
        }
    }

    #[test]
    fn sensitive_offer_read_is_owner_authored_select_only() {
        let statement = read_statement(RD_SENSITIVE_OFFER).expect("registered owner read kind");
        assert_eq!(statement.kind, RD_SENSITIVE_OFFER);
        assert_eq!(statement.sql, SQL_RD_SENSITIVE_OFFER);
        assert_eq!(statement.bind_count, 2);
        assert!(
            statement.sql.starts_with("SELECT "),
            "owner read must be SELECT-only: {sql}",
            sql = statement.sql
        );
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
        ] {
            assert!(
                !statement.sql.contains(forbidden),
                "owner read must not mutate: {forbidden}"
            );
        }
        for table in [
            "talent_offers",
            "talent_applications",
            "talent_requisitions",
            "talent_hire_handoffs",
            "talent_hire_consumption_receipts",
        ] {
            assert!(
                statement.sql.contains(table),
                "sensitive offer read must stay on owner-local Talent tables: {table}"
            );
        }
        assert_eq!(statement.sql.matches('?').count(), 2);
    }

    #[test]
    fn sensitive_application_read_is_owner_authored_select_only() {
        let statement =
            read_statement(RD_SENSITIVE_APPLICATIONS).expect("registered owner read kind");
        assert_eq!(statement.kind, RD_SENSITIVE_APPLICATIONS);
        assert_eq!(statement.sql, SQL_RD_SENSITIVE_APPLICATIONS);
        assert_eq!(statement.bind_count, 5);
        assert!(
            statement.sql.starts_with("SELECT "),
            "owner read must be SELECT-only: {sql}",
            sql = statement.sql
        );
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
        ] {
            assert!(
                !statement.sql.contains(forbidden),
                "owner read must not mutate: {forbidden}"
            );
        }
        for table in [
            "talent_candidates",
            "talent_applications",
            "talent_requisitions",
        ] {
            assert!(
                statement.sql.contains(table),
                "sensitive application read must stay on owner-local Talent tables: {table}"
            );
        }
        assert_eq!(statement.sql.matches('?').count(), 5);
    }

    #[test]
    fn hire_handoff_reads_are_owner_authored_select_only() {
        let expected = [(
            RD_CONSUME_HIRE_HANDOFF_RECEIPT,
            SQL_RD_CONSUME_HIRE_HANDOFF_RECEIPT,
        )];
        for (kind, sql) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 2);
            assert!(
                sql.starts_with("SELECT "),
                "owner read must be SELECT-only: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "owner read must not mutate: {forbidden}"
                );
            }
            assert!(
                sql.contains("talent_"),
                "owner read must stay on owner-local Talent tables: {sql}"
            );
            assert_eq!(sql.matches('?').count(), 2);
        }
        assert!(read_statement("talent_rd_consume_hire_handoff_receipt").is_some());
        assert!(read_statement("talent_rd_change_candidate_privacy_row").is_none());
    }

    #[test]
    fn privacy_history_read_is_owner_authored_select_only() {
        let statement = read_statement(RD_PRIVACY_HISTORY).expect("registered owner read kind");
        assert_eq!(statement.kind, RD_PRIVACY_HISTORY);
        assert_eq!(statement.sql, SQL_RD_PRIVACY_HISTORY);
        assert_eq!(statement.bind_count, 2);
        assert!(
            statement.sql.starts_with("SELECT "),
            "owner read must be SELECT-only: {sql}",
            sql = statement.sql
        );
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
        ] {
            assert!(
                !statement.sql.contains(forbidden),
                "owner read must not mutate: {forbidden}"
            );
        }
        assert!(
            statement.sql.contains("talent_candidate_privacy_events"),
            "privacy history must stay on the owner-local Talent table: {sql}",
            sql = statement.sql
        );
        assert_eq!(statement.sql.matches('?').count(), 2);
    }

    #[test]
    fn hire_handoff_fact_reads_are_owner_authored_select_only() {
        let expected = [
            (RD_HIRE_SOURCE_ROW, SQL_RD_HIRE_SOURCE_ROW, 2usize),
            (RD_HIRE_HANDOFF_QUEUE, SQL_RD_HIRE_HANDOFF_QUEUE, 1usize),
        ];
        for (kind, sql, binds) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert!(
                sql.starts_with("SELECT "),
                "owner read must be SELECT-only: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "owner read must not mutate: {forbidden}"
                );
            }
            for table in [
                "talent_hire_handoffs",
                "talent_offers",
                "talent_applications",
                "talent_requisitions",
                "talent_candidates",
            ] {
                assert!(
                    sql.contains(table),
                    "hire fact read must stay on owner-local Talent tables: {table}"
                );
            }
            assert_eq!(sql.matches('?').count(), binds);
        }
        assert!(SQL_RD_HIRE_HANDOFF_QUEUE.contains("o.company_id=h.company_id"));
        assert!(SQL_RD_HIRE_HANDOFF_QUEUE.contains("c.company_id=h.company_id"));
        assert!(SQL_RD_HIRE_HANDOFF_QUEUE.contains("a.company_id=h.company_id"));
        assert!(SQL_RD_HIRE_HANDOFF_QUEUE.contains("x.company_id=h.company_id"));
        assert!(SQL_RD_WORK_APPLICATIONS.contains("c.company_id=a.company_id"));
        assert!(SQL_RD_WORKSPACE_APPLICATIONS.contains("c.status candidate_status"));
        assert!(SQL_RD_WORKSPACE_APPLICATIONS.contains("c.company_id=a.company_id"));
    }

    #[test]
    fn workspace_record_source_point_read_is_owner_authored_select_only() {
        let statement =
            read_statement(RD_WORKSPACE_RECORD_SOURCE).expect("registered owner read kind");
        assert_eq!(statement.kind, RD_WORKSPACE_RECORD_SOURCE);
        assert_eq!(statement.sql, SQL_RD_WORKSPACE_RECORD_SOURCE);
        assert_eq!(statement.bind_count, 1);
        assert!(
            statement.sql.starts_with("SELECT "),
            "point read must be SELECT-only: {sql}",
            sql = statement.sql
        );
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
            "FOR SHARE",
        ] {
            assert!(
                !statement.sql.contains(forbidden),
                "point read must not mutate or lock: {forbidden}"
            );
        }
        for table in [
            "talent_requisitions",
            "talent_candidates",
            "talent_applications",
            "talent_proposals",
            "talent_offers",
        ] {
            assert!(
                statement.sql.contains(table),
                "point read must stay on owner-local Talent tables: {table}"
            );
        }
        assert_eq!(statement.sql.matches('?').count(), 1);
        // Byte-exact mirror of the retired TypeScript `record-purchases.ts`
        // point read: the same five-row `sources` union and the same trailing
        // `WHERE id=? LIMIT 1`, with the emitted newline/space layout.
        assert_eq!(
            statement.sql,
            "SELECT capability,company_id FROM (SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r\n UNION ALL SELECT c.id,c.company_id,NULL,NULL,'candidate','recruit.candidates' FROM talent_candidates c\n UNION ALL SELECT a.id,a.company_id,r.branch_id,r.department_id,'application','recruit.applications' FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id\n UNION ALL SELECT p.id,a.company_id,r.branch_id,r.department_id,'proposal','recruit.applications' FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id\n UNION ALL SELECT o.id,o.company_id,r.branch_id,r.department_id,'offer','recruit.offers' FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) actual_talent_source WHERE id=? LIMIT 1"
        );
    }

    #[test]
    fn application_proposal_image_plans_are_owner_authored_select_only() {
        let expected = [
            (RD_APPLICATION_SOURCE_IMAGE, SQL_RD_APPLICATION_SOURCE_IMAGE),
            (
                RD_APPLICATION_SOURCE_IMAGE_FILE,
                SQL_RD_APPLICATION_SOURCE_IMAGE_FILE,
            ),
            (RD_PROPOSAL_SOURCE_IMAGE, SQL_RD_PROPOSAL_SOURCE_IMAGE),
            (
                RD_PROPOSAL_SOURCE_IMAGE_FILE,
                SQL_RD_PROPOSAL_SOURCE_IMAGE_FILE,
            ),
        ];
        for (kind, sql) in expected {
            let statement =
                read_statement(kind).expect("registered application/proposal image kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 6);
            assert_eq!(sql.matches('?').count(), 6);
            assert!(
                sql.starts_with("SELECT "),
                "image read must be SELECT-only: {kind}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "image read must not mutate: {forbidden}"
                );
            }
            for fragment in [
                "jsonb_build_object('record'",
                "owner_assignment.scope_kind='branch'",
                "iam_assignment_active",
                "iam_principal_active",
                "ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment",
            ] {
                assert!(
                    sql.contains(fragment),
                    "image read must keep its witness: {fragment}"
                );
            }
            assert_eq!(
                STATEMENTS.iter().filter(|entry| entry.kind == kind).count(),
                1,
                "image kind must resolve once: {kind}"
            );
        }
        assert!(SQL_RD_APPLICATION_SOURCE_IMAGE.contains("t.requisition_version<=r.version"));
        assert!(SQL_RD_PROPOSAL_SOURCE_IMAGE.contains("t.application_version<=a.version"));
        assert!(
            SQL_RD_APPLICATION_SOURCE_IMAGE_FILE
                .contains("'record',to_jsonb(t)-'version'-'updated_at'")
        );
        assert!(
            SQL_RD_PROPOSAL_SOURCE_IMAGE_FILE
                .contains("'record',to_jsonb(t)-'version'-'updated_at'")
        );
        assert!(read_statement("talent_rd_application_source_image_missing").is_none());
    }

    #[test]
    fn composite_image_plans_are_owner_authored_select_only() {
        let expected = [
            (RD_OFFER_SOURCE_IMAGE, SQL_RD_OFFER_SOURCE_IMAGE),
            (RD_OFFER_SOURCE_IMAGE_FILE, SQL_RD_OFFER_SOURCE_IMAGE_FILE),
            (RD_HANDOFF_SOURCE_IMAGE, SQL_RD_HANDOFF_SOURCE_IMAGE),
            (
                RD_HANDOFF_SOURCE_IMAGE_FILE,
                SQL_RD_HANDOFF_SOURCE_IMAGE_FILE,
            ),
        ];
        for (kind, sql) in expected {
            let statement = read_statement(kind).expect("registered composite image kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 6);
            assert_eq!(sql.matches('?').count(), 6);
            assert!(
                sql.starts_with("SELECT "),
                "composite image must be SELECT-only: {kind}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "composite image must not mutate: {forbidden}"
                );
            }
            for fragment in [
                "jsonb_build_object('record'",
                "'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment",
                "iam_assignment_active",
                "iam_principal_active",
                "owner_assignment.scope_kind='branch'",
            ] {
                assert!(
                    sql.contains(fragment),
                    "composite image must keep its projection: {fragment}"
                );
            }
            assert_eq!(
                STATEMENTS.iter().filter(|entry| entry.kind == kind).count(),
                1,
                "composite image kind must resolve once: {kind}"
            );
        }
        assert!(
            SQL_RD_OFFER_SOURCE_IMAGE_FILE.contains("'record',to_jsonb(t)-'version'-'updated_at'")
        );
        assert!(
            SQL_RD_HANDOFF_SOURCE_IMAGE_FILE
                .contains("'record',to_jsonb(t)-'version'-'updated_at'")
        );
        assert!(SQL_RD_HANDOFF_SOURCE_IMAGE.contains("'people',hired.image"));
        assert!(SQL_RD_HANDOFF_SOURCE_IMAGE.contains("hr_compensation_revisions"));
        assert!(read_statement("talent_rd_offer_source_image_missing").is_none());
    }

    #[test]
    fn requisition_image_plans_are_owner_authored_select_only() {
        let expected = [
            (RD_REQUISITION_SOURCE_IMAGE, SQL_RD_REQUISITION_SOURCE_IMAGE),
            (
                RD_REQUISITION_SOURCE_IMAGE_FILE,
                SQL_RD_REQUISITION_SOURCE_IMAGE_FILE,
            ),
        ];
        for (kind, sql) in expected {
            let statement = read_statement(kind).expect("registered requisition image kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 6);
            assert_eq!(sql.matches('?').count(), 6);
            assert!(
                sql.starts_with("SELECT "),
                "requisition image read must be SELECT-only: {kind}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "requisition image read must not mutate: {forbidden}"
                );
            }
            for table in [
                "talent_requisitions",
                "r.company_id=?",
                "r.branch_id=?",
                "r.department_id=?",
            ] {
                assert!(
                    sql.contains(table),
                    "requisition image read must stay on its owner scope: {table}"
                );
            }
            assert_eq!(
                STATEMENTS.iter().filter(|entry| entry.kind == kind).count(),
                1,
                "requisition image kind must resolve once: {kind}"
            );
        }
        // The file variant strips exactly version and updated_at.
        assert!(
            SQL_RD_REQUISITION_SOURCE_IMAGE_FILE.contains("to_jsonb(r)-'version'-'updated_at'")
        );
        assert!(read_statement("talent_rd_requisition_source_image_file_missing").is_none());
    }

    #[test]
    fn offer_candidate_cutover_kinds_are_the_owner_authority() {
        // Exactly the four discriminators the TS command-plan client sends for
        // the offer/candidate cutover. They must stay registered, SELECT-only
        // and uniquely resolved; no caller-supplied SQL can impersonate them.
        let cutover = [
            (RD_CANDIDATE_SOURCE_IMAGE, 2usize),
            (RD_CANDIDATE_SOURCE_IMAGE_FILE, 2usize),
            (RD_CANDIDATE_EVENTS, 1usize),
            (RD_OFFER_EVENTS, 1usize),
        ];
        for (kind, binds) in cutover {
            let statement = read_statement(kind).expect("registered cutover kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(statement.sql.matches('?').count(), binds);
            assert!(
                statement.sql.starts_with("SELECT "),
                "cutover read must be SELECT-only: {kind}"
            );
            assert_eq!(
                STATEMENTS.iter().filter(|entry| entry.kind == kind).count(),
                1,
                "cutover kind must resolve to exactly one statement: {kind}"
            );
        }
        assert_eq!(STATEMENTS.len(), 91);
        // A SQL literal, a case variant and a truncated kind never resolve.
        for forged in [
            "SELECT * FROM talent_offers",
            "TALENT_RD_OFFER_EVENTS",
            "talent_rd_offer",
            "talent_rd_candidate",
        ] {
            assert!(
                read_statement(forged).is_none(),
                "forged kind must fail closed: {forged}"
            );
        }
    }

    #[test]
    fn candidate_privacy_workspace_read_is_owner_authored_select_only() {
        let statement = read_statement(RD_CANDIDATE_PRIVACY_WORKSPACE)
            .expect("registered candidate privacy workspace read kind");
        assert_eq!(statement.kind, RD_CANDIDATE_PRIVACY_WORKSPACE);
        assert_eq!(statement.sql, SQL_RD_CANDIDATE_PRIVACY_WORKSPACE);
        assert_eq!(statement.bind_count, 14);
        assert!(
            statement.sql.starts_with("WITH privacy_viewer AS (SELECT "),
            "privacy read must be SELECT-only: {sql}",
            sql = statement.sql
        );
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
        ] {
            assert!(
                !statement.sql.contains(forbidden),
                "privacy read must not mutate or lock: {forbidden}"
            );
        }
        for fragment in [
            "talent_candidates c CROSS JOIN privacy_viewer",
            "c.id=? AND c.company_id=privacy_viewer.company_id",
            "iam_role_allows(g.role,g.company_id,'legal.hold')",
            "iam_role_allows(g.role,g.company_id,'legal.hold.release')",
            "iam_role_allows(g.role,g.company_id,'legal.destroy')",
            "iam_role_allows(g.role,g.company_id,'people.manage')",
            "iam_assignment_active",
            "iam_principal_active",
        ] {
            assert!(
                statement.sql.contains(fragment),
                "privacy read must keep its authority fragment: {fragment}"
            );
        }
        assert_eq!(statement.sql.matches('?').count(), 14);
        assert_eq!(statement.sql.len(), 2610);
        assert_eq!(
            STATEMENTS
                .iter()
                .filter(|entry| entry.kind == RD_CANDIDATE_PRIVACY_WORKSPACE)
                .count(),
            1,
            "privacy workspace kind must resolve once"
        );
        assert!(read_statement("talent_rd_candidate_privacy_workspace_missing").is_none());
    }

    #[test]
    fn privacy_purchase_verdict_read_is_owner_authored_select_only() {
        let statement =
            read_statement(RD_PRIVACY_PURCHASE).expect("registered privacy purchase read kind");
        assert_eq!(statement.kind, RD_PRIVACY_PURCHASE);
        assert_eq!(statement.sql, SQL_RD_PRIVACY_PURCHASE);
        assert_eq!(statement.bind_count, 1);
        assert!(
            statement.sql.starts_with("SELECT "),
            "privacy purchase read must be SELECT-only: {sql}",
            sql = statement.sql
        );
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
        ] {
            assert!(
                !statement.sql.contains(forbidden),
                "privacy purchase read must not mutate or lock: {forbidden}"
            );
        }
        for fragment in [
            "state='active' AND (ends_at IS NULL OR ends_at>",
            "state<>'inactive' AND package_id='recruit' AND package_version=1) settle_existing",
            "company_package_history_rights WHERE company_id=talent_privacy_purchase_scope.company_id AND retained_at<=",
            "jsonb_agg(to_jsonb(g))",
            "jsonb_agg(to_jsonb(r))",
            "talent_privacy_purchase_scope",
        ] {
            assert!(
                statement.sql.contains(fragment),
                "privacy purchase read must keep its verdict fragment: {fragment}"
            );
        }
        assert_eq!(statement.sql.matches('?').count(), 1);
        assert_eq!(
            STATEMENTS
                .iter()
                .filter(|entry| entry.kind == RD_PRIVACY_PURCHASE)
                .count(),
            1,
            "privacy purchase kind must resolve once"
        );
        assert!(read_statement("talent_rd_privacy_purchase_missing").is_none());
    }

    #[test]
    fn workspace_record_and_actor_scope_reads_are_owner_authored_select_only() {
        let expected = [
            (RD_WORKSPACE_RECORD_READ, 10usize),
            (RD_WORKSPACE_RECORD_READ_UNPERMITTED, 10usize),
            (RD_WORKFORCE_ACTOR_SCOPE_BASE, 19usize),
            (RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY, 25usize),
            (RD_WORKFORCE_ACTOR_SCOPE_HR, 23usize),
            (RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR, 29usize),
        ];
        for (kind, binds) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.bind_count, binds);
            assert!(statement.sql.starts_with("SELECT "));
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !statement.sql.contains(forbidden),
                    "owner read must not mutate or lock: {forbidden}"
                );
            }
            assert_eq!(statement.sql.matches('?').count(), binds);
        }
        assert!(
            read_statement(RD_WORKSPACE_RECORD_READ)
                .expect("workspace record read")
                .sql
                .contains("talent_source.id=workspace_records.id")
        );
        for kind in [
            RD_WORKFORCE_ACTOR_SCOPE_BASE,
            RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
            RD_WORKFORCE_ACTOR_SCOPE_HR,
            RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
        ] {
            assert!(
                read_statement(kind)
                    .expect("actor scope read")
                    .sql
                    .contains("workforce_actor_scope")
            );
        }
    }

    #[test]
    fn executive_metric_reads_are_owner_authored_select_only() {
        let expected = [
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT,
                5usize,
            ),
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS,
                5usize,
            ),
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH,
                5usize,
            ),
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT,
                5usize,
            ),
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
                11usize,
            ),
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS,
                11usize,
            ),
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH,
                11usize,
            ),
            (
                RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT,
                SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT,
                11usize,
            ),
            (
                RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
                SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
                7usize,
            ),
            (
                RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH,
                SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH,
                7usize,
            ),
            (
                RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT,
                SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT,
                7usize,
            ),
            (
                RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
                SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
                13usize,
            ),
            (
                RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH,
                SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH,
                13usize,
            ),
            (
                RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT,
                SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT,
                13usize,
            ),
        ];
        for (kind, sql, binds) in expected {
            let statement = read_statement(kind).expect("registered executive metric kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(sql.matches('?').count(), binds);
            assert!(
                sql.starts_with("SELECT "),
                "executive metric read must be SELECT-only: {kind}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "executive metric read must not mutate or lock: {forbidden}"
                );
            }
            assert_eq!(
                STATEMENTS.iter().filter(|entry| entry.kind == kind).count(),
                1,
                "executive metric kind must resolve once: {kind}"
            );
        }
        for sql in [
            SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
            SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
        ] {
            assert!(sql.contains("talent_metric_owned"));
            assert!(sql.contains("iam_role_allows(g.role,g.company_id,'records.read')"));
            assert!(sql.contains("iam_role_allows(g.role,g.company_id,'records.review')"));
            assert!(sql.contains("company_package_grants"));
        }
        assert!(SQL_RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT.contains("FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open' GROUP BY 1 ORDER BY 1"));
        assert!(
            SQL_RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT
                .contains("a.updated_at>=? AND a.updated_at<? GROUP BY 1 ORDER BY 1")
        );
        assert!(read_statement("talent_rd_exec_metric_open_requisitions_open_missing").is_none());
    }

    #[test]
    fn executive_evidence_reads_are_owner_authored_select_only() {
        let expected = [
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT,
                6usize,
            ),
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR,
                9usize,
            ),
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY,
                9usize,
            ),
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR,
                12usize,
            ),
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
                12usize,
            ),
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR,
                15usize,
            ),
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY,
                15usize,
            ),
            (
                RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR,
                SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR,
                18usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT,
                8usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR,
                11usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY,
                11usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR,
                14usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
                14usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR,
                17usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY,
                17usize,
            ),
            (
                RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR,
                SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR,
                20usize,
            ),
        ];
        for (kind, sql, binds) in expected {
            let statement = read_statement(kind).expect("registered executive evidence kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(sql.matches('?').count(), binds);
            assert!(
                sql.starts_with("SELECT "),
                "executive evidence read must be SELECT-only: {kind}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "executive evidence read must not mutate or lock: {forbidden}"
                );
            }
            assert_eq!(
                STATEMENTS.iter().filter(|entry| entry.kind == kind).count(),
                1,
                "executive evidence kind must resolve once: {kind}"
            );
        }
        for sql in [
            SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT,
            SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT,
        ] {
            assert!(sql.contains("talent_metric_owned"));
            assert!(sql.contains("iam_role_allows(g.role,g.company_id,'records.read')"));
            assert!(sql.contains("iam_role_allows(g.role,g.company_id,'records.review')"));
            assert!(sql.contains("company_package_grants"));
        }
        assert!(SQL_RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT.contains("FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status='open'"));
        assert!(
            SQL_RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT
                .contains("a.updated_at>=? AND a.updated_at<?")
        );
        assert!(read_statement("talent_rd_exec_evidence_open_requisitions_open_missing").is_none());
    }

    #[test]
    fn attachment_read_source_image_reads_are_owner_authored_select_only() {
        let expected = [
            (
                RD_ATTACHMENT_READ_CANDIDATE,
                SQL_RD_ATTACHMENT_READ_CANDIDATE,
                2usize,
            ),
            (
                RD_ATTACHMENT_READ_OFFER,
                SQL_RD_ATTACHMENT_READ_OFFER,
                2usize,
            ),
        ];
        for (kind, sql, binds) in expected {
            let statement = read_statement(kind).expect("registered attachment read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(sql.matches('?').count(), binds);
            assert!(
                sql.starts_with("SELECT "),
                "attachment read must be SELECT-only: {kind}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "attachment read must not mutate or lock: {forbidden}"
                );
            }
            assert_eq!(
                STATEMENTS.iter().filter(|entry| entry.kind == kind).count(),
                1,
                "attachment read kind must resolve once: {kind}"
            );
        }
        assert!(
            SQL_RD_ATTACHMENT_READ_CANDIDATE
                .contains("FROM talent_candidates c WHERE c.id=? AND c.company_id=?")
        );
        assert!(SQL_RD_ATTACHMENT_READ_OFFER.contains("WHERE EXISTS(SELECT 1 FROM talent_offers selected JOIN talent_applications a ON a.id=selected.application_id AND a.company_id=selected.company_id WHERE selected.id=? AND selected.company_id=c.company_id AND a.candidate_id=c.id) AND c.company_id=?"));
        for sql in [
            SQL_RD_ATTACHMENT_READ_CANDIDATE,
            SQL_RD_ATTACHMENT_READ_OFFER,
        ] {
            assert!(sql.contains("talent_candidate_privacy_events"));
            assert!(sql.contains("hr_people"));
            assert!(sql.contains(")::text image"));
        }
        assert!(read_statement("talent_rd_attachment_read_missing").is_none());
    }

    #[test]
    fn unknown_and_mismatched_read_kinds_fail_closed() {
        assert!(read_statement("SELECT * FROM talent_offers").is_none());
        assert!(read_statement("").is_none());
        assert!(read_statement("talent_rd_unknown").is_none());
        let statement = read_statement(RD_PROPOSALS).expect("proposal read");
        assert!(statement.bind_count != 2);
    }
}
