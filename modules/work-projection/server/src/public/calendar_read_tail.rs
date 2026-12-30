//! Owner-local public port for the Work calendar read tail.
//!
//! The typed application service and its domain records are exposed here for a
//! future composition mount. This slice deliberately stops at the owner
//! boundary: nothing is wired into `platform/composition/**` and no TypeScript
//! consumer is deleted.
pub use crate::application::calendar_read_tail::family_of;
use crate::adapters::calendar_read_tail::PgCalendarReadTail;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

pub struct CalendarReadTail<'a> {
    inner: crate::application::calendar_read_tail::CalendarReadTail<
        'a,
        PgCalendarReadTail<'a>,
    >,
}

impl<'a> CalendarReadTail<'a> {
    pub fn new(connection: &'a mut PgConnection, company_id: &'a str) -> Self {
        Self {
            inner: crate::application::calendar_read_tail::CalendarReadTail::new(
                PgCalendarReadTail::new(connection),
                company_id,
            ),
        }
    }

    pub async fn appointment_row(
        &mut self,
        id: &str,
    ) -> Result<
        Option<crate::domain::calendar_read_tail::AppointmentRow>,
        PgTransactionError<BusinessError>,
    > {
        self.inner.appointment_row(id).await
    }

    pub async fn occurrence_exception(
        &mut self,
        appointment_id: &str,
        occurrence_key: &str,
    ) -> Result<
        Option<crate::domain::calendar_read_tail::OccurrenceExceptionChange>,
        PgTransactionError<BusinessError>,
    > {
        self.inner
            .occurrence_exception(appointment_id, occurrence_key)
            .await
    }

    pub async fn occurrence_response(
        &mut self,
        appointment_id: &str,
        occurrence_key: &str,
        user_id: &str,
    ) -> Result<
        Option<crate::domain::calendar_read_tail::OccurrenceResponseValue>,
        PgTransactionError<BusinessError>,
    > {
        self.inner
            .occurrence_response(appointment_id, occurrence_key, user_id)
            .await
    }

    pub async fn moved_occurrences(
        &mut self,
        appointment_id: &str,
    ) -> Result<Vec<crate::domain::calendar_read_tail::MovedOccurrence>, PgTransactionError<BusinessError>>
    {
        self.inner.moved_occurrences(appointment_id).await
    }

    pub async fn occurrence_exceptions(
        &mut self,
        appointment_ids: &[&str],
    ) -> Result<Vec<crate::domain::calendar_read_tail::OccurrenceException>, PgTransactionError<BusinessError>>
    {
        self.inner.occurrence_exceptions(appointment_ids).await
    }

    pub async fn occurrence_responses(
        &mut self,
        appointment_ids: &[&str],
    ) -> Result<Vec<crate::domain::calendar_read_tail::OccurrenceResponse>, PgTransactionError<BusinessError>>
    {
        self.inner.occurrence_responses(appointment_ids).await
    }

    pub async fn appointment_version(
        &mut self,
        id: &str,
    ) -> Result<Option<crate::domain::calendar_read_tail::AppointmentVersion>, PgTransactionError<BusinessError>>
    {
        self.inner.appointment_version(id).await
    }

    pub async fn reminder_configuration(
        &mut self,
        id: &str,
        user_id: &str,
    ) -> Result<
        Option<crate::domain::calendar_read_tail::ReminderConfiguration>,
        PgTransactionError<BusinessError>,
    > {
        self.inner.reminder_configuration(id, user_id).await
    }

    pub async fn reminder_authorization(
        &mut self,
        id: &str,
        recipient_id: &str,
    ) -> Result<
        Option<crate::domain::calendar_read_tail::ReminderAuthorization>,
        PgTransactionError<BusinessError>,
    > {
        self.inner.reminder_authorization(id, recipient_id).await
    }
}
pub use crate::domain::calendar_read_tail::{
    AppointmentRow, AppointmentVersion, CalendarReadFamily, MovedOccurrence, OccurrenceException,
    OccurrenceExceptionChange, OccurrenceResponse, OccurrenceResponseValue, ReminderAuthorization,
    ReminderConfiguration,
};
