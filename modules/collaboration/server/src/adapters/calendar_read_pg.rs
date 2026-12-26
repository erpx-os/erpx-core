//! PostgreSQL executor for the allow-listed `wp_cal_read_*` calendar kinds.
//!
//! The SQL literals, kind names, arities and row shapes are byte-identical to
//! the Work Projection owner port in
//! `modules/work-projection/server/src/adapters/calendar_read.rs`: this crate
//! adds no SQL shape of its own in kinds 01-69, it only re-executes the
//! same facts on the Holding connection the calendar backend opens. The
//! kinds cover appointment / announcement detail, attendee/participant
//! rows, occurrence exceptions and responses, reminder authority, interval
//! bounds and calendar history. Kinds 70-140 (OC167/OC222) copy the owner
//! layer/access/availability SELECT sets byte-identically (only `?`→`$n`
//! renumbering), hash-pinned per literal in the tests below, so the
//! backend can serve the 17 layer lists through this one executor.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe, Column, Database, PgConnection, Row, TypeInfo, postgres::PgRow, query::Query,
};

/// One allow-listed kind per clock/command read fact (F1-F6).
pub const READ_01: &str = "wp_cal_read_01"; // local interval time (F1)
pub const READ_03: &str = "wp_cal_read_03"; // series (F2)
pub const READ_04: &str = "wp_cal_read_04"; // attendee users (F3)
pub const READ_12: &str = "wp_cal_read_12"; // appointment (F4)
pub const READ_13: &str = "wp_cal_read_13"; // participants (F6)
pub const READ_23: &str = "wp_cal_read_23"; // announcement (F5)
pub const READ_26: &str = "wp_cal_read_26"; // appointment (F4)
pub const READ_30: &str = "wp_cal_read_30"; // attendee state (F3)
pub const READ_37: &str = "wp_cal_read_37"; // appointment (F4)
pub const READ_38: &str = "wp_cal_read_38"; // attendance (F3)
pub const READ_42: &str = "wp_cal_read_42"; // organizer (F3)
pub const READ_53: &str = "wp_cal_read_53"; // announcement (F5)

// Occurrence exception/response read tail (calendar-appointments-facts.ts
// read4/read5 and calendar-availability-facts.ts readOccurrence* helpers).
pub const READ_60: &str = "wp_cal_read_60"; // occurrence exception by key
pub const READ_61: &str = "wp_cal_read_61"; // occurrence response by key/user
pub const READ_62: &str = "wp_cal_read_62"; // moved occurrences
pub const READ_63: &str = "wp_cal_read_63"; // exceptions by appointment list
pub const READ_64: &str = "wp_cal_read_64"; // responses by appointment list

// Reminder authority read tail (calendar/reminder-authority.ts,
// calendar/reminder-purchases.ts and calendar-reminders-facts.ts).
pub const READ_65: &str = "wp_cal_read_65"; // appointment version
pub const READ_66: &str = "wp_cal_read_66"; // reminder configuration image
pub const READ_67: &str = "wp_cal_read_67"; // latest execution authorization

// Work index read tail (calendar-index-facts.ts read2/read5).
pub const READ_68: &str = "wp_cal_read_68"; // interval from_ms/to_ms bounds
pub const READ_69: &str = "wp_cal_read_69"; // authorized calendar history
// Layer-list kinds 70-140 (OC167 allocation; SQL copied from owner consts).
pub const READ_70: &str = "wp_cal_read_70"; // OC167 layer kind 70
pub const READ_71: &str = "wp_cal_read_71"; // OC167 layer kind 71
pub const READ_72: &str = "wp_cal_read_72"; // OC167 layer kind 72
pub const READ_73: &str = "wp_cal_read_73"; // OC167 layer kind 73
pub const READ_74: &str = "wp_cal_read_74"; // OC167 layer kind 74
pub const READ_75: &str = "wp_cal_read_75"; // OC167 layer kind 75
pub const READ_76: &str = "wp_cal_read_76"; // OC167 layer kind 76
pub const READ_77: &str = "wp_cal_read_77"; // OC167 layer kind 77
pub const READ_78: &str = "wp_cal_read_78"; // OC167 layer kind 78
pub const READ_79: &str = "wp_cal_read_79"; // OC167 layer kind 79
pub const READ_80: &str = "wp_cal_read_80"; // OC167 layer kind 80
pub const READ_81: &str = "wp_cal_read_81"; // OC167 layer kind 81
pub const READ_82: &str = "wp_cal_read_82"; // OC167 layer kind 82
pub const READ_83: &str = "wp_cal_read_83"; // OC167 layer kind 83
pub const READ_84: &str = "wp_cal_read_84"; // OC167 layer kind 84
pub const READ_85: &str = "wp_cal_read_85"; // OC167 layer kind 85
pub const READ_86: &str = "wp_cal_read_86"; // OC167 layer kind 86
pub const READ_87: &str = "wp_cal_read_87"; // OC167 layer kind 87
pub const READ_88: &str = "wp_cal_read_88"; // OC167 layer kind 88
pub const READ_89: &str = "wp_cal_read_89"; // OC167 layer kind 89
pub const READ_90: &str = "wp_cal_read_90"; // OC167 layer kind 90
pub const READ_91: &str = "wp_cal_read_91"; // OC167 layer kind 91
pub const READ_92: &str = "wp_cal_read_92"; // OC167 layer kind 92
pub const READ_93: &str = "wp_cal_read_93"; // OC167 layer kind 93
pub const READ_94: &str = "wp_cal_read_94"; // OC167 layer kind 94
pub const READ_95: &str = "wp_cal_read_95"; // OC167 layer kind 95
pub const READ_96: &str = "wp_cal_read_96"; // OC167 layer kind 96
pub const READ_97: &str = "wp_cal_read_97"; // OC167 layer kind 97
pub const READ_98: &str = "wp_cal_read_98"; // OC167 layer kind 98
pub const READ_99: &str = "wp_cal_read_99"; // OC167 layer kind 99
pub const READ_100: &str = "wp_cal_read_100"; // OC167 layer kind 100
pub const READ_101: &str = "wp_cal_read_101"; // OC167 layer kind 101
pub const READ_102: &str = "wp_cal_read_102"; // OC167 layer kind 102
pub const READ_103: &str = "wp_cal_read_103"; // OC167 layer kind 103
pub const READ_104: &str = "wp_cal_read_104"; // OC167 layer kind 104
pub const READ_105: &str = "wp_cal_read_105"; // OC167 layer kind 105
pub const READ_106: &str = "wp_cal_read_106"; // OC167 layer kind 106
pub const READ_107: &str = "wp_cal_read_107"; // OC167 layer kind 107
pub const READ_108: &str = "wp_cal_read_108"; // OC167 layer kind 108
pub const READ_109: &str = "wp_cal_read_109"; // OC167 layer kind 109
pub const READ_110: &str = "wp_cal_read_110"; // OC167 layer kind 110
pub const READ_111: &str = "wp_cal_read_111"; // OC167 layer kind 111
pub const READ_112: &str = "wp_cal_read_112"; // OC167 layer kind 112
pub const READ_113: &str = "wp_cal_read_113"; // OC167 layer kind 113
pub const READ_114: &str = "wp_cal_read_114"; // OC167 layer kind 114
pub const READ_115: &str = "wp_cal_read_115"; // OC167 layer kind 115
pub const READ_116: &str = "wp_cal_read_116"; // OC167 layer kind 116
pub const READ_117: &str = "wp_cal_read_117"; // OC167 layer kind 117
pub const READ_118: &str = "wp_cal_read_118"; // OC167 layer kind 118
pub const READ_119: &str = "wp_cal_read_119"; // OC167 layer kind 119
pub const READ_120: &str = "wp_cal_read_120"; // OC167 layer kind 120
pub const READ_121: &str = "wp_cal_read_121"; // OC167 layer kind 121
pub const READ_122: &str = "wp_cal_read_122"; // OC167 layer kind 122
pub const READ_123: &str = "wp_cal_read_123"; // OC167 layer kind 123
pub const READ_124: &str = "wp_cal_read_124"; // OC167 layer kind 124
pub const READ_125: &str = "wp_cal_read_125"; // OC167 layer kind 125
pub const READ_126: &str = "wp_cal_read_126"; // OC167 layer kind 126
pub const READ_127: &str = "wp_cal_read_127"; // OC167 layer kind 127
pub const READ_128: &str = "wp_cal_read_128"; // OC167 layer kind 128
pub const READ_129: &str = "wp_cal_read_129"; // OC167 layer kind 129
pub const READ_130: &str = "wp_cal_read_130"; // OC167 layer kind 130
pub const READ_131: &str = "wp_cal_read_131"; // OC167 layer kind 131
pub const READ_132: &str = "wp_cal_read_132"; // OC167 layer kind 132
pub const READ_133: &str = "wp_cal_read_133"; // OC167 layer kind 133
pub const READ_134: &str = "wp_cal_read_134"; // OC167 layer kind 134
pub const READ_135: &str = "wp_cal_read_135"; // OC167 layer kind 135
pub const READ_136: &str = "wp_cal_read_136"; // OC167 layer kind 136
pub const READ_137: &str = "wp_cal_read_137"; // OC167 layer kind 137
pub const READ_138: &str = "wp_cal_read_138"; // OC167 layer kind 138
pub const READ_139: &str = "wp_cal_read_139"; // OC167 layer kind 139
pub const READ_140: &str = "wp_cal_read_140"; // OC167 layer kind 140

const ALL: &[&str] = &[
    READ_01, READ_03, READ_04, READ_12, READ_13, READ_23, READ_26, READ_30, READ_37, READ_38,
    READ_42, READ_53, READ_60, READ_61, READ_62, READ_63, READ_64, READ_65, READ_66, READ_67,
    READ_68, READ_69, READ_70, READ_71, READ_72, READ_73, READ_74, READ_75, READ_76, READ_77,
    READ_78, READ_79, READ_80, READ_81, READ_82, READ_83, READ_84, READ_85, READ_86, READ_87,
    READ_88, READ_89, READ_90, READ_91, READ_92, READ_93, READ_94, READ_95, READ_96, READ_97,
    READ_98, READ_99, READ_100, READ_101, READ_102, READ_103, READ_104, READ_105, READ_106,
    READ_107, READ_108, READ_109, READ_110, READ_111, READ_112, READ_113, READ_114, READ_115,
    READ_116, READ_117, READ_118, READ_119, READ_120, READ_121, READ_122, READ_123, READ_124,
    READ_125, READ_126, READ_127, READ_128, READ_129, READ_130, READ_131, READ_132, READ_133,
    READ_134, READ_135, READ_136, READ_137, READ_138, READ_139, READ_140,
];

const TIME_SQL: &str = "SELECT (extract(epoch FROM ($1::timestamp AT TIME ZONE $2::text))*1000)::bigint starts_at,(extract(epoch FROM ($3::timestamp AT TIME ZONE $4::text))*1000)::bigint ends_at,to_char(($5::timestamp AT TIME ZONE $6::text) AT TIME ZONE $7::text,'YYYY-MM-DD\"T\"HH24:MI') start_local,to_char(($8::timestamp AT TIME ZONE $9::text) AT TIME ZONE $10::text,'YYYY-MM-DD\"T\"HH24:MI') end_local";
const SERIES_SQL: &str = "SELECT frequency,interval_count,weekdays,end_kind,occurrence_count,until_date FROM calendar_series WHERE appointment_id=$1";
const ATTENDEE_USERS_SQL: &str =
    "SELECT user_id FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2";
const APPOINTMENT_SQL: &str = "SELECT * FROM calendar_appointments WHERE id=$1 AND company_id=$2";
const PARTICIPANTS_SQL: &str = "SELECT person_id FROM calendar_appointment_participants WHERE appointment_id=$1 AND company_id=$2";
const ANNOUNCEMENT_SQL: &str = "SELECT * FROM calendar_announcements WHERE id=$1 AND company_id=$2";
const ATTENDEE_STATE_SQL: &str = "SELECT user_id,response,reminder_minutes,response_at FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2";
const ATTENDANCE_SQL: &str = "SELECT attendance FROM calendar_attendees WHERE company_id=$1 AND appointment_id=$2 AND user_id=$3";
const ORGANIZER_SQL: &str = "SELECT user_id FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2 AND attendance='organizer'";

// Verbatim PostgreSQL authority of the retained TypeScript facts. `$n` is the
// only translation from their `?` placeholders; predicates and projections are
// unchanged so a row-for-row parity oracle stays executable.
const OCCURRENCE_EXCEPTION_SQL: &str = "SELECT start_local,end_local,cancelled FROM calendar_occurrence_exceptions WHERE appointment_id=$1 AND company_id=$2 AND occurrence_key=$3";
const OCCURRENCE_RESPONSE_SQL: &str = "SELECT response FROM calendar_occurrence_responses WHERE appointment_id=$1 AND company_id=$2 AND occurrence_key=$3 AND user_id=$4";
const MOVED_OCCURRENCES_SQL: &str = "SELECT occurrence_key,start_local,end_local FROM calendar_occurrence_exceptions WHERE appointment_id=$1 AND company_id=$2 AND cancelled=false AND start_local IS NOT NULL AND end_local IS NOT NULL";
const OCCURRENCE_EXCEPTIONS_SQL: &str = "SELECT * FROM calendar_occurrence_exceptions WHERE company_id=$1 AND appointment_id IN (SELECT jsonb_array_elements_text($2::jsonb))";
const OCCURRENCE_RESPONSES_SQL: &str = "SELECT appointment_id,occurrence_key,user_id,response FROM calendar_occurrence_responses WHERE company_id=$1 AND appointment_id IN (SELECT jsonb_array_elements_text($2::jsonb))";
const APPOINTMENT_VERSION_SQL: &str =
    "SELECT version FROM calendar_appointments WHERE id=$1 AND company_id=$2";
