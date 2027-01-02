//! Calendar read service over the allow-listed `wp_cal_read_*` PostgreSQL
//! facts.
//!
//! The service is bound to one Holding connection and one verified actor,
//! mirroring the Work Projection read-tail port
//! (`modules/work-projection/server/src/application/calendar_read_tail.rs`):
//! every method executes exactly one allow-listed kind through
//! [`CalendarReadPort::execute_calendar_read`] and returns
//! the row shape the retained TypeScript facts already consume. No SQL, no
//! pool and no session resolution live here.
//!
//! [`CalendarService::read`] is the dispatch the calendar HTTP backend
//! consumes: it invokes the adapter-supplied connection-scoped read
//! dispatch exactly once over this service's connection, actor and
//! clock (OC328, OC167 §3.2). Transport validation (query schema,
//! availability bounds, hierarchy page bounds) already happened in
//! the calendar HTTP adapter; access computation, the 17 layer
//! list reads, purchase-controls filtering and
//! `canonicalDestinationLinks` rewriting stay with that supplied
//! dispatch, which keeps pool and transaction ownership in the
//! backend. Slice 1 announcement writes dispatch in this service
//! (`write_announcement`), as do the Slice 2 invitation responses
//! (`write_appointment_invitation`), the Slice 3 appointment
//! lifecycle (`write_appointment_lifecycle`) and the Slice 4
//! preparation tasks (`write_task`) plus roster shift reschedules
//! (`write_shift_reschedule`, delegated to the bound
//! [`CalendarTaskPorts`] roster seam). Every other write stays
//! with the retained TypeScript `calendarCommand` handler.
use crate::domain::calendar_command::{
    AnnouncementStatus, AppointmentSaveInput, AppointmentScope, CalendarCommandKind,
    CalendarCommandReceipt,
    ChangeScope, ClearanceReference, TaskCompletionStatus,
};
use crate::domain::calendar_recurrence::{
    RecurrenceRule, days_from_civil, occurrence_key_matches, occurrence_ordinal,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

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

#[derive(Clone, Copy, Debug)]
pub struct CalendarReadCommand<'a> {
    pub kind: &'a str,
    pub values: &'a [Value],
    pub company_id: &'a str,
}

/// One organization node row for the retained calendar access scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub branch_id: Option<String>,
}

/// One eligible-person row (`eligiblePerson`): the active engagement
/// and account for a person id in the actor's Company.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EligiblePerson {
    pub person_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Retained `write57` history row. The retained writer mints a random
/// UUID; the native id is instead derived from the command key so a
/// retried transaction attempt cannot mint a second row for one
/// command (the table key is TEXT and unique per company/source/
/// record/version, and the receipt replay returns before this write).
pub(crate) struct HistoryInsert<'a> {
    pub(crate) key: &'a str,
    pub(crate) company_id: &'a str,
    pub(crate) source: &'a str,
    pub(crate) record_id: &'a str,
    pub(crate) action: &'a str,
    pub(crate) actor_id: &'a str,
    pub(crate) version: i64,
    pub(crate) now: i64,
}

pub(crate) struct StoredReceipt {
    pub request_hash: String,
    pub result_json: String,
}

/// One preparation-task row (`people_payroll_rd_calendar_task_row`):
/// the `taskCommand` guards and branches consume only these members.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparationTaskRow {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
    pub privileged: bool,
    pub assignee_id: Option<String>,
    pub clearance_type: Option<String>,
    pub title: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Transport-validated `calendarData` query. `date: None` keeps the retained
/// schema default (today at the backend clock); `layers` is the validated
/// selection (canonical filtering stays with the backend service).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarQueryInput {
    pub date: Option<String>,
    pub view: String,
    pub hierarchy: String,
    pub mode: Option<String>,
    pub preset: Option<String>,
    pub person: Option<String>,
    pub node: Option<String>,
    pub search: String,
    pub layers: Vec<String>,
    pub timezone: String,
    pub cursor: i64,
    pub limit: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarReadKind {
    Data(Box<CalendarQueryInput>),
    Availability {
        user_ids: Vec<String>,
        from: i64,
        to: i64,
    },
    Hierarchy {
        cursor: i64,
        search: String,
        limit: i64,
    },
    PublishedAnnouncements,
}

/// The backend returns the retained service value verbatim (the `data`
/// member of the TS `{data}` envelope): `CalendarData`, the availability
/// `{intervals, from, to}`, `CalendarHierarchy`, or the published
/// `{items, sources}` object.
#[derive(Clone)]
pub enum CalendarHttpReadReply {
    Data(Value),
    Availability(Value),
    Hierarchy(Value),
    PublishedAnnouncements(Value),
}

pub enum CalendarStoreError {
    Business(BusinessError),
    Unavailable,
}

pub type CalendarReadPortFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub type CalendarWritePortFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, CalendarStoreError>> + Send + 'a>>;

pub trait CalendarReadPort: Send + Sync {
    fn execute_calendar_read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        command: &'a CalendarReadCommand<'a>,
    ) -> CalendarReadPortFuture<'a>;
}

pub trait CalendarWritePort: Send + Sync {
    fn absence_witness<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_ids: &'a [String],
        ends_at: i64,
        timezone: &'a str,
        starts_at: i64,
    ) -> CalendarWritePortFuture<'a, bool>;

    fn active_recipient_ids<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_ids: &'a [String],
        now: i64,
    ) -> CalendarWritePortFuture<'a, Vec<String>>;

    fn actor_staff_persons<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, Vec<String>>;

    fn announcement_dates<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        start_date: &'a str,
        end_date: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn announcement_status<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        status: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn announcement_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        title: &'a str,
        content: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        status: &'a str,
        version: i64,
        created_by: &'a str,
        created_at: i64,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn appointment_clone<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        new_id: &'a str,
        starts_at: i64,
        ends_at: i64,
        timezone: &'a str,
        now: i64,
        all_day: bool,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
        source_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn appointment_status_write<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        status: &'a str,
        now: i64,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn appointment_update<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        starts_at: i64,
        ends_at: i64,
        timezone: &'a str,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
        now: i64,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn appointment_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        organizer_person_id: Option<&'a str>,
        title: &'a str,
        description: &'a str,
        starts_at: i64,
        ends_at: i64,
        timezone: &'a str,
        location: &'a str,
        meeting_url: &'a str,
        private: bool,
        guests_json: &'a str,
        version: i64,
        created_by: &'a str,
        created_at: i64,
        now: i64,
        all_day: bool,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn appointment_version_bump<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        now: i64,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn attendee_clone<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        new_id: &'a str,
        source_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn attendee_conflict<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        exclude_id: &'a str,
        ends_at: i64,
        starts_at: i64,
        user_ids: &'a [String],
    ) -> CalendarWritePortFuture<'a, bool>;

    fn attendee_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn attendee_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
        person_id: Option<&'a str>,
        attendance: &'a str,
        response: &'a str,
        reminder_minutes: Option<i64>,
        response_at: Option<i64>,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn attendee_reminder_update<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        minutes: Option<i64>,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<String>>;

    fn attendee_response_update<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        response: &'a str,
        now: i64,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn command_authority_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, bool>;

    fn eligible_persons<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        now: i64,
        person_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Vec<EligiblePerson>>;

    fn history_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        insert: HistoryInsert<'a>,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn occurrence_exception_cancel<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        occurrence_key: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn occurrence_exception_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        occurrence_key: &'a str,
        start_local: &'a str,
        end_local: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn occurrence_response_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        occurrence_key: &'a str,
        user_id: &'a str,
        response: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn participant_clone<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        new_id: &'a str,
        source_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn participant_conflict<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        exclude_id: &'a str,
        ends_at: i64,
        starts_at: i64,
        person_ids: &'a [String],
    ) -> CalendarWritePortFuture<'a, bool>;

    fn participant_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn participant_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        person_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn person_id_by_user<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<String>>;

    fn prep_task_complete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        status: &'a str,
        reason: &'a str,
        references_json: &'a str,
        completed_by: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn prep_task_reschedule<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        due_date: Option<&'a str>,
        assignee_id: Option<&'a str>,
        responsibility: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn publish_calendar_notice<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        event_key: &'a str,
        source_id: &'a str,
        source_version: i64,
        actor_user_id: &'a str,
        preview: &'a str,
        recipient_ids: &'a [String],
        source_type: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn reminder_delivery_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn replay_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<StoredReceipt>>;

    fn role_allows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        role: Option<&'a str>,
        company_id: &'a str,
        permission: &'a str,
    ) -> CalendarWritePortFuture<'a, bool>;

    fn same_person<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        assignee_id: Option<&'a str>,
        user_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, bool>;

    fn series_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn series_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
        frequency: &'a str,
        interval_count: i64,
        weekdays: &'a str,
        end_kind: &'a str,
        occurrence_count: Option<i64>,
        until_date: Option<&'a str>,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn series_until<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        until_date: &'a str,
        appointment_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn series_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
        frequency: &'a str,
        interval_count: i64,
        weekdays: &'a str,
        end_kind: &'a str,
        occurrence_count: Option<i64>,
        until_date: Option<&'a str>,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn task_assignee<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<(Option<String>, String)>>;

    fn task_row<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<PreparationTaskRow>>;

    fn unlinked_user_person<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<String>>;

    fn write_command_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
        operation: &'a str,
        actor_id: &'a str,
        assignment_id: &'a str,
        request_hash: &'a str,
        record_id: &'a str,
        result_json: &'a str,
        authority_json: &'a str,
        version: i64,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()>;

    fn organization_nodes<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Vec<CalendarNode>>;
}

/// Verified work actor the calendar reads and Slice 1/2 writes are
/// scoped to. `branch_id` / `department_id` are the selected
/// workspace lineage (the access root is department, else branch, else
/// company); the HTTP header actor port cannot supply them and leaves
/// both `None`, and likewise leaves the IAM authority facts `None` /
/// empty, so a header-resolved actor cannot pass the manual purchase
/// boundary's currentness plans. The session-backed port supplies the
/// full fact set from the verified `AuthorizedWorkContext`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CalendarActor {
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Selected assignment identity (`WorkContext.assignmentId`).
    pub assignment_id: Option<String>,
    /// Selected role (`WorkContext.role`).
    pub role: Option<String>,
    /// `authority.assignmentVersion` when the actor carries verified
    /// authority facts.
    pub assignment_version: Option<i64>,
    /// `iam.roleRevision` snapshot.
    pub role_revision: Option<i64>,
    /// `iam.identityVersion` snapshot.
    pub identity_version: Option<i64>,
    /// `iam.emergencyUntil` snapshot.
    pub emergency_until: Option<i64>,
    /// `authority.sessionId` when authority facts are present.
    pub session_id: Option<String>,
    /// `authority.revision` when authority facts are present.
    pub revision: Option<i64>,
    /// Effective permission snapshot (`iam.permissions`).
    pub permissions: Vec<String>,
    /// Retained beta-workspace gate fact.
    pub beta: bool,
    /// Whether the actor carries verified authority facts, selecting
    /// the `WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT` plan over the plain
    /// scope plan in the purchase boundary.
    pub authority: bool,
    /// `iam.hrAppointmentVersion` snapshot (Slice 2 reminder capture).
    pub hr_appointment_version: Option<i64>,
    /// Registered Holding id, when the actor port proves one.
    pub holding_id: Option<String>,
    /// Verified selected-context expiry (epoch ms) when the actor
    /// port proves one; never synthesized (header port leaves `None`).
    pub expires_at: Option<i64>,
    /// Holding slug stamped by the session port (its own registered
    /// slug); omitted by ports that cannot prove one.
    pub holding_slug: Option<String>,
    /// Holding name snapshot member; no current port proves one.
    pub holding_name: Option<String>,
    /// Reminder-snapshot `name` member; no current port proves one.
    pub snapshot_name: Option<String>,
    /// Reminder-snapshot `email` member; no current port proves one.
    pub snapshot_email: Option<String>,
    /// Reminder-snapshot `scope` object as serialized JSON text; no
    /// current port proves one.
    pub snapshot_scope_json: Option<String>,
    /// Selected assignment scope kind (`holding`/`branch`/`department`).
    pub assignment_scope: Option<String>,
    /// Reminder-snapshot `inherited` member; no current port proves one.
    pub snapshot_inherited: Option<bool>,
    /// Enabled module ids (`WorkContext.modules`).
    pub modules: Vec<String>,
}

impl CalendarActor {
    pub fn valid(&self) -> bool {
        !self.company_id.is_empty() && !self.user_id.is_empty()
    }

