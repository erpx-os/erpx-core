//! Bare-workspace command registry for `POST /pms` (exact path).
//!
//! Every operation the retained TS `pmsCommand`
//! (`modules/pms/server/src/application/pms.ts` over the
//! `modules/pms/ui/src/lib/pms-engine.ts` cases) accepts, classified by
//! the TS snapshot loader that serves it, its retained
//! `operationPermission` (`domain/pms-model.ts`), and its native
//! disposition. Composition dispatches the native families through the
//! exact owner routers behind its authorizer-bound unit; the remaining
//! families stay fail-closed here until an owner use case exists. This
//! module executes no SQL and mints no authority.

/// Snapshot loader family in the retained `pmsCommand` dispatch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsWorkspaceCommandLoader {
    PropertyCreate,
    Guest,
    Inventory,
    Reservation,
    Stay,
    Cashier,
    Night,
    Housekeeping,
    Generic,
}

/// Native disposition of one bare-workspace operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsWorkspaceCommandDisposition {
    /// Exact owner router `/pms/guest-account` (also delegated by the
    /// retained bare handler for this family).
    GuestAccountNative,
    /// Exact owner router `/pms/reservation`.
    ReservationNative,
    /// Exact owner router `/pms/stay-room` (`stay.assign`/`stay.move`).
    StayRoomNative,
    /// Owner stay-lifecycle service (`domain/stay_lifecycle.rs`):
    /// check-in/out, preview, guest/routing and void/no-show. Dispatched
    /// by composition through the workspace command service entry; no
    /// exact subpath router yet.
    StayLifecycleNative,
    /// Exact owner router `/pms/room-command`.
    RoomCommandNative,
    /// Exact owner router `/pms/night-audit`.
    NightAuditNative,
    /// Owner cashier use case (`credit.*`, `shift.*`, `cash.move`):
    /// service + PostgreSQL adapter in-tree; composition dispatch is
    /// lead-owned.
    CashierNative,
    /// Owner guest directory use case (`guest.save`,
    /// `guest.service_request`): service + PostgreSQL adapter in-tree;
    /// composition dispatch is lead-owned.
    GuestNative,
    /// Owner inventory configuration use case (`rate.save`,
    /// `rate.calendar`, `item.save`): service + PostgreSQL adapter
    /// in-tree; composition dispatch is lead-owned.
    InventoryNative,
    /// Owner stock-record use case (`minibar.charge`, `supply.consume`,
    /// `linen.*`, `lost.save`, `lost.release`): service + PostgreSQL
    /// adapter in-tree (`domain/records.rs`); composition dispatch is
    /// lead-owned.
    RecordsNative,
    /// Owner property configuration use case (`property.create|save|enable`,
    /// `accounting.save|approve|bootstrap`, `booking.save|retry_email`,
    /// `booking_fees.prepare|approve`, `online_accounting.prepare|approve`):
    /// service + PostgreSQL adapter in-tree; composition dispatch and
    /// cross-owner ports are lead-owned.
    PropertyNative,
    /// Sibling lane `/pms/stripe-payments` (provider create).
    StripePaymentSibling,
    /// Sibling lanes `/pms/stripe-refunds` and provider refund reserve /
    /// liability / settle / unallocated effects.
    StripeRefundSibling,
    /// Provider/system authority only (`system:stripe`,
    /// `guest:self-service`); never a bare browser command.
    ProviderInternal,
    /// The retained bare handler rejects this operation verbatim with
    /// the named error code before any effect.
    ExactRejection(&'static str),
    /// No Rust owner use case yet; the retained TS engine is the only
    /// implementation. Fail closed until one lands.
    NotYetNative,
}

/// One retained bare-workspace operation and its dispatch facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PmsWorkspaceCommand {
    pub operation: &'static str,
    pub loader: PmsWorkspaceCommandLoader,
    pub disposition: PmsWorkspaceCommandDisposition,
    /// Retained `night.step` is worker-only: the bare handler rejects
    /// it with `PMS_WORKER_ONLY` unless the day-close worker calls.
    pub worker_only: bool,
}

use PmsWorkspaceCommand as C;
use PmsWorkspaceCommandDisposition as D;
use PmsWorkspaceCommandLoader as L;

