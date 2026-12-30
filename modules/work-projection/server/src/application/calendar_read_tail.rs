//! Typed application port for the owner-local Work calendar read tail.
//!
//! Every method executes one allow-listed native read through the
//! feature-owned `CalendarReadPort` and decodes the exact row shape the
//! retained TypeScript facts return. No SQL, no composition mount and no
//! TypeScript fallback live here; the TypeScript consumers stay reachable
//! until the lead's cutover.
use crate::domain::calendar_read_tail::{
    AppointmentRow, AppointmentVersion, CalendarReadFamily, MovedOccurrence,
    OccurrenceException, OccurrenceExceptionChange, OccurrenceResponse,
    OccurrenceResponseValue, READ_12, READ_26, READ_37, READ_60, READ_61, READ_62, READ_63,
    READ_64, READ_65, READ_66, READ_67, ReminderAuthorization, ReminderConfiguration,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type CalendarReadFuture<'a, E> =
    Pin<Box<dyn Future<Output = Result<Value, E>> + Send + 'a>>;

pub trait CalendarReadPort: Send {
    type Error: From<BusinessError> + Send;

    fn read<'a>(
        &'a mut self,
        kind: &'static str,
        values: Vec<Value>,
        company_id: &'a str,
    ) -> CalendarReadFuture<'a, Self::Error>;
}

pub fn family_of(kind: &str) -> Option<CalendarReadFamily> {
    match kind {
        READ_12 | READ_26 | READ_37 => Some(CalendarReadFamily::AppointmentRow),
        READ_60 | READ_61 | READ_62 | READ_63 | READ_64 => Some(CalendarReadFamily::Occurrence),
        READ_65 | READ_66 | READ_67 => Some(CalendarReadFamily::ReminderAuthority),
        _ => None,
    }
}

fn invalid<E: From<BusinessError>>() -> E {
    E::from(BusinessError::invalid(
        "WORK_CALENDAR_READ_INVALID",
        "The native calendar read tail returned an unexpected row.",
    ))
}

fn one<T: DeserializeOwned, E: From<BusinessError>>(value: Value) -> Result<Option<T>, E> {
    if value.is_null() {
        Ok(None)
    } else {
        serde_json::from_value(value).map(Some).map_err(|_| invalid())
    }
}

fn many<T: DeserializeOwned, E: From<BusinessError>>(value: Value) -> Result<Vec<T>, E> {
    serde_json::from_value(value).map_err(|_| invalid())
}

pub struct CalendarReadTail<'a, P: CalendarReadPort> {
    port: P,
    company_id: &'a str,
}

impl<'a, P: CalendarReadPort> CalendarReadTail<'a, P> {
    pub fn new(port: P, company_id: &'a str) -> Self {
        Self { port, company_id }
    }

    async fn read(
        &mut self,
        kind: &'static str,
        values: Vec<Value>,
    ) -> Result<Value, P::Error> {
        let company_id = self.company_id;
        self.port.read(kind, values, company_id).await
    }

    pub async fn appointment_row(
        &mut self,
        id: &str,
    ) -> Result<Option<AppointmentRow>, P::Error> {
        let result = self.read(READ_12, vec![json!(id), json!(self.company_id)]).await?;
        one(result)
    }

    pub async fn occurrence_exception(
        &mut self,
        appointment_id: &str,
        occurrence_key: &str,
    ) -> Result<Option<OccurrenceExceptionChange>, P::Error> {
        let result = self
            .read(
                READ_60,
                vec![
                    json!(appointment_id),
                    json!(self.company_id),
                    json!(occurrence_key),
                ],
            )
            .await?;
        one(result)
    }

    pub async fn occurrence_response(
        &mut self,
        appointment_id: &str,
        occurrence_key: &str,
        user_id: &str,
    ) -> Result<Option<OccurrenceResponseValue>, P::Error> {
        let result = self
            .read(
                READ_61,
                vec![
                    json!(appointment_id),
                    json!(self.company_id),
                    json!(occurrence_key),
                    json!(user_id),
                ],
            )
            .await?;
        one(result)
    }

    pub async fn moved_occurrences(
        &mut self,
        appointment_id: &str,
    ) -> Result<Vec<MovedOccurrence>, P::Error> {
        let result = self
            .read(READ_62, vec![json!(appointment_id), json!(self.company_id)])
            .await?;
        many(result)
    }

    pub async fn occurrence_exceptions(
        &mut self,
        appointment_ids: &[&str],
    ) -> Result<Vec<OccurrenceException>, P::Error> {
        let result = self
            .read(
                READ_63,
                vec![json!(self.company_id), json!(appointment_ids)],
            )
            .await?;
        many(result)
    }

    pub async fn occurrence_responses(
        &mut self,
        appointment_ids: &[&str],
    ) -> Result<Vec<OccurrenceResponse>, P::Error> {
        let result = self
            .read(
                READ_64,
                vec![json!(self.company_id), json!(appointment_ids)],
            )
            .await?;
        many(result)
    }

    pub async fn appointment_version(
        &mut self,
        id: &str,
    ) -> Result<Option<AppointmentVersion>, P::Error> {
        let result = self.read(READ_65, vec![json!(id), json!(self.company_id)]).await?;
        one(result)
    }

    pub async fn reminder_configuration(
        &mut self,
        id: &str,
        user_id: &str,
    ) -> Result<Option<ReminderConfiguration>, P::Error> {
        let result = self
            .read(READ_66, vec![json!(id), json!(self.company_id), json!(user_id)])
            .await?;
        one(result)
    }

    pub async fn reminder_authorization(
        &mut self,
        id: &str,
        recipient_id: &str,
    ) -> Result<Option<ReminderAuthorization>, P::Error> {
        let result = self
            .read(
                READ_67,
                vec![json!(id), json!(self.company_id), json!(recipient_id)],
            )
            .await?;
        one(result)
    }
}