const REMINDER_CONFIGURATION_SQL: &str = "SELECT jsonb_build_object('record',to_jsonb(a)-ARRAY['version','updated_at'],'attendee',to_jsonb(t)-ARRAY['response','response_at'],'series',(SELECT to_jsonb(s)-'version' FROM calendar_series s WHERE s.appointment_id=a.id AND s.company_id=a.company_id),'exceptions',(SELECT jsonb_agg(to_jsonb(e)-'version' ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=a.id AND e.company_id=a.company_id))::text image FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND t.user_id=$3";
const REMINDER_AUTHORIZATION_SQL: &str = "SELECT * FROM calendar_reminder_execution_authorizations WHERE appointment_id=$1 AND company_id=$2 AND recipient_id=$3 ORDER BY source_version DESC,created_at DESC,command_id DESC LIMIT 1";
/// Byte-identical to the retired `calendar-index-facts.ts` read2 literal; `$n`
/// is the only translation from its `?` placeholders.
pub const INTERVAL_BOUNDS_SQL: &str = "SELECT (extract(epoch FROM ($1::timestamp AT TIME ZONE $2))*1000)::bigint from_ms,(extract(epoch FROM ($3::timestamp AT TIME ZONE $4))*1000)::bigint to_ms";
/// Byte-identical to the retired `calendar-index-facts.ts` read5 literal after
/// inlining its two fixed TS fragments (`inList(record_id)` and the r45 people
/// projection). `$n` is the only translation from its `?` placeholders.
pub const CALENDAR_HISTORY_SQL: &str = "SELECT h.record_id,h.action,coalesce(p.legal_name,'Authorized colleague') actor,h.created_at at FROM (SELECT *,row_number() OVER(PARTITION BY record_id ORDER BY created_at DESC,id DESC) ordinal FROM calendar_history WHERE company_id=$1 AND record_id IN (SELECT jsonb_array_elements_text($2::jsonb))) h LEFT JOIN (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) p ON p.user_id=h.actor_id AND p.company_id=h.company_id AND p.merged_into_id IS NULL WHERE ordinal<=20 ORDER BY h.created_at DESC";

// Owner layer SELECT sets, byte-identical after ?->$n renumbering (OC222).
const STAFF_PERSON_SQL: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)"#;
const PERSON_SCOPE_SQL: &str = r#"SELECT 1 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.id=$1 AND p.company_id=$2 AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text($3::jsonb)) LIMIT 1"#;
const ABSENCE_WITNESS_SQL: &str = r#"SELECT 1 FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id AND e.company_id=l.company_id WHERE l.company_id=$1 AND l.state='approved' AND coalesce(l.person_id,e.person_id) IN (SELECT jsonb_array_elements_text($2::jsonb)) AND EXISTS(SELECT 1 FROM (
 SELECT s.leave_date::date absence_date FROM leave_day_segments s WHERE s.request_id=l.id AND s.company_id=l.company_id
 UNION ALL SELECT generate_series(l.start_date::date,coalesce(l.end_date::date,l.start_date::date+l.days::int-1),interval '1 day')::date WHERE NOT EXISTS(SELECT 1 FROM leave_day_segments s WHERE s.request_id=l.id)
 ) absence WHERE absence_date<=(to_timestamp(($3::bigint-1)/1000.0) AT TIME ZONE $4)::date AND absence_date>=(to_timestamp($5::bigint/1000.0) AT TIME ZONE $6)::date) LIMIT 1"#;
const LEGACY_HISTORY_SQL: &str = r#"SELECT record_id,action,actor,at FROM (SELECT e.record_id,e.action,coalesce(p.legal_name,'Authorized colleague') actor,e.created_at at,row_number() OVER(PARTITION BY e.record_id ORDER BY e.created_at DESC,e.id DESC) ordinal FROM audit_events e JOIN command_receipts r ON r.command_id=e.command_id LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=e.actor_id AND p.company_id=$1 AND p.merged_into_id IS NULL WHERE r.authority_json::jsonb->>'companyId'=$2 AND e.record_id IN (SELECT jsonb_array_elements_text($3::jsonb))) h WHERE ordinal<=20 ORDER BY at DESC"#;
const CALENDAR_PEOPLE_SQL: &str = r#"SELECT * FROM (SELECT DISTINCT ON(p.id) p.id,p.legal_name name,p.user_id "userId",e.department_id "departmentId",e.branch_id "branchId",e.manager_person_id "managerId",e.status
  FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id
  WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text($2::jsonb))
  AND (($3 AND (e.status!='ended' OR EXISTS(SELECT 1 FROM people_lifecycle_cases lc WHERE lc.engagement_id=e.id AND lc.company_id=e.company_id))) OR (e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) AND ($4='' OR p.legal_name ILIKE '%'||$5||'%')
  ORDER BY p.id,CASE WHEN e.status='active' THEN 0 ELSE 1 END,e.start_date DESC,e.id) x ORDER BY name,id LIMIT $6 OFFSET $7"#;
const SUPPORT_TICKETS_SQL: &str = r#"SELECT t.id,t.title,t.source_record_json,t.target_date due_date,CASE WHEN t.sla_clock_json->>'state'='running' THEN (t.sla_clock_json->>'dueAt')::bigint ELSE NULL END sla_due_at,t.status,t.version,t.branch_id,t.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=t.company_id AND user_id=t.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM (SELECT s.*,CASE WHEN s.sla_clock_json->>'state'='running' THEN to_char(to_timestamp((s.sla_clock_json->>'dueAt')::bigint/1000.0) AT TIME ZONE $1,'YYYY-MM-DD') ELSE s.due_date END target_date FROM support_tickets s) t WHERE t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$4) AND ($5::text IS NULL OR t.department_id=$6) AND coalesce(t.department_id,t.branch_id,t.company_id) IN (SELECT jsonb_array_elements_text($7::jsonb)) AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) g WHERE g.id=$8 AND g.user_id=$9 AND g.role=$10 AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id) AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND t.status NOT IN ('closed','cancelled') AND t.target_date>=$11 AND t.target_date<$12 AND ($13='team' OR t.owner_id=$14 OR t.created_by=$15) AND ($16::text IS NULL OR t.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$17 AND company_id=t.company_id)) AND ($18='' OR t.title ILIKE '%'||$19||'%') ORDER BY t.target_date,t.id LIMIT $20"#;
const SUPPORT_INCIDENTS_SQL: &str = r#"SELECT t.id,t.title,t.due_date,t.status,t.version,t.branch_id,t.department_id FROM support_incidents t WHERE t.company_id=$1 AND ($2::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$5) AND coalesce(t.department_id,t.branch_id,t.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) g WHERE g.id=$7 AND g.user_id=$8 AND g.role=$9 AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)) AND t.status NOT IN ('closed','cancelled') AND t.due_date>=$10 AND t.due_date<$11 AND ($12='team' OR t.owner_id=$13 OR t.created_by=$14) AND ($15::text IS NULL OR t.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$16 AND company_id=t.company_id)) AND ($17='' OR t.title ILIKE '%'||$18||'%') ORDER BY t.due_date,t.id LIMIT $19"#;
const CRM_LEADS_SQL: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=$7 AND COALESCE(v.close_date,l.due_date)<$8 AND ($9='team' OR l.owner_id=$10 OR l.created_by=$11) AND ($12::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=l.company_id)) AND ($14='' OR l.title ILIKE '%'||$15||'%') AND TRUE ORDER BY due_date,l.id LIMIT $16"#;
const CRM_LEADS_SCOPED_SQL: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=$7 AND COALESCE(v.close_date,l.due_date)<$8 AND ($9='team' OR l.owner_id=$10 OR l.created_by=$11) AND ($12::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=l.company_id)) AND ($14='' OR l.title ILIKE '%'||$15||'%') AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id
 JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote'
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id
 LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$16 AND g.user_id=$17 AND g.role=$18 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) ORDER BY due_date,l.id LIMIT $19"#;
const CRM_LEADS_DENIED_SQL: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=$7 AND COALESCE(v.close_date,l.due_date)<$8 AND ($9='team' OR l.owner_id=$10 OR l.created_by=$11) AND ($12::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=l.company_id)) AND ($14='' OR l.title ILIKE '%'||$15||'%') AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id
 JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote'
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id
 LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$16 AND g.user_id=$17 AND g.role=$18 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) ORDER BY due_date,l.id LIMIT $19"#;
const FOLLOWUPS_TRUE_SQL: &str = r#"SELECT c.*,o.branch_id,o.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM customer_followups c JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE c.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND c.status='open' AND c.due_date>=$7 AND c.due_date<$8 AND ($9='team' OR c.owner_id=$10 OR c.created_by=$11) AND ($12::text IS NULL OR c.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=c.company_id)) AND ($14='' OR c.next_action ILIKE '%'||$15||'%') AND TRUE ORDER BY c.due_date,c.id LIMIT $16"#;
const FOLLOWUPS_PURCHASE_READ_SQL: &str = r#"SELECT c.*,o.branch_id,o.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM customer_followups c JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE c.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND c.status='open' AND c.due_date>=$7 AND c.due_date<$8 AND ($9='team' OR c.owner_id=$10 OR c.created_by=$11) AND ($12::text IS NULL OR c.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=c.company_id)) AND ($14='' OR c.next_action ILIKE '%'||$15||'%') AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND ($16::text IS NULL OR followup_native.branch_id=$17) AND ($18::text IS NULL OR followup_native.department_id=$19) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$20 AND g.user_id=$21 AND g.role=$22 AND g.company_id=followup_native.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) ORDER BY c.due_date,c.id LIMIT $23"#;
const FOLLOWUPS_PURCHASE_DENY_SQL: &str = r#"SELECT c.*,o.branch_id,o.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM customer_followups c JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE c.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND c.status='open' AND c.due_date>=$7 AND c.due_date<$8 AND ($9='team' OR c.owner_id=$10 OR c.created_by=$11) AND ($12::text IS NULL OR c.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=c.company_id)) AND ($14='' OR c.next_action ILIKE '%'||$15||'%') AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND ($16::text IS NULL OR followup_native.branch_id=$17) AND ($18::text IS NULL OR followup_native.department_id=$19) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$20 AND g.user_id=$21 AND g.role=$22 AND g.company_id=followup_native.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) ORDER BY c.due_date,c.id LIMIT $23"#;
const TRANSIT_PLAIN_SQL: &str = r#"SELECT d.id,t.number,d.due_date,d.status,d.version,d.target_branch_id FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit' WHERE d.company_id=$1 AND ($2::text IS NULL OR d.source_branch_id=$3 OR d.target_branch_id=$4) AND (d.source_branch_id IN (SELECT jsonb_array_elements_text($5::jsonb)) OR d.target_branch_id IN (SELECT jsonb_array_elements_text($6::jsonb))) AND d.due_date>=$7 AND d.due_date<$8 AND d.status NOT IN ('completed','cancelled') AND ($9='team' OR d.created_by=$10 OR d.approved_by=$11 OR d.dispatched_by=$12) AND ($13::text IS NULL OR d.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$14 AND company_id=d.company_id)) AND ($15='' OR t.number ILIKE '%'||$16||'%')  ORDER BY d.id LIMIT $17"#;
const TRANSIT_ENFORCED_SQL: &str = r#"WITH transit_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT d.id,t.number,d.due_date,d.status,d.version,d.target_branch_id FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit' CROSS JOIN transit_calendar_clock CROSS JOIN (SELECT $1::text company_id,$2::text branch_id,NULL::text department_id) transit_calendar_scope WHERE d.company_id=$3 AND ($4::text IS NULL OR d.source_branch_id=$5 OR d.target_branch_id=$6) AND (d.source_branch_id IN (SELECT jsonb_array_elements_text($7::jsonb)) OR d.target_branch_id IN (SELECT jsonb_array_elements_text($8::jsonb))) AND d.due_date>=$9 AND d.due_date<$10 AND d.status NOT IN ('completed','cancelled') AND ($11='team' OR d.created_by=$12 OR d.approved_by=$13 OR d.dispatched_by=$14) AND ($15::text IS NULL OR d.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$16 AND company_id=d.company_id)) AND ($17='' OR t.number ILIKE '%'||$18||'%')  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=d.company_id AND starts_at<=transit_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=d.company_id AND retained_at<=transit_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$19 AND g.user_id=$20 AND g.role=$21 AND g.company_id=transit_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transit_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transit_calendar_scope.department_id)) ORDER BY d.id LIMIT $22"#;
const PROMISES_DISABLED_SQL: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=$7 AND p.promised_date<$8 AND ($9='team' OR h.recorded_by=$10 OR o.created_by=$11) AND ($12::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=o.company_id)) AND ($14='' OR o.number ILIKE '%'||$15||'%' OR p.description ILIKE '%'||$16||'%') AND TRUE ORDER BY p.id LIMIT $17"#;
const PROMISES_DENIED_SQL: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=$7 AND p.promised_date<$8 AND ($9='team' OR h.recorded_by=$10 OR o.created_by=$11) AND ($12::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=o.company_id)) AND ($14='' OR o.number ILIKE '%'||$15||'%' OR p.description ILIKE '%'||$16||'%') AND FALSE ORDER BY p.id LIMIT $17"#;
const PROMISES_SHADOW_SQL: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=$7 AND p.promised_date<$8 AND ($9='team' OR h.recorded_by=$10 OR o.created_by=$11) AND ($12::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=o.company_id)) AND ($14='' OR o.number ILIKE '%'||$15||'%' OR p.description ILIKE '%'||$16||'%') AND o.company_id=$17 AND ($18::text IS NULL OR o.branch_id=$19) AND ($20::text IS NULL OR o.department_id=$21) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$22 AND g.user_id=$23 AND g.role=$24 AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND TRUE ORDER BY p.id LIMIT $25"#;
const PROMISES_ENFORCED_SQL: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=$7 AND p.promised_date<$8 AND ($9='team' OR h.recorded_by=$10 OR o.created_by=$11) AND ($12::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=o.company_id)) AND ($14='' OR o.number ILIKE '%'||$15||'%' OR p.description ILIKE '%'||$16||'%') AND o.company_id=$17 AND ($18::text IS NULL OR o.branch_id=$19) AND ($20::text IS NULL OR o.department_id=$21) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$22 AND g.user_id=$23 AND g.role=$24 AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) ORDER BY p.id LIMIT $25"#;
const RFQS_DISABLED_SQL: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=$7 AND r.needed_date<$8 AND ($9='team' OR r.created_by=$10 OR r.submitted_by=$11 OR r.approved_by=$12) AND ($13::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$14 AND company_id=r.company_id)) AND ($15='' OR r.title ILIKE '%'||$16||'%') AND TRUE ORDER BY r.needed_date,r.id LIMIT $17"#;
const RFQS_DENIED_SQL: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=$7 AND r.needed_date<$8 AND ($9='team' OR r.created_by=$10 OR r.submitted_by=$11 OR r.approved_by=$12) AND ($13::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$14 AND company_id=r.company_id)) AND ($15='' OR r.title ILIKE '%'||$16||'%') AND FALSE ORDER BY r.needed_date,r.id LIMIT $17"#;
const RFQS_SHADOW_SQL: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=$7 AND r.needed_date<$8 AND ($9='team' OR r.created_by=$10 OR r.submitted_by=$11 OR r.approved_by=$12) AND ($13::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$14 AND company_id=r.company_id)) AND ($15='' OR r.title ILIKE '%'||$16||'%') AND r.company_id=$17 AND ($18::text IS NULL OR r.branch_id=$19) AND ($20::text IS NULL OR r.department_id=$21) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$22 AND g.user_id=$23 AND g.role=$24 AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE ORDER BY r.needed_date,r.id LIMIT $25"#;
const RFQS_ENFORCED_SQL: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=$7 AND r.needed_date<$8 AND ($9='team' OR r.created_by=$10 OR r.submitted_by=$11 OR r.approved_by=$12) AND ($13::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$14 AND company_id=r.company_id)) AND ($15='' OR r.title ILIKE '%'||$16||'%') AND r.company_id=$17 AND ($18::text IS NULL OR r.branch_id=$19) AND ($20::text IS NULL OR r.department_id=$21) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$22 AND g.user_id=$23 AND g.role=$24 AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) ORDER BY r.needed_date,r.id LIMIT $25"#;
const BILLS_DISABLED_SQL: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=$7 AND r.due_date<$8 AND ($9='team' OR r.created_by=$10 OR r.reviewed_by=$11) AND ($12::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=$13 AND company_id=r.company_id)) AND ($14='' OR r.reference ILIKE '%'||$15||'%') AND TRUE ORDER BY r.due_date,r.id LIMIT $16"#;
const BILLS_DENIED_SQL: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=$7 AND r.due_date<$8 AND ($9='team' OR r.created_by=$10 OR r.reviewed_by=$11) AND ($12::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=$13 AND company_id=r.company_id)) AND ($14='' OR r.reference ILIKE '%'||$15||'%') AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT $16"#;
const BILLS_SHADOW_SQL: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=$7 AND r.due_date<$8 AND ($9='team' OR r.created_by=$10 OR r.reviewed_by=$11) AND ($12::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=$13 AND company_id=r.company_id)) AND ($14='' OR r.reference ILIKE '%'||$15||'%') AND (r.company_id=$16 AND ($17::text IS NULL OR r.branch_id=$18) AND ($19::text IS NULL OR r.department_id=$20) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$21 AND g.user_id=$22 AND g.role=$23 AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT $24"#;
const BILLS_ENFORCED_SQL: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=$7 AND r.due_date<$8 AND ($9='team' OR r.created_by=$10 OR r.reviewed_by=$11) AND ($12::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=$13 AND company_id=r.company_id)) AND ($14='' OR r.reference ILIKE '%'||$15||'%') AND (r.company_id=$16 AND ($17::text IS NULL OR r.branch_id=$18) AND ($19::text IS NULL OR r.department_id=$20) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$21 AND g.user_id=$22 AND g.role=$23 AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT $24"#;
const QUALITY_OPEN_SQL: &str = r#"SELECT h.id,h.due_date,h.status,h.version,h.branch_id,p.name product_name FROM inventory_quality_holds h JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id WHERE h.company_id=$1 AND ($2::text IS NULL OR h.branch_id=$3) AND h.branch_id IN (SELECT jsonb_array_elements_text($4::jsonb)) AND h.due_date>=$5 AND h.due_date<$6 AND h.status NOT IN ('released','cancelled','disposed') AND ($7='team' OR h.created_by=$8 OR h.last_inspector=$9) AND ($10::text IS NULL OR h.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$11 AND company_id=h.company_id)) AND ($12='' OR p.name ILIKE '%'||$13||'%')  ORDER BY h.id LIMIT $14"#;
const QUALITY_ENFORCED_SQL: &str = r#"WITH quality_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT h.id,h.due_date,h.status,h.version,h.branch_id,p.name product_name FROM inventory_quality_holds h JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id WHERE h.company_id=$1 AND ($2::text IS NULL OR h.branch_id=$3) AND h.branch_id IN (SELECT jsonb_array_elements_text($4::jsonb)) AND h.due_date>=$5 AND h.due_date<$6 AND h.status NOT IN ('released','cancelled','disposed') AND ($7='team' OR h.created_by=$8 OR h.last_inspector=$9) AND ($10::text IS NULL OR h.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$11 AND company_id=h.company_id)) AND ($12='' OR p.name ILIKE '%'||$13||'%')  AND EXISTS(SELECT 1 FROM (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
 FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id
 JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'
 JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'
 WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id
 JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) quality_calendar_source CROSS JOIN quality_calendar_clock WHERE quality_calendar_source.id=h.id AND quality_calendar_source.company_id=h.company_id AND ((quality_calendar_source.kind='advanced' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply-quality' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='supply' AND parent.package_version IN (1))))) OR (quality_calendar_source.kind='receipt' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) OR (quality_calendar_source.kind='customer-return' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))))) AND EXISTS(SELECT 1 FROM (SELECT h.company_id,h.branch_id,NULL::text department_id) quality_calendar_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$14 AND g.user_id=$15 AND g.role=$16 AND g.company_id=quality_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_calendar_scope.department_id))) ORDER BY h.id LIMIT $17"#;
const BATCHES_DISABLED_SQL: &str = r#"
 SELECT b.id,b.planned_date,b.status,b.version,(SELECT count(*) FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status='unknown') unknown_count
 FROM finance_supplier_batches b WHERE b.company_id=$1 AND b.planned_date>=$2 AND b.planned_date<$3 AND b.status<>'cancelled'
 AND ($4='team' OR b.created_by=$5 OR b.approved_by=$6 OR b.exported_by=$7)
 AND ($8::text IS NULL OR b.created_by IN (SELECT user_id FROM hr_people WHERE id=$9 AND company_id=b.company_id))
 AND ($10='' OR b.id ILIKE '%'||$11||'%') AND TRUE ORDER BY b.id LIMIT $12"#;
const BATCHES_SHADOW_SQL: &str = r#"WITH finance_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) 
 SELECT b.id,b.planned_date,b.status,b.version,(SELECT count(*) FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status='unknown') unknown_count
 FROM finance_supplier_batches b WHERE b.company_id=$1 AND b.planned_date>=$2 AND b.planned_date<$3 AND b.status<>'cancelled'
 AND ($4='team' OR b.created_by=$5 OR b.approved_by=$6 OR b.exported_by=$7)
 AND ($8::text IS NULL OR b.created_by IN (SELECT user_id FROM hr_people WHERE id=$9 AND company_id=b.company_id))
 AND ($10='' OR b.id ILIKE '%'||$11||'%') AND TRUE AND b.company_id=$12 AND ($13::text IS NULL OR NULL::text=$14) AND ($15::text IS NULL OR NULL::text=$16) AND (SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$17 AND g.user_id=$18 AND g.role=$19 AND g.company_id=finance_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=finance_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=finance_calendar_scope.department_id)) FROM (SELECT b.company_id,NULL::text branch_id,NULL::text department_id) finance_calendar_scope) ORDER BY b.id LIMIT $20"#;
