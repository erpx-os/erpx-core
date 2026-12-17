//! Owner registry for fixed Work read and lock plans.
//!
//! The existing `/work/owner-write` transport already reaches the Work owner
//! crate. Plan kinds are resolved here and executed by the owner adapter on
//! its open transaction; lock kinds also return `{sql, values, affected}` so
//! a caller-unit consumer can batch the unchanged statement in order. No
//! caller-supplied SQL is admitted, except the
//! four list-page fragment kinds: a validated server-composed inner fragment
//! (never wire-client SQL) is spliced at the registered marker by
//! `assembled_list_page_plan` after the empty/semicolon/comment guards and
//! the query-shape guard (query-headed, no bare write-capable tokens).

use serde_json::Value;

pub const WP_RD_WORK_CACHE_REVISIONS: &str = "wp_rd_work_cache_revisions";
pub const WP_RD_WORK_CACHE_REVISIONS_FILTERED: &str = "wp_rd_work_cache_revisions_filtered";
pub const WP_RD_WORK_CACHE_FENCE: &str = "wp_rd_work_cache_fence";
pub const WP_RD_CALENDAR_ANNOUNCEMENT_AUTHORITY: &str = "wp_rd_calendar_announcement_authority";
pub const WP_RD_CALENDAR_APPOINTMENT_AUTHORITY: &str = "wp_rd_calendar_appointment_authority";
pub const WP_RD_CALENDAR_APPOINTMENT_EXISTS: &str = "wp_rd_calendar_appointment_exists";
pub const WP_RD_CALENDAR_APPOINTMENT_VERSION: &str = "wp_rd_calendar_appointment_version";
pub const WP_RD_CALENDAR_ANNOUNCEMENT_VERSION: &str = "wp_rd_calendar_announcement_version";
pub const WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE: &str = "wp_rd_calendar_announcement_image";
pub const WP_RD_CALENDAR_APPOINTMENT_IMAGE: &str = "wp_rd_calendar_appointment_image";
pub const WP_RD_CALENDAR_ROLE_PUBLISH: &str = "wp_rd_calendar_role_publish";
pub const WP_RD_CALENDAR_ACTOR_SCOPE: &str = "wp_rd_calendar_actor_scope";
pub const WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT: &str = "wp_rd_calendar_actor_scope_context";
pub const WP_RD_CALENDAR_MANUAL_RELEASE: &str = "wp_rd_calendar_manual_release";
pub const WP_RD_CALENDAR_ROLE_MANAGE: &str = "wp_rd_calendar_role_manage";
pub const WP_RD_CALENDAR_INVITED_ATTENDEE: &str = "wp_rd_calendar_invited_attendee";
pub const WP_RD_CALENDAR_COMMAND_RECEIPT: &str = "wp_rd_calendar_command_receipt";
pub const WP_RD_CALENDAR_REMINDER_CONFIGURATION: &str = "wp_rd_calendar_reminder_configuration";
pub const WP_RD_CALENDAR_REMINDER_RECIPIENTS: &str = "wp_rd_calendar_reminder_recipients";
pub const WP_RD_CALENDAR_REMINDER_RECIPIENT: &str = "wp_rd_calendar_reminder_recipient";
pub const WP_RD_CALENDAR_REMINDER_SOURCE: &str = "wp_rd_calendar_reminder_source";
pub const WP_RD_CALENDAR_OCCURRENCE_EXCEPTION: &str = "wp_rd_calendar_occurrence_exception";
pub const WP_RD_CALENDAR_ORGANIZER_PERSON: &str = "wp_rd_calendar_organizer_person";
pub const WP_RD_COLLABORATION_CALENDAR_APPOINTMENT: &str =
    "wp_rd_collaboration_calendar_appointment";
pub const WP_RD_COLLABORATION_CALENDAR_RECIPIENT: &str = "wp_rd_collaboration_calendar_recipient";
pub const WP_RD_PAGE_LAYOUT: &str = "wp_rd_page_layout";
pub const WP_RD_PAGE_LAYOUT_RECEIPT: &str = "wp_rd_page_layout_receipt";
pub const WP_LOCK_CALENDAR_MANUAL_SOURCES: &str = "wp_lock_calendar_manual_sources";
pub const WP_LOCK_CALENDAR_SETTLEMENT_SOURCES: &str = "wp_lock_calendar_settlement_sources";
pub const WP_LOCK_PAGE_LAYOUT: &str = "wp_lock_page_layout";
pub const WP_RD_CALENDAR_REMINDER_CANDIDATES: &str = "wp_rd_calendar_reminder_candidates";
pub const WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED: &str =
    "wp_rd_calendar_reminder_candidates_enforced";
pub const WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD: &str =
    "wp_rd_calendar_reminder_candidates_enforced_prod";
pub const WP_RD_LIST_PAGE_NO_CURSOR_ASC: &str = "wp_rd_list_page_no_cursor_asc";
pub const WP_RD_LIST_PAGE_NO_CURSOR_DESC: &str = "wp_rd_list_page_no_cursor_desc";
pub const WP_RD_LIST_PAGE_CURSOR_ASC: &str = "wp_rd_list_page_cursor_asc";
pub const WP_RD_LIST_PAGE_CURSOR_DESC: &str = "wp_rd_list_page_cursor_desc";

pub struct Plan {
    pub sql: String,
    pub values: Vec<Value>,
}

const WORK_CACHE_REVISIONS: &str =
    "SELECT table_name,revision FROM work_cache_revisions ORDER BY table_name";
