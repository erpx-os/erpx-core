//! Native calendar POST ingress (Slice 1: announcements; Slice 2:
//! appointment invitation responses; Slice 3: appointment lifecycle;
//! Slice 4: tasks, shifts and the bare root) and the write port.
//! Composition mounts the router beside the calendar GET router and
//! supplies the backend (the same `CalendarBackend` object, bound
//! with the Holding id via `with_purchase_holding` and the task ports
//! via `with_task_ports`); the gateway templates are the cutover
//! switches, and every other calendar POST stays with the retained
//! TypeScript handlers.

pub use crate::adapters::calendar_post_http::{
    CalendarPostBackend, CalendarPostFuture, CalendarPostReply, CalendarPostRequest,
    CalendarPostState, CalendarPostTarget, CalendarProduct, calendar_post_router,
    write_announcements, write_appointments, write_calendar, write_shifts, write_tasks,
    write_unknown,
};
pub use crate::domain::calendar_command::{
    AnnouncementStatus, AppointmentAttendance, AppointmentAttendeeInput, AppointmentGuest,
    AppointmentRecurrence, AppointmentResponse, AppointmentScope, AppointmentStatus,
    CalendarCommandKind, CalendarCommandReceipt, ChangeScope, parse_calendar_command,
};