const BATCHES_ENFORCED_SQL: &str = r#"WITH finance_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) 
 SELECT b.id,b.planned_date,b.status,b.version,(SELECT count(*) FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status='unknown') unknown_count
 FROM finance_supplier_batches b WHERE b.company_id=$1 AND b.planned_date>=$2 AND b.planned_date<$3 AND b.status<>'cancelled'
 AND ($4='team' OR b.created_by=$5 OR b.approved_by=$6 OR b.exported_by=$7)
 AND ($8::text IS NULL OR b.created_by IN (SELECT user_id FROM hr_people WHERE id=$9 AND company_id=b.company_id))
 AND ($10='' OR b.id ILIKE '%'||$11||'%') AND (SELECT (((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=b.company_id AND starts_at<=finance_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=b.company_id AND retained_at<=finance_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='finance' AND purchase.package_version=1))) OR (((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=b.company_id AND starts_at<=finance_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=b.company_id AND retained_at<=finance_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM finance_supplier_instructions owned_item WHERE owned_item.batch_id=b.id) AND NOT EXISTS(SELECT 1 FROM finance_supplier_instructions owned_item WHERE owned_item.batch_id=b.id AND NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_source WHERE owned_source.id=owned_item.invoice_id AND owned_source.company_id=b.company_id)))) FROM finance_calendar_clock) AND b.company_id=$12 AND ($13::text IS NULL OR NULL::text=$14) AND ($15::text IS NULL OR NULL::text=$16) AND (SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$17 AND g.user_id=$18 AND g.role=$19 AND g.company_id=finance_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=finance_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=finance_calendar_scope.department_id)) FROM (SELECT b.company_id,NULL::text branch_id,NULL::text department_id) finance_calendar_scope) ORDER BY b.id LIMIT $20"#;
const REFUNDS_DISABLED_SQL: &str = r#"
 SELECT i.id,i.obligation_id,i.planned_date,i.status,i.version,i.prepared_by,o.branch_id,o.department_id,COALESCE(r.number,c.number) number,coalesce((SELECT legal_name FROM hr_people WHERE user_id=i.prepared_by AND company_id=o.company_id AND merged_into_id IS NULL LIMIT 1),'Treasury') owner_name
 FROM finance_refund_instructions i JOIN finance_refund_obligations o ON o.id=i.obligation_id LEFT JOIN commerce_returns r ON r.id=o.return_id AND r.company_id=o.company_id LEFT JOIN finance_billing_corrections c ON c.id=o.billing_correction_id AND c.company_id=o.company_id
 WHERE (r.id IS NOT NULL OR c.id IS NOT NULL) AND o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5)
 AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb))
 AND i.planned_date>=$7 AND i.planned_date<$8 AND i.status NOT IN ('cancelled','failed')
 AND ($9='team' OR i.prepared_by=$10 OR o.created_by=$11 OR o.approved_by=$12)
 AND ($13::text IS NULL OR i.prepared_by IN (SELECT user_id FROM hr_people WHERE id=$14 AND company_id=o.company_id))
 AND ($15='' OR COALESCE(r.number,c.number) ILIKE '%'||$16||'%') AND TRUE ORDER BY i.id LIMIT $17"#;
const REFUNDS_SHADOW_SQL: &str = r#"WITH finance_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) 
 SELECT i.id,i.obligation_id,i.planned_date,i.status,i.version,i.prepared_by,o.branch_id,o.department_id,COALESCE(r.number,c.number) number,coalesce((SELECT legal_name FROM hr_people WHERE user_id=i.prepared_by AND company_id=o.company_id AND merged_into_id IS NULL LIMIT 1),'Treasury') owner_name
 FROM finance_refund_instructions i JOIN finance_refund_obligations o ON o.id=i.obligation_id LEFT JOIN commerce_returns r ON r.id=o.return_id AND r.company_id=o.company_id LEFT JOIN finance_billing_corrections c ON c.id=o.billing_correction_id AND c.company_id=o.company_id
 WHERE (r.id IS NOT NULL OR c.id IS NOT NULL) AND o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5)
 AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb))
 AND i.planned_date>=$7 AND i.planned_date<$8 AND i.status NOT IN ('cancelled','failed')
 AND ($9='team' OR i.prepared_by=$10 OR o.created_by=$11 OR o.approved_by=$12)
 AND ($13::text IS NULL OR i.prepared_by IN (SELECT user_id FROM hr_people WHERE id=$14 AND company_id=o.company_id))
 AND ($15='' OR COALESCE(r.number,c.number) ILIKE '%'||$16||'%') AND TRUE AND o.company_id=$17 AND ($18::text IS NULL OR o.branch_id=$19) AND ($20::text IS NULL OR o.department_id=$21) AND (SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$22 AND g.user_id=$23 AND g.role=$24 AND g.company_id=finance_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=finance_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=finance_calendar_scope.department_id)) FROM (SELECT o.company_id,o.branch_id branch_id,o.department_id department_id) finance_calendar_scope) ORDER BY i.id LIMIT $25"#;
const REFUNDS_ENFORCED_SQL: &str = r#"WITH finance_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) 
 SELECT i.id,i.obligation_id,i.planned_date,i.status,i.version,i.prepared_by,o.branch_id,o.department_id,COALESCE(r.number,c.number) number,coalesce((SELECT legal_name FROM hr_people WHERE user_id=i.prepared_by AND company_id=o.company_id AND merged_into_id IS NULL LIMIT 1),'Treasury') owner_name
 FROM finance_refund_instructions i JOIN finance_refund_obligations o ON o.id=i.obligation_id LEFT JOIN commerce_returns r ON r.id=o.return_id AND r.company_id=o.company_id LEFT JOIN finance_billing_corrections c ON c.id=o.billing_correction_id AND c.company_id=o.company_id
 WHERE (r.id IS NOT NULL OR c.id IS NOT NULL) AND o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5)
 AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb))
 AND i.planned_date>=$7 AND i.planned_date<$8 AND i.status NOT IN ('cancelled','failed')
 AND ($9='team' OR i.prepared_by=$10 OR o.created_by=$11 OR o.approved_by=$12)
 AND ($13::text IS NULL OR i.prepared_by IN (SELECT user_id FROM hr_people WHERE id=$14 AND company_id=o.company_id))
 AND ($15='' OR COALESCE(r.number,c.number) ILIKE '%'||$16||'%') AND (SELECT (((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=finance_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=finance_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='finance' AND purchase.package_version=1)))) FROM finance_calendar_clock) AND o.company_id=$17 AND ($18::text IS NULL OR o.branch_id=$19) AND ($20::text IS NULL OR o.department_id=$21) AND (SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$22 AND g.user_id=$23 AND g.role=$24 AND g.company_id=finance_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=finance_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=finance_calendar_scope.department_id)) FROM (SELECT o.company_id,o.branch_id branch_id,o.department_id department_id) finance_calendar_scope) ORDER BY i.id LIMIT $25"#;
const MAINTENANCE_TRUE_SQL: &str = r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$3) AND ($4::text IS NULL OR s.department_id=$5) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text($6::jsonb))
  AND s.due_at>=$7 AND s.due_at<$8 AND ($9='team' OR s.owner_id=$10 OR s.created_by=$11)
  AND ($12::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=s.company_id))
  AND ($14='' OR s.title ILIKE '%'||$15||'%') AND ((s.source_kind='maintenance_work' AND TRUE) OR (s.source_kind='maintenance_plan' AND TRUE)) ORDER BY s.due_at,s.id LIMIT $16"#;