const WORK_CACHE_FENCE: &str = r#"SELECT current_database() || ':' || (SELECT oid::text FROM pg_database WHERE datname=current_database()) || ':' || coalesce(inet_server_addr()::text, 'local') || ':' || coalesce(inet_server_port()::text, 'socket') database,
    (SELECT md5(string_agg(table_name || ':' || revision::text, ',' ORDER BY table_name)) FROM work_cache_revisions WHERE table_name <> 'legal_runtime_health') revision,
    NOT EXISTS (SELECT 1 FROM pg_tables t WHERE t.schemaname='public' AND work_cache_tracks(t.tablename)
      AND (NOT EXISTS (SELECT 1 FROM work_cache_revisions r WHERE r.table_name=t.tablename)
        OR (SELECT count(*) FROM pg_trigger g WHERE g.tgrelid=to_regclass(format('public.%I',t.tablename))
          AND g.tgname IN ('work_cache_change','work_cache_truncate') AND g.tgenabled='O') <> 2)) covered,
    (SELECT min(deadline) FROM (
      SELECT valid_from deadline FROM assignments UNION ALL SELECT valid_until FROM assignments UNION ALL SELECT expires_at FROM iam_emergency_sessions UNION ALL SELECT observed_at+300000 FROM iam_identities UNION ALL SELECT effective_at FROM people_access_cutoffs WHERE cancelled_at IS NULL UNION ALL SELECT restored_at FROM people_access_cutoffs WHERE cancelled_at IS NULL UNION ALL SELECT effective_at FROM people_lifecycle_cases WHERE status IN ('scheduled','completed') UNION ALL SELECT valid_from FROM people_applied_packages WHERE ended_at IS NULL UNION ALL SELECT valid_until FROM people_applied_packages WHERE ended_at IS NULL UNION ALL SELECT starts_at FROM overtime_requests UNION ALL SELECT ends_at FROM overtime_requests UNION ALL SELECT (definition->>'validUntil')::bigint FROM um_candidates UNION ALL SELECT starts_at FROM staff_task_delegations WHERE status='active' UNION ALL SELECT expires_at FROM staff_task_delegations WHERE status='active'
    ) deadlines WHERE deadline > floor(extract(epoch FROM clock_timestamp())*1000)::bigint) deadline"#;
const CALENDAR_ANNOUNCEMENT_AUTHORITY: &str = "SELECT company_id,branch_id,department_id,created_by FROM calendar_announcements WHERE id=? AND company_id=?";
const CALENDAR_APPOINTMENT_AUTHORITY: &str = "SELECT company_id,branch_id,department_id,created_by,organizer_person_id FROM calendar_appointments WHERE id=? AND company_id=?";
const CALENDAR_APPOINTMENT_EXISTS: &str =
    "SELECT 1 FROM calendar_appointments WHERE id=? AND company_id=?";
const CALENDAR_APPOINTMENT_VERSION: &str =
    "SELECT version FROM calendar_appointments WHERE id=? AND company_id=?";
const CALENDAR_ANNOUNCEMENT_VERSION: &str =
    "SELECT version FROM calendar_announcements WHERE id=? AND company_id=?";
const CALENDAR_ANNOUNCEMENT_IMAGE: &str =
    "SELECT to_jsonb(row)::text image FROM calendar_announcements row WHERE id=? AND company_id=?";
const CALENDAR_APPOINTMENT_IMAGE: &str = r#"SELECT jsonb_build_object('record',to_jsonb(row),
 'attendees',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.user_id) FROM calendar_attendees a WHERE a.appointment_id=row.id AND a.company_id=row.company_id),
 'participants',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.person_id) FROM calendar_appointment_participants p WHERE p.appointment_id=row.id AND p.company_id=row.company_id),
 'series',(SELECT to_jsonb(s) FROM calendar_series s WHERE s.appointment_id=row.id AND s.company_id=row.company_id),
 'exceptions',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=row.id AND e.company_id=row.company_id),
 'responses',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.occurrence_key,r.user_id) FROM calendar_occurrence_responses r WHERE r.appointment_id=row.id AND r.company_id=row.company_id))::text image FROM calendar_appointments row WHERE id=? AND company_id=?"#;
const CALENDAR_ROLE_PUBLISH: &str =
    "SELECT iam_role_allows(?,?,'calendar.announcements.publish') allowed";
const CALENDAR_ROLE_MANAGE: &str =
    "SELECT iam_role_allows(?,?,'calendar.appointments.manage') allowed";
const CALENDAR_INVITED_ATTENDEE: &str =
    "SELECT 1 FROM calendar_attendees WHERE appointment_id=? AND company_id=? AND user_id=?";
const CALENDAR_COMMAND_RECEIPT: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND actor_id=? AND operation=? AND record_id=? AND authority_json::jsonb->>'companyId'=?";
const CALENDAR_REMINDER_CONFIGURATION: &str = r#"SELECT jsonb_build_object('record',to_jsonb(a)-ARRAY['version','updated_at'],'attendee',to_jsonb(t)-ARRAY['response','response_at'],'series',(SELECT to_jsonb(s)-'version' FROM calendar_series s WHERE s.appointment_id=a.id AND s.company_id=a.company_id),'exceptions',(SELECT jsonb_agg(to_jsonb(e)-'version' ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=a.id AND e.company_id=a.company_id))::text image FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND t.user_id=?"#;
const CALENDAR_REMINDER_RECIPIENTS: &str = "SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.status='scheduled' AND t.reminder_minutes IS NOT NULL";
const CALENDAR_REMINDER_RECIPIENT: &str = "SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.status='scheduled' AND t.reminder_minutes IS NOT NULL AND t.user_id=?";
const CALENDAR_REMINDER_SOURCE: &str = "SELECT a.version,a.status,a.title,a.starts_at,a.ends_at,a.timezone,t.reminder_minutes,t.response FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND t.user_id=?";
const CALENDAR_OCCURRENCE_EXCEPTION: &str = "SELECT cancelled,start_local FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND occurrence_key=?";
const CALENDAR_ORGANIZER_PERSON: &str = "SELECT 1 FROM (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) person WHERE person.id=? AND person.company_id=? AND iam_same_person(person.user_id,?,person.company_id)";
const COLLABORATION_CALENDAR_APPOINTMENT: &str =
    "SELECT id,version FROM calendar_appointments WHERE id=? AND company_id=?";