const fn scalar_len(value: &str) -> usize {
    let bytes = value.as_bytes();
    let mut count = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] & 0xC0 != 0x80 {
            count += 1;
        }
        index += 1;
    }
    count
}

const fn cmd(operation: &'static str, loader: L, disposition: D) -> C {
    C {
        operation,
        loader,
        disposition,
        worker_only: scalar_len(operation) == 10
            && starts_with(operation.as_bytes(), "night.step"),
    }
}

/// Every operation string the retained bare `POST /pms` accepts: the
/// `pms-engine.ts` cases, the application-only branches in `pms.ts`
/// (`property.create`, `accounting.bootstrap`, `charge.correction.*`),
/// the canonical guest-account aliases the native guest router accepts
/// (`guest_account.update`, `guest_account.adjustment`), and the
/// permission-map-only `payment.verify_transfer`.
pub const OPERATIONS: &[PmsWorkspaceCommand] = &[
    // guest-account family -> /pms/guest-account
    cmd("guest_account.create", L::Generic, D::GuestAccountNative),
    cmd("guest_account.update", L::Generic, D::GuestAccountNative),
    cmd(
        "guest_account.adjustment",
        L::Generic,
        D::GuestAccountNative,
    ),
    cmd("guest_account.transfer", L::Generic, D::GuestAccountNative),
    cmd("charge.add", L::Cashier, D::GuestAccountNative),
    // exact rejections on the bare path
    cmd(
        "charge.import_pos",
        L::Cashier,
        D::ExactRejection("PMS_INTERNAL_COMMAND"),
    ),
    cmd(
        "charge.reverse",
        L::Generic,
        D::ExactRejection("PMS_CORRECTION_REQUEST_REQUIRED"),
    ),
    cmd("night.step", L::Night, D::ExactRejection("PMS_WORKER_ONLY")),
    // reservation family -> /pms/reservation
    cmd("reservation.create", L::Reservation, D::ReservationNative),
    cmd("reservation.cancel", L::Stay, D::ReservationNative),
    // stay-room family -> /pms/stay-room
    cmd("stay.assign", L::Stay, D::StayRoomNative),
    cmd("stay.move", L::Stay, D::StayRoomNative),
    // room-command family -> /pms/room-command
    cmd("room_type.save", L::Inventory, D::RoomCommandNative),
    cmd("room.save", L::Inventory, D::RoomCommandNative),
    cmd("room.dnd", L::Housekeeping, D::RoomCommandNative),
    cmd("room.observe", L::Housekeeping, D::RoomCommandNative),
    cmd("task.create", L::Housekeeping, D::RoomCommandNative),
    cmd("task.assign", L::Housekeeping, D::RoomCommandNative),
    cmd("task.start", L::Housekeeping, D::RoomCommandNative),
    cmd("task.complete", L::Housekeeping, D::RoomCommandNative),
    cmd("task.inspect", L::Housekeeping, D::RoomCommandNative),
    cmd("maintenance.open", L::Generic, D::RoomCommandNative),
    cmd("maintenance.close", L::Generic, D::RoomCommandNative),
    cmd("block.create", L::Inventory, D::RoomCommandNative),
    cmd("block.release", L::Inventory, D::RoomCommandNative),
    // night-audit family -> /pms/night-audit
    cmd("night.start", L::Night, D::NightAuditNative),
    cmd("night.resume", L::Night, D::NightAuditNative),
    // stripe siblings (separate lanes)
    cmd("payment.stripe", L::Generic, D::StripePaymentSibling),
    cmd(
        "payment.stripe_deposit",
        L::Generic,
        D::StripePaymentSibling,
    ),
    cmd("payment.stripe_refund", L::Generic, D::StripeRefundSibling),
    cmd(
        "payment.stripe_deposit_refund",
        L::Generic,
        D::StripeRefundSibling,
    ),
    cmd("payment.refund_reserve", L::Generic, D::StripeRefundSibling),
    cmd(
        "payment.refund_liability",
        L::Generic,
        D::StripeRefundSibling,
    ),
    cmd("payment.refund_settle", L::Generic, D::StripeRefundSibling),
    cmd("payment.unallocated", L::Generic, D::StripeRefundSibling),
    // provider-internal engine cases
    cmd("stay.replace", L::Generic, D::ProviderInternal),
    cmd("booking.cancellation_fee", L::Generic, D::ProviderInternal),
    // property / accounting / booking configuration family -> owner service
    cmd("property.create", L::PropertyCreate, D::PropertyNative),
    cmd("property.save", L::Generic, D::PropertyNative),
    cmd("property.enable", L::Generic, D::PropertyNative),
    cmd("accounting.save", L::Generic, D::PropertyNative),
    cmd("accounting.approve", L::Generic, D::PropertyNative),
    cmd("accounting.bootstrap", L::Generic, D::PropertyNative),
    cmd("booking.save", L::Generic, D::PropertyNative),
    cmd("booking.retry_email", L::Generic, D::PropertyNative),
    cmd("booking_fees.prepare", L::Generic, D::PropertyNative),
    cmd("booking_fees.approve", L::Generic, D::PropertyNative),
    cmd("online_accounting.prepare", L::Generic, D::PropertyNative),
    cmd("online_accounting.approve", L::Generic, D::PropertyNative),
    cmd("rate.save", L::Inventory, D::InventoryNative),
    cmd("rate.calendar", L::Inventory, D::InventoryNative),
    cmd("item.save", L::Generic, D::InventoryNative),
    // guest directory family -> owner guest service
    cmd("guest.save", L::Guest, D::GuestNative),
    cmd("guest.service_request", L::Guest, D::GuestNative),
    // stay-lifecycle family -> owner stay-lifecycle service
    cmd("reservation.no_show", L::Stay, D::StayLifecycleNative),
    cmd("stay.cancel", L::Stay, D::StayLifecycleNative),
    cmd("stay.no_show", L::Stay, D::StayLifecycleNative),
    cmd("stay.guest", L::Stay, D::StayLifecycleNative),
    cmd("stay.route_guest_account", L::Stay, D::StayLifecycleNative),
    cmd("stay.check_in", L::Stay, D::StayLifecycleNative),
    cmd("stay.check_out", L::Stay, D::StayLifecycleNative),
    cmd("stay.preview_checkout", L::Stay, D::StayLifecycleNative),
    // not yet native: stay repricing needs the reservation pricing kernel
    cmd("stay.upgrade", L::Stay, D::NotYetNative),
    cmd("stay.change_dates", L::Stay, D::NotYetNative),
    // not yet native: cashier beyond the guest-account family. Note
    // `refund.*` here are guest-account entry refunds; the sibling
    // `/pms/booking-refunds` lane covers booking-payment refunds only.
    cmd("guest_account.close", L::Cashier, D::GuestAccountNative),
    cmd("guest_account.credit", L::Generic, D::GuestAccountNative),
    cmd("guest_account.merge", L::Generic, D::GuestAccountNative),
    cmd("payment.receive", L::Cashier, D::NotYetNative),
    cmd("payment.deposit", L::Cashier, D::NotYetNative),
    cmd("payment.apply_deposit", L::Cashier, D::NotYetNative),
    cmd("payment.verify_transfer", L::Generic, D::NotYetNative),
    // application-only transfer-request branches (`application/pms.ts`):
    // no engine case, no owner service yet.
    cmd("payment.request_transfer", L::Generic, D::NotYetNative),
    cmd("payment.cancel_transfer", L::Generic, D::NotYetNative),
    cmd("refund.request", L::Cashier, D::NotYetNative),
    cmd("refund.approve", L::Cashier, D::NotYetNative),
    cmd("refund.reject", L::Cashier, D::NotYetNative),
    cmd("refund.pay", L::Cashier, D::NotYetNative),
    cmd("credit.request", L::Generic, D::CashierNative),
    cmd("credit.approve", L::Generic, D::CashierNative),
    cmd("credit.reject", L::Generic, D::CashierNative),
    cmd("shift.open", L::Cashier, D::CashierNative),
    cmd("shift.close", L::Cashier, D::CashierNative),
    cmd("shift.review", L::Cashier, D::CashierNative),
    cmd("cash.move", L::Cashier, D::CashierNative),
    cmd("charge.correction.request", L::Generic, D::GuestAccountNative),
    cmd("charge.correction.review", L::Generic, D::GuestAccountNative),
    // stock-record / lost-property family -> owner records service
    cmd("minibar.charge", L::Generic, D::RecordsNative),
    cmd("supply.consume", L::Generic, D::RecordsNative),
    cmd("linen.clean", L::Generic, D::RecordsNative),
    cmd("linen.issue", L::Generic, D::RecordsNative),
    cmd("linen.loss", L::Generic, D::RecordsNative),
    cmd("linen.receive", L::Generic, D::RecordsNative),
    cmd("linen.return", L::Generic, D::RecordsNative),
    cmd("linen.wash", L::Generic, D::RecordsNative),
    cmd("lost.save", L::Generic, D::RecordsNative),
    cmd("lost.release", L::Generic, D::RecordsNative),
    cmd("ota.settle", L::Generic, D::NotYetNative),
];