const MAINTENANCE_FALSE_SQL: &str = r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$3) AND ($4::text IS NULL OR s.department_id=$5) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text($6::jsonb))
  AND s.due_at>=$7 AND s.due_at<$8 AND ($9='team' OR s.owner_id=$10 OR s.created_by=$11)
  AND ($12::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=s.company_id))
  AND ($14='' OR s.title ILIKE '%'||$15||'%') AND ((s.source_kind='maintenance_work' AND FALSE) OR (s.source_kind='maintenance_plan' AND FALSE)) ORDER BY s.due_at,s.id LIMIT $16"#;
const MAINTENANCE_SHADOW_SQL: &str = r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$3) AND ($4::text IS NULL OR s.department_id=$5) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text($6::jsonb))
  AND s.due_at>=$7 AND s.due_at<$8 AND ($9='team' OR s.owner_id=$10 OR s.created_by=$11)
  AND ($12::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=s.company_id))
  AND ($14='' OR s.title ILIKE '%'||$15||'%') AND ((s.source_kind='maintenance_work' AND s.company_id=$16 AND ($17::text IS NULL OR s.branch_id=$18) AND ($19::text IS NULL OR s.department_id=$20) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$21 AND g.user_id=$22 AND g.role=$23 AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND TRUE) OR (s.source_kind='maintenance_plan' AND s.company_id=$24 AND ($25::text IS NULL OR s.branch_id=$26) AND ($27::text IS NULL OR s.department_id=$28) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$29 AND g.user_id=$30 AND g.role=$31 AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND TRUE)) ORDER BY s.due_at,s.id LIMIT $32"#;
const MAINTENANCE_ENFORCED_SQL: &str = r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$3) AND ($4::text IS NULL OR s.department_id=$5) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text($6::jsonb))
  AND s.due_at>=$7 AND s.due_at<$8 AND ($9='team' OR s.owner_id=$10 OR s.created_by=$11)
  AND ($12::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=s.company_id))
  AND ($14='' OR s.title ILIKE '%'||$15||'%') AND ((s.source_kind='maintenance_work' AND s.company_id=$16 AND ($17::text IS NULL OR s.branch_id=$18) AND ($19::text IS NULL OR s.department_id=$20) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$21 AND g.user_id=$22 AND g.role=$23 AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1))))) OR (s.source_kind='maintenance_plan' AND s.company_id=$24 AND ($25::text IS NULL OR s.branch_id=$26) AND ($27::text IS NULL OR s.department_id=$28) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$29 AND g.user_id=$30 AND g.role=$31 AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1))))))) ORDER BY s.due_at,s.id LIMIT $32"#;
const LEGAL_N_OPEN_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND TRUE AND i.due_date>=$7 AND i.due_date<$8 AND i.state NOT IN ('archived','cancelled') AND ($9='team' OR i.owner_id=$10) AND ($11='' OR strpos(lower(i.title),lower($12))>0) ORDER BY i.id LIMIT $13"#;
const LEGAL_N_ENF_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND TRUE AND i.due_date>=$7 AND i.due_date<$8 AND i.state NOT IN ('archived','cancelled') AND ($9='team' OR i.owner_id=$10) AND ($11='' OR strpos(lower(i.title),lower($12))>0) ORDER BY i.id LIMIT $13"#;
const LEGAL_N_MGR_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND (TRUE OR i.kind IN ('rule','template')) AND i.due_date>=$7 AND i.due_date<$8 AND i.state NOT IN ('archived','cancelled') AND ($9='team' OR i.owner_id=$10) AND ($11='' OR strpos(lower(i.title),lower($12))>0) ORDER BY i.id LIMIT $13"#;
const LEGAL_R_OPEN_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND i.kind='request' AND i.created_by=$7 AND TRUE AND i.due_date>=$8 AND i.due_date<$9 AND i.state NOT IN ('archived','cancelled') AND ($10='team' OR i.owner_id=$11) AND ($12='' OR strpos(lower(i.title),lower($13))>0) ORDER BY i.id LIMIT $14"#;
const LEGAL_R_ENF_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND i.kind='request' AND i.created_by=$7 AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND TRUE AND i.due_date>=$8 AND i.due_date<$9 AND i.state NOT IN ('archived','cancelled') AND ($10='team' OR i.owner_id=$11) AND ($12='' OR strpos(lower(i.title),lower($13))>0) ORDER BY i.id LIMIT $14"#;
const LEGAL_R_MGR_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND i.kind='request' AND i.created_by=$7 AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND (TRUE OR i.kind IN ('rule','template')) AND i.due_date>=$8 AND i.due_date<$9 AND i.state NOT IN ('archived','cancelled') AND ($10='team' OR i.owner_id=$11) AND ($12='' OR strpos(lower(i.title),lower($13))>0) ORDER BY i.id LIMIT $14"#;
const LEGAL_N_ENF_PROD_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND i.due_date>=$7 AND i.due_date<$8 AND i.state NOT IN ('archived','cancelled') AND ($9='team' OR i.owner_id=$10) AND ($11='' OR strpos(lower(i.title),lower($12))>0) ORDER BY i.id LIMIT $13"#;
const LEGAL_N_MGR_PROD_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR i.kind IN ('rule','template')) AND i.due_date>=$7 AND i.due_date<$8 AND i.state NOT IN ('archived','cancelled') AND ($9='team' OR i.owner_id=$10) AND ($11='' OR strpos(lower(i.title),lower($12))>0) ORDER BY i.id LIMIT $13"#;
const LEGAL_R_ENF_PROD_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND i.kind='request' AND i.created_by=$7 AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND i.due_date>=$8 AND i.due_date<$9 AND i.state NOT IN ('archived','cancelled') AND ($10='team' OR i.owner_id=$11) AND ($12='' OR strpos(lower(i.title),lower($13))>0) ORDER BY i.id LIMIT $14"#;
const LEGAL_R_MGR_PROD_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND i.kind='request' AND i.created_by=$7 AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR i.kind IN ('rule','template')) AND i.due_date>=$8 AND i.due_date<$9 AND i.state NOT IN ('archived','cancelled') AND ($10='team' OR i.owner_id=$11) AND ($12='' OR strpos(lower(i.title),lower($13))>0) ORDER BY i.id LIMIT $14"#;
const LEGAL_N_ENG_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND __ENG_SCHEDULED__ AND i.due_date>=$7 AND i.due_date<$8 AND i.state NOT IN ('archived','cancelled') AND ($9='team' OR i.owner_id=$10) AND ($11='' OR strpos(lower(i.title),lower($12))>0) ORDER BY i.id LIMIT $13"#;
const LEGAL_R_ENG_SQL: &str = r#"SELECT i.* FROM (SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_case_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_compliance_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_privacy_cases f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_corporate_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_ip_actions f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_counsel_entries f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_obligation_schedule f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_custody_events f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_policy_acknowledgements f JOIN legal_items i ON i.id=f.item_id UNION ALL SELECT f.id,i.id item_id,f.title,i.description,f.due_date,i.timezone,i.department_id,i.branch_id,f.owner_id,f.state,f.version,i.company_id,i.classification,i.kind,i.created_by FROM legal_intake_questions f JOIN legal_items i ON i.id=f.item_id) i WHERE i.company_id=$1 AND ($2::text IS NULL OR i.branch_id=$3) AND ($4::text IS NULL OR i.department_id=$5) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.item_id AND lm.user_id=$6)) AND i.kind='request' AND i.created_by=$7 AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))))) AND __ENG_SCHEDULED__ AND i.due_date>=$8 AND i.due_date<$9 AND i.state NOT IN ('archived','cancelled') AND ($10='team' OR i.owner_id=$11) AND ($12='' OR strpos(lower(i.title),lower($13))>0) ORDER BY i.id LIMIT $14"#;
const ROSTER_SHIFTS_OPEN_SQL: &str = r#"SELECT s.id,s.name,s.local_date,s.starts_at,s.ends_at,s.capacity,s.version,s.week_id,w.week_start,w.timezone,w.state,w.department_id,w.branch_id,coalesce(p.legal_name,'Roster manager') owner_name
 FROM people_roster_shifts s JOIN people_roster_weeks w ON w.id=s.week_id LEFT JOIN hr_people p ON p.user_id=w.created_by AND p.company_id=w.company_id AND p.merged_into_id IS NULL
 WHERE w.company_id=$1 AND w.department_id IN (SELECT jsonb_array_elements_text($2::jsonb)) AND ($3 OR w.state='published') AND s.state='active' AND s.starts_at<$4 AND s.ends_at>$5
 AND ($6::text IS NULL OR EXISTS(SELECT 1 FROM people_roster_assignments ra WHERE ra.shift_id=s.id AND ra.state='assigned' AND ra.person_id=$7))
 AND ($8='' OR s.name ILIKE '%'||$9||'%' OR EXISTS(SELECT 1 FROM people_roster_assignments ra JOIN hr_people hp ON hp.id=ra.person_id WHERE ra.shift_id=s.id AND ra.state='assigned' AND hp.legal_name ILIKE '%'||$10||'%')) ORDER BY s.id LIMIT $11"#;
const ROSTER_SHIFTS_ENFORCED_SQL: &str = r#"WITH roster_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT s.id,s.name,s.local_date,s.starts_at,s.ends_at,s.capacity,s.version,s.week_id,w.week_start,w.timezone,w.state,w.department_id,w.branch_id,coalesce(p.legal_name,'Roster manager') owner_name
 FROM people_roster_shifts s JOIN people_roster_weeks w ON w.id=s.week_id LEFT JOIN hr_people p ON p.user_id=w.created_by AND p.company_id=w.company_id AND p.merged_into_id IS NULL
 WHERE w.company_id=$1 AND w.department_id IN (SELECT jsonb_array_elements_text($2::jsonb)) AND ($3 OR w.state='published') AND s.state='active' AND s.starts_at<$4 AND s.ends_at>$5
 AND ($6::text IS NULL OR EXISTS(SELECT 1 FROM people_roster_assignments ra WHERE ra.shift_id=s.id AND ra.state='assigned' AND ra.person_id=$7))
 AND ($8='' OR s.name ILIKE '%'||$9||'%' OR EXISTS(SELECT 1 FROM people_roster_assignments ra JOIN hr_people hp ON hp.id=ra.person_id WHERE ra.shift_id=s.id AND ra.state='assigned' AND hp.legal_name ILIKE '%'||$10||'%')) AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=roster_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=roster_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=roster_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=roster_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM roster_purchase_clock) ORDER BY s.id LIMIT $11"#;
const ROSTER_ASSIGNMENTS_OPEN_SQL: &str = r#"SELECT ra.shift_id,p.id,p.legal_name name FROM people_roster_assignments ra JOIN people_roster_shifts s ON s.id=ra.shift_id JOIN people_roster_weeks w ON w.id=s.week_id JOIN hr_people p ON p.id=ra.person_id AND p.company_id=w.company_id WHERE ra.state='assigned' AND ra.shift_id IN (SELECT jsonb_array_elements_text($1::jsonb)) ORDER BY p.legal_name"#;
const ROSTER_ASSIGNMENTS_ENFORCED_SQL: &str = r#"WITH roster_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT ra.shift_id,p.id,p.legal_name name FROM people_roster_assignments ra JOIN people_roster_shifts s ON s.id=ra.shift_id JOIN people_roster_weeks w ON w.id=s.week_id JOIN hr_people p ON p.id=ra.person_id AND p.company_id=w.company_id WHERE ra.state='assigned' AND ra.shift_id IN (SELECT jsonb_array_elements_text($1::jsonb)) AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=roster_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=roster_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=roster_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=roster_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM roster_purchase_clock) ORDER BY p.legal_name"#;
const LEAVE_ROWS_OPEN_SQL: &str = r#"WITH visible AS (SELECT l.id,coalesce(l.person_id,e.person_id) person_id,p.legal_name name,l.start_date,l.end_date,l.days,l.state,l.version,coalesce(nullif(l.branch_id,''),nullif(e.branch_id,'')) branch_id,coalesce(nullif(l.department_id,''),nullif(e.department_id,'')) department_id,s.leave_date,s.segment,coalesce(l.calculation_snapshot->'policy'->>'timezone',v.timezone,'UTC') timezone,
 (l.created_by=$1 OR l.decided_by=$2 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='leave' AND ai.record_id=l.id AND ai.company_id=l.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,$3,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) aa WHERE aa.id=$4 AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id))))) full_detail
 FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id AND e.company_id=l.company_id JOIN hr_people p ON p.id=coalesce(l.person_id,e.person_id) AND p.company_id=l.company_id
 LEFT JOIN leave_day_segments s ON s.request_id=l.id AND s.company_id=l.company_id LEFT JOIN leave_policy_versions v ON v.id=l.policy_version_id
 WHERE l.company_id=$5 AND TRUE AND coalesce(s.leave_date,l.start_date)<$6 AND coalesce(s.leave_date::date,l.end_date::date,l.start_date::date+(l.days::int-1))>=$7::date)
 SELECT * FROM visible l WHERE coalesce(l.department_id,l.branch_id,$8) IN (SELECT jsonb_array_elements_text($9::jsonb)) AND (full_detail OR ($10 AND state='approved')) AND state!='draft'
 AND ($11::text IS NULL OR person_id=$12) AND ($13='' OR name ILIKE '%'||$14||'%' OR 'Absence' ILIKE '%'||$15||'%') ORDER BY id,leave_date LIMIT $16"#;
const LEAVE_ROWS_ENFORCED_SQL: &str = r#"WITH visible AS (SELECT l.id,coalesce(l.person_id,e.person_id) person_id,p.legal_name name,l.start_date,l.end_date,l.days,l.state,l.version,coalesce(nullif(l.branch_id,''),nullif(e.branch_id,'')) branch_id,coalesce(nullif(l.department_id,''),nullif(e.department_id,'')) department_id,s.leave_date,s.segment,coalesce(l.calculation_snapshot->'policy'->>'timezone',v.timezone,'UTC') timezone,
 (l.created_by=$1 OR l.decided_by=$2 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='leave' AND ai.record_id=l.id AND ai.company_id=l.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,$3,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) aa WHERE aa.id=$4 AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id))))) full_detail
 FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id AND e.company_id=l.company_id JOIN hr_people p ON p.id=coalesce(l.person_id,e.person_id) AND p.company_id=l.company_id
 LEFT JOIN leave_day_segments s ON s.request_id=l.id AND s.company_id=l.company_id LEFT JOIN leave_policy_versions v ON v.id=l.policy_version_id
 WHERE l.company_id=$5 AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=l.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=l.company_id AND retained_at<=workforce_history_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=l.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=l.company_id AND retained_at<=workforce_history_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) AND coalesce(s.leave_date,l.start_date)<$6 AND coalesce(s.leave_date::date,l.end_date::date,l.start_date::date+(l.days::int-1))>=$7::date)
 SELECT * FROM visible l WHERE coalesce(l.department_id,l.branch_id,$8) IN (SELECT jsonb_array_elements_text($9::jsonb)) AND (full_detail OR ($10 AND state='approved')) AND state!='draft'
 AND ($11::text IS NULL OR person_id=$12) AND ($13='' OR name ILIKE '%'||$14||'%' OR 'Absence' ILIKE '%'||$15||'%') ORDER BY id,leave_date LIMIT $16"#;