const COLLABORATION_CALENDAR_RECIPIENT: &str = "SELECT 1 FROM calendar_attendees WHERE appointment_id=? AND company_id=? AND user_id=?\n        UNION ALL SELECT 1 FROM calendar_appointments WHERE id=? AND company_id=? AND created_by=? LIMIT 1";
const PAGE_LAYOUT: &str = "SELECT owner_id,layout_json,version FROM page_layouts WHERE company_id=? AND page_key=? AND ((owner_id=? AND workspace_base=?) OR (owner_id=? AND workspace_base=?))";
const PAGE_LAYOUT_RECEIPT: &str =
    "SELECT request_hash,result_json FROM page_layout_receipts WHERE id=?";
const WP_RD_CALENDAR_ACTOR_SCOPE_SQL: &str = "SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
const WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT_SQL: &str = "SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
const WP_RD_CALENDAR_MANUAL_RELEASE_SQL: &str =
    "SELECT TRUE allowed FROM (SELECT ?::text company_id) calendar_release";
const LOCK_CALENDAR_MANUAL_SOURCES: &str = "LOCK TABLE calendar_appointments,calendar_announcements,calendar_appointment_participants,calendar_attendees,calendar_series,calendar_occurrence_exceptions,calendar_occurrence_responses,calendar_reminder_deliveries,calendar_history,calendar_reminder_execution_authorizations IN SHARE ROW EXCLUSIVE MODE";
const LOCK_CALENDAR_SETTLEMENT_SOURCES: &str = "LOCK TABLE calendar_announcements,calendar_appointments,calendar_appointment_participants,calendar_attendees,calendar_series,calendar_occurrence_exceptions,calendar_occurrence_responses,calendar_reminder_deliveries,calendar_history IN SHARE MODE";
const LOCK_PAGE_LAYOUT: &str = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))";
const CALENDAR_REMINDER_CANDIDATES: &str = r#"SELECT a.id,a.company_id,a.title,a.version,a.starts_at,a.ends_at,a.timezone,s.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,t.user_id,t.reminder_minutes,t.response FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id LEFT JOIN calendar_series s ON s.appointment_id=a.id WHERE a.status='scheduled' AND a.starts_at<? AND t.reminder_minutes IS NOT NULL AND t.response!='declined' AND (s.appointment_id IS NOT NULL OR a.ends_at>?) AND (a.id||':'||t.user_id)>? AND TRUE ORDER BY a.id,t.user_id LIMIT 200"#;
const CALENDAR_REMINDER_CANDIDATES_ENFORCED: &str = r#"SELECT a.id,a.company_id,a.title,a.version,a.starts_at,a.ends_at,a.timezone,s.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,t.user_id,t.reminder_minutes,t.response FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id LEFT JOIN calendar_series s ON s.appointment_id=a.id WHERE a.status='scheduled' AND a.starts_at<? AND t.reminder_minutes IS NOT NULL AND t.response!='declined' AND (s.appointment_id IS NOT NULL OR a.ends_at>?) AND (a.id||':'||t.user_id)>? AND EXISTS(SELECT 1 FROM calendar_reminder_execution_authorizations reminder_authority JOIN command_receipts receipt ON receipt.command_id=reminder_authority.command_id AND receipt.actor_id=reminder_authority.actor_id AND receipt.operation='calendar.'||reminder_authority.action AND receipt.authority_json::jsonb->>'companyId'=a.company_id WHERE reminder_authority.appointment_id=a.id AND reminder_authority.company_id=a.company_id AND reminder_authority.recipient_id=t.user_id AND reminder_authority.source_hash=encode(sha256(convert_to(jsonb_build_object('record',to_jsonb(a)-ARRAY['version','updated_at'],'attendee',to_jsonb(t)-ARRAY['response','response_at'],'series',(SELECT to_jsonb(s)-'version' FROM calendar_series s WHERE s.appointment_id=a.id AND s.company_id=a.company_id),'exceptions',(SELECT jsonb_agg(to_jsonb(e)-'version' ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=a.id AND e.company_id=a.company_id))::text,'UTF8')),'hex') AND (receipt.result_json::jsonb->>'id'=a.id OR receipt.record_id=a.id OR a.id='calendar-'||receipt.command_id AND receipt.operation='calendar.appointment.reschedule') AND (receipt.result_json::jsonb->>'version')::bigint>=reminder_authority.source_version) AND EXISTS(WITH reminder_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM reminder_clock WHERE ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=a.company_id AND purchase.package_id='work' AND purchase.package_version=1 AND purchase.starts_at<=reminder_clock.now_ms AND purchase.state<>'inactive'))) AND TRUE) ORDER BY a.id,t.user_id LIMIT 200"#;
const CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD: &str = r#"SELECT a.id,a.company_id,a.title,a.version,a.starts_at,a.ends_at,a.timezone,s.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,t.user_id,t.reminder_minutes,t.response FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id LEFT JOIN calendar_series s ON s.appointment_id=a.id WHERE a.status='scheduled' AND a.starts_at<? AND t.reminder_minutes IS NOT NULL AND t.response!='declined' AND (s.appointment_id IS NOT NULL OR a.ends_at>?) AND (a.id||':'||t.user_id)>? AND EXISTS(SELECT 1 FROM calendar_reminder_execution_authorizations reminder_authority JOIN command_receipts receipt ON receipt.command_id=reminder_authority.command_id AND receipt.actor_id=reminder_authority.actor_id AND receipt.operation='calendar.'||reminder_authority.action AND receipt.authority_json::jsonb->>'companyId'=a.company_id WHERE reminder_authority.appointment_id=a.id AND reminder_authority.company_id=a.company_id AND reminder_authority.recipient_id=t.user_id AND reminder_authority.source_hash=encode(sha256(convert_to(jsonb_build_object('record',to_jsonb(a)-ARRAY['version','updated_at'],'attendee',to_jsonb(t)-ARRAY['response','response_at'],'series',(SELECT to_jsonb(s)-'version' FROM calendar_series s WHERE s.appointment_id=a.id AND s.company_id=a.company_id),'exceptions',(SELECT jsonb_agg(to_jsonb(e)-'version' ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=a.id AND e.company_id=a.company_id))::text,'UTF8')),'hex') AND (receipt.result_json::jsonb->>'id'=a.id OR receipt.record_id=a.id OR a.id='calendar-'||receipt.command_id AND receipt.operation='calendar.appointment.reschedule') AND (receipt.result_json::jsonb->>'version')::bigint>=reminder_authority.source_version) AND EXISTS(WITH reminder_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM reminder_clock WHERE ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=a.company_id AND purchase.package_id='work' AND purchase.package_version=1 AND purchase.starts_at<=reminder_clock.now_ms AND purchase.state<>'inactive'))) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=a.company_id AND f.module_id='operations' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))) ORDER BY a.id,t.user_id LIMIT 200"#;

