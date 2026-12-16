//! Organization-owned facts consumed by the native staff-settings store.
//!
//! Operations owns the serializable transaction and the command receipt. The
//! composed port lends its connection to the Organization facts; the default
//! refuses every cross-owner effect so no adapter can skip owner validation.

use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;
use std::{future::Future, pin::Pin};

pub type StaffOrganizationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct StaffOrganizationRequest<'a> {
    pub company_id: &'a str,
    pub engagement_id: &'a str,
    pub level_id: &'a str,
    pub require_active: bool,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct LeaveDefaultRequest<'a> {
    pub company_id: &'a str,
    pub engagement_id: &'a str,
    pub level_id: &'a str,
    pub prior_level_id: Option<&'a str>,
    pub command_key: &'a str,
    pub actor_id: &'a str,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct HeadAppointmentRequest<'a> {
    pub company_id: &'a str,
    pub department_id: &'a str,
    pub person_id: &'a str,
    pub user_id: &'a str,
    pub assignment_id: &'a str,
    pub command_key: &'a str,
    pub reason: &'a str,
    pub version: i64,
    pub now: i64,
}

pub trait StaffOrganizationPort: Send + Sync {
    fn validate_staff<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: StaffOrganizationRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()>;

    fn stage_leave_default<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: LeaveDefaultRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()>;

    fn record_head_appointment<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: HeadAppointmentRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()>;
}

/// Fail-closed default: no Organization witness means no assign/head write.
pub struct NoStaffOrganizationPort;

impl StaffOrganizationPort for NoStaffOrganizationPort {
    fn validate_staff<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: StaffOrganizationRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()> {
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "STAFF_SETTINGS_CROSS_OWNER_PORT_REQUIRED",
                "Organization staff-placement validation is not mounted.",
            ))
        })
    }

    fn stage_leave_default<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: LeaveDefaultRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()> {
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "STAFF_SETTINGS_CROSS_OWNER_PORT_REQUIRED",
                "Organization leave-default recommendation is not mounted.",
            ))
        })
    }

    fn record_head_appointment<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: HeadAppointmentRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()> {
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "STAFF_SETTINGS_CROSS_OWNER_PORT_REQUIRED",
                "Organization appointment authority is not mounted.",
            ))
        })
    }
}