const HOLIDAYS_OPEN_SQL: &str = r#"SELECT h.id,h.name,h.holiday_date,c.timezone,c.name calendar,e.department_id,e.branch_id,jsonb_agg(DISTINCT jsonb_build_object('id',e.person_id,'name',p.legal_name)) participants
 FROM leave_holidays h JOIN leave_holiday_calendars c ON c.id=h.calendar_id
 JOIN leave_policy_assignments pa ON pa.holiday_calendar_id=c.id AND pa.company_id=c.company_id AND pa.effective_from<=h.holiday_date AND coalesce(pa.effective_to,'9999-12-31')>=h.holiday_date
 JOIN hr_engagements e ON e.id=pa.engagement_id AND e.company_id=pa.company_id JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id
 WHERE c.company_id=$1 AND TRUE AND h.holiday_date>=$2 AND h.holiday_date<$3 AND e.start_date<=h.holiday_date AND (e.end_date IS NULL OR e.end_date>=h.holiday_date) AND p.merged_into_id IS NULL AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text($4::jsonb))
 AND ($5::text IS NULL OR e.person_id=$6) AND ($7 OR e.person_id=$8) AND ($9='' OR h.name ILIKE '%'||$10||'%' OR c.name ILIKE '%'||$11||'%')
 GROUP BY h.id,h.name,h.holiday_date,c.timezone,c.name,e.department_id,e.branch_id ORDER BY h.id,e.department_id,e.branch_id LIMIT $12"#;
const HOLIDAYS_ENFORCED_SQL: &str = r#"SELECT h.id,h.name,h.holiday_date,c.timezone,c.name calendar,e.department_id,e.branch_id,jsonb_agg(DISTINCT jsonb_build_object('id',e.person_id,'name',p.legal_name)) participants
 FROM leave_holidays h JOIN leave_holiday_calendars c ON c.id=h.calendar_id
 JOIN leave_policy_assignments pa ON pa.holiday_calendar_id=c.id AND pa.company_id=c.company_id AND pa.effective_from<=h.holiday_date AND coalesce(pa.effective_to,'9999-12-31')>=h.holiday_date
 JOIN hr_engagements e ON e.id=pa.engagement_id AND e.company_id=pa.company_id JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id
 WHERE c.company_id=$1 AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=c.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=c.company_id AND retained_at<=workforce_history_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=c.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=c.company_id AND retained_at<=workforce_history_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) AND h.holiday_date>=$2 AND h.holiday_date<$3 AND e.start_date<=h.holiday_date AND (e.end_date IS NULL OR e.end_date>=h.holiday_date) AND p.merged_into_id IS NULL AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text($4::jsonb))
 AND ($5::text IS NULL OR e.person_id=$6) AND ($7 OR e.person_id=$8) AND ($9='' OR h.name ILIKE '%'||$10||'%' OR c.name ILIKE '%'||$11||'%')
 GROUP BY h.id,h.name,h.holiday_date,c.timezone,c.name,e.department_id,e.branch_id ORDER BY h.id,e.department_id,e.branch_id LIMIT $12"#;
const APPOINTMENT_CANDIDATES_SQL: &str = r#"WITH candidates AS (
 SELECT x.*,p.legal_name organizer_name,
 (($1 AND coalesce(x.department_id,x.branch_id,x.company_id) IN (SELECT jsonb_array_elements_text($2::jsonb))) OR x.organizer_person_id=$3 OR EXISTS(SELECT 1 FROM calendar_attendees ap WHERE ap.appointment_id=x.id AND ap.user_id=$4)) full_detail
 FROM calendar_appointments x LEFT JOIN (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) p ON p.id=x.organizer_person_id AND p.company_id=x.company_id
 WHERE x.company_id=$5 AND x.starts_at<$6 AND (x.ends_at>$7 OR EXISTS(SELECT 1 FROM calendar_series s WHERE s.appointment_id=x.id))
 AND (coalesce(x.department_id,x.branch_id,x.company_id) IN (SELECT jsonb_array_elements_text($8::jsonb)) OR EXISTS(SELECT 1 FROM calendar_attendees ap WHERE ap.appointment_id=x.id AND ap.user_id=$9) OR EXISTS(SELECT 1 FROM calendar_appointment_participants ap JOIN (SELECT person_id,company_id,status,branch_id,department_id FROM hr_engagements) e ON e.person_id=ap.person_id AND e.company_id=ap.company_id WHERE ap.appointment_id=x.id AND e.status='active' AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text($10::jsonb)))))
 SELECT x.* FROM candidates x WHERE (full_detail OR ($11 AND x.status='scheduled'))
 AND (($12::text IS NOT NULL AND EXISTS(SELECT 1 FROM calendar_appointment_participants ap WHERE ap.appointment_id=x.id AND ap.person_id=$13))
   OR ($14::text IS NULL AND ($15='team' OR EXISTS(SELECT 1 FROM calendar_attendees ap WHERE ap.appointment_id=x.id AND ap.user_id=$16) OR x.organizer_person_id=$17)))
 AND ($18='' OR (CASE WHEN full_detail THEN x.title ELSE 'Busy' END) ILIKE '%'||$19||'%') ORDER BY x.id LIMIT $20"#;
const ATTENDEE_ROWS_SQL: &str = r#"SELECT ap.appointment_id,ap.user_id,ap.person_id,p.legal_name name,EXISTS(SELECT 1 FROM (SELECT person_id,company_id,status,branch_id,department_id FROM hr_engagements) e WHERE e.person_id=p.id AND e.company_id=p.company_id AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text($1::jsonb)))) in_scope,ap.attendance,ap.response
          FROM calendar_attendees ap LEFT JOIN (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) p ON p.id=ap.person_id AND p.company_id=ap.company_id WHERE ap.appointment_id IN (SELECT jsonb_array_elements_text($2::jsonb)) ORDER BY p.legal_name,ap.user_id"#;
const SERIES_BATCH_SQL: &str = r#"SELECT * FROM calendar_series WHERE company_id=$1 AND appointment_id IN (SELECT jsonb_array_elements_text($2::jsonb))"#;
const CONFLICT_PARTICIPANT_SQL: &str = r#"SELECT 1 FROM calendar_appointments a JOIN calendar_appointment_participants p ON p.appointment_id=a.id WHERE a.company_id=$1 AND a.status='scheduled' AND a.id!=$2 AND a.starts_at<$3 AND a.ends_at>$4 AND p.person_id IN (SELECT jsonb_array_elements_text($5::jsonb)) LIMIT 1"#;
const CONFLICT_ATTENDEE_SQL: &str = r#"SELECT 1 FROM calendar_appointments a JOIN calendar_attendees p ON p.appointment_id=a.id WHERE a.company_id=$1 AND a.status='scheduled' AND a.id!=$2 AND a.starts_at<$3 AND a.ends_at>$4 AND p.response!='declined' AND p.user_id IN (SELECT jsonb_array_elements_text($5::jsonb)) LIMIT 1"#;
const ANNOUNCEMENT_CANDIDATES_SQL: &str = r#"SELECT n.*,coalesce(p.legal_name,'Publisher') owner_name FROM calendar_announcements n LEFT JOIN (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) p ON p.user_id=n.created_by AND p.company_id=n.company_id AND p.merged_into_id IS NULL
 WHERE n.company_id=$1 AND coalesce(n.department_id,n.branch_id,n.company_id) IN (SELECT jsonb_array_elements_text($2::jsonb)) AND (n.status='published' OR ($3 AND coalesce(n.department_id,n.branch_id,n.company_id) IN (SELECT jsonb_array_elements_text($4::jsonb))))
 AND n.start_date<$5 AND n.end_date>=$6 AND ($7='' OR n.title ILIKE '%'||$8||'%' OR n.content ILIKE '%'||$9||'%') ORDER BY n.id LIMIT $10"#;
const LIFECYCLE_TASKS_SQL: &str = r#"SELECT t.*,iam_same_person(t.assignee_id,$1,t.company_id) own_assignee,c.person_id,h.legal_name person_name,coalesce(e.branch_id,p.branch_id) branch_id,coalesce(e.department_id,p.department_id) department_id,assignee.legal_name assignee_name
 FROM people_preparation_tasks t LEFT JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id LEFT JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=t.company_id LEFT JOIN hr_people h ON h.id=c.person_id AND h.company_id=t.company_id LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) p ON p.id=t.position_id AND p.company_id=t.company_id LEFT JOIN hr_people assignee ON assignee.user_id=t.assignee_id AND assignee.company_id=t.company_id AND assignee.merged_into_id IS NULL
 WHERE t.company_id=$2 AND coalesce(e.department_id,p.department_id,e.branch_id,p.branch_id,t.company_id) IN (SELECT jsonb_array_elements_text($3::jsonb)) AND ($4 OR iam_same_person(t.assignee_id,$5,t.company_id))
 AND (t.due_date>=$6 AND t.due_date<$7 OR t.status='pending' AND (t.due_date IS NULL OR t.due_date<$8))
 AND ($9::text IS NULL OR c.person_id=$10 OR (t.assignee_id=$11 AND $12))
 AND ($13='' OR t.title ILIKE '%'||$14||'%' OR h.legal_name ILIKE '%'||$15||'%') ORDER BY t.id LIMIT $16"#;
const LIFECYCLE_CASES_SQL: &str = r#"SELECT c.id,c.kind,c.status,c.version,c.departure_reason,coalesce(c.definition->>'timezone','Asia/Bangkok') timezone,c.effective_at,c.definition->>'lastWorkingDate' last_day,c.person_id,p.legal_name person_name,e.branch_id,e.department_id,x.effective_at cutoff_at,x.restored_at,d.directory_at
 FROM people_lifecycle_cases c JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id JOIN hr_people p ON p.id=c.person_id AND p.company_id=c.company_id LEFT JOIN people_access_cutoffs x ON x.case_id=c.id AND x.company_id=c.company_id AND x.cancelled_at IS NULL
 LEFT JOIN LATERAL (SELECT max(o.updated_at) directory_at FROM (SELECT "id","company_id","connection_id","connection_version","state_version","version","status","definition","evidence","review_id","created_by","assignment_id","created_at","updated_at","attempts","next_attempt_at","last_error","result","approval_mode","mfa_session_id","steps","provision_id" FROM people_directory_operations) o WHERE o.company_id=c.company_id AND o.status='completed' AND o.result->>'verified'='true' AND o.definition->'action'->>'caseId'=c.id AND o.definition->'action'->>'kind'='account.disable') d ON true
 WHERE c.company_id=$1 AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text($2::jsonb)) AND c.status!='cancelled'
 AND (c.effective_at>=$3 AND c.effective_at<$4 OR c.definition->>'lastWorkingDate'>=$5 AND c.definition->>'lastWorkingDate'<$6 OR x.effective_at>=$7 AND x.effective_at<$8 OR d.directory_at>=$9 AND d.directory_at<$10)
 AND ($11::text IS NULL OR c.person_id=$12) AND ($13='' OR p.legal_name ILIKE '%'||$14||'%') ORDER BY c.id LIMIT $15"#;
const ACTIVE_RECIPIENTS_SQL: &str = r#"SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND user_id = ANY(string_to_array($2::text,',')) AND revoked_at IS NULL AND iam_assignment_active(id,$3) AND iam_principal_active(user_id,company_id,$4)"#;
const AVAILABILITY_SOURCES_HEAD_SQL: &str = r#"SELECT a.id,a.starts_at,a.ends_at,a.timezone,a.status,a.all_day,s.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,t.user_id,t.response FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id LEFT JOIN calendar_series s ON s.appointment_id=a.id WHERE a.company_id=$1 AND a.status='scheduled' AND a.starts_at<$2 AND t.response!='declined' AND t.user_id IN ("#;
const AVAILABILITY_LEAVE_DAYS_TEMPLATE_SQL: &str = r#"SELECT DISTINCT p.user_id,d.leave_date::text leave_date
    FROM leave_requests l JOIN hr_people p ON p.id=l.person_id AND p.company_id=l.company_id
    CROSS JOIN LATERAL (
      SELECT s.leave_date::date leave_date FROM leave_day_segments s WHERE s.request_id=l.id AND s.company_id=l.company_id
      UNION ALL
      SELECT generate_series(l.start_date::date,coalesce(l.end_date::date,l.start_date::date+l.days::int-1),interval '1 day')::date
      WHERE NOT EXISTS(SELECT 1 FROM leave_day_segments s WHERE s.request_id=l.id AND s.company_id=l.company_id)
    ) d
    WHERE l.company_id=$1 AND l.state='approved' AND p.user_id IN (__USERS__)
    AND d.leave_date BETWEEN __FROM__::date AND __TO__::date"#;
const INSTANT_LOCAL_SQL: &str = "SELECT to_char((to_timestamp($1::double precision/1000) AT TIME ZONE $2::text),'YYYY-MM-DD\"T\"HH24:MI') local";

pub fn supported(kind: &str) -> bool {
    ALL.contains(&kind)
}

/// Exact positional arity; `read1` takes the ten time binds, `read38` three.
pub fn arity(kind: &str) -> Option<usize> {
    match kind {
        READ_01 => Some(10),
        READ_38 | READ_60 | READ_66 | READ_67 => Some(3),
        READ_61 | READ_68 => Some(4),
        READ_69 => Some(2),
        READ_03 => Some(1),
        READ_04 | READ_12 | READ_13 | READ_23 | READ_26 | READ_30 | READ_37 | READ_42 | READ_53
        | READ_62 | READ_63 | READ_64 | READ_65 => Some(2),
        READ_123 | READ_124 => Some(1),
        READ_130 | READ_131 | READ_140 => Some(2),
        READ_71 | READ_73 => Some(3),
        READ_70 | READ_137 => Some(4),
        READ_132 | READ_133 => Some(5),
        READ_72 => Some(6),
        READ_74 => Some(7),
        READ_134 => Some(10),
        READ_121 | READ_122 => Some(11),
        READ_99 | READ_127 | READ_128 => Some(12),
        READ_109 | READ_110 | READ_111 | READ_115 | READ_116 => Some(13),
        READ_97 | READ_112 | READ_113 | READ_114 | READ_117 | READ_118 => Some(14),
        READ_119 | READ_136 => Some(15),
        READ_77 | READ_80 | READ_93 | READ_94 | READ_105 | READ_106 | READ_120 | READ_125
        | READ_126 | READ_135 => Some(16),
        READ_83 | READ_85 | READ_86 | READ_89 | READ_90 | READ_98 | READ_102 => Some(17),
        READ_76 | READ_78 | READ_79 => Some(19),
        READ_75 | READ_100 | READ_101 | READ_129 => Some(20),
        READ_84 => Some(22),
        READ_81 | READ_82 => Some(23),
        READ_95 | READ_96 => Some(24),
        READ_87 | READ_88 | READ_91 | READ_92 | READ_103 | READ_104 => Some(25),
        READ_107 | READ_108 => Some(32),
        _ => None,
    }
}