const LIST_PAGE_FRAGMENT_MARKER: &str = "__ERPX_LIST_PAGE_FRAGMENT__";
const LIST_PAGE_NO_CURSOR_ASC: &str = r#"WITH list AS (__ERPX_LIST_PAGE_FRAGMENT__) SELECT * FROM list  ORDER BY page_key ASC,id ASC LIMIT ?"#;
const LIST_PAGE_NO_CURSOR_DESC: &str = r#"WITH list AS (__ERPX_LIST_PAGE_FRAGMENT__) SELECT * FROM list  ORDER BY page_key DESC,id DESC LIMIT ?"#;
const LIST_PAGE_CURSOR_ASC: &str = r#"WITH list AS (__ERPX_LIST_PAGE_FRAGMENT__) SELECT * FROM list WHERE (page_key,id) > (?,?) ORDER BY page_key ASC,id ASC LIMIT ?"#;
const LIST_PAGE_CURSOR_DESC: &str = r#"WITH list AS (__ERPX_LIST_PAGE_FRAGMENT__) SELECT * FROM list WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?"#;

pub fn is_plan(kind: &str) -> bool {
    kind.starts_with("wp_rd_") || kind.starts_with("wp_lock_")
}

/// Arity fence for every plan kind. `None` means the kind is not a plan kind.
pub fn validate(kind: &str, value_count: usize) -> Option<bool> {
    let expected = match kind {
        WP_RD_WORK_CACHE_REVISIONS_FILTERED => {
            return Some((1..=32).contains(&value_count));
        }
        WP_RD_WORK_CACHE_REVISIONS => 0,
        WP_RD_WORK_CACHE_FENCE => 0,
        WP_RD_CALENDAR_ANNOUNCEMENT_AUTHORITY
        | WP_RD_CALENDAR_APPOINTMENT_AUTHORITY
        | WP_RD_CALENDAR_APPOINTMENT_EXISTS
        | WP_RD_CALENDAR_APPOINTMENT_VERSION
        | WP_RD_CALENDAR_ANNOUNCEMENT_VERSION
        | WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE
        | WP_RD_CALENDAR_APPOINTMENT_IMAGE
        | WP_RD_CALENDAR_ROLE_PUBLISH
        | WP_RD_CALENDAR_ROLE_MANAGE
        | WP_RD_CALENDAR_REMINDER_RECIPIENTS
        | WP_RD_COLLABORATION_CALENDAR_APPOINTMENT => 2,
        WP_RD_CALENDAR_INVITED_ATTENDEE
        | WP_RD_CALENDAR_REMINDER_CONFIGURATION
        | WP_RD_CALENDAR_REMINDER_RECIPIENT
        | WP_RD_CALENDAR_REMINDER_SOURCE
        | WP_RD_CALENDAR_OCCURRENCE_EXCEPTION
        | WP_RD_CALENDAR_ORGANIZER_PERSON
        | WP_RD_CALENDAR_REMINDER_CANDIDATES
        | WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED
        | WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD => 3,
        WP_RD_CALENDAR_COMMAND_RECEIPT => 5,
        WP_RD_COLLABORATION_CALENDAR_RECIPIENT | WP_RD_PAGE_LAYOUT => 6,
        WP_RD_PAGE_LAYOUT_RECEIPT | WP_LOCK_PAGE_LAYOUT => 1,
        WP_LOCK_CALENDAR_MANUAL_SOURCES | WP_LOCK_CALENDAR_SETTLEMENT_SOURCES => 0,
        WP_RD_LIST_PAGE_NO_CURSOR_ASC
        | WP_RD_LIST_PAGE_NO_CURSOR_DESC
        | WP_RD_LIST_PAGE_CURSOR_ASC
        | WP_RD_LIST_PAGE_CURSOR_DESC => {
            // Fragment travels as values[0]; binds follow it (see plan()).
            return Some((2..=64).contains(&value_count));
        }
        WP_RD_CALENDAR_ACTOR_SCOPE => 19,
        WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT => 25,
        WP_RD_CALENDAR_MANUAL_RELEASE => 1,
        _ => return None,
    };
    Some(value_count == expected)
}

