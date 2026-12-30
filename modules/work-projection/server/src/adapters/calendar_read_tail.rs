use crate::adapters::calendar_read::{CalendarReadCommand, execute_calendar_read};
use crate::application::calendar_read_tail::{CalendarReadFuture, CalendarReadPort};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;

pub struct PgCalendarReadTail<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgCalendarReadTail<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl CalendarReadPort for PgCalendarReadTail<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn read<'a>(
        &'a mut self,
        kind: &'static str,
        values: Vec<Value>,
        company_id: &'a str,
    ) -> CalendarReadFuture<'a, Self::Error> {
        Box::pin(async move {
            let command = CalendarReadCommand {
                kind,
                values: &values,
                company_id,
            };
            execute_calendar_read(&mut *self.connection, &command).await
        })
    }
}