    /// Retained `hasPermission` for the Slice 1/3/4 permissions: the
    /// snapshot list when present, else the catalogued built-in roles
    /// for `calendar.announcements.publish` and
    /// `calendar.appointments.manage` (`holding_owner`, `hr_admin`,
    /// `people_manager`, `operations_manager` — the same live catalog
    /// role set for both), `iam.directory.manage` (`holding_owner`,
    /// `it_admin`, holding scope only) and `organization.manage`
    /// (`holding_owner`, `hr_admin`) for the Slice 4 task gates. The
    /// database `iam_role_allows` half still gates every command.
    pub fn has_permission(&self, permission: &str) -> bool {
        if self.permissions.contains(&permission.to_owned()) {
            return true;
        }
        if !self.permissions.is_empty() {
            return false;
        }
        let role = self.role.as_deref();
        match permission {
            "calendar.announcements.publish" | "calendar.appointments.manage" => matches!(
                role,
                Some("holding_owner" | "hr_admin" | "people_manager" | "operations_manager")
            ),
            "iam.directory.manage" => {
                matches!(role, Some("holding_owner" | "it_admin"))
                    && self.assignment_scope.as_deref().is_none_or(|scope| scope == "holding")
            }
            "organization.manage" => matches!(role, Some("holding_owner" | "hr_admin")),
            _ => false,
        }
    }
}

/// Fail-closed code for a write whose owner facts are not bound.
/// Mirrors the read service's `CALENDAR_DATA_UNAVAILABLE` discipline.
pub fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CALENDAR_COMMAND_UNAVAILABLE",
        "The native calendar command is not available.",
    )
}

fn write_err(error: CalendarStoreError) -> BusinessError {
    match error {
        CalendarStoreError::Business(business) => business,
        CalendarStoreError::Unavailable => command_unavailable(),
    }
}

/// Retained `fail()` default: 403 `CALENDAR_FORBIDDEN`.
fn forbidden(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "CALENDAR_FORBIDDEN", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn not_found(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", message)
}

fn invalid_action() -> BusinessError {
    BusinessError::invalid(
        "INVALID_CALENDAR_ACTION",
        "Use an action for this calendar resource.",
    )
}

/// Retained dispatch invitation gate (`INVITATION_UNAVAILABLE`, 403).
fn invitation_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVITATION_UNAVAILABLE",
        "This invitation is unavailable.",
    )
}

fn occurrence_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "OCCURRENCE_NOT_FOUND",
        "This occurrence is unavailable.",
    )
}

/// Retained `expected(actual, supplied)`: an absent supplied version
/// never equals the stored version.
fn expected(actual: i64, supplied: Option<i64>) -> Result<(), BusinessError> {
    if Some(actual) == supplied {
        Ok(())
    } else {
        Err(conflict(
            "VERSION_CONFLICT",
            "This record changed. Refresh before trying again.",
        ))
    }
}

/// Retained Company-IT authority fact (`it` in `taskCommand`):
/// directory-manage permission with no selected branch or
/// department workspace.
fn company_it(actor: &CalendarActor) -> bool {
    actor.has_permission("iam.directory.manage")
        && actor.branch_id.is_none()
        && actor.department_id.is_none()
}

/// Organization scope for one actor: the retained node list plus the
/// descendant scope ids of the selected workspace root, and the
/// actor's single active-staff person id when exactly one engagement
/// resolves (the retained `staff` fact, of which the lifecycle arms
/// consume only `person_id`). The Slice 2 invitation arms run
/// `access()` for its beta/node-limit gates and use nothing else.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarAccess {
    pub nodes: Vec<CalendarNode>,
    pub scope_ids: Vec<String>,
    pub staff_person_id: Option<String>,
}

/// Retained `descendants(nodes, root)` from
/// `domain/calendar/access.ts`, insertion order preserved.
pub fn descendants(nodes: &[CalendarNode], root: &str) -> Vec<String> {
    let mut found: Vec<String> = vec![root.to_owned()];
    loop {
        let before = found.len();
        for node in nodes {
            if let Some(parent) = &node.parent_id
                && found.contains(parent)
                && !found.contains(&node.id)
            {
                found.push(node.id.clone());
            }
        }
        if found.len() == before {
            break;
        }
    }
    found
}

/// Retained `withinScope`: the record placement resolves to a node in
/// the actor's scope ids (department, else branch, else company).
pub fn within_scope(access: &CalendarAccess, company_id: &str, branch: Option<&str>, department: Option<&str>) -> bool {
    let target = department.or(branch).unwrap_or(company_id);
    access.scope_ids.iter().any(|id| id == target)
}

fn json_text(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The retained receipt fingerprint: SHA-256 over the
/// `JSON.stringify` of `{actor, assignment, role, authority, company,
/// branch, department, operation, recordId, input}`, with absent
/// members omitted exactly as `JSON.stringify` drops `undefined`.
fn command_fingerprint(actor: &CalendarActor, operation: &str, record_id: &str, kind: &CalendarCommandKind) -> String {
    let mut fields = vec![format!("\"actor\":{}", json_text(&actor.user_id))];
    if let Some(assignment) = &actor.assignment_id {
        fields.push(format!("\"assignment\":{}", json_text(assignment)));
    }
    if let Some(role) = &actor.role {
        fields.push(format!("\"role\":{}", json_text(role)));
    }
    if actor.authority {
        let mut authority = Vec::new();
        if let Some(session) = &actor.session_id {
            authority.push(format!("\"sessionId\":{}", json_text(session)));
        }
        if let Some(revision) = actor.revision {
            authority.push(format!("\"revision\":{revision}"));
        }
        if let Some(version) = actor.assignment_version {
            authority.push(format!("\"assignmentVersion\":{version}"));
        }
        fields.push(format!("\"authority\":{{{}}}", authority.join(",")));
    }
    fields.push(format!("\"company\":{}", json_text(&actor.company_id)));
    if let Some(branch) = &actor.branch_id {
        fields.push(format!("\"branch\":{}", json_text(branch)));
    }
    if let Some(department) = &actor.department_id {
        fields.push(format!("\"department\":{}", json_text(department)));
    }
    fields.push(format!("\"operation\":{}", json_text(operation)));
    fields.push(format!("\"recordId\":{}", json_text(record_id)));
    fields.push(format!("\"input\":{}", kind.fingerprint_input_json()));
    let source = format!("{{{}}}", fields.join(","));
    Sha256::digest(source.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The retained `authority_json` receipt member:
/// `{role, assignmentId, iam, ...authority, companyId, branchId,
/// departmentId}` with absent members omitted.
fn authority_json(actor: &CalendarActor) -> String {
    let mut fields = Vec::new();
    if let Some(role) = &actor.role {
        fields.push(format!("\"role\":{}", json_text(role)));
    }
    if let Some(assignment) = &actor.assignment_id {
        fields.push(format!("\"assignmentId\":{}", json_text(assignment)));
    }
    let mut iam = Vec::new();
    if let Some(identity) = actor.identity_version {
        iam.push(format!("\"identityVersion\":{identity}"));
    }
    if let Some(revision) = actor.role_revision {
        iam.push(format!("\"roleRevision\":{revision}"));
    }
    if let Some(emergency) = actor.emergency_until {
        iam.push(format!("\"emergencyUntil\":{emergency}"));
    }
    if !iam.is_empty() {
        fields.push(format!("\"iam\":{{{}}}", iam.join(",")));
    }
    if actor.authority {
        if let Some(session) = &actor.session_id {
            fields.push(format!("\"sessionId\":{}", json_text(session)));
        }
        if let Some(revision) = actor.revision {
            fields.push(format!("\"revision\":{revision}"));
        }
        if let Some(version) = actor.assignment_version {
            fields.push(format!("\"assignmentVersion\":{version}"));
        }
    }
    fields.push(format!("\"companyId\":{}", json_text(&actor.company_id)));
    if let Some(branch) = &actor.branch_id {
        fields.push(format!("\"branchId\":{}", json_text(branch)));
    }
    if let Some(department) = &actor.department_id {
        fields.push(format!("\"departmentId\":{}", json_text(department)));
    }
    format!("{{{}}}", fields.join(","))
}

/// The native reader cannot yet prove a read kind (layer list facts are not
/// ported as `wp_cal_read_*` kinds). Fails closed 503, never partial data.
pub fn data_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CALENDAR_DATA_UNAVAILABLE",
        "The native calendar reader is not available.",
    )
}

fn invalid_row() -> BusinessError {
    BusinessError::invalid(
        "WORK_CALENDAR_READ_INVALID",
        "The native calendar read returned an unexpected row.",
    )
}

const BANGKOK_OFFSET_MS: i64 = 7 * 3_600_000;
const DAY_MS: i64 = 86_400_000;

/// Retained `calendarTodayAt(now, "Asia/Bangkok")` default: the Bangkok
/// calendar date (`YYYY-MM-DD`) for an epoch-ms instant. Asia/Bangkok is a
/// fixed UTC+07:00 zone in the modern tz database, so the conversion is a
/// pure offset plus civil-date arithmetic (no tz lookup to drift).
pub fn bangkok_today(now_ms: i64) -> String {
    let days = now_ms.saturating_add(BANGKOK_OFFSET_MS).div_euclid(DAY_MS);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days since 1970-01-01 to a proleptic Gregorian `(year, month, day)`
/// (Howard Hinnant's `civil_from_days`, euclidean division throughout).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

/// Retained roster `addDays(date, delta)` on an ISO calendar date
/// (proleptic Gregorian civil arithmetic, no timezone shift).
fn add_days(date: &str, delta: i64) -> String {
    let year: i64 = date[0..4].parse().unwrap_or(1970);
    let month: u32 = date[5..7].parse().unwrap_or(1);
    let day: u32 = date[8..10].parse().unwrap_or(1);
    let (next_year, next_month, next_day) =
        civil_from_days(days_from_civil(year, month, day) + delta);
    format!("{next_year:04}-{next_month:02}-{next_day:02}")
}

/// Dedupe keeping first-seen order (the retained JS `Set` spread).
fn dedup_nonempty(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for value in values {
        if !found.contains(&value) {
            found.push(value);
        }
    }
    found
}

fn row_version(row: &Value) -> Result<i64, BusinessError> {
    row.get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| BusinessError::invalid(
            "WORK_CALENDAR_READ_INVALID",
            "The native calendar read returned an unexpected row.",
        ))
}

fn row_status_text(row: &Value) -> Result<&str, BusinessError> {
    row.get("status")
        .and_then(Value::as_str)
        .ok_or_else(|| BusinessError::invalid(
            "WORK_CALENDAR_READ_INVALID",
            "The native calendar read returned an unexpected row.",
        ))
}

fn announcement_status_text(row: &Value) -> Result<&str, BusinessError> {
    row_status_text(row)
}

/// Naive UTC `YYYY-MM-DD HH:MM:SS` rendering of an epoch-ms instant,
/// for the `wp_cal_read_01` local-time binds.
fn utc_timestamp_text(epoch_ms: i64) -> String {
    let days = epoch_ms.div_euclid(DAY_MS);
    let remainder = epoch_ms.rem_euclid(DAY_MS);
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600_000;
    let minute = (remainder % 3_600_000) / 60_000;
    let second = (remainder % 60_000) / 1000;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Future returned by one connection-scoped calendar read dispatch.
pub type CalendarReadFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CalendarHttpReadReply, BusinessError>> + Send + 'a>>;

/// Future returned by one Slice 4 owner-port call.
pub type CalendarTaskPortFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The preparation-task facts the Slice 4 owner ports consume
/// (the retained `taskCommand` row, without placement fields the
/// service has already enforced).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarTaskView {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
    pub privileged: bool,
    pub assignee_id: Option<String>,
    pub clearance_type: Option<String>,
    pub title: String,
}

impl From<&PreparationTaskRow> for CalendarTaskView {
    fn from(row: &PreparationTaskRow) -> Self {
        Self {
            id: row.id.clone(),
            kind: row.kind.clone(),
            status: row.status.clone(),
            version: row.version,
            privileged: row.privileged,
            assignee_id: row.assignee_id.clone(),
            clearance_type: row.clearance_type.clone(),
            title: row.title.clone(),
        }
    }
}

/// One validated `shift.reschedule` input for the roster seam.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarShiftReschedule {
    pub id: String,
    pub expected_version: i64,
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    pub reason: String,
}