pub fn plan(kind: &str, values: &[Value]) -> Option<Plan> {
    let sql = match kind {
        WP_RD_WORK_CACHE_REVISIONS => WORK_CACHE_REVISIONS,
        WP_RD_WORK_CACHE_FENCE => WORK_CACHE_FENCE,
        WP_RD_WORK_CACHE_REVISIONS_FILTERED => {
            if values.is_empty() {
                return None;
            }
            let placeholders = vec!["?"; values.len()].join(",");
            return Some(Plan {
                sql: format!(
                    "SELECT table_name,revision::text revision FROM work_cache_revisions WHERE table_name IN ({placeholders}) ORDER BY table_name"
                ),
                values: values.to_vec(),
            });
        }
        WP_RD_CALENDAR_ANNOUNCEMENT_AUTHORITY => CALENDAR_ANNOUNCEMENT_AUTHORITY,
        WP_RD_CALENDAR_APPOINTMENT_AUTHORITY => CALENDAR_APPOINTMENT_AUTHORITY,
        WP_RD_CALENDAR_APPOINTMENT_EXISTS => CALENDAR_APPOINTMENT_EXISTS,
        WP_RD_CALENDAR_APPOINTMENT_VERSION => CALENDAR_APPOINTMENT_VERSION,
        WP_RD_CALENDAR_ANNOUNCEMENT_VERSION => CALENDAR_ANNOUNCEMENT_VERSION,
        WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE => CALENDAR_ANNOUNCEMENT_IMAGE,
        WP_RD_CALENDAR_APPOINTMENT_IMAGE => CALENDAR_APPOINTMENT_IMAGE,
        WP_RD_CALENDAR_ROLE_PUBLISH => CALENDAR_ROLE_PUBLISH,
        WP_RD_CALENDAR_ROLE_MANAGE => CALENDAR_ROLE_MANAGE,
        WP_RD_CALENDAR_INVITED_ATTENDEE => CALENDAR_INVITED_ATTENDEE,
        WP_RD_CALENDAR_COMMAND_RECEIPT => CALENDAR_COMMAND_RECEIPT,
        WP_RD_CALENDAR_REMINDER_CONFIGURATION => CALENDAR_REMINDER_CONFIGURATION,
        WP_RD_CALENDAR_REMINDER_RECIPIENTS => CALENDAR_REMINDER_RECIPIENTS,
        WP_RD_CALENDAR_REMINDER_RECIPIENT => CALENDAR_REMINDER_RECIPIENT,
        WP_RD_CALENDAR_REMINDER_SOURCE => CALENDAR_REMINDER_SOURCE,
        WP_RD_CALENDAR_OCCURRENCE_EXCEPTION => CALENDAR_OCCURRENCE_EXCEPTION,
        WP_RD_CALENDAR_ORGANIZER_PERSON => CALENDAR_ORGANIZER_PERSON,
        WP_RD_COLLABORATION_CALENDAR_APPOINTMENT => COLLABORATION_CALENDAR_APPOINTMENT,
        WP_RD_COLLABORATION_CALENDAR_RECIPIENT => COLLABORATION_CALENDAR_RECIPIENT,
        WP_RD_PAGE_LAYOUT => PAGE_LAYOUT,
        WP_RD_PAGE_LAYOUT_RECEIPT => PAGE_LAYOUT_RECEIPT,
        WP_LOCK_CALENDAR_MANUAL_SOURCES => LOCK_CALENDAR_MANUAL_SOURCES,
        WP_LOCK_CALENDAR_SETTLEMENT_SOURCES => LOCK_CALENDAR_SETTLEMENT_SOURCES,
        WP_LOCK_PAGE_LAYOUT => LOCK_PAGE_LAYOUT,
        WP_RD_CALENDAR_ACTOR_SCOPE => WP_RD_CALENDAR_ACTOR_SCOPE_SQL,
        WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT => WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT_SQL,
        WP_RD_CALENDAR_MANUAL_RELEASE => WP_RD_CALENDAR_MANUAL_RELEASE_SQL,
        WP_RD_CALENDAR_REMINDER_CANDIDATES => CALENDAR_REMINDER_CANDIDATES,
        WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED => CALENDAR_REMINDER_CANDIDATES_ENFORCED,
        WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD => {
            CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD
        }
        WP_RD_LIST_PAGE_NO_CURSOR_ASC
        | WP_RD_LIST_PAGE_NO_CURSOR_DESC
        | WP_RD_LIST_PAGE_CURSOR_ASC
        | WP_RD_LIST_PAGE_CURSOR_DESC => {
            return assembled_list_page_plan(kind, values);
        }
        _ => return None,
    };
    Some(Plan {
        sql: sql.to_owned(),
        values: values.to_vec(),
    })
}

/// Scalar bound for a list-page inner fragment. Mirrored in the TS bridge and
/// list-page dispatch guard; larger fragments keep the retained TS fallback.
const LIST_PAGE_FRAGMENT_MAX_SCALARS: usize = 16_000;