pub fn validate(kind: &str, count: usize) -> Result<(), BusinessError> {
    // Kinds 138/139 render one bind per user: 138 is [company, to, users...]
    // and 139 is [company, users..., from, to]; both need at least one user.
    let ok = match kind {
        READ_138 => count >= 3,
        READ_139 => count >= 4,
        _ => arity(kind) == Some(count),
    };
    if ok {
        Ok(())
    } else {
        Err(BusinessError::invalid(
            "WORK_CALENDAR_READ_INVALID",
            "Unsupported calendar read kind or value count.",
        ))
    }
}

fn storage() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CALENDAR_READ_QUERY_FAILED",
        "The calendar reader is unavailable.",
    )
}

#[derive(Clone, Copy, Debug)]
pub struct CalendarReadCommand<'a> {
    pub kind: &'a str,
    pub values: &'a [Value],
    pub company_id: &'a str,
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, <sqlx::Postgres as Database>::Arguments>;

fn bind_error() -> sqlx::Error {
    sqlx::Error::Encode(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "unbindable numeric value",
    )))
}

fn bind_one<'q>(query: BoundQuery<'q>, value: &'q Value) -> Result<BoundQuery<'q>, sqlx::Error> {
    match value {
        Value::Null => Ok(query.bind(Option::<String>::None)),
        Value::Bool(value) => Ok(query.bind(*value)),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Ok(query.bind(integer))
            } else if number.is_u64() {
                Err(bind_error())
            } else {
                match number.as_f64() {
                    Some(float) if float.is_finite() => Ok(query.bind(float)),
                    _ => Err(bind_error()),
                }
            }
        }
        Value::String(value) => Ok(query.bind(value.clone())),
        other => Ok(query.bind(other.to_string())),
    }
}

fn bind_all<'q>(
    mut query: BoundQuery<'q>,
    values: &'q [Value],
) -> Result<BoundQuery<'q>, sqlx::Error> {
    for value in values {
        query = bind_one(query, value)?;
    }
    Ok(query)
}

fn time(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "starts_at": row.try_get::<i64, _>("starts_at")?,
        "ends_at": row.try_get::<i64, _>("ends_at")?,
        "start_local": row.try_get::<String, _>("start_local")?,
        "end_local": row.try_get::<String, _>("end_local")?,
    }))
}

fn series(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "frequency": row.try_get::<String, _>("frequency")?,
        "interval_count": row.try_get::<i32, _>("interval_count")?,
        "weekdays": row.try_get::<String, _>("weekdays")?,
        "end_kind": row.try_get::<String, _>("end_kind")?,
        "occurrence_count": row.try_get::<Option<i32>, _>("occurrence_count")?,
        "until_date": row.try_get::<Option<String>, _>("until_date")?,
    }))
}

fn attendee_user(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({"user_id": row.try_get::<String, _>("user_id")?}))
}

fn attendee_state(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "user_id": row.try_get::<String, _>("user_id")?,
        "response": row.try_get::<String, _>("response")?,
        "reminder_minutes": row.try_get::<Option<i32>, _>("reminder_minutes")?,
        "response_at": row.try_get::<Option<i64>, _>("response_at")?,
    }))
}

fn attendance(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({"attendance": row.try_get::<String, _>("attendance")?}))
}

fn participant(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({"person_id": row.try_get::<String, _>("person_id")?}))
}

fn appointment(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "id": row.try_get::<String, _>("id")?,
        "company_id": row.try_get::<String, _>("company_id")?,
        "branch_id": row.try_get::<Option<String>, _>("branch_id")?,
        "department_id": row.try_get::<Option<String>, _>("department_id")?,
        "organizer_person_id": row.try_get::<String, _>("organizer_person_id")?,
        "title": row.try_get::<String, _>("title")?,
        "description": row.try_get::<String, _>("description")?,
        "starts_at": row.try_get::<i64, _>("starts_at")?,
        "ends_at": row.try_get::<i64, _>("ends_at")?,
        "timezone": row.try_get::<String, _>("timezone")?,
        "location": row.try_get::<String, _>("location")?,
        "meeting_url": row.try_get::<String, _>("meeting_url")?,
        "private": row.try_get::<bool, _>("private")?,
        "guests": row.try_get::<Value, _>("guests")?,
        "status": row.try_get::<String, _>("status")?,
        "version": row.try_get::<i32, _>("version")?,
        "created_by": row.try_get::<String, _>("created_by")?,
        "created_at": row.try_get::<i64, _>("created_at")?,
        "updated_at": row.try_get::<i64, _>("updated_at")?,
        "all_day": row.try_get::<bool, _>("all_day")?,
        "start_date": row.try_get::<Option<String>, _>("start_date")?,
        "end_date": row.try_get::<Option<String>, _>("end_date")?,
    }))
}

fn announcement(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "id": row.try_get::<String, _>("id")?,
        "company_id": row.try_get::<String, _>("company_id")?,
        "branch_id": row.try_get::<Option<String>, _>("branch_id")?,
        "department_id": row.try_get::<Option<String>, _>("department_id")?,
        "title": row.try_get::<String, _>("title")?,
        "content": row.try_get::<String, _>("content")?,
        "start_date": row.try_get::<String, _>("start_date")?,
        "end_date": row.try_get::<String, _>("end_date")?,
        "status": row.try_get::<String, _>("status")?,
        "version": row.try_get::<i32, _>("version")?,
        "created_by": row.try_get::<String, _>("created_by")?,
        "created_at": row.try_get::<i64, _>("created_at")?,
        "updated_at": row.try_get::<i64, _>("updated_at")?,
    }))
}

fn occurrence_exception_change(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "start_local": row.try_get::<Option<String>, _>("start_local")?,
        "end_local": row.try_get::<Option<String>, _>("end_local")?,
        "cancelled": row.try_get::<bool, _>("cancelled")?,
    }))
}

fn occurrence_response_value(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({"response": row.try_get::<String, _>("response")?}))
}

fn moved_occurrence(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "occurrence_key": row.try_get::<String, _>("occurrence_key")?,
        "start_local": row.try_get::<String, _>("start_local")?,
        "end_local": row.try_get::<String, _>("end_local")?,
    }))
}

fn occurrence_exception(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "appointment_id": row.try_get::<String, _>("appointment_id")?,
        "occurrence_key": row.try_get::<String, _>("occurrence_key")?,
        "start_local": row.try_get::<Option<String>, _>("start_local")?,
        "end_local": row.try_get::<Option<String>, _>("end_local")?,
        "cancelled": row.try_get::<bool, _>("cancelled")?,
    }))
}

fn occurrence_response(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "appointment_id": row.try_get::<String, _>("appointment_id")?,
        "occurrence_key": row.try_get::<String, _>("occurrence_key")?,
        "user_id": row.try_get::<String, _>("user_id")?,
        "response": row.try_get::<String, _>("response")?,
    }))
}

fn version(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({"version": row.try_get::<i32, _>("version")?}))
}

fn image(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({"image": row.try_get::<Option<String>, _>("image")?}))
}

fn interval_bounds(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "from_ms": row.try_get::<i64, _>("from_ms")?,
        "to_ms": row.try_get::<i64, _>("to_ms")?,
    }))
}

fn calendar_history(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "record_id": row.try_get::<String, _>("record_id")?,
        "action": row.try_get::<String, _>("action")?,
        "actor": row.try_get::<String, _>("actor")?,
        "at": row.try_get::<i64, _>("at")?,
    }))
}

fn reminder_authorization(row: &PgRow) -> Result<Value, sqlx::Error> {
    Ok(json!({
        "command_id": row.try_get::<String, _>("command_id")?,
        "appointment_id": row.try_get::<String, _>("appointment_id")?,
        "recipient_id": row.try_get::<String, _>("recipient_id")?,
        "company_id": row.try_get::<String, _>("company_id")?,
        "actor_id": row.try_get::<String, _>("actor_id")?,
        "assignment_id": row.try_get::<String, _>("assignment_id")?,
        "action": row.try_get::<String, _>("action")?,
        "authority_json": row.try_get::<String, _>("authority_json")?,
        "source_hash": row.try_get::<String, _>("source_hash")?,
        "source_version": row.try_get::<i64, _>("source_version")?,
        "created_at": row.try_get::<i64, _>("created_at")?,
    }))
}

async fn first<F>(
    sql: &'static str,
    values: &[Value],
    map: F,
    connection: &mut PgConnection,
) -> Result<Value, sqlx::Error>
where
    F: Fn(&PgRow) -> Result<Value, sqlx::Error>,
{
    let row = bind_all(sqlx::query(sql), values)?
        .fetch_optional(&mut *connection)
        .await?;
    row.as_ref()
        .map(&map)
        .transpose()
        .map(|v| v.unwrap_or(Value::Null))
}

async fn all<F>(
    sql: &'static str,
    values: &[Value],
    map: F,
    connection: &mut PgConnection,
) -> Result<Value, sqlx::Error>
where
    F: Fn(&PgRow) -> Result<Value, sqlx::Error>,
{
    let rows = bind_all(sqlx::query(sql), values)?
        .fetch_all(&mut *connection)
        .await?;
    let mut values = Vec::with_capacity(rows.len());
    for row in &rows {
        values.push(map(row)?);
    }
    Ok(Value::Array(values))
}

/// One cell decoded by its PostgreSQL type name. Owner projections alias
/// every column to the exact fact key the retained TypeScript reads
/// consumed, so the layer kinds share this mapper: integers/counts stay
/// JSON numbers, epoch-ms columns are already bigint in the owner schema,
/// dates are text in the owner schema, and JSON columns stay JSON.
fn dyn_cell(row: &PgRow, index: usize, type_name: &str) -> Result<Value, sqlx::Error> {
    match type_name {
        "BOOL" => Ok(row
            .try_get::<Option<bool>, _>(index)?
            .map_or(Value::Null, |value| json!(value))),
        "INT2" => Ok(row
            .try_get::<Option<i16>, _>(index)?
            .map_or(Value::Null, |value| json!(i64::from(value)))),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(index)?
            .map_or(Value::Null, |value| json!(i64::from(value)))),
        "INT8" | "OID" => Ok(row
            .try_get::<Option<i64>, _>(index)?
            .map_or(Value::Null, |value| json!(value))),
        "FLOAT4" | "FLOAT8" | "NUMERIC" => Ok(row
            .try_get::<Option<f64>, _>(index)?
            .map_or(Value::Null, |value| json!(value))),
        "JSON" | "JSONB" => Ok(row
            .try_get::<Option<Value>, _>(index)?
            .unwrap_or(Value::Null)),
        "DATE" => Ok(row
            .try_get::<Option<sqlx::types::time::Date>, _>(index)?
            .map_or(Value::Null, |value| json!(value.to_string()))),
        "TIMESTAMPTZ" => Ok(row
            .try_get::<Option<sqlx::types::time::OffsetDateTime>, _>(index)?
            .map_or(Value::Null, |value| {
                json!((value.unix_timestamp_nanos() / 1_000_000) as i64)
            })),
        "TIMESTAMP" => Ok(row
            .try_get::<Option<sqlx::types::time::PrimitiveDateTime>, _>(index)?
            .map_or(Value::Null, |value| {
                json!((value.assume_utc().unix_timestamp_nanos() / 1_000_000) as i64)
            })),
        _ => Ok(row
            .try_get::<Option<String>, _>(index)?
            .map_or(Value::Null, |value| json!(value))),
    }
}

fn dyn_row(row: &PgRow) -> Result<Value, sqlx::Error> {
    let mut fields = serde_json::Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        fields.insert(
            column.name().to_owned(),
            dyn_cell(row, index, column.type_info().name())?,
        );
    }
    Ok(Value::Object(fields))
}

async fn first_dyn<F>(
    sql: String,
    values: &[Value],
    map: F,
    connection: &mut PgConnection,
) -> Result<Value, sqlx::Error>
where
    F: Fn(&PgRow) -> Result<Value, sqlx::Error>,
{
    let row = bind_all(sqlx::query(AssertSqlSafe(sql)), values)?
        .fetch_optional(&mut *connection)
        .await?;
    row.as_ref()
        .map(&map)
        .transpose()
        .map(|value| value.unwrap_or(Value::Null))
}

async fn all_dyn<F>(
    sql: String,
    values: &[Value],
    map: F,
    connection: &mut PgConnection,
) -> Result<Value, sqlx::Error>
where
    F: Fn(&PgRow) -> Result<Value, sqlx::Error>,
{
    let rows = bind_all(sqlx::query(AssertSqlSafe(sql)), values)?
        .fetch_all(&mut *connection)
        .await?;
    let mut values = Vec::with_capacity(rows.len());
    for row in &rows {
        values.push(map(row)?);
    }
    Ok(Value::Array(values))
}

/// Lane-29 `sql_availability_sources`: head plus `$3..` recipient list.
fn availability_sources_sql(user_count: usize) -> String {
    let placeholders = (0..user_count)
        .map(|index| format!("${}", index + 3))
        .collect::<Vec<_>>()
        .join(",");
    format!("{AVAILABILITY_SOURCES_HEAD_SQL}{placeholders})")
}

/// People lane-6 `render_sql`: users are `$2..`, then from/to dates.
fn availability_leave_days_sql(user_count: usize) -> String {
    let users = (2..=user_count + 1)
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(",");
    AVAILABILITY_LEAVE_DAYS_TEMPLATE_SQL
        .replace("__USERS__", &users)
        .replace("__FROM__", &format!("${}", user_count + 2))
        .replace("__TO__", &format!("${}", user_count + 3))
}