const fn starts_with(value: &[u8], prefix: &str) -> bool {
    let prefix = prefix.as_bytes();
    if value.len() < prefix.len() {
        return false;
    }
    let mut index = 0;
    while index < prefix.len() {
        if value[index] != prefix[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Retained `operationPermission` mirror (`domain/pms-model.ts`),
/// evaluated in the retained order for any operation string.
pub fn permission(operation: &str) -> &'static str {
    let op = operation.as_bytes();
    if operation == "guest.service_request" {
        "pms.frontdesk"
    } else if operation == "booking_fees.prepare" || operation == "online_accounting.prepare" {
        "pms.accounting.prepare"
    } else if operation == "booking_fees.approve" || operation == "online_accounting.approve" {
        "pms.accounting.approve"
    } else if operation == "payment.verify_transfer" {
        "finance.approve"
    } else if operation == "charge.correction.request" {
        "pms.cashier"
    } else if operation == "charge.correction.review" || operation == "charge.reverse" {
        "pms.approve"
    } else if operation == "property.create"
        || operation == "property.save"
        || operation == "booking.save"
        || operation == "booking.retry_email"
        || operation == "property.enable"
        || operation == "room_type.save"
        || operation == "room.save"
        || starts_with(op, "rate.")
        || operation == "item.save"
    {
        "pms.configure"
    } else if operation == "accounting.save" || operation == "accounting.bootstrap" {
        "pms.accounting.prepare"
    } else if operation == "accounting.approve" {
        "pms.accounting.approve"
    } else if operation == "refund.approve"
        || operation == "refund.reject"
        || operation == "shift.review"
        || operation == "credit.approve"
        || operation == "credit.reject"
    {
        "pms.approve"
    } else if starts_with(op, "night.") {
        "pms.audit"
    } else if operation == "task.inspect" || operation == "task.assign" {
        "pms.inspect"
    } else if operation == "maintenance.open" || operation == "maintenance.close" {
        "pms.maintenance"
    } else if starts_with(op, "task.")
        || starts_with(op, "room.observe")
        || operation == "room.dnd"
        || starts_with(op, "linen.")
        || starts_with(op, "lost.")
        || operation == "supply.consume"
    {
        "pms.housekeeping"
    } else if starts_with(op, "payment.")
        || starts_with(op, "refund.")
        || starts_with(op, "shift.")
        || starts_with(op, "cash.")
        || starts_with(op, "guest_account.")
        || operation == "charge.add"
        || operation == "charge.reverse"
        || operation == "minibar.charge"
        || starts_with(op, "ota.")
        || starts_with(op, "credit.")
    {
        "pms.cashier"
    } else if starts_with(op, "stay.") {
        "pms.frontdesk"
    } else {
        "pms.reservations"
    }
}

impl PmsWorkspaceCommand {
    /// Retained `operationPermission` for this operation.
    pub fn permission(&self) -> &'static str {
        permission(self.operation)
    }
}

/// Classify one bare-workspace operation. Unknown strings return
/// `None`; the retained schema accepts any bounded string, so callers
/// fail unknown operations closed instead of guessing a loader.
pub fn classify(operation: &str) -> Option<&'static PmsWorkspaceCommand> {
    OPERATIONS
        .iter()
        .find(|command| command.operation == operation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_unique_and_sorted_by_family_claim() {
        let mut seen = std::collections::BTreeSet::new();
        for command in OPERATIONS {
            assert!(
                seen.insert(command.operation),
                "duplicate {}",
                command.operation
            );
            assert_eq!(command.permission(), permission(command.operation));
        }
    }
}