/// Write-capable bare word tokens that must never appear in a list-page
/// fragment: a data-modifying CTE (`WITH x AS (DELETE ...)`) would
/// otherwise ride the fixed read template and execute a write on the
/// caller's read unit. `UPDATE` is excepted only in a locking clause
/// (`FOR [NO KEY|KEY] [SHARE] UPDATE`) — see
/// `valid_list_page_fragment_shape`. This shape guard is Rust-authoritative;
/// the TS bridge pre-check is a strict subset and `plan()` fails closed
/// for fragments only this guard rejects.
const WP_LIST_PAGE_WRITE_TOKENS: &[&str] = &[
    "INSERT", "DELETE", "MERGE", "CREATE", "DROP", "ALTER", "TRUNCATE", "COPY", "GRANT", "REVOKE",
    "CALL", "DO", "VACUUM", "REINDEX", "CLUSTER", "REFRESH", "LOCK",
];

/// Word tokens of a fragment outside single-quoted literals, double-quoted
/// identifiers and dollar-quoted strings, upper-cased. A word is
/// `[A-Za-z_][A-Za-z0-9_]*`, so `updated_at` is one token and never equals
/// `UPDATE`; doubled quotes are escapes inside quoted spans.
fn list_page_fragment_tokens(fragment: &str) -> Vec<String> {
    let bytes = fragment.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'\'' || byte == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == byte {
                    if bytes.get(i + 1) == Some(&byte) {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if byte == b'$' {
            // Dollar-quoted string: $tag$...$tag$ with tag following the
            // identifier rule (empty tag allowed). An unmatched opener
            // consumes the rest of the fragment.
            let mut j = i + 1;
            if bytes.get(j) == Some(&b'$') {
                j += 1;
                match find_bytes(bytes, b"$$", j) {
                    Some(end) => i = end + 2,
                    None => i = bytes.len(),
                }
                continue;
            }
            if bytes
                .get(j)
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            {
                j += 1;
                while bytes
                    .get(j)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'$') {
                    let tag = &bytes[i..=j];
                    match find_bytes(bytes, tag, j + 1) {
                        Some(end) => i = end + tag.len(),
                        None => i = bytes.len(),
                    }
                    continue;
                }
            }
            i += 1;
            continue;
        }
        if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(fragment[start..i].to_ascii_uppercase());
            continue;
        }
        i += 1;
    }
    tokens
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() || from > haystack.len() - needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&i| &haystack[i..i + needle.len()] == needle)
}

/// Query-shape guard for a list-page fragment: the first token must head a
/// query (`SELECT`, `WITH` or `VALUES`) and no bare write-capable token may
/// appear outside literals. `UPDATE` passes only directly after a locking
/// predecessor (`FOR`, `NO`, `KEY`, `SHARE`).
fn valid_list_page_fragment_shape(fragment: &str) -> bool {
    let tokens = list_page_fragment_tokens(fragment);
    match tokens.first().map(String::as_str) {
        Some("SELECT") | Some("WITH") | Some("VALUES") => {}
        _ => return false,
    }
    for (index, token) in tokens.iter().enumerate() {
        if token == "UPDATE" {
            let prev = if index == 0 {
                None
            } else {
                Some(tokens[index - 1].as_str())
            };
            if matches!(prev, Some("FOR" | "NO" | "KEY" | "SHARE")) {
                continue;
            }
            return false;
        }
        if WP_LIST_PAGE_WRITE_TOKENS.contains(&token.as_str()) {
            return false;
        }
    }
    true
}

fn list_page_template(kind: &str) -> Option<&'static str> {
    match kind {
        WP_RD_LIST_PAGE_NO_CURSOR_ASC => Some(LIST_PAGE_NO_CURSOR_ASC),
        WP_RD_LIST_PAGE_NO_CURSOR_DESC => Some(LIST_PAGE_NO_CURSOR_DESC),
        WP_RD_LIST_PAGE_CURSOR_ASC => Some(LIST_PAGE_CURSOR_ASC),
        WP_RD_LIST_PAGE_CURSOR_DESC => Some(LIST_PAGE_CURSOR_DESC),
        _ => None,
    }
}