fn max_dollar(sql: &str) -> usize {
    let bytes = sql.as_bytes();
    let mut best = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let mut j = i + 1;
            let mut n = 0usize;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                n = n * 10 + (bytes[j] - b'0') as usize;
                j += 1;
            }
            if j > i + 1 {
                best = best.max(n);
                i = j;
                continue;
            }
        }
        i += 1;
    }
    best
}

/// Legal `plan_eng`: substitute the `__ENG_SCHEDULED__` slot; the last two
/// binds are `[dim, scheduled]`, manager slots wrap the scheduled fragment.
fn eng_render(template: &str, values: &[Value]) -> Result<(String, Vec<Value>), BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "WORK_CALENDAR_READ_INVALID",
            "Unsupported calendar read kind or value count.",
        )
    };
    let binds = max_dollar(template);
    if values.len() != binds + 2 || template.matches("__ENG_SCHEDULED__").count() != 1 {
        return Err(invalid());
    }
    let dim = values[binds].as_str().ok_or_else(invalid)?;
    if dim != "enf" && dim != "mgr" {
        return Err(invalid());
    }
    let scheduled = values[binds + 1].as_str().ok_or_else(invalid)?;
    let slot = if dim == "mgr" {
        format!("({scheduled} OR i.kind IN ('rule','template'))")
    } else {
        scheduled.to_owned()
    };
    Ok((
        template.replace("__ENG_SCHEDULED__", &slot),
        values[..binds].to_vec(),
    ))
}