/// Cross-owner ports the Slice 4 task branches delegate to: the
/// people-payroll retirement-clearance gates and attachment binding
/// (`requireClearancePlan`, `requireClearanceCompletion`,
/// `prepareAttachmentBinding`, the `write9` retirement notice) and
/// the roster reschedule (`rescheduleRosterShift`). No Rust port
/// trait exists in-tree for these owners (OC514 §5.2), so this is
/// the smallest seam: composition binds an implementation over the
/// same Holding connection; unbound, clearance branches and shift
/// reschedules fail closed `CALENDAR_COMMAND_UNAVAILABLE` before
/// any write, while non-clearance task branches run owner-local.
pub trait CalendarTaskPorts: Send + Sync {
    fn clearance_plan<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        assignee_id: Option<&'a str>,
    ) -> CalendarTaskPortFuture<'a, ()>;

    fn clearance_completion<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        status: TaskCompletionStatus,
        reason: &'a str,
        references: &'a [ClearanceReference],
    ) -> CalendarTaskPortFuture<'a, ()>;

    fn bind_clearance_attachments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        attachment_set_ids: &'a [String],
        command_id: &'a str,
    ) -> CalendarTaskPortFuture<'a, ()>;

    /// Retained `write9`: the retirement-clearance assignment notice
    /// for a newly assigned clearance task.
    #[allow(clippy::too_many_arguments)]
    fn retirement_notice<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        assignee_id: &'a str,
        new_version: i64,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()>;

    fn reschedule_roster_shift<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        shift: &'a CalendarShiftReschedule,
    ) -> CalendarTaskPortFuture<'a, CalendarCommandReceipt>;
}

/// Scoped calendar reads bound to one transaction, one actor and one clock.
pub struct CalendarService<'a> {
    connection: &'a mut PgConnection,
    actor: CalendarActor,
    clock: Arc<dyn Clock + Send + Sync>,
    task_ports: Option<Arc<dyn CalendarTaskPorts>>,
    read_port: Option<Arc<dyn CalendarReadPort>>,
    write_port: Option<Arc<dyn CalendarWritePort>>,
}

struct CalendarNotice<'a> {
    appointment_id: &'a str,
    version: i64,
    kind: &'a str,
    preview: &'a str,
    users: &'a [String],
    source_type: &'a str,
    now: i64,
}