/// Plan one list-page read. `values[0]` carries the validated inner fragment
/// (server-composed caller SQL, never wire-client text); the remaining values
/// are the binds in the original caller order (inner binds, cursor binds,
/// then the limit). The cheap guards mirror the TS bridge pre-check
/// (non-empty, bounded, no `;`, `--` or `/*`, no marker text); the
/// query-shape guard is Rust-authoritative (see
/// `valid_list_page_fragment_shape`). A template with exactly one marker
/// and bind count == fragment `?` count + template binds is also required.
fn assembled_list_page_plan(kind: &str, values: &[Value]) -> Option<Plan> {
    let fragment = values.first()?.as_str()?;
    if fragment.trim().is_empty()
        || fragment.chars().count() > LIST_PAGE_FRAGMENT_MAX_SCALARS
        || fragment.contains(';')
        || fragment.contains("--")
        || fragment.contains("/*")
        || fragment.contains(LIST_PAGE_FRAGMENT_MARKER)
        || !valid_list_page_fragment_shape(fragment)
    {
        return None;
    }
    let template = list_page_template(kind)?;
    if template.matches(LIST_PAGE_FRAGMENT_MARKER).count() != 1 {
        return None;
    }
    let binds = &values[1..];
    if binds.len() != fragment.matches('?').count() + template.matches('?').count() {
        return None;
    }
    Some(Plan {
        sql: template.replacen(LIST_PAGE_FRAGMENT_MARKER, fragment, 1),
        values: binds.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_plan_kind_is_arity_fenced() {
        assert_eq!(validate(WP_RD_WORK_CACHE_REVISIONS, 0), Some(true));
        assert_eq!(validate(WP_RD_WORK_CACHE_FENCE, 0), Some(true));
        assert_eq!(validate(WP_RD_WORK_CACHE_FENCE, 1), Some(false));
        assert_eq!(validate(WP_RD_WORK_CACHE_REVISIONS, 1), Some(false));
        assert_eq!(validate(WP_RD_WORK_CACHE_REVISIONS_FILTERED, 2), Some(true));
        assert_eq!(
            validate(WP_RD_WORK_CACHE_REVISIONS_FILTERED, 0),
            Some(false)
        );
        assert_eq!(validate(WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE, 2), Some(true));
        assert_eq!(validate(WP_RD_CALENDAR_ORGANIZER_PERSON, 3), Some(true));
        assert_eq!(validate(WP_RD_CALENDAR_REMINDER_SOURCE, 3), Some(true));
        assert_eq!(validate(WP_RD_CALENDAR_OCCURRENCE_EXCEPTION, 3), Some(true));
        assert_eq!(validate(WP_RD_PAGE_LAYOUT, 6), Some(true));
        assert_eq!(validate(WP_LOCK_PAGE_LAYOUT, 1), Some(true));
        assert_eq!(validate(WP_RD_CALENDAR_ACTOR_SCOPE, 19), Some(true));
        assert_eq!(validate(WP_RD_CALENDAR_ACTOR_SCOPE, 18), Some(false));
        assert_eq!(validate(WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT, 25), Some(true));
        assert_eq!(
            validate(WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT, 24),
            Some(false)
        );
        assert_eq!(validate(WP_RD_CALENDAR_MANUAL_RELEASE, 1), Some(true));
        assert_eq!(validate(WP_RD_CALENDAR_MANUAL_RELEASE, 0), Some(false));
        assert_eq!(validate("wp_cal_appointment_upsert", 21), None);
    }

    #[test]
    fn plans_keep_the_fixed_sql_and_binds() {
        let read = plan(
            WP_RD_CALENDAR_INVITED_ATTENDEE,
            &[json!("a"), json!("c"), json!("u")],
        )
        .expect("plan");
        assert!(read.sql.contains("FROM calendar_attendees"));
        assert_eq!(read.values, vec![json!("a"), json!("c"), json!("u")]);
        let source = plan(
            WP_RD_CALENDAR_REMINDER_SOURCE,
            &[json!("a"), json!("c"), json!("u")],
        )
        .expect("source");
        assert!(source.sql.contains("t.reminder_minutes,t.response"));
        let fence = plan(WP_RD_WORK_CACHE_FENCE, &[]).expect("fence");
        assert!(fence.sql.contains("work_cache_tracks(t.tablename)"));
        assert!(
            fence
                .sql
                .contains("FROM staff_task_delegations WHERE status='active'")
        );
        assert!(fence.values.is_empty());
        let lock = plan(WP_LOCK_CALENDAR_MANUAL_SOURCES, &[]).expect("lock");
        assert!(lock.sql.starts_with("LOCK TABLE calendar_appointments"));
        assert!(lock.values.is_empty());
    }

    #[test]
    fn reminder_candidate_plans_keep_fixed_sql_and_binds() {
        for (kind, len) in [
            (WP_RD_CALENDAR_REMINDER_CANDIDATES, 590),
            (WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED, 2222),
            (WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD, 2497),
        ] {
            assert_eq!(validate(kind, 3), Some(true));
            assert_eq!(validate(kind, 2), Some(false));
            let planned =
                plan(kind, &[json!(111), json!(222), json!("appt1:user1")]).expect("plan");
            assert_eq!(planned.sql.len(), len);
            assert_eq!(planned.sql.matches('?').count(), 3);
            assert_eq!(
                planned.values,
                vec![json!(111), json!(222), json!("appt1:user1")]
            );
            assert!(planned.sql.contains("ORDER BY a.id,t.user_id LIMIT 200"));
        }
        let open = plan(
            WP_RD_CALENDAR_REMINDER_CANDIDATES,
            &[json!(1), json!(2), json!("x")],
        )
        .expect("open");
        assert!(open.sql.contains("AND TRUE ORDER BY"));
        let enforced = plan(
            WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED,
            &[json!(1), json!(2), json!("x")],
        )
        .expect("enforced");
        assert!(
            enforced
                .sql
                .contains("calendar_reminder_execution_authorizations reminder_authority")
        );
        assert!(enforced.sql.contains("AND TRUE ORDER BY") == false);
        let prod = plan(
            WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD,
            &[json!(1), json!(2), json!("x")],
        )
        .expect("prod");
        assert!(prod.sql.contains("f.module_id='operations'"));
    }

    #[test]
    fn list_page_fragment_plans_assemble_byte_identical_sql() {
        let inner = "SELECT lpad(n::text,4,'0') AS id, (n/3)::text AS page_key FROM generate_series(1,95) n";
        let cases: [(&str, usize, usize, &[Value]); 4] = [
            (
                WP_RD_LIST_PAGE_NO_CURSOR_ASC,
                99,
                1,
                &[json!(inner), json!(31)],
            ),
            (
                WP_RD_LIST_PAGE_NO_CURSOR_DESC,
                101,
                1,
                &[json!(inner), json!(31)],
            ),
            (
                WP_RD_LIST_PAGE_CURSOR_ASC,
                126,
                3,
                &[json!(inner), json!("2026-01-01"), json!("row1"), json!(31)],
            ),
            (
                WP_RD_LIST_PAGE_CURSOR_DESC,
                128,
                3,
                &[json!(inner), json!("2026-01-01"), json!("row1"), json!(31)],
            ),
        ];
        for (kind, template_len, template_qs, values) in cases {
            assert_eq!(validate(kind, values.len()), Some(true));
            let planned = plan(kind, values).expect("list-page plan");
            let template = list_page_template(kind).expect("template");
            assert_eq!(template.len(), template_len);
            assert_eq!(template.matches('?').count(), template_qs);
            assert_eq!(template.matches(LIST_PAGE_FRAGMENT_MARKER).count(), 1);
            assert_eq!(
                planned.sql,
                template.replacen(LIST_PAGE_FRAGMENT_MARKER, inner, 1)
            );
            assert_eq!(planned.values, values[1..].to_vec());
            assert_eq!(planned.sql.matches('?').count(), planned.values.len());
        }
        let asc = plan(
            WP_RD_LIST_PAGE_CURSOR_ASC,
            &[json!(inner), json!("k"), json!("i"), json!(31)],
        )
        .expect("asc");
        assert!(asc.sql.starts_with(&format!(
            "WITH list AS ({inner}) SELECT * FROM list WHERE (page_key,id) > (?,?)"
        )));
        let no_cursor =
            plan(WP_RD_LIST_PAGE_NO_CURSOR_ASC, &[json!(inner), json!(31)]).expect("no cursor");
        assert!(
            no_cursor
                .sql
                .contains("FROM list  ORDER BY page_key ASC,id ASC LIMIT ?")
        );
    }

    #[test]
    fn list_page_fragment_guards_reject_unsafe_fragments_and_binds() {
        let kind = WP_RD_LIST_PAGE_CURSOR_ASC;
        for fragment in [
            "",
            "   ",
            "SELECT 1; SELECT 2",
            "SELECT 1 -- trailing",
            "SELECT /*x*/ 1",
            "SELECT '__ERPX_LIST_PAGE_FRAGMENT__'",
        ] {
            assert!(
                plan(kind, &[json!(fragment), json!("k"), json!("i"), json!(31)]).is_none(),
                "{fragment:?}"
            );
        }
        // bind mismatch: fragment has one ?, only limit bind supplied after it
        assert!(
            plan(
                kind,
                &[
                    json!("SELECT id,page_key FROM t WHERE company_id=?"),
                    json!(31)
                ]
            )
            .is_none()
        );
        // query-shape guard: statement heads and data-modifying CTE bodies
        // never splice into the fixed read template.
        for fragment in [
            "INSERT INTO t VALUES(1)",
            "DELETE FROM t WHERE id=?",
            "DROP TABLE t",
            "TABLE t",
            "WITH x AS (DELETE FROM t RETURNING id,page_key) SELECT * FROM x",
            "WITH x AS (UPDATE t SET a=1 RETURNING id,page_key) SELECT * FROM x",
            "WITH x AS (INSERT INTO t VALUES(1) RETURNING id,page_key) SELECT * FROM x",
            "SELECT id,page_key FROM t WHERE x=(DELETE FROM u RETURNING id)",
        ] {
            let binds = fragment.matches('?').count();
            let mut values = vec![json!(fragment)];
            for _ in 0..binds {
                values.push(json!("b"));
            }
            values.push(json!("k"));
            values.push(json!("i"));
            values.push(json!(31));
            assert!(plan(kind, &values).is_none(), "{fragment:?}");
        }
        // literals, quoted identifiers and dollar-quoted strings are not
        // tokens; locking-clause UPDATE is not a write head.
        for fragment in [
            "SELECT id,page_key FROM t WHERE status='delete-me'",
            "SELECT updated_at AS page_key,id FROM t WHERE \"copy\" IS NULL",
            "SELECT id,page_key FROM t WHERE x=$tag$drop table t$tag$",
            "SELECT id,page_key FROM t FOR UPDATE",
            "SELECT id,page_key FROM t FOR NO KEY UPDATE",
        ] {
            assert!(valid_list_page_fragment_shape(fragment), "{fragment:?}");
        }
        // non-string fragment carrier
        assert!(plan(kind, &[json!(7), json!(31)]).is_none());
        // oversize fragment
        let big = "x".repeat(LIST_PAGE_FRAGMENT_MAX_SCALARS + 1);
        assert!(plan(WP_RD_LIST_PAGE_NO_CURSOR_ASC, &[json!(big), json!(31)]).is_none());
        let prefix = "SELECT '";
        let suffix = "' AS page_key,id FROM t";
        let pad = LIST_PAGE_FRAGMENT_MAX_SCALARS - prefix.chars().count() - suffix.chars().count();
        let at_limit = format!("{prefix}{}{suffix}", "é".repeat(pad));
        assert_eq!(at_limit.chars().count(), LIST_PAGE_FRAGMENT_MAX_SCALARS);
        assert!(at_limit.len() > LIST_PAGE_FRAGMENT_MAX_SCALARS);
        assert!(
            plan(
                WP_RD_LIST_PAGE_NO_CURSOR_ASC,
                &[json!(at_limit), json!(31)]
            )
            .is_some()
        );
        let over_limit = format!("{prefix}{}{suffix}", "😀".repeat(pad + 1));
        assert!(over_limit.len() > LIST_PAGE_FRAGMENT_MAX_SCALARS);
        assert!(
            plan(
                WP_RD_LIST_PAGE_NO_CURSOR_ASC,
                &[json!(over_limit), json!(31)]
            )
            .is_none()
        );
        assert_eq!(validate(kind, 1), Some(false));
        assert_eq!(validate(kind, 65), Some(false));
        assert_eq!(validate(kind, 4), Some(true));
    }
}