/// Execute one allow-listed calendar read on the caller's connection.
pub async fn execute_calendar_read(
    connection: &mut PgConnection,
    command: &CalendarReadCommand<'_>,
) -> Result<Value, BusinessError> {
    validate(command.kind, command.values.len())?;
    let result = match command.kind {
        READ_01 => first(TIME_SQL, command.values, time, connection).await,
        READ_03 => first(SERIES_SQL, command.values, series, connection).await,
        READ_04 => {
            all(
                ATTENDEE_USERS_SQL,
                command.values,
                attendee_user,
                connection,
            )
            .await
        }
        READ_12 | READ_26 | READ_37 => {
            first(APPOINTMENT_SQL, command.values, appointment, connection).await
        }
        READ_13 => all(PARTICIPANTS_SQL, command.values, participant, connection).await,
        READ_23 | READ_53 => {
            first(ANNOUNCEMENT_SQL, command.values, announcement, connection).await
        }
        READ_30 => {
            all(
                ATTENDEE_STATE_SQL,
                command.values,
                attendee_state,
                connection,
            )
            .await
        }
        READ_38 => first(ATTENDANCE_SQL, command.values, attendance, connection).await,
        READ_42 => first(ORGANIZER_SQL, command.values, attendee_user, connection).await,
        READ_60 => {
            first(
                OCCURRENCE_EXCEPTION_SQL,
                command.values,
                occurrence_exception_change,
                connection,
            )
            .await
        }
        READ_61 => {
            first(
                OCCURRENCE_RESPONSE_SQL,
                command.values,
                occurrence_response_value,
                connection,
            )
            .await
        }
        READ_62 => {
            all(
                MOVED_OCCURRENCES_SQL,
                command.values,
                moved_occurrence,
                connection,
            )
            .await
        }
        READ_63 => {
            all(
                OCCURRENCE_EXCEPTIONS_SQL,
                command.values,
                occurrence_exception,
                connection,
            )
            .await
        }
        READ_64 => {
            all(
                OCCURRENCE_RESPONSES_SQL,
                command.values,
                occurrence_response,
                connection,
            )
            .await
        }
        READ_65 => first(APPOINTMENT_VERSION_SQL, command.values, version, connection).await,
        READ_66 => {
            first(
                REMINDER_CONFIGURATION_SQL,
                command.values,
                image,
                connection,
            )
            .await
        }
        READ_67 => {
            first(
                REMINDER_AUTHORIZATION_SQL,
                command.values,
                reminder_authorization,
                connection,
            )
            .await
        }
        READ_68 => {
            first(
                INTERVAL_BOUNDS_SQL,
                command.values,
                interval_bounds,
                connection,
            )
            .await
        }
        READ_69 => {
            all(
                CALENDAR_HISTORY_SQL,
                command.values,
                calendar_history,
                connection,
            )
            .await
        }
        READ_70 => {
            all_dyn(
                STAFF_PERSON_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_71 => {
            first_dyn(
                PERSON_SCOPE_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_72 => {
            first_dyn(
                ABSENCE_WITNESS_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_73 => {
            all_dyn(
                LEGACY_HISTORY_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_74 => {
            all_dyn(
                CALENDAR_PEOPLE_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_75 => {
            all_dyn(
                SUPPORT_TICKETS_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_76 => {
            all_dyn(
                SUPPORT_INCIDENTS_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_77 => {
            all_dyn(
                CRM_LEADS_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_78 => {
            all_dyn(
                CRM_LEADS_SCOPED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_79 => {
            all_dyn(
                CRM_LEADS_DENIED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_80 => {
            all_dyn(
                FOLLOWUPS_TRUE_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_81 => {
            all_dyn(
                FOLLOWUPS_PURCHASE_READ_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_82 => {
            all_dyn(
                FOLLOWUPS_PURCHASE_DENY_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_83 => {
            all_dyn(
                TRANSIT_PLAIN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_84 => {
            all_dyn(
                TRANSIT_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_85 => {
            all_dyn(
                PROMISES_DISABLED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_86 => {
            all_dyn(
                PROMISES_DENIED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_87 => {
            all_dyn(
                PROMISES_SHADOW_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_88 => {
            all_dyn(
                PROMISES_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_89 => {
            all_dyn(
                RFQS_DISABLED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_90 => {
            all_dyn(
                RFQS_DENIED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_91 => {
            all_dyn(
                RFQS_SHADOW_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_92 => {
            all_dyn(
                RFQS_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_93 => {
            all_dyn(
                BILLS_DISABLED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_94 => {
            all_dyn(
                BILLS_DENIED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_95 => {
            all_dyn(
                BILLS_SHADOW_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_96 => {
            all_dyn(
                BILLS_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_97 => {
            all_dyn(
                QUALITY_OPEN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_98 => {
            all_dyn(
                QUALITY_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_99 => {
            all_dyn(
                BATCHES_DISABLED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_100 => {
            all_dyn(
                BATCHES_SHADOW_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_101 => {
            all_dyn(
                BATCHES_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_102 => {
            all_dyn(
                REFUNDS_DISABLED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_103 => {
            all_dyn(
                REFUNDS_SHADOW_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_104 => {
            all_dyn(
                REFUNDS_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_105 => {
            all_dyn(
                MAINTENANCE_TRUE_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_106 => {
            all_dyn(
                MAINTENANCE_FALSE_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_107 => {
            all_dyn(
                MAINTENANCE_SHADOW_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_108 => {
            all_dyn(
                MAINTENANCE_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_109 => {
            all_dyn(
                LEGAL_N_OPEN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_110 => {
            all_dyn(
                LEGAL_N_ENF_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_111 => {
            all_dyn(
                LEGAL_N_MGR_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_112 => {
            all_dyn(
                LEGAL_R_OPEN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_113 => {
            all_dyn(
                LEGAL_R_ENF_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_114 => {
            all_dyn(
                LEGAL_R_MGR_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_115 => {
            all_dyn(
                LEGAL_N_ENF_PROD_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_116 => {
            all_dyn(
                LEGAL_N_MGR_PROD_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_117 => {
            all_dyn(
                LEGAL_R_ENF_PROD_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_118 => {
            all_dyn(
                LEGAL_R_MGR_PROD_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_119 => match eng_render(LEGAL_N_ENG_SQL, command.values) {
            Ok((sql, binds)) => all_dyn(sql, &binds, dyn_row, connection).await,
            Err(error) => return Err(error),
        },
        READ_120 => match eng_render(LEGAL_R_ENG_SQL, command.values) {
            Ok((sql, binds)) => all_dyn(sql, &binds, dyn_row, connection).await,
            Err(error) => return Err(error),
        },
        READ_121 => {
            all_dyn(
                ROSTER_SHIFTS_OPEN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_122 => {
            all_dyn(
                ROSTER_SHIFTS_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_123 => {
            all_dyn(
                ROSTER_ASSIGNMENTS_OPEN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_124 => {
            all_dyn(
                ROSTER_ASSIGNMENTS_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_125 => {
            all_dyn(
                LEAVE_ROWS_OPEN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_126 => {
            all_dyn(
                LEAVE_ROWS_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_127 => {
            all_dyn(
                HOLIDAYS_OPEN_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_128 => {
            all_dyn(
                HOLIDAYS_ENFORCED_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_129 => {
            all_dyn(
                APPOINTMENT_CANDIDATES_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_130 => {
            all_dyn(
                ATTENDEE_ROWS_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_131 => {
            all_dyn(
                SERIES_BATCH_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_132 => {
            first_dyn(
                CONFLICT_PARTICIPANT_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_133 => {
            first_dyn(
                CONFLICT_ATTENDEE_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_134 => {
            all_dyn(
                ANNOUNCEMENT_CANDIDATES_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_135 => {
            all_dyn(
                LIFECYCLE_TASKS_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_136 => {
            all_dyn(
                LIFECYCLE_CASES_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_137 => {
            all_dyn(
                ACTIVE_RECIPIENTS_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_138 => {
            all_dyn(
                availability_sources_sql(command.values.len() - 2),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_139 => {
            all_dyn(
                availability_leave_days_sql(command.values.len() - 3),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        READ_140 => {
            first_dyn(
                INSTANT_LOCAL_SQL.to_owned(),
                command.values,
                dyn_row,
                connection,
            )
            .await
        }
        _ => {
            return Err(BusinessError::invalid(
                "WORK_CALENDAR_READ_INVALID",
                "Unsupported calendar read kind.",
            ));
        }
    };
    result.map_err(|error| match &error {
        sqlx::Error::Encode(source)
            if source.to_string().contains("unbindable numeric value") =>
        {
            BusinessError::invalid(
                "WORK_CALENDAR_READ_INVALID",
                "Unsupported calendar read value.",
            )
        }
        _ => storage(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn hash(sql: &str) -> String {
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&Sha256::digest(sql.as_bytes()));
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn calendar_interval_bounds_sql_is_byte_identical_to_work_projection() {
        assert_eq!(
            hash(INTERVAL_BOUNDS_SQL),
            "84cb1cbf466f34450b94fa78287bdf16b0463efeb77cc61667e2329207e67cb7"
        );
    }

    #[test]
    fn calendar_history_sql_is_byte_identical_to_work_projection() {
        assert_eq!(
            hash(CALENDAR_HISTORY_SQL),
            "541bb31b09d37dd5208fbee258d95432c615d588051cb398505c245f1c17b104"
        );
        assert!(CALENDAR_HISTORY_SQL.contains("hr_people"));
        assert!(CALENDAR_HISTORY_SQL.contains("jsonb_array_elements_text($2::jsonb)"));
    }

    #[test]
    fn calendar_kinds_keep_the_work_projection_allowlist_and_arities() {
        assert_eq!(ALL.len(), 93);
        for kind in ALL {
            assert!(supported(kind), "{kind}");
            if *kind != READ_138 && *kind != READ_139 {
                assert!(arity(kind).is_some(), "{kind}");
            }
        }
        assert_eq!(arity(READ_01), Some(10));
        assert_eq!(arity(READ_68), Some(4));
        assert_eq!(arity(READ_69), Some(2));
        assert_eq!(arity(READ_38), Some(3));
        assert!(!supported("wp_cal_read_02"));
        assert!(!supported("wp_cal_read_141"));
        assert!(validate(READ_68, 4).is_ok());
        assert!(validate(READ_68, 3).is_err());
        let error = validate("wp_cal_read_02", 1).unwrap_err();
        assert_eq!(error.code, "WORK_CALENDAR_READ_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }
    #[test]
    fn oc222_layer_sql_literals_match_owner_hashes() {
        assert_eq!(
            hash(STAFF_PERSON_SQL),
            "d486dbdb23a44a8e7d8b305cd63e3df2f4b0d9f2b16a231d628ab10402484da3",
            "kind 70"
        );
        assert_eq!(
            hash(PERSON_SCOPE_SQL),
            "93be8d4c66ee07620e22108acc07854a20182e9dfaf635af53cdcf6b2cd18c8e",
            "kind 71"
        );
        assert_eq!(
            hash(ABSENCE_WITNESS_SQL),
            "b70ce657ec58d1508c7522cfb456a315585590190b82f52d3e3f6ca58cf05da8",
            "kind 72"
        );
        assert_eq!(
            hash(LEGACY_HISTORY_SQL),
            "4905706935fa75090e3eab3c9a86d54c1fde7ed4598cd1919742cbac1a331239",
            "kind 73"
        );
        assert_eq!(
            hash(CALENDAR_PEOPLE_SQL),
            "5bee5e45cc7b6c287fd1186cbfeeb7316885f9857dba79b58f52debaad9591a5",
            "kind 74"
        );
        assert_eq!(
            hash(SUPPORT_TICKETS_SQL),
            "9c31149c1ff22d764dedce8d52dbcce90c0fbd5ef89f9f92a40c9e570c87ad58",
            "kind 75"
        );
        assert_eq!(
            hash(SUPPORT_INCIDENTS_SQL),
            "8366f3e3cfcd47f5ee0394717c1b181e711f33c8b5cf132f2a092692b0255c81",
            "kind 76"
        );
        assert_eq!(
            hash(CRM_LEADS_SQL),
            "fe5a79097585404a35215e6d6f76addfd28da5b3d83e0a115bd9572d2092b6e1",
            "kind 77"
        );
        assert_eq!(
            hash(CRM_LEADS_SCOPED_SQL),
            "f5eb5cf73a7d5c27a51b332178d99420fb8297b3917911e887c46000d08d1967",
            "kind 78"
        );
        assert_eq!(
            hash(CRM_LEADS_DENIED_SQL),
            "0b04c38b37a30dd81c5dbbe7601195339f2a57b71b750d70f4449dd6cc27840c",
            "kind 79"
        );
        assert_eq!(
            hash(FOLLOWUPS_TRUE_SQL),
            "4882096cb39a814799e68ab1812196cdef29a834dc50641cb9648791d24cc66a",
            "kind 80"
        );
        assert_eq!(
            hash(FOLLOWUPS_PURCHASE_READ_SQL),
            "c549be46f03f6fb34342c35d0a311d0456508bcc56a51d98c41b7ac4ad1da837",
            "kind 81"
        );
        assert_eq!(
            hash(FOLLOWUPS_PURCHASE_DENY_SQL),
            "59c95be1ad0f8aa168752605cbb00e22d77382d72f29d32dbf76c6b866d8e2bc",
            "kind 82"
        );
        assert_eq!(
            hash(TRANSIT_PLAIN_SQL),
            "dd1b36a5bcafef6bad91a6ed12e28840dabdbf2414783380c38dfa6a7be1fe90",
            "kind 83"
        );
        assert_eq!(
            hash(TRANSIT_ENFORCED_SQL),
            "a4f8ec1a47477361d553f2a6a39e30c1ebf6d70d8c645f5bf5a2c073616ded17",
            "kind 84"
        );
        assert_eq!(
            hash(PROMISES_DISABLED_SQL),
            "7880425bea103a62e6c847ca3bf41341cb34b6fb0050c5ba2916e16dd0093e8e",
            "kind 85"
        );
        assert_eq!(
            hash(PROMISES_DENIED_SQL),
            "22a9c569c72c1a3322be25e410035d020c5c437b4c3b061a545a9d3a132e10e3",
            "kind 86"
        );
        assert_eq!(
            hash(PROMISES_SHADOW_SQL),
            "c698b4e455b85063e370b0af6b7af12ab804320059ff5561c34fb318ceeda40c",
            "kind 87"
        );
        assert_eq!(
            hash(PROMISES_ENFORCED_SQL),
            "383b752db42498bea407c1b9933706ef52926d03f5589dc23070a6c4effb6c76",
            "kind 88"
        );
        assert_eq!(
            hash(RFQS_DISABLED_SQL),
            "efd2d94051182bcc337751db8c1ebd994c1ebe1f5993e3654c46129c97564b82",
            "kind 89"
        );
        assert_eq!(
            hash(RFQS_DENIED_SQL),
            "f6a310f0db7e8a8601d79ac6516a060607f1ee7964413819d3189b9a5eda5799",
            "kind 90"
        );
        assert_eq!(
            hash(RFQS_SHADOW_SQL),
            "196545f1f0fb6a84b187c204931bcbfa44d18797593a76eff639c7bbc34f93e9",
            "kind 91"
        );
        assert_eq!(
            hash(RFQS_ENFORCED_SQL),
            "ee882d9d74ee5e499a05d81f985d43204157474ed90415e6ec61eb39a3d8f0f8",
            "kind 92"
        );
        assert_eq!(
            hash(BILLS_DISABLED_SQL),
            "aa3684132f5f1480e676e5d93d8a469bcc399b4f7462f190b69f3feb65f8db7f",
            "kind 93"
        );
        assert_eq!(
            hash(BILLS_DENIED_SQL),
            "6b2091e5f99859aaeaba1ff3f5ce31b87513e2e2320cfe4c5b87b220f514515c",
            "kind 94"
        );
        assert_eq!(
            hash(BILLS_SHADOW_SQL),
            "6dcfdcbdef60b60c2e52d397971a0cac609788e5f1350c03d5c6a05a257179f1",
            "kind 95"
        );
        assert_eq!(
            hash(BILLS_ENFORCED_SQL),
            "fe79eecf57d29e1e40aa36a325eee9de59b910b49509570b4734a83c16ff1685",
            "kind 96"
        );
        assert_eq!(
            hash(QUALITY_OPEN_SQL),
            "1d9fb5ce766cc41179a13a6ea85a382b549ec08f8c5956dc022acfe7bf8b66c5",
            "kind 97"
        );
        assert_eq!(
            hash(QUALITY_ENFORCED_SQL),
            "5a73d8fccd84bd2bc3207a42e0ed5f32610f57fa32e366150fbb4e440d8516d5",
            "kind 98"
        );
        assert_eq!(
            hash(BATCHES_DISABLED_SQL),
            "2114127cab5f8ccc92a16d81874abaa2f4789a4cf72b89c6f752d0cf07f0c9e5",
            "kind 99"
        );
        assert_eq!(
            hash(BATCHES_SHADOW_SQL),
            "2196512b78867255b38aaa1790020f87793013129bd982c9b0d2c250ed54bfe2",
            "kind 100"
        );
        assert_eq!(
            hash(BATCHES_ENFORCED_SQL),
            "7c618b2e7490c767faf7824520d38aa8e4feaa1bef0c1945c5dc1e3eef9f0578",
            "kind 101"
        );
        assert_eq!(
            hash(REFUNDS_DISABLED_SQL),
            "fdd8b0337e881beada69548a6dad1cb68f5a33519f7285bcbb8d8969639d638e",
            "kind 102"
        );
        assert_eq!(
            hash(REFUNDS_SHADOW_SQL),
            "a785fe01e3413dafa39f863c98a1471abbb39ff1ee7bd3615be11985ddd67318",
            "kind 103"
        );
        assert_eq!(
            hash(REFUNDS_ENFORCED_SQL),
            "399ed03e328c4fbfd669d278e535207ddd717458cad0ca24145434e78ded0634",
            "kind 104"
        );
        assert_eq!(
            hash(MAINTENANCE_TRUE_SQL),
            "bf2857a6c762d7f2aa728c8d17792c5728820e57128224e893900567ce344b39",
            "kind 105"
        );
        assert_eq!(
            hash(MAINTENANCE_FALSE_SQL),
            "72add9dfda4a7cd8cb123de7ac2b2969d908991fe2be589dd4a9dfe095573206",
            "kind 106"
        );
        assert_eq!(
            hash(MAINTENANCE_SHADOW_SQL),
            "117ae45926d30dd42e609d7fbdcbb86ac2261a79d8cf836c3ccbe2037c598eac",
            "kind 107"
        );
        assert_eq!(
            hash(MAINTENANCE_ENFORCED_SQL),
            "962436b322e02f1139c7de9a20b6b09fab721c9a4c5c85b30621b7141756fe86",
            "kind 108"
        );
        assert_eq!(
            hash(LEGAL_N_OPEN_SQL),
            "717d21928a29fd11973198ec33862b65010c97245573fd7b3af18276dbe7c3a1",
            "kind 109"
        );
        assert_eq!(
            hash(LEGAL_N_ENF_SQL),
            "3ec161dc963c3f17721fa3b9ddbd1d70fc0eb03dda22cded0e5b54d65c2b24ad",
            "kind 110"
        );
        assert_eq!(
            hash(LEGAL_N_MGR_SQL),
            "c4db728f7f5dfc4d2e45452012f9b33da25bd953e3345d0e7ac1b2ce55707ac6",
            "kind 111"
        );
        assert_eq!(
            hash(LEGAL_R_OPEN_SQL),
            "47860a8f1099241e430912827de2fae78f2e6b47fc5dd26e71157884d15c6209",
            "kind 112"
        );
        assert_eq!(
            hash(LEGAL_R_ENF_SQL),
            "483eb29ae4b17010db1f6f40d3368b5a5725b3bf2329985ce0a97f53807f3cdc",
            "kind 113"
        );
        assert_eq!(
            hash(LEGAL_R_MGR_SQL),
            "acf14d0c157f62bff7ff05b9c148153d28010abbb1434b42099def11dddbb591",
            "kind 114"
        );
        assert_eq!(
            hash(LEGAL_N_ENF_PROD_SQL),
            "aaabec18887a3a86baec8b9809580d1b0b02bf0d37eeb38b5b4008f002544ced",
            "kind 115"
        );
        assert_eq!(
            hash(LEGAL_N_MGR_PROD_SQL),
            "a81b7d2f06cf03b291159dee23fc6851fc1f56c1822c9fef448ef29d13432a68",
            "kind 116"
        );
        assert_eq!(
            hash(LEGAL_R_ENF_PROD_SQL),
            "3e2da8c44c91783e1d9a91de86c1e52109ffa92294eacf334a497652de4a1ec1",
            "kind 117"
        );
        assert_eq!(
            hash(LEGAL_R_MGR_PROD_SQL),
            "cbb2c60ad342c8297cf8cc77d822cbaf457c4b981d555344433b3e962b5c07fa",
            "kind 118"
        );
        assert_eq!(
            hash(LEGAL_N_ENG_SQL),
            "108dbfd5f55ed62d0b62dcfcd3fbe9fcb04b8c6894fadee87fed54f9008b8386",
            "kind 119"
        );
        assert_eq!(
            hash(LEGAL_R_ENG_SQL),
            "f6688f329327d75cb09cf6915529d7bef6886e804a07fc3d4759dadf2a390a0a",
            "kind 120"
        );
        assert_eq!(
            hash(ROSTER_SHIFTS_OPEN_SQL),
            "7c8168f07d2eeb07cee08ef61d427d5f0557333d7a709cab5e2fdbca137d08e1",
            "kind 121"
        );
        assert_eq!(
            hash(ROSTER_SHIFTS_ENFORCED_SQL),
            "d4010bb16e076c77a23afdb68f150bf9bed34bdb7f3d6109a142adaaa1e81172",
            "kind 122"
        );
        assert_eq!(
            hash(ROSTER_ASSIGNMENTS_OPEN_SQL),
            "b6530feb8ce8f4bc0c72387e1004e0c806f1756ccfd8e40844dfe533c048f8a8",
            "kind 123"
        );
        assert_eq!(
            hash(ROSTER_ASSIGNMENTS_ENFORCED_SQL),
            "2eafba39b24735fec63789550fa0b2332069935963b8a2e13203661bc98cdd35",
            "kind 124"
        );
        assert_eq!(
            hash(LEAVE_ROWS_OPEN_SQL),
            "948a99c249c3746f2187ee1de7763ce21f5d0ea075bd6ead3064514b86d8d6fc",
            "kind 125"
        );
        assert_eq!(
            hash(LEAVE_ROWS_ENFORCED_SQL),
            "66fd4f508f5ff6f512f58b098cd58c315331048cef1ae71c3e64e9499d2d93b9",
            "kind 126"
        );
        assert_eq!(
            hash(HOLIDAYS_OPEN_SQL),
            "16e46f01703c4e036e1dc8ca853b3e57fcb46b09770c02644d2f3777e82088df",
            "kind 127"
        );
        assert_eq!(
            hash(HOLIDAYS_ENFORCED_SQL),
            "e7fe1a75b2e5f9711c7285e720b8403eda6f0b497f4d7c63e999a58a62569624",
            "kind 128"
        );
        assert_eq!(
            hash(APPOINTMENT_CANDIDATES_SQL),
            "d6c5f523d29aefbf566e6d80bf3827d5de0e2d4e9b1e395a4fccfaedf5788265",
            "kind 129"
        );
        assert_eq!(
            hash(ATTENDEE_ROWS_SQL),
            "2291bea94a779bee303217b13d61a76f42d9c5ec27f81edca1b5b9c7a87e467d",
            "kind 130"
        );
        assert_eq!(
            hash(SERIES_BATCH_SQL),
            "46ae301749a20a402fc7dfc7560f0007a805bace47c5df793e1280aafec2d336",
            "kind 131"
        );
        assert_eq!(
            hash(CONFLICT_PARTICIPANT_SQL),
            "613db35276b9d29e8ab019c00ad5b4b72381621d7543fe8266eebebfa6e487c1",
            "kind 132"
        );
        assert_eq!(
            hash(CONFLICT_ATTENDEE_SQL),
            "fa8e749772b2dc348cf49b54bbb5d4f06a4802ef132e8e49fe7aafc41ae52a31",
            "kind 133"
        );
        assert_eq!(
            hash(ANNOUNCEMENT_CANDIDATES_SQL),
            "dd8aac8bb80605a577e0e3bfcaae1d076b7c163d5f83fdb30926c1db19d4b8a7",
            "kind 134"
        );
        assert_eq!(
            hash(LIFECYCLE_TASKS_SQL),
            "3bea305614d12ed2ef4a7cbc7e75f8c8baf8aeea312b64bdfb05210fc422a246",
            "kind 135"
        );
        assert_eq!(
            hash(LIFECYCLE_CASES_SQL),
            "ecf88b7f2489ac19187c218bfaec39f2e499ba7e100f357aa61c939bc9f90632",
            "kind 136"
        );
        assert_eq!(
            hash(ACTIVE_RECIPIENTS_SQL),
            "a79ec3b90caa6d0bd24d80c443f9349b0de4e00b674dbd3f99a461458d3e497b",
            "kind 137"
        );
        assert_eq!(
            hash(AVAILABILITY_SOURCES_HEAD_SQL),
            "81c3a94f1900fcb5797c80272608478b7ce6f65588372ea85bcb2699dcc8b763",
            "kind 138"
        );
        assert_eq!(
            hash(AVAILABILITY_LEAVE_DAYS_TEMPLATE_SQL),
            "106b286a893cce50b7d39c56aaaee1ff31361b9c75f145b31e9b95116c43a10e",
            "kind 139"
        );
        assert_eq!(
            hash(INSTANT_LOCAL_SQL),
            "f6b3156bb0ba2cb7c4d2ada6f5b1c7fb378d55251bd623f385595a54631d7cd8",
            "kind 140"
        );
    }

    #[test]
    fn oc222_arities_and_variable_kinds() {
        assert_eq!(arity(READ_70), Some(4));
        assert_eq!(arity(READ_75), Some(20));
        assert_eq!(arity(READ_85), Some(17));
        assert_eq!(arity(READ_87), Some(25));
        assert_eq!(arity(READ_97), Some(14));
        assert_eq!(arity(READ_105), Some(16));
        assert_eq!(arity(READ_107), Some(32));
        assert_eq!(arity(READ_119), Some(15));
        assert_eq!(arity(READ_129), Some(20));
        assert_eq!(arity(READ_134), Some(10));
        assert_eq!(arity(READ_140), Some(2));
        assert!(arity(READ_138).is_none());
        assert!(validate(READ_138, 3).is_ok());
        assert!(validate(READ_138, 2).is_err());
        assert!(validate(READ_139, 4).is_ok());
        assert!(validate(READ_139, 3).is_err());
        assert!(availability_sources_sql(2).ends_with("IN ($3,$4)"));
        assert!(availability_leave_days_sql(2).contains("IN ($2,$3)"));
        assert!(availability_leave_days_sql(2).contains("BETWEEN $4::date AND $5::date"));
        let mut eng_values = vec![json!("x"); 15];
        eng_values[13] = json!("enf");
        eng_values[14] = json!("TRUE");
        let (sql, binds) = eng_render(LEGAL_N_ENG_SQL, &eng_values).unwrap();
        assert_eq!(binds.len(), 13);
        assert!(!sql.contains("__ENG_SCHEDULED__"));
        assert!(eng_render(LEGAL_N_ENG_SQL, &vec![json!("x"); 14]).is_err());
    }
}