impl<'a> CalendarService<'a> {
    pub fn new(
        connection: &'a mut PgConnection,
        actor: CalendarActor,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            connection,
            actor,
            clock,
            task_ports: None,
            read_port: None,
            write_port: None,
        }
    }

    /// Bind the Slice 4 owner ports (clearance, attachment binding,
    /// roster). Unbound services fail those branches closed.
    pub fn with_task_ports(mut self, ports: Arc<dyn CalendarTaskPorts>) -> Self {
        self.task_ports = Some(ports);
        self
    }

    pub fn with_ports(
        mut self,
        read_port: Arc<dyn CalendarReadPort>,
        write_port: Arc<dyn CalendarWritePort>,
    ) -> Self {
        self.read_port = Some(read_port);
        self.write_port = Some(write_port);
        self
    }

    pub fn actor(&self) -> &CalendarActor {
        &self.actor
    }

    /// Retained Bangkok today default for `date: None` queries and the
    /// published-announcements day, at the service clock.
    pub fn today(&self) -> String {
        bangkok_today(self.clock.now().get())
    }

    /// Backend dispatch for one transport-validated read kind. The
    /// caller owns the pool and the transaction and supplies the
    /// connection-scoped dispatch over the `wp_cal_read_*` layer kinds;
    /// this service invokes it exactly once over its own connection,
    /// actor and clock, so the HTTP path dispatches through the
    /// service instead of bypassing it (OC328, OC167 §3.2). With no
    /// dispatch supplied there is no call to make and no row is read.
    pub async fn read<F>(
        &mut self,
        kind: CalendarReadKind,
        dispatch: F,
    ) -> Result<CalendarHttpReadReply, BusinessError>
    where
        F: FnOnce(
                &mut PgConnection,
                CalendarActor,
                CalendarReadKind,
                Arc<dyn Clock + Send + Sync>,
            ) -> CalendarReadFuture<'_>
            + Send,
    {
        dispatch(
            &mut *self.connection,
            self.actor.clone(),
            kind,
            self.clock.clone(),
        )
        .await
    }

    async fn read_kind(
        &mut self,
        kind: &'static str,
        values: Vec<Value>,
    ) -> Result<Value, BusinessError> {
        let command = CalendarReadCommand {
            kind,
            values: &values,
            company_id: &self.actor.company_id,
        };
        self.read_port
            .clone()
            .ok_or_else(data_unavailable)?
            .execute_calendar_read(&mut *self.connection, &command)
            .await
    }

    /// Retained organization scope for this actor (nodes + descendant
    /// scope ids + single active-staff person). The beta gate fires
    /// first, then the staff read (`STAFF_LINK_REQUIRED` degrades to
    /// a null staff fact, as retained), then the 5000-node calendar
    /// limit, exactly as in `calendarAccess`.
    pub async fn access(&mut self) -> Result<CalendarAccess, BusinessError> {
        if self.actor.beta {
            return Err(forbidden("Calendar is unavailable in this workspace."));
        }
        let staff_persons = self.write_port.clone().ok_or_else(command_unavailable)?.actor_staff_persons(&mut *self.connection,
            &self.actor.company_id,
            &self.actor.user_id,
            self.clock.now().get(),
        )
        .await
        .map_err(write_err)?;
        let staff_person_id = if staff_persons.len() == 1 {
            staff_persons.into_iter().next()
        } else {
            None
        };
        let nodes =
            self.write_port.clone().ok_or_else(command_unavailable)?.organization_nodes(&mut *self.connection, &self.actor.company_id)
                .await
                .map_err(write_err)?;
        if nodes.len() > 5000 {
            return Err(BusinessError::invalid(
                "CALENDAR_LIMIT",
                "This organization exceeds the calendar navigation limit.",
            ));
        }
        let root = self
            .actor
            .department_id
            .as_deref()
            .or(self.actor.branch_id.as_deref())
            .unwrap_or(&self.actor.company_id);
        let scope_ids = descendants(&nodes, root);
        Ok(CalendarAccess {
            nodes,
            scope_ids,
            staff_person_id,
        })
    }

    /// Retained `requirePlacement`: the record's placement must land
    /// inside the selected workspace scope.
    pub fn require_placement(
        access: &CalendarAccess,
        company_id: &str,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> Result<(), BusinessError> {
        if within_scope(access, company_id, branch, department) {
            Ok(())
        } else {
            Err(forbidden("This record is outside the selected workspace."))
        }
    }

    /// Retained `needPermission`: snapshot permission plus the current
    /// database role check, else 403 `PERMISSION_REQUIRED`.
    pub async fn need_permission(&mut self, permission: &str) -> Result<(), BusinessError> {
        let denied = || {
            BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role cannot perform this action.",
            )
        };
        if !self.actor.has_permission(permission) {
            return Err(denied());
        }
        let allowed = self.write_port.clone().ok_or_else(command_unavailable)?.role_allows(&mut *self.connection,
            self.actor.role.as_deref(),
            &self.actor.company_id,
            permission,
        )
        .await
        .map_err(write_err)?;
        if allowed {
            Ok(())
        } else {
            Err(denied())
        }
    }

    /// One announcement row by id (`wp_cal_read_23` / `wp_cal_read_53`,
    /// the retained reschedule/status and save reads share one SQL
    /// shape), or `None` outside the actor's Company.
    pub async fn announcement_row(
        &mut self,
        announcement_id: &str,
        read_kind: &'static str,
    ) -> Result<Option<Value>, BusinessError> {
        let result = self
            .read_kind(
                read_kind,
                vec![json!(announcement_id), json!(self.actor.company_id)],
            )
            .await?;
        Ok(if result.is_null() { None } else { Some(result) })
    }

    /// Slice 1 dispatch: `announcement.save`, `announcement.reschedule`
    /// and `announcement.status`, in the retained order — receipt
    /// replay first, then access, then the per-action branch, the
    /// `write57` history row, and finally the transactional receipt
    /// commit shared with the other workflows. The caller owns the
    /// transaction (and, outside disabled purchase mode, the manual
    /// purchase boundary that wraps this method).
    pub async fn write_announcement(
        &mut self,
        kind: &CalendarCommandKind,
        key: &str,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let operation = kind.operation();
        let record_id = kind.record_id(key);
        let now = self.clock.now().get();
        let actor = self.actor.clone();
        let fingerprint = command_fingerprint(&actor, &operation, &record_id, kind);
        if let Some(receipt) = self.stored_receipt(key, &fingerprint).await? {
            return Ok(receipt);
        }
        let access = self.access().await?;
        let result = match kind {
            CalendarCommandKind::AnnouncementSave {
                id,
                expected_version,
                audience_id,
                title,
                content,
                start_date,
                end_date,
            } => {
                self.need_permission("calendar.announcements.publish").await?;
                let old = match id {
                    Some(id) => self.announcement_row(id, READ_53).await?,
                    None => None,
                };
                if id.is_some() && old.is_none() {
                    return Err(not_found("Announcement not found."));
                }
                let mut status = "draft";
                let mut version = 1i64;
                let mut created_by = actor.user_id.as_str();
                let mut created_at = now;
                if let Some(old) = &old {
                    Self::require_placement(
                        &access,
                        &actor.company_id,
                        old.get("branch_id").and_then(Value::as_str),
                        old.get("department_id").and_then(Value::as_str),
                    )?;
                    expected(row_version(old)?, *expected_version)?;
                    status = announcement_status_text(old)?;
                    version = row_version(old)? + 1;
                    created_by = old
                        .get("created_by")
                        .and_then(Value::as_str)
                        .unwrap_or(&actor.user_id);
                    created_at = old.get("created_at").and_then(Value::as_i64).unwrap_or(now);
                }
                let audience = access
                    .nodes
                    .iter()
                    .find(|node| {
                        node.id == *audience_id
                            && matches!(node.kind.as_str(), "company" | "branch" | "department")
                    })
                    .filter(|node| access.scope_ids.contains(&node.id));
                let Some(audience) = audience else {
                    return Err(forbidden(
                        "Choose an audience inside the selected workspace.",
                    ));
                };
                let branch = if audience.kind == "branch" {
                    Some(audience.id.as_str())
                } else {
                    audience.branch_id.as_deref()
                };
                let department = if audience.kind == "department" {
                    Some(audience.id.as_str())
                } else {
                    None
                };
                self.write_port.clone().ok_or_else(command_unavailable)?.announcement_upsert(&mut *self.connection,
                    &record_id,
                    &actor.company_id,
                    branch,
                    department,
                    title,
                    content,
                    start_date,
                    end_date,
                    status,
                    version,
                    created_by,
                    created_at,
                    now,
                )
                .await
                .map_err(write_err)?;
                CalendarCommandReceipt {
                    id: record_id.clone(),
                    version,
                    status: status.to_owned(),
                    warnings: Vec::new(),
                }
            }
            CalendarCommandKind::AnnouncementReschedule {
                id,
                expected_version,
                start_date,
                end_date,
            } => {
                self.need_permission("calendar.announcements.publish").await?;
                let Some(old) = self.announcement_row(id, READ_23).await? else {
                    return Err(not_found("Announcement not found."));
                };
                Self::require_placement(
                    &access,
                    &actor.company_id,
                    old.get("branch_id").and_then(Value::as_str),
                    old.get("department_id").and_then(Value::as_str),
                )?;
                expected(row_version(&old)?, Some(*expected_version))?;
                let status = announcement_status_text(&old)?;
                if !matches!(status, "draft" | "published") {
                    return Err(conflict(
                        "INVALID_TRANSITION",
                        "Only active announcements can be rescheduled.",
                    ));
                }
                self.write_port.clone().ok_or_else(command_unavailable)?.announcement_dates(&mut *self.connection,
                    start_date,
                    end_date,
                    now,
                    id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?;
                CalendarCommandReceipt {
                    id: id.clone(),
                    version: row_version(&old)? + 1,
                    status: status.to_owned(),
                    warnings: Vec::new(),
                }
            }
            CalendarCommandKind::AnnouncementStatus {
                id,
                expected_version,
                status: wanted,
            } => {
                self.need_permission("calendar.announcements.publish").await?;
                let Some(old) = self.announcement_row(id, READ_23).await? else {
                    return Err(not_found("Announcement not found."));
                };
                Self::require_placement(
                    &access,
                    &actor.company_id,
                    old.get("branch_id").and_then(Value::as_str),
                    old.get("department_id").and_then(Value::as_str),
                )?;
                expected(row_version(&old)?, Some(*expected_version))?;
                let current = announcement_status_text(&old)?;
                if current == wanted.as_str()
                    || (*wanted == AnnouncementStatus::Withdrawn && current != "published")
                {
                    return Err(conflict(
                        "INVALID_TRANSITION",
                        "This announcement cannot make that transition.",
                    ));
                }
                self.write_port.clone().ok_or_else(command_unavailable)?.announcement_status(&mut *self.connection,
                    wanted.as_str(),
                    now,
                    id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?;
                CalendarCommandReceipt {
                    id: id.clone(),
                    version: row_version(&old)? + 1,
                    status: wanted.as_str().to_owned(),
                    warnings: Vec::new(),
                }
            }
            _ => return Err(invalid_action()),
        };
        self.finish_command(kind, key, &operation, &record_id, &fingerprint, result, now)
            .await
    }

    /// Replay probe shared by both write families: a stored receipt
    /// for this key returns verbatim (hash mismatch is a conflict);
    /// no stored receipt is `None` and the dispatch runs.
    async fn stored_receipt(
        &mut self,
        key: &str,
        fingerprint: &str,
    ) -> Result<Option<CalendarCommandReceipt>, BusinessError> {
        let Some(stored) = self.write_port.clone().ok_or_else(command_unavailable)?.replay_receipt(&mut *self.connection, key)
            .await
            .map_err(write_err)?
        else {
            return Ok(None);
        };
        if stored.request_hash != fingerprint {
            return Err(conflict(
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            ));
        }
        let receipt: CalendarCommandReceipt =
            serde_json::from_str(&stored.result_json).map_err(|_| {
                conflict(
                    "COLLABORATION_RECEIPT_INVALID",
                    "The stored receipt is unavailable.",
                )
            })?;
        Ok(Some(receipt))
    }

    /// Retained shared tail (`write57` history row, then the
    /// transactional receipt commit). The history source is the
    /// action prefix (`announcement` / `appointment`).
    #[allow(clippy::too_many_arguments)]
    async fn finish_command(
        &mut self,
        kind: &CalendarCommandKind,
        key: &str,
        operation: &str,
        record_id: &str,
        fingerprint: &str,
        result: CalendarCommandReceipt,
        now: i64,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let actor = self.actor.clone();
        let source = kind.action().split('.').next().unwrap_or(kind.action());
        self.write_port.clone().ok_or_else(command_unavailable)?.history_insert(&mut *self.connection,
            HistoryInsert {
                key,
                company_id: &actor.company_id,
                source,
                record_id,
                action: &kind.history_action(),
                actor_id: &actor.user_id,
                version: result.version,
                now,
            },
        )
        .await
        .map_err(write_err)?;
        let result_json = serde_json::to_string(&result).map_err(|_| {
            conflict(
                "COLLABORATION_RECEIPT_INVALID",
                "The owner result could not be encoded.",
            )
        })?;
        self.write_port.clone().ok_or_else(command_unavailable)?.write_command_receipt(&mut *self.connection,
            key,
            operation,
            &actor.user_id,
            actor.assignment_id.as_deref().unwrap_or_default(),
            fingerprint,
            record_id,
            &result_json,
            &authority_json(&actor),
            result.version,
            now,
        )
        .await
        .map_err(write_err)?;
        Ok(result)
    }

    /// Slice 2 dispatch: `appointment.respond` and
    /// `appointment.reminder.set`, in the retained order — receipt
    /// replay first, then access, then the per-action branch, the
    /// `write57` history row, and the shared receipt commit. Neither
    /// action enforces `expectedVersion`: its receipt version is
    /// always the stored row version + 1. One `now` per dispatch
    /// (the Slice 1 clock deviation the retained TS tail inherits).
    pub async fn write_appointment_invitation(
        &mut self,
        kind: &CalendarCommandKind,
        key: &str,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let operation = kind.operation();
        let record_id = kind.record_id(key);
        let now = self.clock.now().get();
        let actor = self.actor.clone();
        let fingerprint = command_fingerprint(&actor, &operation, &record_id, kind);
        if let Some(receipt) = self.stored_receipt(key, &fingerprint).await? {
            return Ok(receipt);
        }
        let _access = self.access().await?;
        let result = match kind {
            CalendarCommandKind::AppointmentRespond {
                id,
                response,
                occurrence_id,
                scope,
                ..
            } => {
                let Some(row) = self.appointment_row_with(id, READ_37).await? else {
                    return Err(not_found("Meeting unavailable."));
                };
                if row_status_text(&row)? != "scheduled" {
                    return Err(not_found("Meeting unavailable."));
                }
                let attendance = self.attendance_row(id, &actor.user_id).await?;
                let unavailable = match &attendance {
                    None => true,
                    Some(attendance) => {
                        attendance.get("attendance").and_then(Value::as_str)
                            == Some("organizer")
                    }
                };
                if unavailable {
                    return Err(invitation_unavailable());
                }
                let series = self.series_row(id).await?;
                if *scope == AppointmentScope::Single && let Some(occurrence) = occurrence_id {
                    let Some(series) = series else {
                        return Err(BusinessError::new(
                            FailureKind::NotFound,
                            "OCCURRENCE_NOT_FOUND",
                            "This meeting does not repeat.",
                        ));
                    };
                    self.assert_occurrence(&row, &series, occurrence).await?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.occurrence_response_upsert(&mut *self.connection,
                        &actor.company_id,
                        id,
                        occurrence,
                        &actor.user_id,
                        response.as_str(),
                        now,
                    )
                    .await
                    .map_err(write_err)?;
                } else {
                    self.write_port.clone().ok_or_else(command_unavailable)?.attendee_response_update(&mut *self.connection,
                        response.as_str(),
                        now,
                        &actor.company_id,
                        id,
                        &actor.user_id,
                    )
                    .await
                    .map_err(write_err)?;
                }
                self.write_port.clone().ok_or_else(command_unavailable)?.appointment_version_bump(&mut *self.connection,
                    now,
                    id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?;
                let result = CalendarCommandReceipt {
                    id: id.clone(),
                    version: row_version(&row)? + 1,
                    status: row_status_text(&row)?.to_owned(),
                    warnings: Vec::new(),
                };
                let organizer = self.organizer_row(id).await?;
                let users: Vec<String> = organizer
                    .and_then(|row| {
                        row.get("user_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .into_iter()
                    .collect();
                self.calendar_notice(CalendarNotice {
                    appointment_id: id,
                    version: result.version,
                    kind: &format!("response:{}:{key}", actor.user_id),
                    preview: &format!("Meeting response: {}", response.as_str()),
                    users: &users,
                    source_type: "calendar_appointment",
                    now,
                })
                .await?;
                result
            }
            CalendarCommandKind::AppointmentReminderSet { id, minutes, .. } => {
                let Some(row) = self.appointment_row_with(id, READ_37).await? else {
                    return Err(not_found("Meeting unavailable."));
                };
                if row_status_text(&row)? != "scheduled" {
                    return Err(not_found("Meeting unavailable."));
                }
                let changed = self.write_port.clone().ok_or_else(command_unavailable)?.attendee_reminder_update(&mut *self.connection,
                    *minutes,
                    &actor.company_id,
                    id,
                    &actor.user_id,
                )
                .await
                .map_err(write_err)?;
                if changed.is_none() {
                    return Err(invitation_unavailable());
                }
                self.write_port.clone().ok_or_else(command_unavailable)?.reminder_delivery_delete(&mut *self.connection,
                    &actor.company_id,
                    id,
                    &actor.user_id,
                )
                .await
                .map_err(write_err)?;
                self.write_port.clone().ok_or_else(command_unavailable)?.appointment_version_bump(&mut *self.connection,
                    now,
                    id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?;
                CalendarCommandReceipt {
                    id: id.clone(),
                    version: row_version(&row)? + 1,
                    status: row_status_text(&row)?.to_owned(),
                    warnings: Vec::new(),
                }
            }
            _ => return Err(invalid_action()),
        };
        self.finish_command(kind, key, &operation, &record_id, &fingerprint, result, now)
            .await
    }

    /// Retained `manageAppointment`: placement, creator/organizer or
    /// manage permission, then the scheduled-only gate.
    async fn manage_appointment(
        &mut self,
        access: &CalendarAccess,
        row: &Value,
    ) -> Result<(), BusinessError> {
        Self::require_placement(
            access,
            &self.actor.company_id,
            row.get("branch_id").and_then(Value::as_str),
            row.get("department_id").and_then(Value::as_str),
        )?;
        let created_by = row
            .get("created_by")
            .and_then(Value::as_str)
            .ok_or_else(invalid_row)?;
        let organizer = match row.get("organizer_person_id") {
            Some(Value::String(text)) => Some(text.as_str()),
            _ => None,
        };
        if created_by != self.actor.user_id
            && organizer != access.staff_person_id.as_deref()
        {
            self.need_permission("calendar.appointments.manage").await?;
        }
        if row_status_text(row)? != "scheduled" {
            return Err(conflict(
                "INVALID_TRANSITION",
                "Only scheduled appointments can be changed.",
            ));
        }
        Ok(())
    }

    /// Retained `eligiblePerson`: exactly one active engagement and
    /// account row, optionally placement-scoped.
    async fn eligible_person(
        &mut self,
        access: &CalendarAccess,
        person_id: &str,
        scope_required: bool,
    ) -> Result<EligiblePerson, BusinessError> {
        let found = self.write_port.clone().ok_or_else(command_unavailable)?.eligible_persons(&mut *self.connection,
            &self.actor.company_id,
            self.clock.now().get(),
            person_id,
        )
        .await
        .map_err(write_err)?;
        if found.len() != 1 {
            return Err(BusinessError::invalid(
                "CALENDAR_STAFF",
                "Choose a colleague with one active engagement and account.",
            ));
        }
        let person = found.into_iter().next().unwrap_or_else(|| EligiblePerson {
            person_id: String::new(),
            user_id: String::new(),
            branch_id: None,
            department_id: None,
        });
        if scope_required {
            Self::require_placement(
                access,
                &self.actor.company_id,
                person.branch_id.as_deref(),
                person.department_id.as_deref(),
            )?;
        }
        Ok(person)
    }

    /// Retained `localInterval` (`wp_cal_read_01` round-trip legs):
    /// both wall times must render back unchanged at a duration in
    /// `(0, 31 days]`, else `CALENDAR_TIME`.
    async fn local_interval(
        &mut self,
        start: &str,
        end: &str,
        zone: &str,
    ) -> Result<(i64, i64), BusinessError> {
        let calendar_time = || {
            BusinessError::invalid(
                "CALENDAR_TIME",
                "Choose valid local times, with the end after the start (up to 31 days).",
            )
        };
        let result = self
            .read_kind(
                READ_01,
                vec![
                    json!(start),
                    json!(zone),
                    json!(end),
                    json!(zone),
                    json!(start),
                    json!(zone),
                    json!(zone),
                    json!(end),
                    json!(zone),
                    json!(zone),
                ],
            )
            .await?;
        if result.is_null() {
            return Err(calendar_time());
        }
        let starts_at = result
            .get("starts_at")
            .and_then(Value::as_i64)
            .ok_or_else(calendar_time)?;
        let ends_at = result
            .get("ends_at")
            .and_then(Value::as_i64)
            .ok_or_else(calendar_time)?;
        let start_local = result
            .get("start_local")
            .and_then(Value::as_str)
            .ok_or_else(calendar_time)?;
        let end_local = result
            .get("end_local")
            .and_then(Value::as_str)
            .ok_or_else(calendar_time)?;
        if start_local != start
            || end_local != end
            || ends_at <= starts_at
            || ends_at - starts_at > 31 * DAY_MS
        {
            return Err(calendar_time());
        }
        Ok((starts_at, ends_at))
    }

    /// Retained `appointmentWarningMessages`: participant and
    /// attendee overlap probes plus the approved-absence witness, in
    /// retained message order. The lane-29 transport recipient bound
    /// (64) is retained as the probe failure it is under TS.
    async fn warnings(
        &mut self,
        person_ids: &[String],
        starts_at: i64,
        ends_at: i64,
        zone: &str,
        except_id: &str,
        user_ids: &[String],
    ) -> Result<Vec<String>, BusinessError> {
        if person_ids.len() > 64 || user_ids.len() > 64 {
            return Err(BusinessError::invalid(
                "LANE29_CONFLICT_REQUEST_INVALID",
                "Use at most 64 bounded recipients.",
            ));
        }
        let overlap = self.write_port.clone().ok_or_else(command_unavailable)?.participant_conflict(&mut *self.connection,
            &self.actor.company_id,
            except_id,
            ends_at,
            starts_at,
            person_ids,
        )
        .await
        .map_err(write_err)?;
        let account_overlap = if user_ids.is_empty() {
            false
        } else {
            self.write_port.clone().ok_or_else(command_unavailable)?.attendee_conflict(&mut *self.connection,
                &self.actor.company_id,
                except_id,
                ends_at,
                starts_at,
                user_ids,
            )
            .await
            .map_err(write_err)?
        };
        let leave = self.write_port.clone().ok_or_else(command_unavailable)?.absence_witness(&mut *self.connection,
            &self.actor.company_id,
            person_ids,
            ends_at,
            zone,
            starts_at,
        )
        .await
        .map_err(write_err)?;
        let mut found = Vec::new();
        if overlap || account_overlap {
            found.push("An attendee is unavailable during this time.".to_owned());
        }
        if leave {
            found.push("An attendee has approved absence during this time.".to_owned());
        }
        Ok(found)
    }

    /// Slice 3 dispatch: `appointment.save`, `appointment.reschedule`
    /// and `appointment.status`, in the retained order — receipt
    /// replay first, then access, then the per-action branch, the
    /// `write57` history row, and the shared receipt commit. One
    /// `now` per dispatch (the Slice 1 clock deviation). The caller
    /// owns the transaction (and, outside disabled purchase mode,
    /// the manual purchase boundary that wraps this method).
    pub async fn write_appointment_lifecycle(
        &mut self,
        kind: &CalendarCommandKind,
        key: &str,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let operation = kind.operation();
        let record_id = kind.record_id(key);
        let now = self.clock.now().get();
        let actor = self.actor.clone();
        let fingerprint = command_fingerprint(&actor, &operation, &record_id, kind);
        if let Some(receipt) = self.stored_receipt(key, &fingerprint).await? {
            return Ok(receipt);
        }
        let access = self.access().await?;
        let result = match kind {
            CalendarCommandKind::AppointmentReschedule {
                id,
                expected_version,
                start_local,
                end_local,
                timezone,
                occurrence_id,
                scope,
            } => {
                let Some(old) = self.appointment_row_with(id, READ_12).await? else {
                    return Err(not_found("Appointment not found."));
                };
                self.manage_appointment(&access, &old).await?;
                expected(row_version(&old)?, Some(*expected_version))?;
                let (starts_at, ends_at) =
                    self.local_interval(start_local, end_local, timezone).await?;
                let series = self.series_row(id).await?;
                if occurrence_id.is_some() && series.is_some() {
                    // Both present by the guard above.
                    let occurrence = occurrence_id.as_deref().unwrap_or_default();
                    let series_row = series.as_ref().unwrap_or(&Value::Null);
                    self.assert_occurrence(&old, series_row, occurrence).await?;
                }
                let participants = self.participant_rows(id).await?;
                let person_ids: Vec<String> = participants
                    .iter()
                    .filter_map(|row| {
                        row.get("person_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .collect();
                let warnings = self
                    .warnings(&person_ids, starts_at, ends_at, timezone, id, &[])
                    .await?;
                let old_status = row_status_text(&old)?.to_owned();
                let old_title = old
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let old_all_day = old
                    .get("all_day")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let result = CalendarCommandReceipt {
                    id: id.clone(),
                    version: row_version(&old)? + 1,
                    status: old_status,
                    warnings,
                };
                let mut future_split_id: Option<String> = None;
                if series.is_some()
                    && occurrence_id.is_some()
                    && *scope == Some(ChangeScope::Single)
                {
                    let occurrence = occurrence_id.as_deref().unwrap_or_default();
                    self.write_port.clone().ok_or_else(command_unavailable)?.occurrence_exception_upsert(&mut *self.connection,
                        &actor.company_id,
                        id,
                        occurrence,
                        start_local,
                        end_local,
                    )
                    .await
                    .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.appointment_version_bump(&mut *self.connection,
                        now,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                } else if series.is_some()
                    && occurrence_id.is_some()
                    && *scope == Some(ChangeScope::Future)
                {
                    let occurrence = occurrence_id.as_deref().unwrap_or_default();
                    let new_id = format!("calendar-{key}");
                    future_split_id = Some(new_id.clone());
                    let before = add_days(&occurrence[0..10], -1);
                    let series_row = series.as_ref().unwrap_or(&Value::Null);
                    let mut remaining = series_row
                        .get("occurrence_count")
                        .and_then(Value::as_i64);
                    if series_row.get("end_kind").and_then(Value::as_str) == Some("count")
                        && remaining.is_some()
                    {
                        let old_starts = old
                            .get("starts_at")
                            .and_then(Value::as_i64)
                            .ok_or_else(invalid_row)?;
                        let old_ends = old
                            .get("ends_at")
                            .and_then(Value::as_i64)
                            .ok_or_else(invalid_row)?;
                        let old_zone = old
                            .get("timezone")
                            .and_then(Value::as_str)
                            .ok_or_else(invalid_row)?;
                        let (old_start_local, old_end_local) = self
                            .local_start_end(old_starts, old_ends, old_zone)
                            .await?;
                        let rule = RecurrenceRule::from_series_row(series_row)
                            .ok_or_else(invalid_row)?;
                        let ordinal = occurrence_ordinal(
                            &old_start_local,
                            &old_end_local,
                            &rule,
                            occurrence,
                        )
                        .unwrap_or(0);
                        remaining = Some((remaining.unwrap_or(0) - ordinal + 1).max(1));
                    }
                    self.write_port.clone().ok_or_else(command_unavailable)?.series_until(&mut *self.connection, &before, id)
                        .await
                        .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.appointment_version_bump(&mut *self.connection,
                        now,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.appointment_clone(&mut *self.connection,
                        &new_id,
                        starts_at,
                        ends_at,
                        timezone,
                        now,
                        old_all_day,
                        old_all_day.then_some(start_local[0..10].as_ref()),
                        old_all_day.then_some(end_local[0..10].as_ref()),
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.series_insert(&mut *self.connection,
                        &new_id,
                        &actor.company_id,
                        series_row
                            .get("frequency")
                            .and_then(Value::as_str)
                            .ok_or_else(invalid_row)?,
                        series_row
                            .get("interval_count")
                            .and_then(Value::as_i64)
                            .ok_or_else(invalid_row)?,
                        series_row
                            .get("weekdays")
                            .and_then(Value::as_str)
                            .ok_or_else(invalid_row)?,
                        series_row
                            .get("end_kind")
                            .and_then(Value::as_str)
                            .ok_or_else(invalid_row)?,
                        if series_row.get("end_kind").and_then(Value::as_str) == Some("count") {
                            remaining
                        } else {
                            None
                        },
                        series_row
                            .get("until_date")
                            .and_then(Value::as_str),
                    )
                    .await
                    .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.attendee_clone(&mut *self.connection,
                        &new_id,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.participant_clone(&mut *self.connection,
                        &new_id,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                } else {
                    self.write_port.clone().ok_or_else(command_unavailable)?.appointment_update(&mut *self.connection,
                        starts_at,
                        ends_at,
                        timezone,
                        old_all_day.then_some(start_local[0..10].as_ref()),
                        old_all_day.then_some(end_local[0..10].as_ref()),
                        now,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                }
                let users = self.appointment_users(id).await?;
                self.calendar_notice(CalendarNotice {
                    appointment_id: id,
                    version: result.version,
                    kind: "moved",
                    preview: &format!("Meeting time changed: {old_title}"),
                    users: &users,
                    source_type: "calendar_appointment",
                    now,
                })
                .await?;
                if let Some(split_id) = &future_split_id {
                    let split_users = self.appointment_users(split_id).await?;
                    self.calendar_notice(CalendarNotice {
                        appointment_id: split_id,
                        version: 1,
                        kind: "invited",
                        preview: &format!("Meeting invitation: {old_title}"),
                        users: &split_users,
                        source_type: "calendar_appointment",
                        now,
                    })
                    .await?;
                }
                result
            }
            CalendarCommandKind::AppointmentSave(input) => {
                let AppointmentSaveInput {
                    id,
                    expected_version,
                    organizer_person_id,
                    participant_ids,
                    attendees,
                    title,
                    description,
                    start_local,
                    end_local,
                    all_day,
                    start_date,
                    end_date,
                    recurrence,
                    timezone,
                    location,
                    meeting_url,
                    private,
                    guests,
                } = input.as_ref();
                let old = match id {
                    Some(id) => self.appointment_row_with(id, READ_26).await?,
                    None => None,
                };
                if id.is_some() && old.is_none() {
                    return Err(not_found("Appointment not found."));
                }
                if let Some(old_row) = &old {
                    self.manage_appointment(&access, old_row).await?;
                    expected(row_version(old_row)?, *expected_version)?;
                }
                let organizer = match organizer_person_id {
                    Some(person_id) => Some(
                        self.eligible_person(&access, person_id, true).await?,
                    ),
                    None => None,
                };
                if organizer_person_id.is_some()
                    && organizer_person_id.as_deref() != access.staff_person_id.as_deref()
                {
                    self.need_permission("calendar.appointments.manage").await?;
                }
                // Retained `chosen` map: first-insertion order, a
                // later write for the same user replaces the entry
                // in place (JS Map semantics).
                struct Chosen {
                    user_id: String,
                    person_id: Option<String>,
                    attendance: String,
                }
                let organizer_user = organizer
                    .as_ref()
                    .map(|row| row.user_id.clone())
                    .unwrap_or_else(|| actor.user_id.clone());
                let mut chosen: Vec<Chosen> = vec![Chosen {
                    user_id: organizer_user.clone(),
                    person_id: organizer_person_id
                        .clone()
                        .or_else(|| access.staff_person_id.clone()),
                    attendance: "organizer".to_owned(),
                }];
                let put = |chosen: &mut Vec<Chosen>, entry: Chosen| {
                    if let Some(existing) =
                        chosen.iter_mut().find(|slot| slot.user_id == entry.user_id)
                    {
                        *existing = entry;
                    } else {
                        chosen.push(entry);
                    }
                };
                let mut eligible_ids: Vec<&String> = Vec::new();
                if let Some(organizer_id) = organizer_person_id {
                    eligible_ids.push(organizer_id);
                }
                eligible_ids.extend(participant_ids.iter());
                // The retained helper dedupes person ids before the
                // eligible reads (`[...new Set(ids)]`).
                let mut seen_persons: Vec<&String> = Vec::new();
                for person_id in eligible_ids {
                    if seen_persons.contains(&person_id) {
                        continue;
                    }
                    seen_persons.push(person_id);
                    let person = self.eligible_person(&access, person_id, false).await?;
                    put(
                        &mut chosen,
                        Chosen {
                            user_id: person.user_id.clone(),
                            person_id: Some((*person_id).clone()),
                            attendance: if person.user_id == organizer_user {
                                "organizer".to_owned()
                            } else {
                                "required".to_owned()
                            },
                        },
                    );
                }
                for attendee in attendees.as_deref().unwrap_or(&[]) {
                    let linked = self.write_port.clone().ok_or_else(command_unavailable)?.unlinked_user_person(&mut *self.connection,
                        &actor.company_id,
                        &attendee.user_id,
                    )
                    .await
                    .map_err(write_err)?;
                    put(
                        &mut chosen,
                        Chosen {
                            user_id: attendee.user_id.clone(),
                            person_id: linked,
                            attendance: if attendee.user_id == organizer_user {
                                "organizer".to_owned()
                            } else {
                                attendee.attendance.as_str().to_owned()
                            },
                        },
                    );
                }
                if chosen.len() > 100 {
                    return Err(BusinessError::invalid(
                        "TOO_MANY_ATTENDEES",
                        "Choose up to 100 attendees.",
                    ));
                }
                let user_ids: Vec<String> =
                    chosen.iter().map(|entry| entry.user_id.clone()).collect();
                let active = self.write_port.clone().ok_or_else(command_unavailable)?.active_recipient_ids(&mut *self.connection,
                    &actor.company_id,
                    &user_ids,
                    now,
                )
                .await
                .map_err(write_err)?;
                if active.len() != user_ids.len() {
                    return Err(BusinessError::invalid(
                        "CALENDAR_ATTENDEE_UNAVAILABLE",
                        "Choose active accounts in this Company.",
                    ));
                }
                let start_text = if *all_day {
                    format!("{}T00:00", start_date.as_deref().unwrap_or_default())
                } else {
                    start_local.clone().unwrap_or_default()
                };
                let end_text = if *all_day {
                    format!("{}T00:00", end_date.as_deref().unwrap_or_default())
                } else {
                    end_local.clone().unwrap_or_default()
                };
                let (starts_at, ends_at) =
                    self.local_interval(&start_text, &end_text, timezone).await?;
                let person_ids: Vec<String> = dedup_nonempty(
                    chosen
                        .iter()
                        .filter_map(|entry| entry.person_id.clone()),
                );
                let warnings = self
                    .warnings(
                        &person_ids,
                        starts_at,
                        ends_at,
                        timezone,
                        &record_id,
                        &user_ids,
                    )
                    .await?;
                let result = CalendarCommandReceipt {
                    id: record_id.clone(),
                    version: old
                        .as_ref()
                        .map(|row| row_version(row).unwrap_or(0))
                        .unwrap_or(0)
                        + 1,
                    status: "scheduled".to_owned(),
                    warnings,
                };
                let guests_json = serde_json::to_string(guests).map_err(|_| {
                    conflict(
                        "COLLABORATION_RECEIPT_INVALID",
                        "The owner result could not be encoded.",
                    )
                })?;
                self.write_port.clone().ok_or_else(command_unavailable)?.appointment_upsert(&mut *self.connection,
                    &record_id,
                    &actor.company_id,
                    organizer
                        .as_ref()
                        .map(|row| row.branch_id.as_deref())
                        .unwrap_or(actor.branch_id.as_deref()),
                    organizer
                        .as_ref()
                        .map(|row| row.department_id.as_deref())
                        .unwrap_or(actor.department_id.as_deref()),
                    organizer_person_id.as_deref(),
                    title,
                    description,
                    starts_at,
                    ends_at,
                    timezone,
                    location,
                    meeting_url,
                    *private,
                    &guests_json,
                    result.version,
                    old.as_ref()
                        .and_then(|row| row.get("created_by").and_then(Value::as_str))
                        .unwrap_or(&actor.user_id),
                    old.as_ref()
                        .and_then(|row| row.get("created_at").and_then(Value::as_i64))
                        .unwrap_or(now),
                    now,
                    *all_day,
                    if *all_day {
                        start_date.as_deref()
                    } else {
                        None
                    },
                    if *all_day { end_date.as_deref() } else { None },
                )
                .await
                .map_err(write_err)?;
                let old_attendees = self.attendee_state(&record_id).await?;
                self.write_port.clone().ok_or_else(command_unavailable)?.attendee_delete(&mut *self.connection,
                    &record_id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?;
                for entry in &chosen {
                    let previous = old_attendees
                        .iter()
                        .find(|row| row.get("user_id").and_then(Value::as_str) == Some(entry.user_id.as_str()));
                    let response = if entry.attendance == "organizer" {
                        "accepted"
                    } else {
                        previous
                            .and_then(|row| row.get("response").and_then(Value::as_str))
                            .unwrap_or("pending")
                    };
                    // Retained: a missing previous row defaults the
                    // reminder to 15; a stored null stays null.
                    let reminder_minutes = match previous {
                        None => Some(15),
                        Some(row) => {
                            row.get("reminder_minutes").and_then(Value::as_i64)
                        }
                    };
                    let response_at = previous
                        .and_then(|row| row.get("response_at").and_then(Value::as_i64));
                    self.write_port.clone().ok_or_else(command_unavailable)?.attendee_insert(&mut *self.connection,
                        &actor.company_id,
                        &record_id,
                        &entry.user_id,
                        entry.person_id.as_deref(),
                        &entry.attendance,
                        response,
                        reminder_minutes,
                        response_at,
                    )
                    .await
                    .map_err(write_err)?;
                }
                self.write_port.clone().ok_or_else(command_unavailable)?.participant_delete(&mut *self.connection,
                    &record_id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?;
                for person_id in &person_ids {
                    self.write_port.clone().ok_or_else(command_unavailable)?.participant_insert(&mut *self.connection,
                        &actor.company_id,
                        &record_id,
                        person_id,
                    )
                    .await
                    .map_err(write_err)?;
                }
                match recurrence {
                    None => {}
                    Some(None) => {
                        self.write_port.clone().ok_or_else(command_unavailable)?.series_delete(&mut *self.connection,
                            &record_id,
                            &actor.company_id,
                        )
                        .await
                        .map_err(write_err)?;
                    }
                    Some(Some(rule)) => {
                        if rule.end_kind.as_str() == "until"
                            && rule
                                .until_date
                                .as_deref()
                                .unwrap_or_default()
                                < &start_text[0..10]
                        {
                            return Err(BusinessError::invalid(
                                "CALENDAR_RECURRENCE_END",
                                "Recurrence must end on or after the first event.",
                            ));
                        }
                        self.write_port.clone().ok_or_else(command_unavailable)?.series_upsert(&mut *self.connection,
                            &record_id,
                            &actor.company_id,
                            rule.frequency.as_str(),
                            rule.interval_count,
                            &rule
                                .weekdays
                                .iter()
                                .map(|day| day.to_string())
                                .collect::<Vec<_>>()
                                .join(","),
                            rule.end_kind.as_str(),
                            if rule.end_kind.as_str() == "count" {
                                rule.occurrence_count
                            } else {
                                None
                            },
                            if rule.end_kind.as_str() == "until" {
                                rule.until_date.as_deref()
                            } else {
                                None
                            },
                        )
                        .await
                        .map_err(write_err)?;
                    }
                }
                let old_users: Vec<String> = old_attendees
                    .iter()
                    .filter_map(|row| {
                        row.get("user_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .collect();
                let added: Vec<String> = user_ids
                    .iter()
                    .filter(|user| !old_users.contains(user) && **user != actor.user_id)
                    .cloned()
                    .collect();
                let retained: Vec<String> = user_ids
                    .iter()
                    .filter(|user| old_users.contains(user) && **user != actor.user_id)
                    .cloned()
                    .collect();
                let removed: Vec<String> = old_users
                    .iter()
                    .filter(|user| !user_ids.contains(user) && **user != actor.user_id)
                    .cloned()
                    .collect();
                self.calendar_notice(CalendarNotice {
                    appointment_id: &record_id,
                    version: result.version,
                    kind: "invited",
                    preview: &format!("Meeting invitation: {title}"),
                    users: &added,
                    source_type: "calendar_appointment",
                    now,
                })
                .await?;
                self.calendar_notice(CalendarNotice {
                    appointment_id: &record_id,
                    version: result.version,
                    kind: "updated",
                    preview: &format!("Meeting updated: {title}"),
                    users: &retained,
                    source_type: "calendar_appointment",
                    now,
                })
                .await?;
                self.calendar_notice(CalendarNotice {
                    appointment_id: &record_id,
                    version: result.version,
                    kind: "removed",
                    preview: "A meeting invitation was withdrawn.",
                    users: &removed,
                    source_type: "calendar_removed",
                    now,
                })
                .await?;
                result
            }
            CalendarCommandKind::AppointmentStatusChange {
                id,
                expected_version,
                status,
                occurrence_id,
                scope,
            } => {
                let Some(row) = self.appointment_row_with(id, READ_12).await? else {
                    return Err(not_found("Appointment not found."));
                };
                self.manage_appointment(&access, &row).await?;
                expected(row_version(&row)?, Some(*expected_version))?;
                let series = self.series_row(id).await?;
                if occurrence_id.is_some() && series.is_some() {
                    let occurrence = occurrence_id.as_deref().unwrap_or_default();
                    let series_row = series.as_ref().unwrap_or(&Value::Null);
                    self.assert_occurrence(&row, series_row, occurrence).await?;
                }
                let starts_at = row
                    .get("starts_at")
                    .and_then(Value::as_i64)
                    .ok_or_else(invalid_row)?;
                if *status != crate::domain::calendar_command::AppointmentStatus::Cancelled
                    && starts_at > now
                {
                    return Err(conflict(
                        "INVALID_TRANSITION",
                        "Record completion or a no-show after the appointment starts.",
                    ));
                }
                if *status
                    == crate::domain::calendar_command::AppointmentStatus::Cancelled
                    && series.is_some()
                    && occurrence_id.is_some()
                    && *scope == Some(ChangeScope::Single)
                {
                    self.write_port.clone().ok_or_else(command_unavailable)?.occurrence_exception_cancel(&mut *self.connection,
                        &actor.company_id,
                        id,
                        occurrence_id.as_deref().unwrap_or_default(),
                    )
                    .await
                    .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.appointment_version_bump(&mut *self.connection,
                        now,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                } else if *status
                    == crate::domain::calendar_command::AppointmentStatus::Cancelled
                    && series.is_some()
                    && occurrence_id.is_some()
                    && *scope == Some(ChangeScope::Future)
                {
                    let occurrence = occurrence_id.as_deref().unwrap_or_default();
                    self.write_port.clone().ok_or_else(command_unavailable)?.series_until(&mut *self.connection,
                        &add_days(&occurrence[0..10], -1),
                        id,
                    )
                    .await
                    .map_err(write_err)?;
                    self.write_port.clone().ok_or_else(command_unavailable)?.appointment_version_bump(&mut *self.connection,
                        now,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                } else {
                    self.write_port.clone().ok_or_else(command_unavailable)?.appointment_status_write(&mut *self.connection,
                        status.as_str(),
                        now,
                        id,
                        &actor.company_id,
                    )
                    .await
                    .map_err(write_err)?;
                }
                let scoped = matches!(scope, Some(ChangeScope::Single | ChangeScope::Future));
                let result = CalendarCommandReceipt {
                    id: id.clone(),
                    version: row_version(&row)? + 1,
                    status: if scoped {
                        row_status_text(&row)?.to_owned()
                    } else {
                        status.as_str().to_owned()
                    },
                    warnings: Vec::new(),
                };
                let title = row
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let users = self.appointment_users(id).await?;
                self.calendar_notice(CalendarNotice {
                    appointment_id: id,
                    version: result.version,
                    kind: status.as_str(),
                    preview: &format!("Meeting {}: {title}", status.as_str()),
                    users: &users,
                    source_type: "calendar_appointment",
                    now,
                })
                .await?;
                result
            }
            _ => return Err(invalid_action()),
        };
        self.finish_command(kind, key, &operation, &record_id, &fingerprint, result, now)
            .await
    }

    /// Retained `calendarNotice`: no users means no inbox event at
    /// all; the actor is filtered out of the recipients.
    async fn calendar_notice(
        &mut self,
        notice: CalendarNotice<'_>,
    ) -> Result<(), BusinessError> {
        let CalendarNotice {
            appointment_id,
            version,
            kind,
            preview,
            users,
            source_type,
            now,
        } = notice;
        if users.is_empty() {
            return Ok(());
        }
        let recipients: Vec<String> = users
            .iter()
            .filter(|user| **user != self.actor.user_id)
            .cloned()
            .collect();
        self.write_port.clone().ok_or_else(command_unavailable)?.publish_calendar_notice(&mut *self.connection,
            &self.actor.company_id,
            &format!("calendar:{appointment_id}:{version}:{kind}"),
            appointment_id,
            version,
            &self.actor.user_id,
            preview,
            &recipients,
            source_type,
            now,
        )
        .await
        .map_err(write_err)
    }

    /// Retained `assertOccurrence` for the single supplied key: the
    /// pure membership test, then the key validated through
    /// PostgreSQL `AT TIME ZONE` (`wp_cal_read_68`). A nonexistent
    /// local time shifts under PostgreSQL instead of throwing as it
    /// does under Intl — the accepted Slice 2 deviation (the default
    /// Asia/Bangkok zone has no DST).
    async fn assert_occurrence(
        &mut self,
        appointment: &Value,
        series: &Value,
        key: &str,
    ) -> Result<(), BusinessError> {
        let starts_at = appointment
            .get("starts_at")
            .and_then(Value::as_i64)
            .ok_or_else(invalid_row)?;
        let ends_at = appointment
            .get("ends_at")
            .and_then(Value::as_i64)
            .ok_or_else(invalid_row)?;
        let timezone = appointment
            .get("timezone")
            .and_then(Value::as_str)
            .ok_or_else(invalid_row)?;
        let rule = RecurrenceRule::from_series_row(series).ok_or_else(invalid_row)?;
        let (start_local, end_local) = self
            .local_start_end(starts_at, ends_at, timezone)
            .await?;
        if !occurrence_key_matches(&start_local, &end_local, &rule, key) {
            return Err(occurrence_not_found());
        }
        self.interval_bounds(key, key, timezone).await?;
        Ok(())
    }

    /// Slice 4 dispatch: `task.plan`, `task.complete` and
    /// `task.reschedule` (the retained delegation to the plan body
    /// with the stored assignee/responsibility), in the retained
    /// order — receipt replay first, then access, the shared
    /// `taskCommand` guards, the per-action branch, the `write57`
    /// history row, and the shared receipt commit. Clearance
    /// branches delegate their gates to the bound
    /// [`CalendarTaskPorts`]; unbound they fail closed before any
    /// write. The caller owns the transaction.
    pub async fn write_task(
        &mut self,
        kind: &CalendarCommandKind,
        key: &str,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let operation = kind.operation();
        let record_id = kind.record_id(key);
        let now = self.clock.now().get();
        let actor = self.actor.clone();
        let fingerprint = command_fingerprint(&actor, &operation, &record_id, kind);
        if let Some(receipt) = self.stored_receipt(key, &fingerprint).await? {
            return Ok(receipt);
        }
        let access = self.access().await?;
        let result = match kind {
            CalendarCommandKind::TaskPlan {
                id,
                expected_version,
                due_date,
                assignee_id,
                responsibility,
            } => {
                self.task_plan_body(
                    &access,
                    id,
                    *expected_version,
                    due_date.as_deref(),
                    assignee_id.as_deref(),
                    responsibility,
                    &record_id,
                    now,
                )
                .await?
            }
            CalendarCommandKind::TaskReschedule {
                id,
                expected_version,
                due_date,
            } => {
                let Some((assignee_id, responsibility)) = self.write_port.clone().ok_or_else(command_unavailable)?.task_assignee(&mut *self.connection,
                    id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?
                else {
                    return Err(not_found("Task not found."));
                };
                self.task_plan_body(
                    &access,
                    id,
                    *expected_version,
                    Some(due_date.as_str()),
                    assignee_id.as_deref(),
                    &responsibility,
                    &record_id,
                    now,
                )
                .await?
            }
            CalendarCommandKind::TaskComplete {
                status,
                reason,
                references,
                attachment_set_ids,
                id,
                expected_version,
            } => {
                self.task_complete_body(
                    &access,
                    id,
                    *expected_version,
                    *status,
                    reason,
                    references,
                    attachment_set_ids,
                    &record_id,
                    key,
                    now,
                )
                .await?
            }
            _ => return Err(invalid_action()),
        };
        self.finish_command(kind, key, &operation, &record_id, &fingerprint, result, now)
            .await
    }

    /// Retained `taskCommand` plan branch, in order: row, placement,
    /// version and pending guards; clearance plan gate or the
    /// privileged/`organization.manage` authority split; assignee
    /// eligibility (`read6` Company-IT probe for privileged tasks,
    /// `read7` + `eligiblePerson` otherwise); the `write8` update;
    /// and the `write9` retirement notice on a clearance
    /// reassignment.
    #[allow(clippy::too_many_arguments)]
    async fn task_plan_body(
        &mut self,
        access: &CalendarAccess,
        id: &str,
        expected_version: i64,
        due_date: Option<&str>,
        assignee_id: Option<&str>,
        responsibility: &str,
        record_id: &str,
        now: i64,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let actor = self.actor.clone();
        let Some(task) = self.write_port.clone().ok_or_else(command_unavailable)?.task_row(&mut *self.connection, id, &actor.company_id)
            .await
            .map_err(write_err)?
        else {
            return Err(not_found("Task not found."));
        };
        Self::require_placement(
            access,
            &actor.company_id,
            task.branch_id.as_deref(),
            task.department_id.as_deref(),
        )?;
        expected(task.version, Some(expected_version))?;
        if task.status != "pending" {
            return Err(conflict(
                "INVALID_TRANSITION",
                "Only pending preparation tasks can be changed.",
            ));
        }
        let view = CalendarTaskView::from(&task);
        if task.clearance_type.is_some() {
            let ports = self.task_ports.clone().ok_or_else(command_unavailable)?;
            ports
                .clearance_plan(&mut *self.connection, &actor, &view, assignee_id)
                .await?;
            if due_date.is_none() {
                return Err(BusinessError::invalid(
                    "CLEARANCE_DUE_DATE",
                    "Clearance tasks need a due date.",
                ));
            }
        } else if task.privileged || !actor.has_permission("organization.manage") {
            if !company_it(&actor) {
                return Err(forbidden(
                    "This preparation task requires Company IT authority.",
                ));
            }
            self.need_permission("iam.directory.manage").await?;
        } else {
            self.need_permission("organization.manage").await?;
        }
        if let Some(assignee) = assignee_id
            && task.clearance_type.is_none()
        {
            if task.privileged {
                let authority = self.write_port.clone().ok_or_else(command_unavailable)?.command_authority_exists(&mut *self.connection,
                    &actor.company_id,
                    assignee,
                    now,
                )
                .await
                .map_err(write_err)?;
                if !authority {
                    return Err(BusinessError::invalid(
                        "CALENDAR_ASSIGNEE",
                        "Access and directory tasks require an active Company IT assignee.",
                    ));
                }
            } else {
                let Some(person_id) =
                    self.write_port.clone().ok_or_else(command_unavailable)?.person_id_by_user(&mut *self.connection, &actor.company_id, assignee)
                        .await
                        .map_err(write_err)?
                else {
                    return Err(BusinessError::invalid(
                        "CALENDAR_ASSIGNEE",
                        "Choose an active staff assignee in this Company.",
                    ));
                };
                self.eligible_person(access, &person_id, false).await?;
            }
        }
        self.write_port.clone().ok_or_else(command_unavailable)?.prep_task_reschedule(&mut *self.connection,
            due_date,
            assignee_id,
            responsibility,
            now,
            id,
            &actor.company_id,
        )
        .await
        .map_err(write_err)?;
        if task.clearance_type.is_some()
            && let Some(assignee) = assignee_id
            && task.assignee_id.as_deref() != Some(assignee)
        {
            let ports = self.task_ports.clone().ok_or_else(command_unavailable)?;
            ports
                .retirement_notice(
                    &mut *self.connection,
                    &actor,
                    &view,
                    assignee,
                    task.version + 1,
                    now,
                )
                .await?;
        }
        Ok(CalendarCommandReceipt {
            id: record_id.to_owned(),
            version: task.version + 1,
            status: "pending".to_owned(),
            warnings: Vec::new(),
        })
    }

    /// Retained `taskCommand` complete branch, in order: the shared
    /// guards; the position-workflow and not-required gates; the
    /// clearance completion gate or the assigned-colleague /
    /// Company-IT split (`read10` same-person probe); the clearance
    /// attachment binding; and the `write11` completion update.
    #[allow(clippy::too_many_arguments)]
    async fn task_complete_body(
        &mut self,
        access: &CalendarAccess,
        id: &str,
        expected_version: i64,
        status: TaskCompletionStatus,
        reason: &str,
        references: &[ClearanceReference],
        attachment_set_ids: &[String],
        record_id: &str,
        key: &str,
        now: i64,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let actor = self.actor.clone();
        let Some(task) = self.write_port.clone().ok_or_else(command_unavailable)?.task_row(&mut *self.connection, id, &actor.company_id)
            .await
            .map_err(write_err)?
        else {
            return Err(not_found("Task not found."));
        };
        Self::require_placement(
            access,
            &actor.company_id,
            task.branch_id.as_deref(),
            task.department_id.as_deref(),
        )?;
        expected(task.version, Some(expected_version))?;
        if task.status != "pending" {
            return Err(conflict(
                "INVALID_TRANSITION",
                "Only pending preparation tasks can be changed.",
            ));
        }
        let view = CalendarTaskView::from(&task);
        if task.kind == "position" {
            return Err(conflict(
                "PRIVILEGED_WORKFLOW",
                "Position preparation completes through the access package workflow.",
            ));
        }
        let clearance = task.clearance_type.is_some();
        if !clearance && status == TaskCompletionStatus::NotRequired {
            return Err(BusinessError::invalid(
                "INVALID_TRANSITION",
                "Not required is available for retirement clearance tasks.",
            ));
        }
        if clearance {
            let ports = self.task_ports.clone().ok_or_else(command_unavailable)?;
            ports
                .clearance_completion(
                    &mut *self.connection,
                    &actor,
                    &view,
                    status,
                    reason,
                    references,
                )
                .await?;
        } else {
            let needs_it_gate = task.privileged || access.staff_person_id.is_none();
            let needs_it_gate = if needs_it_gate {
                true
            } else {
                !self.write_port.clone().ok_or_else(command_unavailable)?.same_person(&mut *self.connection,
                    task.assignee_id.as_deref(),
                    &actor.user_id,
                    &actor.company_id,
                )
                .await
                .map_err(write_err)?
            };
            if needs_it_gate {
                if !company_it(&actor) {
                    return Err(forbidden(
                        "Only the assigned colleague can complete this task; IT work requires Company IT authority.",
                    ));
                }
                self.need_permission("iam.directory.manage").await?;
            }
        }
        if clearance && !attachment_set_ids.is_empty() {
            let ports = self.task_ports.clone().ok_or_else(command_unavailable)?;
            ports
                .bind_clearance_attachments(
                    &mut *self.connection,
                    &actor,
                    &view,
                    attachment_set_ids,
                    key,
                )
                .await?;
        }
        let references_json = serde_json::to_string(
            &references
                .iter()
                .map(|reference| json!({"kind": reference.kind.as_str(), "id": reference.id}))
                .collect::<Vec<_>>(),
        )
        .unwrap_or_default();
        self.write_port.clone().ok_or_else(command_unavailable)?.prep_task_complete(&mut *self.connection,
            status.as_str(),
            reason,
            &references_json,
            &actor.user_id,
            now,
            id,
            &actor.company_id,
        )
        .await
        .map_err(write_err)?;
        Ok(CalendarCommandReceipt {
            id: record_id.to_owned(),
            version: task.version + 1,
            status: status.as_str().to_owned(),
            warnings: Vec::new(),
        })
    }

    /// Slice 4 shift dispatch: receipt replay first, then access,
    /// then the bound roster port (`rescheduleRosterShift` in the
    /// retained dispatch), the `write57` history row, and the
    /// shared receipt commit. Unbound, it fails closed before any
    /// write; the roster purchase boundary stays with the port's
    /// composition binding.
    pub async fn write_shift_reschedule(
        &mut self,
        kind: &CalendarCommandKind,
        key: &str,
    ) -> Result<CalendarCommandReceipt, BusinessError> {
        let operation = kind.operation();
        let record_id = kind.record_id(key);
        let now = self.clock.now().get();
        let actor = self.actor.clone();
        let fingerprint = command_fingerprint(&actor, &operation, &record_id, kind);
        if let Some(receipt) = self.stored_receipt(key, &fingerprint).await? {
            return Ok(receipt);
        }
        let _access = self.access().await?;
        let result = match kind {
            CalendarCommandKind::ShiftReschedule {
                id,
                expected_version,
                date,
                start_time,
                end_time,
                reason,
            } => {
                let ports = self.task_ports.clone().ok_or_else(command_unavailable)?;
                let input = CalendarShiftReschedule {
                    id: id.clone(),
                    expected_version: *expected_version,
                    date: date.clone(),
                    start_time: start_time.clone(),
                    end_time: end_time.clone(),
                    reason: reason.clone(),
                };
                ports
                    .reschedule_roster_shift(&mut *self.connection, &actor, &input)
                    .await?
            }
            _ => return Err(invalid_action()),
        };
        self.finish_command(kind, key, &operation, &record_id, &fingerprint, result, now)
            .await
    }

    /// Local `YYYY-MM-DDTHH:MM` renderings of two instants in
    /// `timezone` (`wp_cal_read_01`): the instant binds travel as UTC
    /// timestamps through the `AT TIME ZONE 'UTC'` leg, then render
    /// in the appointment zone.
    pub async fn local_start_end(
        &mut self,
        starts_at: i64,
        ends_at: i64,
        timezone: &str,
    ) -> Result<(String, String), BusinessError> {
        let start_utc = utc_timestamp_text(starts_at);
        let end_utc = utc_timestamp_text(ends_at);
        let result = self
            .read_kind(
                READ_01,
                vec![
                    json!(start_utc),
                    json!(timezone),
                    json!(end_utc),
                    json!(timezone),
                    json!(start_utc),
                    json!("UTC"),
                    json!(timezone),
                    json!(end_utc),
                    json!("UTC"),
                    json!(timezone),
                ],
            )
            .await?;
        let start_local = result
            .get("start_local")
            .and_then(Value::as_str)
            .ok_or_else(invalid_row)?
            .to_owned();
        let end_local = result
            .get("end_local")
            .and_then(Value::as_str)
            .ok_or_else(invalid_row)?
            .to_owned();
        Ok((start_local, end_local))
    }

    /// `calendar-index-facts.ts::read2` bounds: local `from`/`to` wall times
    /// in `timezone` to epoch milliseconds (`wp_cal_read_68`).
    pub async fn interval_bounds(
        &mut self,
        from: &str,
        to: &str,
        timezone: &str,
    ) -> Result<(i64, i64), BusinessError> {
        let result = self
            .read_kind(
                READ_68,
                vec![json!(from), json!(timezone), json!(to), json!(timezone)],
            )
            .await?;
        let from_ms = result
            .get("from_ms")
            .and_then(Value::as_i64)
            .ok_or_else(invalid_row)?;
        let to_ms = result
            .get("to_ms")
            .and_then(Value::as_i64)
            .ok_or_else(invalid_row)?;
        Ok((from_ms, to_ms))
    }

    /// Authorized calendar history for record ids (`wp_cal_read_69`, the
    /// retired index read5). Rows carry `record_id/action/actor/at`.
    pub async fn history(&mut self, record_ids: &[String]) -> Result<Vec<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_69,
                vec![json!(self.actor.company_id), json!(record_ids)],
            )
            .await?;
        result.as_array().cloned().ok_or_else(invalid_row)
    }

    /// One appointment row by id (`wp_cal_read_12`), or `None` outside the
    /// actor's Company.
    pub async fn appointment_row(
        &mut self,
        appointment_id: &str,
    ) -> Result<Option<Value>, BusinessError> {
        self.appointment_row_with(appointment_id, READ_12).await
    }

    /// One appointment row by id under an explicit read kind
    /// (`wp_cal_read_37` serves the Slice 2 invitation arms; the SQL
    /// literal is the same as `wp_cal_read_12`).
    pub async fn appointment_row_with(
        &mut self,
        appointment_id: &str,
        read_kind: &'static str,
    ) -> Result<Option<Value>, BusinessError> {
        let result = self
            .read_kind(
                read_kind,
                vec![json!(appointment_id), json!(self.actor.company_id)],
            )
            .await?;
        Ok(if result.is_null() { None } else { Some(result) })
    }

    /// The actor's attendance row for an appointment (`wp_cal_read_38`:
    /// company, appointment, user), or `None` when not attending.
    pub async fn attendance_row(
        &mut self,
        appointment_id: &str,
        user_id: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_38,
                vec![
                    json!(self.actor.company_id),
                    json!(appointment_id),
                    json!(user_id),
                ],
            )
            .await?;
        Ok(if result.is_null() { None } else { Some(result) })
    }

    /// The organizer attendee row for an appointment (`wp_cal_read_42`).
    pub async fn organizer_row(
        &mut self,
        appointment_id: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_42,
                vec![json!(appointment_id), json!(self.actor.company_id)],
            )
            .await?;
        Ok(if result.is_null() { None } else { Some(result) })
    }

    /// The recurrence series row for an appointment (`wp_cal_read_03`,
    /// appointment bind only, no Company predicate), or `None` when
    /// the appointment does not repeat.
    pub async fn series_row(
        &mut self,
        appointment_id: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let result = self
            .read_kind(READ_03, vec![json!(appointment_id)])
            .await?;
        Ok(if result.is_null() { None } else { Some(result) })
    }

    /// Every attendee user id of an appointment (`wp_cal_read_04`).
    pub async fn appointment_users(
        &mut self,
        appointment_id: &str,
    ) -> Result<Vec<String>, BusinessError> {
        let result = self
            .read_kind(
                READ_04,
                vec![json!(appointment_id), json!(self.actor.company_id)],
            )
            .await?;
        let rows = result.as_array().cloned().ok_or_else(invalid_row)?;
        let mut users = Vec::with_capacity(rows.len());
        for row in &rows {
            users.push(
                row.get("user_id")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid_row)?
                    .to_owned(),
            );
        }
        Ok(users)
    }

    /// Every attendee state row of an appointment (`wp_cal_read_30`).
    pub async fn attendee_state(
        &mut self,
        appointment_id: &str,
    ) -> Result<Vec<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_30,
                vec![json!(appointment_id), json!(self.actor.company_id)],
            )
            .await?;
        result.as_array().cloned().ok_or_else(invalid_row)
    }

    /// Every participant person row of an appointment
    /// (`wp_cal_read_13`).
    pub async fn participant_rows(
        &mut self,
        appointment_id: &str,
    ) -> Result<Vec<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_13,
                vec![json!(appointment_id), json!(self.actor.company_id)],
            )
            .await?;
        result.as_array().cloned().ok_or_else(invalid_row)
    }

    /// The exact reminder-configuration image for one attendee
    /// (`wp_cal_read_66`), or `None` when no joined row exists.
    pub async fn reminder_configuration(
        &mut self,
        appointment_id: &str,
        user_id: &str,
    ) -> Result<Option<String>, BusinessError> {
        let result = self
            .read_kind(
                READ_66,
                vec![
                    json!(appointment_id),
                    json!(self.actor.company_id),
                    json!(user_id),
                ],
            )
            .await?;
        Ok(result
            .get("image")
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    /// Occurrence exception/ moved rows for an appointment list
    /// (`wp_cal_read_63`).
    pub async fn occurrence_exceptions(
        &mut self,
        appointment_ids: &[String],
    ) -> Result<Vec<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_63,
                vec![json!(self.actor.company_id), json!(appointment_ids)],
            )
            .await?;
        result.as_array().cloned().ok_or_else(invalid_row)
    }

    /// Occurrence responses for an appointment list (`wp_cal_read_64`).
    pub async fn occurrence_responses(
        &mut self,
        appointment_ids: &[String],
    ) -> Result<Vec<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_64,
                vec![json!(self.actor.company_id), json!(appointment_ids)],
            )
            .await?;
        result.as_array().cloned().ok_or_else(invalid_row)
    }

    /// Moved (rescheduled, non-cancelled) occurrences of one appointment
    /// (`wp_cal_read_62`).
    pub async fn moved_occurrences(
        &mut self,
        appointment_id: &str,
    ) -> Result<Vec<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_62,
                vec![json!(appointment_id), json!(self.actor.company_id)],
            )
            .await?;
        result.as_array().cloned().ok_or_else(invalid_row)
    }

    /// One occurrence exception change by key (`wp_cal_read_60`).
    pub async fn occurrence_exception(
        &mut self,
        appointment_id: &str,
        occurrence_key: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_60,
                vec![
                    json!(appointment_id),
                    json!(self.actor.company_id),
                    json!(occurrence_key),
                ],
            )
            .await?;
        Ok(if result.is_null() { None } else { Some(result) })
    }

    /// One occurrence response by key and user (`wp_cal_read_61`).
    pub async fn occurrence_response(
        &mut self,
        appointment_id: &str,
        occurrence_key: &str,
        user_id: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let result = self
            .read_kind(
                READ_61,
                vec![
                    json!(appointment_id),
                    json!(self.actor.company_id),
                    json!(occurrence_key),
                    json!(user_id),
                ],
            )
            .await?;
        Ok(if result.is_null() { None } else { Some(result) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> CalendarActor {
        CalendarActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            branch_id: None,
            department_id: None,
            ..Default::default()
        }
    }

    #[test]
    fn calendar_actor_requires_company_and_user() {
        assert!(actor().valid());
        assert!(
            !CalendarActor {
                company_id: String::new(),
                ..actor()
            }
            .valid()
        );
        assert!(
            !CalendarActor {
                user_id: String::new(),
                ..actor()
            }
            .valid()
        );
    }

    #[test]
    fn descendants_and_within_scope_match_the_retained_access_rules() {
        let nodes = vec![
            CalendarNode {
                id: "company-1".into(),
                parent_id: None,
                name: "Co".into(),
                kind: "company".into(),
                branch_id: None,
            },
            CalendarNode {
                id: "branch-1".into(),
                parent_id: Some("company-1".into()),
                name: "Br".into(),
                kind: "branch".into(),
                branch_id: None,
            },
            CalendarNode {
                id: "dept-1".into(),
                parent_id: Some("branch-1".into()),
                name: "De".into(),
                kind: "department".into(),
                branch_id: Some("branch-1".into()),
            },
            CalendarNode {
                id: "dept-2".into(),
                parent_id: Some("branch-1".into()),
                name: "De2".into(),
                kind: "department".into(),
                branch_id: Some("branch-1".into()),
            },
        ];
        assert_eq!(
            descendants(&nodes, "branch-1"),
            vec!["branch-1".to_owned(), "dept-1".to_owned(), "dept-2".to_owned()]
        );
        assert_eq!(descendants(&nodes, "company-1").len(), 4);
        let access = CalendarAccess {
            nodes: nodes.clone(),
            scope_ids: descendants(&nodes, "branch-1"),
            staff_person_id: None,
        };
        assert!(within_scope(&access, "company-1", None, Some("dept-1")));
        assert!(within_scope(&access, "company-1", Some("branch-1"), None));
        assert!(!within_scope(&access, "company-1", None, None));
        assert!(!within_scope(&access, "company-1", Some("company-1"), None));
    }

    #[test]
    fn has_permission_uses_snapshot_then_builtin_publish_roles() {
        let mut actor = actor();
        actor.role = Some("hr_admin".into());
        assert!(actor.has_permission("calendar.announcements.publish"));
        // Same live catalog role set grants manage when the
        // snapshot carries no permission list.
        assert!(actor.has_permission("calendar.appointments.manage"));
        actor.permissions = vec!["something.else".into()];
        assert!(!actor.has_permission("calendar.announcements.publish"));
        actor.permissions = vec!["calendar.announcements.publish".into()];
        assert!(actor.has_permission("calendar.announcements.publish"));
        actor.permissions = Vec::new();
        actor.role = Some("viewer".into());
        assert!(!actor.has_permission("calendar.announcements.publish"));
    }

    #[test]
    fn task_permission_fallbacks_match_the_live_catalog_roles() {
        let mut directory_actor = actor();
        directory_actor.role = Some("it_admin".into());
        // Holding scope from the catalog; an absent scope kind keeps
        // the retained scope-check pass-through.
        assert!(directory_actor.has_permission("iam.directory.manage"));
        assert!(!directory_actor.has_permission("organization.manage"));
        directory_actor.assignment_scope = Some("branch".into());
        assert!(!directory_actor.has_permission("iam.directory.manage"));

        let mut org_actor = actor();
        org_actor.role = Some("hr_admin".into());
        assert!(org_actor.has_permission("organization.manage"));
        assert!(!org_actor.has_permission("iam.directory.manage"));
        // A present snapshot list replaces the fallback entirely.
        org_actor.permissions = vec!["organization.manage".into()];
        assert!(org_actor.has_permission("organization.manage"));
        assert!(!org_actor.has_permission("iam.directory.manage"));

        // Company-IT fact: permission plus no selected workspace.
        let mut it_actor = actor();
        it_actor.permissions = vec!["iam.directory.manage".into()];
        assert!(company_it(&it_actor));
        it_actor.branch_id = Some("branch-1".into());
        assert!(!company_it(&it_actor));
        it_actor.branch_id = None;
        it_actor.department_id = Some("dept-1".into());
        assert!(!company_it(&it_actor));
    }

    #[test]
    fn fingerprint_omits_absent_members_and_is_deterministic() {
        let kind = crate::domain::calendar_command::parse_calendar_command(&json!({
            "action":"announcement.status","id":"ann-1","expectedVersion":1,"status":"published"
        }))
        .unwrap();
        let first = command_fingerprint(&actor(), "calendar.announcement.status", "ann-1", &kind);
        let second = command_fingerprint(&actor(), "calendar.announcement.status", "ann-1", &kind);
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        let mut other = actor();
        other.branch_id = Some("branch-1".into());
        assert_ne!(first, command_fingerprint(&other, "calendar.announcement.status", "ann-1", &kind));
        assert_eq!(
            authority_json(&actor()),
            r#"{"companyId":"company-1"}"#
        );
    }

    #[test]
    fn calendar_data_unavailable_is_the_fail_closed_code() {
        let error = data_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    #[test]
    fn bangkok_today_matches_the_retained_today_default() {
        // 1970-01-01T00:00Z is 07:00 the same day in Bangkok.
        assert_eq!(bangkok_today(0), "1970-01-01");
        // 2026-12-12T00:00Z -> 07:00 Bangkok, same date.
        assert_eq!(bangkok_today(1_797_033_600_000), "2026-12-12");
        // One millisecond before 2026-12-12T17:00Z is still 2026-12-12
        // 23:59:59.999 in Bangkok; at 17:00Z Bangkok rolls to the 13th.
        assert_eq!(bangkok_today(1_797_094_799_999), "2026-12-12");
        assert_eq!(bangkok_today(1_797_094_800_000), "2026-12-13");
        // Leap day and year boundary stay on their civil dates.
        assert_eq!(bangkok_today(1_835_438_400_000), "2028-02-29");
        assert_eq!(bangkok_today(1_767_225_600_000), "2026-01-01");
    }

    #[test]
    fn add_days_matches_roster_calendar_arithmetic() {
        assert_eq!(add_days("2026-12-01", -1), "2026-11-30");
        assert_eq!(add_days("2026-01-01", -1), "2025-12-31");
        assert_eq!(add_days("2028-02-28", 1), "2028-02-29");
        assert_eq!(add_days("2026-02-28", 1), "2026-03-01");
        assert_eq!(add_days("1970-01-01", 0), "1970-01-01");
    }

    #[test]
    fn utc_timestamp_text_renders_epoch_milliseconds_in_utc() {
        assert_eq!(utc_timestamp_text(0), "1970-01-01 00:00:00");
        assert_eq!(utc_timestamp_text(1_797_033_600_000), "2026-12-12 00:00:00");
        assert_eq!(utc_timestamp_text(-1), "1969-12-31 23:59:59");
        assert_eq!(utc_timestamp_text(1_835_395_200_000), "2028-02-29 00:00:00");
    }
}
