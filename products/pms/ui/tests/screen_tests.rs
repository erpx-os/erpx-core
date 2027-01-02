use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse, WorkContext};
use erpx_pms_product_ui::port::{
    ACCOUNT_KEYS, AccountFilter, BookingReadiness, CashierPage, ChannelReport, CounterRefund, DayControls, Document, Folio,
    Fut, Guest, GuestAccount, GuestAccountDetail, GuestAccountPage, GuestFilter, GuestOption,
    GuestPage, HousekeepingPage, HttpPmsPort, ImportAction, ImportIntent, InventoryFilter,
    InventoryPage, Item, LostItem,
    MaintenanceBlock, Movement, Night, NightAuditPage, PacePoint, PmsError, PmsPort,
    PropertySettings, RateOption, ReportDay, ReportEntriesFilter, ReportEntry, ReportFilter,
    Reservation, ReservationDetail, ReservationFilter, ReservationGuestInput,
    ReservationLineInput, ReservationPage, Room, RoomFilter, RoomPage, RoomTypeOption,
    SectionAction, SectionIntent, ServiceRequest, SettingsPage, Shift, StaffOption, Stay,
    StayAction, StayFilter, StayIntent, StayPage, Task, TodayView, TransferPage,
    build_section_command,
    build_stay_command, can_accounting_approve, can_accounting_prepare, can_approve,
    can_assign_room, can_audit, can_audit_write, can_block, can_booking_fees_approve, can_booking_fees_prepare,
    can_cancel,
    can_cashier, can_charge_add, can_check_in, can_checkout, can_change_guest, can_configure,
    can_document_view, can_edit_request, can_financial, can_frontdesk, can_guest_save,
    can_guests_view, can_housekeeping, can_inspect, can_item_save, can_lost_release, can_lost_save,
    can_maintenance, can_maintenance_close, can_minibar_charge, can_night_resume,
    can_online_accounting_approve, can_online_accounting_prepare, can_property_create,
    can_property_enable, can_property_save, can_reports, can_reservation_cancel,
    can_reservation_no_show, can_reservations, can_room_dnd, can_room_observe, can_room_save,
    can_service_request, can_shift_close,
    can_shift_review, can_stock_move, can_task_assign, can_task_complete, can_task_inspect,
    can_task_start, can_move_room, can_no_show, can_route_guest_account, page_no, parse_minor,
    parse_signed_minor, prev_cursor,
};
use erpx_pms_product_ui::screens::{
    Pick, account_due_line, active_maintenance, block_row, can_open_shift, can_resume_night,
    can_start_night, night_controls_ready,
    channel_row, error_line, filter_tasks, find_guest, find_item, find_refund, find_room, find_shift, find_stay,
    folio_due_line, group_blocks, guest_rows, import_terms_changed, item_counts_line, item_rows,
    linked_stays, lost_rows, money, movement_label, movement_stock_hint, next_import_intent, next_intent,
    next_section_intent,
    occupancy_line, open_requests, own_open_shift, pace_line,
    pick_account, pick_guest, pick_item, pick_night, pick_reservation, pick_room, pick_shift,
    pick_stay, pick_task, picked_refund, property_rows, rates_for_type, readiness_line,
    refunds_for_account, report_day_row,
    report_entry_row, request_state_label, reservation_rows, retryable, room_label, room_rows,
    route_account_label, setup_counts_line,
    route_account_options, section_terms_changed, shift_rows, shift_state_label, staff_label,
    stay_rows, task_kind_label, task_rows, task_state_label, terms_changed, today_counts,
    today_stays,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

struct Mock {
    hk_permissions: Vec<String>,
    document: Option<Document>,
    postings: Option<Vec<String>>,
    rooms: Vec<Room>,
    stays: Vec<Stay>,
    tasks: Vec<Task>,
    blocks: Vec<MaintenanceBlock>,
    staff: Vec<StaffOption>,
    nights: Vec<Night>,
    night_permissions: Vec<String>,
    accounts: Vec<GuestAccount>,
    reservations: Vec<Reservation>,
    guests: Vec<GuestOption>,
    directory: Vec<Guest>,
    shifts: Vec<Shift>,
    items: Vec<Item>,
    movements: Vec<Movement>,
    lost_items: Vec<LostItem>,
    settings: SettingsPage,
    fail: Option<PmsError>,
    doc_latch: Option<Arc<DocLatch>>,
}

fn sample_settings() -> SettingsPage {
    SettingsPage {
        properties: vec![erpx_pms_product_ui::port::PropertySummary {
            id: "prop1".to_owned(),
            name: "Seaside Hotel".to_owned(),
            branch_id: "b1".to_owned(),
            state: "setup".to_owned(),
            business_date: "2026-01-01".to_owned(),
        }],
        property: Some(PropertySettings {
            id: "prop1".to_owned(),
            branch_id: "b1".to_owned(),
            name: "Seaside Hotel".to_owned(),
            business_date: "2026-01-01".to_owned(),
            state: "setup".to_owned(),
            version: 3,
            country: "TH".to_owned(),
            currency: "THB".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            check_in: "14:00".to_owned(),
            check_out: "12:00".to_owned(),
            cancellation_policy: "Free cancellation".to_owned(),
            chart_id: "chart1".to_owned(),
            accounts: ACCOUNT_KEYS
                .iter()
                .map(|key| (key.to_string(), format!("acct-{key}")))
                .collect(),
            tax_bps: 700,
            service_bps: 1000,
            tax_inclusive: false,
            advance_tax: true,
            prepared_by: "preparer1".to_owned(),
            approved_by: None,
            booking_fees_prepared: true,
            booking_fees_prepared_by: "preparer1".to_owned(),
            online_prepared: false,
            online_prepared_by: String::new(),
        }),
        room_types: vec![RoomTypeOption {
            id: "deluxe".to_owned(),
            name: "Deluxe".to_owned(),
            capacity: 2,
        }],
        rooms: Vec::new(),
        rates: Vec::new(),
        readiness: vec!["Add room types".to_owned()],
        booking_readiness: BookingReadiness {
            email: false,
            accounting: false,
            online_accounting: false,
            fees: false,
            connect: false,
        },
        can_manage_setup: true,
        permissions: vec![
            "pms.read".to_owned(),
            "pms.configure".to_owned(),
            "pms.accounting.prepare".to_owned(),
            "pms.accounting.approve".to_owned(),
        ],
        user_id: "approver1".to_owned(),
        default_date: "2026-01-01".to_owned(),
    }
}

impl Mock {
    fn sample() -> Self {
        Self {
            hk_permissions: vec!["pms.housekeeping".to_owned(), "pms.inspect".to_owned()],
            document: Some(Document {
                id: "doc1".to_owned(),
                property_id: "prop1".to_owned(),
                guest_account_id: "ga1".to_owned(),
                kind: "receipt".to_owned(),
                finance_id: Some("finance-1".to_owned()),
                snapshot_json: r#"{"total":1500}"#.to_owned(),
                created_at: 1_767_225_600_000,
            }),
            postings: Some(vec!["journal-1".to_owned()]),
            rooms: vec![
                Room {
                    id: "r1".to_owned(),
                    number: "101".to_owned(),
                    type_id: "deluxe".to_owned(),
                    building: "A".to_owned(),
                    floor: "1".to_owned(),
                    cleanliness: "clean".to_owned(),
                    active: true,
                    dnd: false,
                },
                Room {
                    id: "r2".to_owned(),
                    number: "102".to_owned(),
                    type_id: "deluxe".to_owned(),
                    building: "A".to_owned(),
                    floor: "1".to_owned(),
                    cleanliness: "inspected".to_owned(),
                    active: true,
                    dnd: true,
                },
            ],
            stays: vec![Stay {
                id: "s1".to_owned(),
                state: "in_house".to_owned(),
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                room_id: "r1".to_owned(),
                arrival: "2026-01-01".to_owned(),
                departure: "2026-01-03".to_owned(),
                adults: 2,
                total_minor: 397_800,
                currency: "THB".to_owned(),
                permissions: vec!["pms.frontdesk".to_owned()],
            }],
            tasks: vec![Task {
                id: "t1".to_owned(),
                room_id: "r1".to_owned(),
                kind: "departure".to_owned(),
                date: "2026-01-01".to_owned(),
                state: "pending".to_owned(),
                priority: "urgent".to_owned(),
                assignee_id: "u2".to_owned(),
                checklist: vec!["Bathroom".to_owned()],
                checked: Vec::new(),
                notes: String::new(),
                completed_by: String::new(),
            }],
            blocks: vec![MaintenanceBlock {
                id: "b1".to_owned(),
                name: "Repair".to_owned(),
                room_id: "r2".to_owned(),
                type_id: String::new(),
                from: "2026-01-01".to_owned(),
                to: "2026-01-02".to_owned(),
                release_date: String::new(),
                quantity: 0,
                kind: "maintenance".to_owned(),
                state: "active".to_owned(),
            }],
            staff: vec![StaffOption {
                id: "u2".to_owned(),
                name: "Bea".to_owned(),
            }],
            nights: vec![Night {
                id: "n1".to_owned(),
                date: "2025-12-31".to_owned(),
                state: "completed".to_owned(),
                message: String::new(),
            }],
            night_permissions: vec!["pms.audit".to_owned()],
            accounts: vec![GuestAccount {
                id: "ga1".to_owned(),
                name: "Ada bill".to_owned(),
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                state: "open".to_owned(),
                due_minor: Some(1_500),
                advance_minor: Some(0),
                deposit_minor: Some(0),
                currency: "THB".to_owned(),
            }],
            reservations: vec![Reservation {
                id: "res1".to_owned(),
                number: "R-1".to_owned(),
                guest_id: "g1".to_owned(),
                guest_name: "Ada".to_owned(),
                source: "direct".to_owned(),
                state: "confirmed".to_owned(),
                external_ref: String::new(),
                group_name: String::new(),
                campaign_code: String::new(),
                notes: String::new(),
                has_booking_policy: false,
            }],
            guests: vec![GuestOption {
                id: "g1".to_owned(),
                name: "Ada".to_owned(),
            }],
            directory: vec![Guest {
                id: "g1".to_owned(),
                name: "Ada".to_owned(),
                email: "ada@example.com".to_owned(),
                phone: "+66812345678".to_owned(),
                nationality: "Thai".to_owned(),
                document_ref: "Passport-1".to_owned(),
                notes: "Quiet room".to_owned(),
                preferred_language: "en".to_owned(),
                room_preference: "High floor".to_owned(),
                requests: vec![
                    ServiceRequest {
                        id: "sr1".to_owned(),
                        text: "Extra towels".to_owned(),
                        state: "open".to_owned(),
                    },
                    ServiceRequest {
                        id: "sr2".to_owned(),
                        text: "Late checkout".to_owned(),
                        state: "completed".to_owned(),
                    },
                ],
            }],
            shifts: vec![Shift {
                id: "sh1".to_owned(),
                name: "Morning shift".to_owned(),
                user_id: "u1".to_owned(),
                date: "2026-01-01".to_owned(),
                state: "open".to_owned(),
                opening_minor: 10_000,
                cash_minor: 12_500,
                counted_minor: 0,
                variance_minor: 0,
                handover: String::new(),
                reviewed_by: String::new(),
            }],
            items: vec![
                Item {
                    id: "i1".to_owned(),
                    name: "Cola".to_owned(),
                    kind: "minibar".to_owned(),
                    product_id: "prod-cola".to_owned(),
                    warehouse_id: "wh1".to_owned(),
                    price_minor: 5_000,
                    clean: 10,
                    issued: 0,
                    laundry: 0,
                    lost_count: 0,
                },
                Item {
                    id: "i2".to_owned(),
                    name: "Towel".to_owned(),
                    kind: "linen".to_owned(),
                    product_id: "prod-towel".to_owned(),
                    warehouse_id: "wh1".to_owned(),
                    price_minor: 0,
                    clean: 10,
                    issued: 4,
                    laundry: 2,
                    lost_count: 1,
                },
            ],
            movements: vec![Movement {
                id: "mv1".to_owned(),
                item_id: "i2".to_owned(),
                room_id: "r1".to_owned(),
                kind: "linen.issue".to_owned(),
                quantity: 2,
                reason: String::new(),
                date: "2026-01-01".to_owned(),
            }],
            lost_items: vec![LostItem {
                id: "lost1".to_owned(),
                description: "Wallet".to_owned(),
                room_id: "r1".to_owned(),
                guest_id: "g1".to_owned(),
                location: "Lobby".to_owned(),
                notes: String::new(),
                found_date: "2026-01-01".to_owned(),
                state: "stored".to_owned(),
            }],
            settings: sample_settings(),
            fail: None,
            doc_latch: None,
        }
    }
}

impl PmsPort for Mock {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        let page = RoomPage {
            items: self.rooms.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        let found = self.rooms.iter().find(|room| room.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        let page = StayPage {
            items: self.stays.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        let found = self.stays.iter().find(|stay| stay.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_tasks_in<'a>(
        &'a self,
        _filter: &'a RoomFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, HousekeepingPage> {
        let page = HousekeepingPage {
            items: self.tasks.clone(),
            next_cursor: None,
            rooms: self.rooms.clone(),
            blocks: self.blocks.clone(),
            staff: self.staff.clone(),
            permissions: self.hk_permissions.clone(),
            user_id: "u1".to_owned(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_task<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Task>> {
        let found = self.tasks.iter().find(|task| task.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_night_audits<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, NightAuditPage> {
        let page = NightAuditPage {
            items: self.nights.clone(),
            next_cursor: None,
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            permissions: self.night_permissions.clone(),
            day_controls: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_night<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Night>> {
        let found = self.nights.iter().find(|night| night.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn today<'a>(&'a self) -> Fut<'a, TodayView> {
        let view = TodayView {
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            permissions: vec!["pms.cashier".to_owned()],
            rooms: self.rooms.clone(),
            stays: self.stays.clone(),
            tasks: self.tasks.clone(),
            accounts: self.accounts.clone(),
            guests: self.guests.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(view),
            }
        })
    }

    fn list_reservations_in<'a>(
        &'a self,
        _filter: &'a ReservationFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, ReservationPage> {
        let page = ReservationPage {
            items: self.reservations.clone(),
            next_cursor: None,
            stays: self.stays.clone(),
            guests: self.guests.clone(),
            room_types: vec![RoomTypeOption {
                id: "deluxe".to_owned(),
                name: "Deluxe".to_owned(),
                capacity: 2,
            }],
            rates: vec![RateOption {
                id: "rate1".to_owned(),
                name: "Standard nightly".to_owned(),
                type_id: "deluxe".to_owned(),
                active: true,
            }],
            blocks: self.blocks.clone(),
            permissions: vec!["pms.reservations".to_owned()],
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_reservation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ReservationDetail>> {
        let found = self
            .reservations
            .iter()
            .find(|item| item.id == id)
            .map(|reservation| ReservationDetail {
                reservation: reservation.clone(),
                stays: self
                    .stays
                    .iter()
                    .filter(|stay| stay.reservation_id == id)
                    .cloned()
                    .collect(),
                rooms: self.rooms.clone(),
                permissions: vec!["pms.reservations".to_owned()],
                property_id: "prop1".to_owned(),
                property_version: 1,
                reservation_version: Some(3),
                business_date: "2026-01-01".to_owned(),
                room_types: vec![RoomTypeOption {
                    id: "deluxe".to_owned(),
                    name: "Deluxe".to_owned(),
                    capacity: 2,
                }],
                rates: vec![RateOption {
                    id: "rate1".to_owned(),
                    name: "Standard nightly".to_owned(),
                    type_id: "deluxe".to_owned(),
                    active: true,
                }],
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_guest_accounts_in<'a>(
        &'a self,
        _filter: &'a AccountFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestAccountPage> {
        let page = GuestAccountPage {
            items: self.accounts.clone(),
            next_cursor: None,
            permissions: vec!["pms.cashier".to_owned()],
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_guest_account<'a>(&'a self, id: &'a str) -> Fut<'a, Option<GuestAccountDetail>> {
        let found = self
            .accounts
            .iter()
            .find(|account| account.id == id)
            .map(|account| GuestAccountDetail {
                account: account.clone(),
                entries: Vec::new(),
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_guests_in<'a>(
        &'a self,
        _filter: &'a GuestFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestPage> {
        let page = GuestPage {
            items: self.directory.clone(),
            next_cursor: None,
            permissions: vec![
                "pms.reservations".to_owned(),
                "pms.frontdesk".to_owned(),
            ],
            property_state: "open".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_guest<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Guest>> {
        let found = self.directory.iter().find(|guest| guest.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_cashier<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        let page = CashierPage {
            items: self.shifts.clone(),
            next_cursor: None,
            permissions: vec!["pms.cashier".to_owned()],
            user_id: "u1".to_owned(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            staff: self.staff.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>> {
        let found = self.shifts.iter().find(|shift| shift.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_inventory_in<'a>(
        &'a self,
        _filter: &'a InventoryFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, InventoryPage> {
        let page = InventoryPage {
            items: self.items.clone(),
            next_cursor: None,
            movements: self.movements.clone(),
            lost_items: self.lost_items.clone(),
            rooms: self.rooms.clone(),
            accounts: self.accounts.clone(),
            guests: self.guests.clone(),
            permissions: vec![
                "pms.housekeeping".to_owned(),
                "pms.cashier".to_owned(),
                "pms.configure".to_owned(),
            ],
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_item<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Item>> {
        let found = self.items.iter().find(|item| item.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_document<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Document>> {
        let found = self
            .document
            .as_ref()
            .filter(|document| document.id == id)
            .cloned();
        let fail = self.fail.clone();
        let latch = self.doc_latch.clone();
        Box::pin(async move {
            if let Some(latch) = latch {
                latch.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_document_postings<'a>(
        &'a self,
        _property_id: &'a str,
        _document_id: &'a str,
    ) -> Fut<'a, Option<Vec<String>>> {
        let found = self.postings.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_settings<'a>(&'a self, _property_id: Option<&'a str>) -> Fut<'a, SettingsPage> {
        let page = self.settings.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        let page = TransferPage {
            items: Vec::new(),
            bank_evidence: Vec::new(),
            permissions: vec!["pms.cashier".to_owned()],
            user_id: "u1".to_owned(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }
}

#[test]
fn mock_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_rooms(None)).expect("room page");
    let rows = room_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "101");
    assert_eq!(rows[0].sub, "A · 1 · clean");
    assert_eq!(rows[0].amount, "");
    assert_eq!(pick_room(&page, "r2"), Pick::Show("r2".to_owned()));
    assert_eq!(pick_room(&page, "gone"), Pick::Missing("gone".to_owned()));
    let found = run(mock.get_room("r2")).expect("room read");
    assert_eq!(found.map(|room| room.number), Some("102".to_owned()));
    let absent = run(mock.get_room("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_room(&page, "r1").is_some());
}

#[test]
fn mock_stay_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_stays(None)).expect("stay page");
    let rows = stay_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "2026-01-01 · 2026-01-03");
    assert_eq!(rows[0].sub, "in_house · r1");
    assert_eq!(rows[0].amount, "3,978.00 THB");
    assert_eq!(pick_stay(&page, "s1"), Pick::Show("s1".to_owned()));
    assert_eq!(pick_stay(&page, "nope"), Pick::Missing("nope".to_owned()));
    assert!(find_stay(&page, "s1").is_some());
    let found = run(mock.get_stay("s1")).expect("stay read");
    assert_eq!(found.map(|stay| stay.state), Some("in_house".to_owned()));
}

#[test]
fn empty_pages_have_no_rows() {
    let rooms = RoomPage {
        items: Vec::new(),
        next_cursor: None,
    };
    let stays = StayPage {
        items: Vec::new(),
        next_cursor: None,
    };
    assert!(room_rows(&rooms).is_empty());
    assert!(stay_rows(&stays).is_empty());
    assert_eq!(pick_room(&rooms, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_stay(&stays, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(186_400, "THB"), "1,864.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-500, "USD"), "-5.00 USD");
    assert_eq!(money(1_234_567_890, "THB"), "12,345,678.90 THB");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&PmsError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&PmsError::Unauthorized));
    assert_eq!(
        error_line(&PmsError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&PmsError::NotFound));
    assert_eq!(
        error_line(&PmsError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&PmsError::Unavailable("down".to_owned())));
    assert!(!retryable(&PmsError::Invalid("bad".to_owned())));
    assert!(error_line(&PmsError::Forbidden).contains("Your role cannot do this"));
    assert!(!retryable(&PmsError::Forbidden));
    assert_eq!(
        error_line(&PmsError::Conflict("PMS_CONFLICT: stale version".to_owned())),
        "PMS_CONFLICT: stale version"
    );
    assert!(!retryable(&PmsError::Conflict("stale".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(PmsError::Unavailable("down".to_owned()));
    let err = run(mock.list_rooms(None)).expect_err("page must fail");
    assert_eq!(err, PmsError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpPmsPort<Rec> {
    HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;
type Reply = Result<(u16, String), String>;
type Gets = Vec<(String, Reply)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    gets: Gets,
    post_reply: Reply,
}

impl RouteRec {
    fn new(gets: Gets, post_reply: Reply) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            gets,
            post_reply,
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for RouteRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        for (needle, reply) in &self.gets {
            if url.contains(needle.as_str()) {
                return match reply {
                    Ok((status, body)) => Ok(TransportResponse {
                        status: *status,
                        body: body.clone(),
                    }),
                    Err(message) => Err(message.clone()),
                };
            }
        }
        Err(format!("no route for {url}"))
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        match &self.post_reply {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        match &self.post_reply {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

fn route_http(transport: RouteRec) -> HttpPmsPort<RouteRec> {
    HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

#[derive(Clone)]
struct SeqRec {
    log: Arc<Mutex<Calls>>,
    gets: Gets,
    posts: Arc<Mutex<std::collections::VecDeque<Reply>>>,
}

impl SeqRec {
    fn new(gets: Gets, posts: Vec<Reply>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            gets,
            posts: Arc::new(Mutex::new(posts.into_iter().collect())),
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for SeqRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        for (needle, reply) in &self.gets {
            if url.contains(needle.as_str()) {
                return match reply {
                    Ok((status, body)) => Ok(TransportResponse {
                        status: *status,
                        body: body.clone(),
                    }),
                    Err(message) => Err(message.clone()),
                };
            }
        }
        Err(format!("no route for {url}"))
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.posts
            .lock()
            .expect("posts lock")
            .pop_front()
            .unwrap_or_else(|| Err("no sequenced reply".to_owned()))
            .map(|(status, body)| TransportResponse { status, body })
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by night actions".to_owned())
    }
}

fn seq_http(transport: SeqRec) -> HttpPmsPort<SeqRec> {
    HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

fn ok(status: u16, body: &str) -> Reply {
    Ok((status, body.to_owned()))
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_rooms_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"properties":[],"snapshot":null,"defaultDate":"2026-01-01","readiness":[],"permissions":[],"userId":"u1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_rooms(Some("2"))).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.next_cursor, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms?page=2"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_stale_context_user_dropped_without_valid_replacement() {
    let body = r#"{"data":{"properties":[],"snapshot":null,"defaultDate":"2026-01-01","readiness":[],"permissions":[],"userId":"u1"},"context":{}}"#;
    let stale = vec![
        ("X-ErpX-ConText-User".to_owned(), "stale-user".to_owned()),
        ("x-ERPX-context-USER".to_owned(), "stale-user-2".to_owned()),
    ];
    for replacement in [None, Some(""), Some("üser-1"), Some("user-1")] {
        let rec = Rec::new(200, body);
        let mut port =
            HttpPmsPort::new("http://127.0.0.1:4100", "acme", stale.clone(), rec.clone())
                .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user);
        }
        run(port.list_rooms(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent: Vec<&str> = calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect();
        if replacement == Some("user-1") {
            assert_eq!(sent, vec!["user-1"]);
        } else {
            assert!(sent.is_empty(), "{replacement:?} transmitted {sent:?}");
        }
    }
}

#[test]
fn http_list_rooms_parse_page() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"r2","kind":"room","version":1,"updatedAt":100,"data":{"number":"102","typeId":"deluxe","building":"B","floor":"1","active":true,"cleanliness":"inspected","dnd":false}},{"id":"t1","kind":"room_type","version":1,"updatedAt":100,"data":{"name":"Deluxe","capacity":2,"amenities":""}},{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}}],"listMeta":{"section":"rooms","kind":"room","ids":["r1","r2"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":true}},"defaultDate":"2026-01-01"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let page = run(port.list_rooms(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("1"));
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "r1");
    assert_eq!(page.items[0].number, "101");
    assert_eq!(page.items[0].type_id, "deluxe");
    assert_eq!(page.items[0].building, "A");
    assert_eq!(page.items[0].floor, "1");
    assert_eq!(page.items[0].cleanliness, "clean");
    assert!(page.items[0].active);
    assert_eq!(page.items[1].number, "102");
    assert_eq!(page.items[1].cleanliness, "inspected");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms"
    );
}

#[test]
fn http_list_stays_parse_page() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"g1","kind":"guest","version":1,"updatedAt":100,"data":{"name":"Ada","email":"","phone":""}},{"id":"s1","kind":"stay","version":2,"updatedAt":200,"data":{"reservationId":"res1","guestId":"g1","typeId":"deluxe","rateId":"rate1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[{"date":"2026-01-01","net":170000,"service":17000,"tax":11900,"total":198900},{"date":"2026-01-02","net":170000,"service":17000,"tax":11900,"total":198900}],"segments":[{"roomId":"r1","from":"2026-01-01","to":"2026-01-03"}]}}],"listMeta":{"section":"front-desk","kind":"stay","ids":["s1"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false}},"defaultDate":"2026-01-01"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items.len(), 1);
    let stay = &page.items[0];
    assert_eq!(stay.id, "s1");
    assert_eq!(stay.state, "in_house");
    assert_eq!(stay.guest_id, "g1");
    assert_eq!(stay.room_id, "r1");
    assert_eq!(stay.arrival, "2026-01-01");
    assert_eq!(stay.departure, "2026-01-03");
    assert_eq!(stay.adults, 2);
    assert_eq!(stay.total_minor, 397_800);
    assert_eq!(stay.currency, "THB");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/front-desk"
    );
}

#[test]
fn http_get_room_parse_detail() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}}]},"defaultDate":"2026-01-01","permissions":[],"userId":"u1"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let got = run(port.get_room("r1")).expect("room");
    let room = got.expect("some room");
    assert_eq!(room.number, "101");
    assert_eq!(room.cleanliness, "clean");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r1"
    );
    let rec = Rec::new(
        200,
        &detail_body(&format!("[{}]", room_row("r/1", room_data())), "[]"),
    );
    let port = http(rec.clone());
    let got = run(port.get_room("r/1")).expect("room");
    assert_eq!(got.map(|room| room.id), Some("r/1".to_owned()));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r%2F1"
    );
}

#[test]
fn http_get_stay_parse_detail() {
    let body = detail_body(
        &format!(
            "[{}]",
            stay_row(
                "s1",
                r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[{"date":"2026-01-01","net":170000,"service":17000,"tax":11900,"total":198900}]}"#
            )
        ),
        "[]",
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_stay("s1")).expect("stay");
    let stay = got.expect("some stay");
    assert_eq!(stay.total_minor, 198_900);
    assert_eq!(stay.currency, "THB");
    assert_eq!(stay.guest_id, "g1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_rooms(None)).expect_err("must be unauthorized");
    assert_eq!(err, PmsError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.get_stay("s1")).expect_err("must be unauthorized");
    assert_eq!(err, PmsError::Forbidden);
}

#[test]
fn http_not_found_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_NOT_FOUND","message":"Hotel not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_room("r9")).expect_err("read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_NOT_FOUND","message":"Hotel not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_stay("s9")).expect_err("read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_room("r9")).expect_err("read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.list_stays(None)).expect_err("list read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_stays(None)).expect_err("list 404 must fail");
    assert_eq!(err, PmsError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_stays(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        PmsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PMS_BOARD_READ_INVALID","message":"The hotel room board could not be read."}}"#,
    ));
    let err = run(port.list_rooms(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        PmsError::Unavailable("The hotel room board could not be read.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpPmsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_rooms(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        PmsError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_room("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PmsError::Invalid("room id is required".to_owned())
    );
    let err = run(port.get_stay("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PmsError::Invalid("stay id is required".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_folio("")).expect_err("empty folio id must fail");
    assert_eq!(
        err,
        PmsError::Invalid("stay id is required".to_owned())
    );
    let err = run(port.list_guests("")).expect_err("empty guest stay must fail");
    assert_eq!(
        err,
        PmsError::Invalid("stay id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.list_stays(Some("nope"))).expect_err("bad cursor must fail");
    assert_eq!(
        err,
        PmsError::Invalid("invalid page cursor".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_window_switch_replaces_company_scope() {
    let second = Context::new("co2", "asg2", 11, 5, None, Some("ops".to_owned()))
        .expect("second context");
    let rec = Rec::new(
        200,
        r#"{"data":{"properties":[],"snapshot":null,"defaultDate":"2026-01-01","readiness":[],"permissions":[],"userId":"u1"},"context":{}}"#,
    );
    let port = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            (
                "X-ERPX-CONTEXT-ASSIGNMENT".to_owned(),
                "asg1".to_owned(),
            ),
            ("x-erpx-workspace-branch".to_owned(), "bkk".to_owned()),
            (
                "x-erpx-workspace-department".to_owned(),
                "front-office".to_owned(),
            ),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let page = run(port.list_rooms(None)).expect("first page");
    assert!(page.items.is_empty());
    let port = port.with_context(second);
    let page = run(port.list_rooms(None)).expect("second page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    assert_eq!(calls[1].1, calls[0].1);
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-revision"), Some("11"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&calls[1].2, "x-erpx-workspace-department"),
        Some("ops")
    );
    assert!(Context::new("co2", "asg2", 11, 0, None, None).is_none());
    assert!(
        Context::new(
            "co2",
            "asg2",
            11,
            5,
            Some("Bad Branch".to_owned()),
            None,
        )
        .is_none()
    );
    assert!(Context::new("co2", "asg2", 9_007_199_254_740_992, 5, None, None).is_none());
}

fn board(records: &str, meta: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}} ,"records":{records},"listMeta":{meta}}},"defaultDate":"2026-01-01"}},"context":{{}}}}"##
    )
}

fn room_row(id: &str, data: &str) -> String {
    format!(r##"{{"id":"{id}","kind":"room","version":1,"updatedAt":100,"data":{data}}}"##)
}

fn room_data() -> &'static str {
    r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}"#
}

fn stay_row(id: &str, data: &str) -> String {
    format!(r##"{{"id":"{id}","kind":"stay","version":2,"updatedAt":100,"data":{data}}}"##)
}

fn stay_data() -> &'static str {
    r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[{"date":"2026-01-01","net":100,"service":10,"tax":7,"total":117}]}"#
}

fn meta(ids: &str, has_next: bool) -> String {
    format!(
        r##"{{"section":"rooms","kind":"room","ids":{ids},"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":{has_next}}}"##
    )
}

fn detail_body(records: &str, permissions: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}} ,"records":{records}}},"defaultDate":"2026-01-01","permissions":{permissions},"userId":"u1"}},"context":{{}}}}"##
    )
}

fn account_row(id: &str, data: &str) -> String {
    format!(r##"{{"id":"{id}","kind":"guest_account","version":1,"updatedAt":100,"data":{data}}}"##)
}

fn guest_row(id: &str, name: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"guest","version":1,"updatedAt":100,"data":{{"name":"{name}"}}}}"##
    )
}

fn unavailable<T: std::fmt::Debug>(result: Result<T, PmsError>) -> PmsError {
    result.expect_err("must be unavailable")
}

#[test]
fn http_list_rooms_malformed_payloads_fail() {
    let bodies = [
        r#"{"data":{"properties":[],"defaultDate":"2026-01-01"},"context":{}}"#.to_owned(),
        board(&room_row("r1", room_data()), "null"),
        format!(
            r##"{{"data":{{"snapshot":{{"property":{{"id":"p1","config":{{"currency":"THB"}}}} ,"listMeta":{}}}}}}},"context":{{}}}}"##,
            meta(r#"["r1"]"#, false)
        ),
        board("{}", &meta(r#"["r1"]"#, false)),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","from":"2025-12-02","to":"2026-03-02","page":0,"hasNext":false}"#,
        ),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","ids":[7],"page":0,"hasNext":false}"#,
        ),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","ids":["r1"],"page":0}"#,
        ),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","ids":["r1"],"hasNext":false}"#,
        ),
        board("[7]", &meta(r#"["r1"]"#, false)),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            &meta(r#"["r9"]"#, false),
        ),
    ];
    for body in &bodies {
        let port = http(Rec::new(200, body));
        let err = unavailable(run(port.list_rooms(None)));
        assert!(
            matches!(err, PmsError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_rooms_malformed_rows_fail() {
    let datas = [
        r#"{"typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":"yes","cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":3}"#,
        r#"{"number":101,"typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
    ];
    for data in datas {
        let body = board(
            &format!("[{}]", room_row("r1", data)),
            &meta(r#"["r1"]"#, false),
        );
        let port = http(Rec::new(200, &body));
        let err = unavailable(run(port.list_rooms(None)));
        assert!(matches!(err, PmsError::Unavailable(_)), "data {data} gave {err:?}");
    }
    let body = board(
        r#"[{"kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}}]"#,
        &meta(r#"["r1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        unavailable(run(port.list_rooms(None))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_list_rooms_empty_ids_page_is_empty() {
    let body = board(
        &format!("[{}]", room_row("r1", room_data())),
        &meta("[]", false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_rooms(None)).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.next_cursor, None);
    let body = board(
        &format!("[{}]", room_row("r1", room_data())),
        &meta("[]", true),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_rooms(None)).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.next_cursor.as_deref(), Some("1"));
}

#[test]
fn http_detail_absent_kind_and_shape_rules() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_room("r9")).expect("read"), None);
    assert_eq!(run(port.get_stay("s9")).expect("read"), None);
    assert_eq!(run(port.get_folio("s9")).expect("read"), None);
    let body = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_room("s1")).expect("read"), None);
    let body = detail_body(&format!("[{}]", room_row("r1", room_data())), "[]");
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_stay("r1")).expect("read"), None);
    assert_eq!(run(port.get_folio("r1")).expect("read"), None);
    assert!(run(port.list_guests("r1")).expect("read").is_empty());
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        unavailable(run(port.get_room("r9"))),
        PmsError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"properties":[],"snapshot":null,"defaultDate":"2026-01-01"},"context":{}}"#,
    ));
    assert_eq!(run(port.get_room("r9")).expect("read"), None);
    assert_eq!(run(port.get_stay("s9")).expect("read"), None);
    assert_eq!(run(port.get_folio("s9")).expect("read"), None);
    assert!(run(port.list_guests("s9")).expect("read").is_empty());
    let bad = detail_body(
        &format!(
            "[{}]",
            room_row(
                "r1",
                r#"{"typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#
            )
        ),
        "[]",
    );
    let port = http(Rec::new(200, &bad));
    assert!(matches!(
        unavailable(run(port.get_room("r1"))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_list_stays_malformed_rows_fail() {
    let datas = [
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","state":"in_house","prices":[]}"#,
        r#"{"roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#,
        r#"{"guestId":"g1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#,
        r#"{"guestId":"g1","roomId":"r1","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"prices":[]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house"}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":{}}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[{"net":100,"service":10}]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[{"total":"117"}]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":"2","state":"in_house","prices":[]}"#,
    ];
    for data in datas {
        let body = board(
            &format!("[{}]", stay_row("s1", data)),
            &meta(r#"["s1"]"#, false),
        );
        let port = http(Rec::new(200, &body));
        let err = unavailable(run(port.list_stays(None)));
        assert!(matches!(err, PmsError::Unavailable(_)), "data {data} gave {err:?}");
    }
    let no_currency = format!(
        r##"{{"data":{{"snapshot":{{"property":{{"id":"prop1","config":{{"chartId":"c1"}}}} ,"records":[{}],"listMeta":{}}}}},"context":{{}}}}"##,
        stay_row("s1", stay_data()),
        meta(r#"["s1"]"#, false)
    );
    let port = http(Rec::new(200, &no_currency));
    assert!(matches!(
        unavailable(run(port.list_stays(None))),
        PmsError::Unavailable(_)
    ));
    let port = http(Rec::new(200, &no_currency));
    assert!(matches!(
        unavailable(run(port.get_stay("s1"))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_list_stays_price_derivation_and_redaction() {
    let derived = r#"{"guestId":"g1","roomId":"","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"status":"reserved","prices":[{"net":100,"service":10,"tax":7},{"net":200,"service":20,"tax":14,"total":234}]}"#;
    let body = board(
        &format!("[{}]", stay_row("s1", derived)),
        &meta(r#"["s1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].total_minor, 117 + 234);
    assert_eq!(page.items[0].room_id, "");
    assert_eq!(page.items[0].state, "reserved");
    let redacted = r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#;
    let body = board(
        &format!("[{}]", stay_row("s1", redacted)),
        &meta(r#"["s1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.items[0].total_minor, 0);
}

#[test]
fn http_get_stay_detail_found_and_missing() {
    let body = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let found = run(port.get_stay("s1")).expect("read").expect("stay");
    assert_eq!(found.total_minor, 117);
    assert_eq!(found.currency, "THB");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_stay("s9")).expect("read"), None);
}

#[test]
fn http_detail_denied_and_transport_fail() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_room("r1")).expect_err("must be unauthorized"),
        PmsError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        unavailable(run(port.get_stay("s1"))),
        PmsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PMS_FRONT_DESK_READ_INVALID","message":"The hotel front desk could not be read."}}"#,
    ));
    assert_eq!(
        unavailable(run(port.get_stay("s1"))),
        PmsError::Unavailable("The hotel front desk could not be read.".to_owned())
    );
}

#[test]
fn http_get_folio_detail_reads() {
    let records = format!(
        "[{},{}]",
        stay_row(
            "s1",
            r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[]}"#
        ),
        account_row(
            "ga1",
            r#"{"state":"open","due":1500,"advance":500,"deposit":200}"#
        )
    );
    let rec = Rec::new(200, &detail_body(&records, r#"["pms.cashier"]"#));
    let port = http(rec.clone());
    let folio = run(port.get_folio("s1")).expect("folio").expect("some folio");
    assert_eq!(folio.account_id, "ga1");
    assert_eq!(folio.state, "open");
    assert_eq!(folio.due_minor, Some(1500));
    assert_eq!(folio.advance_minor, Some(500));
    assert_eq!(folio.deposit_minor, Some(200));
    assert_eq!(folio.currency, "THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    let port = http(Rec::new(200, &detail_body(&records, "[]")));
    let folio = run(port.get_folio("s1")).expect("folio").expect("some folio");
    assert_eq!(folio.account_id, "ga1");
    assert_eq!(folio.due_minor, None);
    assert_eq!(folio.advance_minor, None);
    assert_eq!(folio.deposit_minor, None);
    let linked = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let port = http(Rec::new(200, &linked));
    assert_eq!(run(port.get_folio("s1")).expect("folio"), None);
}

#[test]
fn http_list_guests_choices_reads() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let choices = detail_body(
        &format!(
            "[{},{},{},{}]",
            guest_row("g2", "Bob"),
            guest_row("g1", "Ada"),
            guest_row("g2", "Bob"),
            guest_row("g3", "Cid")
        ),
        "[]",
    );
    let rec = RouteRec::new(
        vec![
            ("view=detail".to_owned(), ok(200, &detail)),
            ("view=choices".to_owned(), ok(200, &choices)),
        ],
        Err("post is not used by reads".to_owned()),
    );
    let port = route_http(rec.clone());
    let guests = run(port.list_guests("s1")).expect("guests");
    assert_eq!(
        guests,
        vec![
            GuestOption {
                id: "g1".to_owned(),
                name: "Ada".to_owned(),
            },
            GuestOption {
                id: "g2".to_owned(),
                name: "Bob".to_owned(),
            },
            GuestOption {
                id: "g3".to_owned(),
                name: "Cid".to_owned(),
            },
        ]
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=choices&kind=guest&selectedId=g1"
    );
    let rec = RouteRec::new(
        vec![(
            "view=detail".to_owned(),
            ok(
                404,
                r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
            ),
        )],
        Err("post is not used by reads".to_owned()),
    );
    let port = route_http(rec.clone());
    assert!(run(port.list_guests("s9")).expect("guests").is_empty());
    assert_eq!(rec.calls().len(), 1);
    let rec = RouteRec::new(
        vec![
            ("view=detail".to_owned(), ok(200, &detail)),
            (
                "view=choices".to_owned(),
                ok(
                    403,
                    r#"{"error":{"code":"PMS_CHOICES_FORBIDDEN","message":"Guest and allocation choices require hotel operation permission."}}"#,
                ),
            ),
        ],
        Err("post is not used by reads".to_owned()),
    );
    let port = route_http(rec);
    assert_eq!(
        run(port.list_guests("s1")).expect_err("must be unauthorized"),
        PmsError::Forbidden
    );
}

#[test]
fn http_stay_action_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"s1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let intent = StayIntent {
        stay_id: "s1".to_owned(),
        action: StayAction::CheckIn,
        key: "key-12345678".to_owned(),
    };
    let data = run(port.stay_action(&intent)).expect("action");
    assert_eq!(
        data.get("id").and_then(|value| value.as_str()),
        Some("s1")
    );
    assert_eq!(
        data.get("propertyId").and_then(|value| value.as_str()),
        Some("prop1")
    );
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert!(calls[1].0.starts_with("POST {"), "post call: {}", calls[1].0);
    assert!(calls[1].0.contains(r#""operation":"stay.check_in""#));
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert!(calls[1].0.contains(r#""expectedVersion":1"#));
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms"
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(
        vec![(
            "view=detail".to_owned(),
            ok(
                404,
                r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
            ),
        )],
        ok(
            200,
            r#"{"data":{"id":"s1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    assert_eq!(
        run(port.stay_action(&intent)).expect_err("must be not found"),
        PmsError::NotFound
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn can_frontdesk_matches_server_stay_permission() {
    assert!(!can_frontdesk(&[]));
    assert!(!can_frontdesk(&[
        "pms.reservations".to_owned(),
        "pms.cashier".to_owned()
    ]));
    assert!(can_frontdesk(&[
        "pms.read".to_owned(),
        "pms.frontdesk".to_owned()
    ]));
    assert!(!can_frontdesk(&["PMS.FRONTDESK".to_owned()]));
}

#[test]
fn http_get_stay_carries_permissions() {
    let body = detail_body(
        &format!("[{}]", stay_row("s1", stay_data())),
        r#"["pms.read","pms.frontdesk"]"#,
    );
    let port = http(Rec::new(200, &body));
    let stay = run(port.get_stay("s1")).expect("stay").expect("some stay");
    assert_eq!(
        stay.permissions,
        vec!["pms.read".to_owned(), "pms.frontdesk".to_owned()]
    );
    assert!(can_frontdesk(&stay.permissions));
    let port = http(Rec::new(
        200,
        &detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]"),
    ));
    let stay = run(port.get_stay("s1")).expect("stay").expect("some stay");
    assert!(stay.permissions.is_empty());
    assert!(!can_frontdesk(&stay.permissions));
    let port = http(Rec::new(
        200,
        &detail_body(&format!("[{}]", stay_row("s1", stay_data())), "{}"),
    ));
    assert!(matches!(
        run(port.get_stay("s1")),
        Err(PmsError::Unavailable(_))
    ));
    let port = http(Rec::new(
        200,
        &detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[1]"),
    ));
    assert!(matches!(
        run(port.get_stay("s1")),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_list_stays_carries_permissions() {
    let body = r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"s1","kind":"stay","version":2,"updatedAt":200,"data":{"reservationId":"res1","guestId":"g1","typeId":"deluxe","rateId":"rate1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[{"date":"2026-01-01","net":170000,"service":17000,"tax":11900,"total":198900}]}}],"listMeta":{"section":"front-desk","kind":"stay","ids":["s1"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false}},"permissions":["pms.frontdesk"],"defaultDate":"2026-01-01"},"context":{}}"##;
    let port = http(Rec::new(200, body));
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.items[0].permissions, vec!["pms.frontdesk".to_owned()]);
    let port = http(Rec::new(
        200,
        &board(
            &format!("[{}]", stay_row("s1", stay_data())),
            &meta(r#"["s1"]"#, false),
        ),
    ));
    let page = run(port.list_stays(None)).expect("page");
    assert!(page.items[0].permissions.is_empty());
}

#[test]
fn css_uses_horizon_pulse_tokens() {
    let css = include_str!("../src/pms.css");
    for token in [
        "--ui-font-sans",
        "--ui-ink-strong",
        "--ui-muted",
        "--ui-card",
        "--ui-line",
        "--ui-line-strong",
        "--ui-brand",
        "--ui-brand-strong",
        "--ui-brand-soft",
        "--ui-on-brand",
        "--ui-red",
        "--ui-green",
        "--ui-radius-lg",
        "--ui-radius-md",
        "--ui-control-height",
        "--ui-motion-fast",
        "--ui-ease-standard",
    ] {
        assert!(css.contains(token), "missing token {token}");
    }
    for (token, value) in [
        ("--ui-ink-strong", "#17202b"),
        ("--ui-muted", "#62748a"),
        ("--ui-line", "#d8e0ea"),
        ("--ui-line", "#e6ecf2"),
        ("--ui-line-strong", "#b9cbdf"),
        ("--ui-brand", "#1d5fb8"),
        ("--ui-red", "#b3261e"),
        ("--ui-green", "#137333"),
        ("--ui-brand-soft", "#eef4fc"),
    ] {
        assert!(
            css.contains(&format!("var({token},{value})")),
            "token {token} value {value} missing"
        );
        assert!(!css.contains(&format!(":{value}")), "bare hex {value} after colon");
        assert!(!css.contains(&format!(" {value}")), "bare hex {value} after space");
    }
    assert!(!css.contains("cursor:pointer}\n.pms-tile"), "tile must not look clickable");
    assert!(!css.contains(".pms-tile{cursor"), "tile must not look clickable");
    let tile = css
        .split(".pms-tile{")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("tile rule missing");
    for token in ["var(--ui-card", "var(--ui-line", "var(--ui-radius-lg"] {
        assert!(tile.contains(token), "tile rule missing token {token}: {tile}");
    }
    assert!(!tile.contains("cursor"), "tile must not look clickable: {tile}");
}

#[test]
fn css_keyboard_focus_and_reduced_motion_hold() {
    let css = include_str!("../src/pms.css");
    assert!(css.contains(":focus-visible"));
    assert!(css.contains(".pms-input:focus-visible"));
    assert!(css.contains(".pms-row:focus-visible"));
    assert!(css.contains(".pms-btn:focus-visible"));
    assert!(css.contains("@media (prefers-reduced-motion:reduce)"));
    assert!(css.contains("transition:none"));
    assert!(css.contains("animation:none"));
}

#[test]
fn page_cursor_display_and_previous_step_by_server_page() {
    assert_eq!(page_no(None), 1);
    assert_eq!(page_no(Some("0")), 1);
    assert_eq!(page_no(Some("1")), 2);
    assert_eq!(page_no(Some("2")), 3);
    assert_eq!(page_no(Some("bad")), 1);
    assert_eq!(prev_cursor(None), None);
    assert_eq!(prev_cursor(Some("0")), None);
    assert_eq!(prev_cursor(Some("1")), None);
    assert_eq!(prev_cursor(Some("2")), Some("1".to_owned()));
    assert_eq!(prev_cursor(Some("7")), Some("6".to_owned()));
    assert_eq!(prev_cursor(Some("bad")), None);
}

#[test]
fn screens_source_has_no_mock_rows() {
    let src = include_str!("../src/screens.rs");
    let port = include_str!("../src/port.rs");
    for banned in ["Mock::", "sample()", "TODO", "FIXME"] {
        assert!(!src.contains(banned), "screens.rs contains {banned}");
        assert!(!port.contains(banned), "port.rs contains {banned}");
    }
}

fn intent(action: StayAction) -> StayIntent {
    StayIntent {
        stay_id: "s1".to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

#[test]
fn intent_key_reuse_rules_hold() {
    let prev = intent(StayAction::Cancel {
        reason: "guest asked".to_owned(),
    });
    let same = StayAction::Cancel {
        reason: "guest asked".to_owned(),
    };
    assert_eq!(
        next_intent(Some(prev.clone()), "s1", same.clone(), true),
        Some(prev.clone())
    );
    assert_eq!(
        next_intent(
            Some(prev.clone()),
            "s1",
            StayAction::Cancel {
                reason: "changed".to_owned()
            },
            true
        ),
        None
    );
    let fresh = next_intent(
        Some(prev.clone()),
        "s1",
        StayAction::Cancel {
            reason: "changed".to_owned(),
        },
        false,
    )
    .expect("certain change mints a new intent");
    assert_ne!(fresh.key, prev.key);
    assert_eq!(fresh.key.len(), 32);
    assert!(fresh.key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let other = next_intent(Some(prev.clone()), "s2", same.clone(), true)
        .expect("a different stay always mints");
    assert_ne!(other.key, prev.key);
    assert!(terms_changed(
        Some(&prev),
        "s1",
        &StayAction::Cancel {
            reason: "changed".to_owned()
        },
        true
    ));
    assert!(!terms_changed(Some(&prev), "s1", &same, true));
    assert!(!terms_changed(
        Some(&prev),
        "s1",
        &StayAction::Cancel {
            reason: "changed".to_owned()
        },
        false
    ));
    assert!(!terms_changed(Some(&prev), "s1", &StayAction::CheckIn, true));
}

#[test]
fn stay_command_envelope_and_validation_hold() {
    let check_in = build_stay_command("prop1", 3, Some(2), &intent(StayAction::CheckIn))
        .expect("check-in envelope");
    assert_eq!(check_in["operation"], "stay.check_in");
    assert_eq!(check_in["propertyId"], "prop1");
    assert_eq!(check_in["expectedVersion"], 3);
    assert_eq!(check_in["input"]["id"], "s1");
    assert_eq!(check_in["input"]["expectedStayVersion"], 2);
    let checkout = build_stay_command(
        "prop1",
        3,
        Some(2),
        &intent(StayAction::CheckOut {
            late_fee_minor: 25_050,
            reason: " late ".to_owned(),
        }),
    )
    .expect("check-out envelope");
    assert_eq!(checkout["operation"], "stay.check_out");
    assert_eq!(checkout["input"]["lateFee"], 25_050);
    assert_eq!(checkout["input"]["reason"], "late");
    for action in [
        StayAction::CheckOut {
            late_fee_minor: -1,
            reason: String::new(),
        },
        StayAction::CheckOut {
            late_fee_minor: 100_000_000_000,
            reason: String::new(),
        },
        StayAction::Cancel {
            reason: "  ".to_owned(),
        },
        StayAction::NoShow {
            reason: String::new(),
        },
        StayAction::AssignRoom {
            room_id: String::new(),
            reason: String::new(),
        },
        StayAction::ChangeGuest {
            guest_id: String::new(),
        },
    ] {
        assert!(
            matches!(
                build_stay_command("prop1", 3, Some(2), &intent(action.clone())),
                Err(PmsError::Invalid(_))
            ),
            "action must be invalid: {action:?}"
        );
    }
    let assign = build_stay_command(
        "prop1",
        3,
        Some(2),
        &intent(StayAction::AssignRoom {
            room_id: "r9".to_owned(),
            reason: String::new(),
        }),
    )
    .expect("assign envelope");
    assert_eq!(assign["operation"], "stay.assign");
    assert_eq!(assign["input"]["roomId"], "r9");
    assert_eq!(assign["input"]["expectedStayVersion"], 2);
    let mut bad_key = intent(StayAction::CheckIn);
    bad_key.key = "x".to_owned();
    assert!(matches!(
        build_stay_command("prop1", 3, Some(2), &bad_key),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        build_stay_command("prop1", 0, Some(2), &intent(StayAction::CheckIn)),
        Err(PmsError::Unavailable(_))
    ));
    assert!(matches!(
        build_stay_command("prop1", 3, Some(0), &intent(StayAction::CheckIn)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn parse_minor_bounds_hold() {
    assert_eq!(parse_minor(""), None);
    assert_eq!(parse_minor("0"), Some(0));
    assert_eq!(parse_minor("250"), Some(25_000));
    assert_eq!(parse_minor("250.5"), Some(25_050));
    assert_eq!(parse_minor("250.50"), Some(25_050));
    assert_eq!(parse_minor(" 12 "), Some(1_200));
    assert_eq!(parse_minor("999999999.99"), Some(99_999_999_999));
    assert_eq!(parse_minor("-1"), None);
    assert_eq!(parse_minor("1.234"), None);
    assert_eq!(parse_minor(".5"), None);
    assert_eq!(parse_minor("abc"), None);
    assert_eq!(parse_minor("1000000000.00"), None);
}

#[test]
fn stay_state_gates_match_server() {
    for state in ["reserved", "in_house", "checked_out", "cancelled", "no_show", "completed"] {
        assert_eq!(can_check_in(state), state == "reserved", "{state}");
        assert_eq!(can_cancel(state), state == "reserved", "{state}");
        assert_eq!(can_no_show(state), state == "reserved", "{state}");
        assert_eq!(can_assign_room(state), state == "reserved", "{state}");
        assert_eq!(can_checkout(state), state == "in_house", "{state}");
        assert_eq!(can_move_room(state), state == "in_house", "{state}");
        assert_eq!(
            can_change_guest(state),
            state == "reserved" || state == "in_house",
            "{state}"
        );
    }
}

#[test]
fn filter_validation_rules_hold() {
    let stay = StayFilter::new(
        "reserved".to_owned(),
        "  q ".to_owned(),
        Some("2026-01-01".to_owned()),
        Some("2026-03-01".to_owned()),
    )
    .expect("stay filter");
    assert_eq!(stay.q, "q");
    assert!(StayFilter::new("bogus".to_owned(), String::new(), None, None).is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-01-01".to_owned()),
        None
    )
    .is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-03-01".to_owned()),
        Some("2026-01-01".to_owned())
    )
    .is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-01-01".to_owned()),
        Some("2026-04-06".to_owned())
    )
    .is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-02-30".to_owned()),
        Some("2026-03-01".to_owned())
    )
    .is_err());
    let room = RoomFilter::new(
        "clean".to_owned(),
        " 101 ".to_owned(),
        " A ".to_owned(),
        " 1 ".to_owned(),
        Some(String::new()),
        None,
        None,
    )
    .expect("room filter");
    assert_eq!(room.q, "101");
    assert_eq!(room.building, "A");
    assert_eq!(room.type_id, None);
    assert!(RoomFilter::new("bogus".to_owned(), String::new(), String::new(), String::new(), None, None, None).is_err());
    assert!(RoomFilter::new(
        String::new(),
        "x".repeat(201),
        String::new(),
        String::new(),
        None,
        None,
        None
    )
    .is_err());
}

#[test]
fn folio_lines_by_role_hold() {
    let folio = Folio {
        account_id: "ga1".to_owned(),
        state: "open".to_owned(),
        due_minor: Some(1_500),
        advance_minor: Some(500),
        deposit_minor: Some(200),
        currency: "THB".to_owned(),
    };
    assert!(folio_due_line(&folio).contains("Amount due 15.00 THB"));
    let held = Folio {
        due_minor: Some(0),
        ..folio.clone()
    };
    let held_line = folio_due_line(&held);
    assert!(held_line.contains("advance 5.00 THB"), "{held_line}");
    assert!(held_line.contains("remains to refund"), "{held_line}");
    let clear = Folio {
        due_minor: Some(0),
        advance_minor: Some(0),
        deposit_minor: Some(0),
        ..folio.clone()
    };
    assert_eq!(folio_due_line(&clear), "No amount is due on this folio.");
    let hidden = Folio {
        due_minor: None,
        advance_minor: None,
        deposit_minor: None,
        ..folio
    };
    assert!(folio_due_line(&hidden).contains("hidden for your role"));
}

#[test]
fn screens_lock_every_action_while_result_unknown() {
    let src = include_str!("../src/screens.rs");
    assert_eq!(src.matches("disabled: submitting || uncertain").count(), 10);
    assert_eq!(
        src.matches("disabled: state.submitting || state.uncertain").count(),
        53
    );
}

fn section_body(records: &str, meta: &str, data_extra: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}} ,"records":{records},"listMeta":{meta}}},"defaultDate":"2026-01-01"{data_extra}}},"context":{{}}}}"##
    )
}

fn task_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"task","version":1,"updatedAt":100,"data":{{"roomId":"r1","type":"departure","date":"2026-01-01","state":"pending","priority":"urgent","assigneeId":"u2","checklist":["Bathroom"],"checked":[],"notes":"","completedBy":""}}}}"##
    )
}

fn shift_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"shift","version":2,"updatedAt":100,"data":{{"name":"Front till","userId":"u1","date":"2026-01-01","state":"open","opening":50000,"cash":25000,"counted":0,"variance":0,"handover":"","reviewedBy":""}}}}"##
    )
}

fn night_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"night","version":1,"updatedAt":100,"data":{{"date":"2025-12-31","state":"completed","message":""}}}}"##
    )
}

fn reservation_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"reservation","version":3,"updatedAt":100,"data":{{"number":"R-1","guestId":"g1","source":"direct","state":"confirmed"}}}}"##
    )
}

fn entry_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"entry","version":1,"updatedAt":100,"data":{{"guestAccountId":"ga1","kind":"charge","date":"2026-01-01","description":"Minibar","reference":"ref1","net":900,"service":90,"tax":63,"total":1053}}}}"##
    )
}

#[test]
fn mock_new_sections_list_then_pick() {
    let mock = Mock::sample();
    let hk = run(mock.list_tasks_in(&RoomFilter::default(), None)).expect("tasks");
    assert_eq!(hk.items.len(), 1);
    assert_eq!(hk.rooms.len(), 2);
    assert_eq!(hk.staff.len(), 1);
    assert_eq!(hk.business_date, "2026-01-01");
    assert_eq!(pick_task(&hk, "t1"), Pick::Show("t1".to_owned()));
    assert_eq!(pick_task(&hk, "gone"), Pick::Missing("gone".to_owned()));
    let rows = task_rows(&hk);
    assert_eq!(rows[0].title, "Room 101 · After check-out");
    assert_eq!(rows[0].amount, "Urgent");
    assert_eq!(active_maintenance(&hk.blocks).len(), 1);
    let nights = run(mock.list_night_audits(None)).expect("nights");
    assert_eq!(pick_night(&nights, "n1"), Pick::Show("n1".to_owned()));
    assert!(can_start_night(&nights));
    let accounts = run(mock.list_guest_accounts_in(&AccountFilter::default(), None)).expect("accounts");
    assert_eq!(pick_account(&accounts, "ga1"), Pick::Show("ga1".to_owned()));
    assert!(account_due_line(&accounts.items[0]).contains("15.00 THB"));
    let reservations = run(mock.list_reservations_in(&ReservationFilter::default(), None)).expect("reservations");
    assert_eq!(pick_reservation(&reservations, "res1"), Pick::Show("res1".to_owned()));
    let rows = reservation_rows(&reservations);
    assert_eq!(rows[0].title, "R-1");
    assert!(rows[0].amount.contains("2026-01-03"), "{}", rows[0].amount);
}

#[test]
fn section_gates_match_server() {
    assert!(can_task_start("pending"));
    assert!(!can_task_start("working"));
    assert!(can_task_complete("working"));
    assert!(!can_task_complete("clean"));
    assert!(can_task_assign("clean"));
    assert!(!can_task_assign("done"));
    assert!(can_task_inspect("clean", "u2", "u1"));
    assert!(!can_task_inspect("clean", "u1", "u1"));
    assert!(!can_task_inspect("clean", "u2", ""));
    assert!(can_maintenance_close("maintenance", "active"));
    assert!(!can_maintenance_close("group", "active"));
    assert!(can_night_resume("blocked"));
    assert!(can_night_resume("pending"));
    assert!(!can_night_resume("completed"));
    assert!(can_reservation_cancel("confirmed", false));
    assert!(!can_reservation_cancel("confirmed", true));
    assert!(can_reservation_no_show("confirmed"));
    assert!(!can_reservation_no_show("cancelled"));
    assert!(can_charge_add("open"));
    assert!(can_charge_add("credit"));
    assert!(!can_charge_add("closed"));
    assert!(can_housekeeping(&["pms.housekeeping".to_owned()]));
    assert!(can_inspect(&["pms.inspect".to_owned()]));
    assert!(can_maintenance(&["pms.maintenance".to_owned()]));
    assert!(can_audit(&["pms.audit".to_owned()]));
    assert!(can_audit_write(&[
        "pms.audit".to_owned(),
        "pms.read".to_owned()
    ]));
    assert!(!can_audit_write(&["pms.audit".to_owned()]));
    assert!(!can_audit_write(&["pms.read".to_owned()]));
    assert!(!can_audit_write(&[
        "pms.audit".to_owned(),
        "pms.reports".to_owned()
    ]));
    assert!(can_cashier(&["pms.cashier".to_owned()]));
    assert!(can_reservations(&["pms.reservations".to_owned()]));
    assert!(can_financial(&["pms.reports".to_owned()]));
    assert!(!can_financial(&["pms.frontdesk".to_owned()]));
    assert_eq!(task_kind_label("arrival"), "Before arrival");
    assert_eq!(task_state_label("clean"), "Needs inspection");
}

#[test]
fn section_filter_validation_holds() {
    let res = ReservationFilter::new(
        "confirmed".to_owned(),
        " R-1 ".to_owned(),
        Some("2026-01-01".to_owned()),
        Some("2026-01-31".to_owned()),
    )
    .expect("reservation filter");
    assert_eq!(res.q, "R-1");
    assert!(ReservationFilter::new("open".to_owned(), String::new(), None, None).is_err());
    assert!(ReservationFilter::new(
        String::new(),
        String::new(),
        Some("2026-01-02".to_owned()),
        Some("2026-01-01".to_owned())
    )
    .is_err());
    let acct = AccountFilter::new("open".to_owned(), String::new(), None, None).expect("account filter");
    assert!(!acct.is_default());
    assert!(AccountFilter::new("credit".to_owned(), String::new(), None, None).is_err());
}

#[test]
fn section_intent_reuse_rules_hold() {
    let prev = SectionIntent {
        target_id: "t1".to_owned(),
        action: SectionAction::TaskStart {
            task_id: "t1".to_owned(),
            checked: Vec::new(),
            notes: String::new(),
        },
        key: "key-12345678".to_owned(),
    };
    let same = prev.action.clone();
    assert_eq!(
        next_section_intent(Some(prev.clone()), "t1", same.clone(), true),
        Some(prev.clone())
    );
    let changed = SectionAction::TaskStart {
        task_id: "t1".to_owned(),
        checked: vec!["Bathroom".to_owned()],
        notes: String::new(),
    };
    assert_eq!(next_section_intent(Some(prev.clone()), "t1", changed.clone(), true), None);
    let fresh = next_section_intent(Some(prev.clone()), "t1", changed.clone(), false)
        .expect("certain change mints");
    assert_ne!(fresh.key, prev.key);
    assert!(section_terms_changed(Some(&prev), "t1", &changed, true));
    assert!(section_terms_changed(Some(&prev), "t2", &same, true));
    assert!(!section_terms_changed(Some(&prev), "t1", &same, true));
    assert!(!section_terms_changed(Some(&prev), "t1", &changed, false));
}

fn section_intent(target: &str, action: SectionAction) -> SectionIntent {
    SectionIntent {
        target_id: target.to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

#[test]
fn section_command_envelope_and_validation_hold() {
    let create = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "r1",
            SectionAction::TaskCreate {
                room_id: "r1".to_owned(),
                kind: "departure".to_owned(),
                date: "2026-01-01".to_owned(),
            },
        ),
    )
    .expect("task create");
    assert_eq!(create["operation"], "task.create");
    assert_eq!(create["input"]["roomId"], "r1");
    assert_eq!(create["input"]["type"], "departure");
    let start = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "t1",
            SectionAction::TaskStart {
                task_id: "t1".to_owned(),
                checked: vec!["Bathroom".to_owned()],
                notes: " ok ".to_owned(),
            },
        ),
    )
    .expect("task start");
    assert_eq!(start["input"]["checked"][0], "Bathroom");
    assert_eq!(start["input"]["notes"], "ok");
    let night = build_section_command(
        "prop1",
        3,
        None,
        &section_intent("", SectionAction::NightStart),
    )
    .expect("night start");
    assert_eq!(night["operation"], "night.start");
    assert!(night["input"].as_object().expect("input object").is_empty());
    let cancel = build_section_command(
        "prop1",
        3,
        Some(4),
        &section_intent(
            "res1",
            SectionAction::ReservationCancel {
                reservation_id: "res1".to_owned(),
                reason: " guest asked ".to_owned(),
            },
        ),
    )
    .expect("reservation cancel");
    assert_eq!(cancel["input"]["fee"], 0);
    assert_eq!(cancel["input"]["expectedReservationVersion"], 4);
    let charge = build_section_command(
        "prop1",
        3,
        Some(1),
        &section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 25_050,
                description: " Minibar ".to_owned(),
            },
        ),
    )
    .expect("charge add");
    assert_eq!(charge["input"]["guestAccountId"], "ga1");
    assert_eq!(charge["input"]["price"], 25_050);
    assert_eq!(charge["input"]["description"], "Minibar");
    let created = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: None,
                guest: Some(ReservationGuestInput {
                    name: "Ada".to_owned(),
                    email: "ada@example.com".to_owned(),
                    phone: "0812345678".to_owned(),
                }),
                source: "direct".to_owned(),
                rooms: vec![ReservationLineInput {
                    type_id: "deluxe".to_owned(),
                    rate_id: "rate1".to_owned(),
                    arrival: "2026-01-10".to_owned(),
                    departure: "2026-01-12".to_owned(),
                    adults: 2,
                    quantity: 1,
                }],
            },
        ),
    )
    .expect("reservation create");
    assert_eq!(created["operation"], "reservation.create");
    assert_eq!(created["input"]["guest"]["name"], "Ada");
    assert_eq!(created["input"]["rooms"][0]["rateId"], "rate1");
}

#[test]
fn section_command_rejects_bad_terms() {
    let bad: Vec<(Option<i64>, SectionIntent)> = vec![
        (None, section_intent("r1", SectionAction::TaskCreate { room_id: "r1".to_owned(), kind: "bogus".to_owned(), date: "2026-01-01".to_owned() })),
        (None, section_intent("r1", SectionAction::TaskCreate { room_id: "r1".to_owned(), kind: "arrival".to_owned(), date: "2026-02-30".to_owned() })),
        (Some(1), section_intent("t1", SectionAction::TaskAssign { task_id: "t1".to_owned(), assignee_id: String::new(), priority: "normal".to_owned() })),
        (Some(1), section_intent("t1", SectionAction::TaskAssign { task_id: "t1".to_owned(), assignee_id: "u2".to_owned(), priority: "high".to_owned() })),
        (Some(1), section_intent("tX", SectionAction::TaskInspect { task_id: "t1".to_owned() })),
        (None, section_intent("r1", SectionAction::MaintenanceOpen { room_id: "r1".to_owned(), from: "2026-01-10".to_owned(), to: "2026-01-01".to_owned(), reason: "leak".to_owned() })),
        (Some(1), section_intent("res1", SectionAction::ReservationCancel { reservation_id: "res1".to_owned(), reason: "no".to_owned() })),
        (Some(1), section_intent("res1", SectionAction::ReservationNoShow { reservation_id: "res1".to_owned(), reason: " ".to_owned() })),
        (Some(1), section_intent("ga1", SectionAction::ChargeAdd { account_id: "ga1".to_owned(), price_minor: 0, description: "Minibar".to_owned() })),
        (None, section_intent("", SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(), guest_id: None, guest: None, source: "direct".to_owned(), rooms: vec![ReservationLineInput { type_id: "deluxe".to_owned(), rate_id: "rate1".to_owned(), arrival: "2026-01-10".to_owned(), departure: "2026-01-12".to_owned(), adults: 2, quantity: 1 }] })),
        (None, section_intent("", SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(), guest_id: Some("g1".to_owned()), guest: None, source: "direct".to_owned(), rooms: vec![ReservationLineInput { type_id: "deluxe".to_owned(), rate_id: "rate1".to_owned(), arrival: "2026-01-12".to_owned(), departure: "2026-01-12".to_owned(), adults: 2, quantity: 1 }] })),
        (None, section_intent("", SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(), guest_id: None, guest: Some(ReservationGuestInput { name: "Ada".to_owned(), email: "not-an-email".to_owned(), phone: "081".to_owned() }), source: "direct".to_owned(), rooms: vec![ReservationLineInput { type_id: "deluxe".to_owned(), rate_id: "rate1".to_owned(), arrival: "2026-01-10".to_owned(), departure: "2026-01-12".to_owned(), adults: 2, quantity: 1 }] })),
    ];
    for (version, intent) in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, version, &intent),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {intent:?}"
        );
    }
    let mut wrong_target = section_intent("t1", SectionAction::NightStart);
    wrong_target.target_id = "x".to_owned();
    assert!(matches!(
        build_section_command("prop1", 3, None, &wrong_target),
        Err(PmsError::Invalid(_))
    ));
}

#[test]
fn today_helpers_count_and_filter() {
    let mock = Mock::sample();
    let view = run(mock.today()).expect("today view");
    let counts = today_counts(&view);
    assert_eq!(counts.guests_in_house, 1);
    assert_eq!(counts.arriving_today, 0);
    assert_eq!(counts.departing_today, 0);
    assert_eq!(counts.arrivals_queue, 0);
    assert_eq!(counts.open_tasks, 1);
    assert_eq!(counts.balances_due, Some(1));
    assert!(today_stays(&view).is_empty());
    assert_eq!(room_label(&view.rooms, "r1"), "101");
    assert_eq!(room_label(&view.rooms, "gone"), "gone");
    assert_eq!(staff_label(&mock.staff, ""), "Unassigned");
    let filtered = filter_tasks(&view.tasks, "pending", "");
    assert_eq!(filtered.len(), 1);
    assert!(filter_tasks(&view.tasks, "done", "").is_empty());
    assert!(filter_tasks(&view.tasks, "", "u1").is_empty());
    let linked = linked_stays("res1", &mock.stays);
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].id, "s1");
    let rates = vec![
        RateOption { id: "rate1".to_owned(), name: "A".to_owned(), type_id: "deluxe".to_owned(), active: true },
        RateOption { id: "rate2".to_owned(), name: "B".to_owned(), type_id: "standard".to_owned(), active: true },
        RateOption { id: "rate3".to_owned(), name: "C".to_owned(), type_id: "deluxe".to_owned(), active: false },
    ];
    assert_eq!(rates_for_type(&rates, "deluxe").len(), 1);
    assert_eq!(rates_for_type(&rates, "").len(), 2);
}

#[test]
fn http_list_tasks_parse_page() {
    let records = format!(
        "[{},{},{}]",
        task_json("t1"),
        room_row("r1", room_data()),
        r#"{"id":"b1","kind":"block","version":1,"updatedAt":100,"data":{"name":"Repair","roomId":"r1","from":"2026-01-01","to":"2026-01-02","kind":"maintenance","state":"active","quantity":1}}"#
    );
    let body = section_body(
        &records,
        &meta(r#"["r1"]"#, false),
        r#","permissions":["pms.housekeeping","pms.inspect"],"userId":"u1","staff":[{"id":"u2","name":"Bea"}]"#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_tasks_in(&RoomFilter::default(), None)).expect("tasks");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].kind, "departure");
    assert_eq!(page.items[0].priority, "urgent");
    assert_eq!(page.items[0].assignee_id, "u2");
    assert_eq!(page.rooms.len(), 1);
    assert_eq!(page.blocks.len(), 1);
    assert_eq!(page.staff[0].name, "Bea");
    assert_eq!(page.user_id, "u1");
    assert_eq!(page.business_date, "2026-01-01");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms?section=housekeeping"
    );
    let bad_task = format!(
        r##"{{"id":"t1","kind":"task","version":1,"updatedAt":100,"data":{{"type":"departure","date":"2026-01-01","state":"pending"}}}}"##
    );
    let body = section_body(
        &format!("[{bad_task},{}]", room_row("r1", room_data())),
        &meta(r#"["r1"]"#, false),
        r#","permissions":[],"userId":"u1","staff":[]"#,
    );
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        run(port.list_tasks_in(&RoomFilter::default(), None)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_list_tasks_captured_housekeeping_shape() {
    let room2_data = r#"{"number":"102","typeId":"deluxe","building":"B","floor":"1","active":true,"cleanliness":"dirty","dnd":false}"#;
    let room3_data = r#"{"number":"103","typeId":"deluxe","building":"B","floor":"1","active":true,"cleanliness":"clean","dnd":false}"#;
    let task2 = r#"{"id":"t2","kind":"task","version":1,"updatedAt":100,"data":{"roomId":"r2","type":"stayover","date":"2026-01-01","state":"pending","priority":"","assigneeId":"","checklist":[],"checked":[],"notes":"","completedBy":""}}"#;
    let records = format!(
        "[{},{},{},{},{}]",
        room_row("r2", room2_data),
        task2,
        room_row("r1", room_data()),
        task_json("t1"),
        room_row("r3", room3_data)
    );
    let hk_meta = r#"{"section":"housekeeping","kind":"room","ids":["r1","r2"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false}"#;
    let body = section_body(
        &records,
        hk_meta,
        r#","permissions":["pms.housekeeping"],"userId":"u1","staff":[]"#,
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_tasks_in(&RoomFilter::default(), None)).expect("tasks");
    let task_ids: Vec<&str> = page.items.iter().map(|task| task.id.as_str()).collect();
    assert_eq!(task_ids, ["t2", "t1"]);
    assert_eq!(page.items[0].room_id, "r2");
    assert_eq!(page.items[1].room_id, "r1");
    let room_ids: Vec<&str> = page.rooms.iter().map(|room| room.id.as_str()).collect();
    assert_eq!(room_ids, ["r2", "r1", "r3"]);
    assert_eq!(page.next_cursor, None);
    let missing_meta = r#"{"section":"housekeeping","kind":"room","ids":["r1","rX"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false}"#;
    let body = section_body(
        &records,
        missing_meta,
        r#","permissions":["pms.housekeeping"],"userId":"u1","staff":[]"#,
    );
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.list_tasks_in(&RoomFilter::default(), None)),
        Err(PmsError::Unavailable(
            "list id missing from PMS records".to_owned()
        ))
    );
}

#[test]
fn http_get_hotel_sources_pins_scoped_front_leg() {
    fn work() -> WorkContext {
        WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            None,
            None,
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        )
    }
    fn body(hotel_id: &str, metric: &str, page: i64, row_data: serde_json::Value) -> String {
        serde_json::json!({
            "data": {
                "hotel": {
                    "id": hotel_id,
                    "name": "Hotel",
                    "branchId": "b1",
                    "businessDate": "2026-01-01",
                    "state": "open",
                    "capacity": 10,
                    "sold": 5,
                    "inspected": 2,
                    "roomCount": 10,
                    "arrivals": 1,
                    "departures": 2,
                    "currency": "THB",
                    "occupancy": 0.5,
                    "roomRevenue": 9000,
                    "adr": 1800.0,
                    "revpar": 900.0,
                    "receivable": 100,
                    "advance": 50,
                    "deposit": 25
                },
                "metric": metric,
                "rows": [{"id": "e1", "kind": "entry", "version": 3, "data": row_data}],
                "page": page,
                "hasNext": true
            }
        })
        .to_string()
    }
    fn port(rec: Rec) -> HttpPmsPort<Rec> {
        HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(work())
    }
    let rec = Rec::new(200, &body("prop1", "occupancy", 1, serde_json::json!({"net": 900})));
    let page = run(port(rec.clone()).get_hotel_sources("prop1", "occupancy", "2026-01-01", 1))
        .expect("hotel sources");
    assert_eq!(page.hotel.id, "prop1");
    assert_eq!(page.hotel.capacity, 10);
    assert_eq!(page.hotel.occupancy, Some(0.5));
    assert_eq!(page.hotel.room_revenue, Some(9000));
    assert_eq!(page.metric, "occupancy");
    assert_eq!(page.page, 1);
    assert!(page.has_next);
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].id, "e1");
    assert_eq!(page.rows[0].kind, "entry");
    assert_eq!(page.rows[0].version, 3);
    assert_eq!(
        page.rows[0].data.get("net").and_then(serde_json::Value::as_i64),
        Some(900)
    );
    assert_eq!(
        rec.calls().iter().map(|call| call.1.as_str()).collect::<Vec<_>>(),
        vec![
            "http://127.0.0.1:4100/api/v1/front/acme/north/pms/home/hotel-sources/prop1?metric=occupancy&businessDate=2026-01-01&page=1"
        ]
    );
    for reply in [
        body("prop2", "occupancy", 1, serde_json::json!({"net": 900})),
        body("prop1", "adr", 1, serde_json::json!({"net": 900})),
        body("prop1", "occupancy", 2, serde_json::json!({"net": 900})),
        body("prop1", "occupancy", 1, serde_json::json!({"email": "a@b.c"})),
    ] {
        assert!(matches!(
            run(port(Rec::new(200, &reply)).get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
            Err(PmsError::Unavailable(_))
        ));
    }
    let rec = Rec::new(200, &body("prop1", "occupancy", 1, serde_json::json!({"net": 900})));
    let bare = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
    assert!(matches!(
        run(bare.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
        Err(PmsError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, &body("prop1", "occupancy", 1, serde_json::json!({"net": 900})));
    assert!(matches!(
        run(port(rec.clone()).get_hotel_sources("prop1", "bogus", "2026-01-01", 1)),
        Err(PmsError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let dept = WorkContext::new(
        true,
        vec!["pms.read".to_owned()],
        vec!["pms".to_owned()],
        None,
        None,
        Some("frontdesk".to_owned()),
        None,
    )
    .with_company(
        Some("company:acme:north".to_owned()),
        Some("north".to_owned()),
        Some("North".to_owned()),
    );
    let rec = Rec::new(200, &body("prop1", "occupancy", 1, serde_json::json!({"net": 900})));
    let scoped = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_work_context(dept);
    assert_eq!(
        run(scoped.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
        Err(PmsError::Forbidden)
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_reports_hotel_sources_record_pins_tenant_metric_and_hotel() {
    fn work() -> WorkContext {
        WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            None,
            None,
            None,
            None,
        )
        .with_company(
            Some("company:northstar:north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        )
    }
    fn body(hotel_id: &str, metric: &str, page: i64) -> String {
        serde_json::json!({
            "data": {
                "hotel": {
                    "id": hotel_id,
                    "name": "Hotel",
                    "branchId": "b1",
                    "businessDate": "2026-01-01",
                    "state": "open",
                    "capacity": 10,
                    "sold": 5,
                    "inspected": 2,
                    "roomCount": 10,
                    "arrivals": 1,
                    "departures": 2,
                    "currency": "THB",
                    "occupancy": 0.5,
                    "roomRevenue": 9000,
                    "adr": 1800.0,
                    "revpar": 900.0,
                    "receivable": 100,
                    "advance": 50,
                    "deposit": 25
                },
                "metric": metric,
                "rows": [{"id": "e1", "kind": "entry", "version": 3, "data": {"net": 900}}],
                "page": page,
                "hasNext": false
            }
        })
        .to_string()
    }
    fn port(rec: Rec) -> HttpPmsPort<Rec> {
        HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "northstar",
            vec![(
                "host".to_owned(),
                "northstar.jesadakorn.com".to_owned(),
            )],
            rec,
        )
        .with_work_context(work())
    }
    let rec = Rec::new(200, &body("prop1", "adr", 2));
    let page = run(port(rec.clone()).get_hotel_sources("prop1", "adr", "2026-01-01", 2))
        .expect("reports hotel sources");
    assert_eq!(page.hotel.id, "prop1");
    assert_eq!(page.metric, "adr");
    assert_eq!(page.page, 2);
    assert!(!page.has_next);
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].id, "e1");
    assert_eq!(
        page.rows[0].data.get("net").and_then(serde_json::Value::as_i64),
        Some(900)
    );
    assert_eq!(
        rec.calls().iter().map(|call| call.1.as_str()).collect::<Vec<_>>(),
        vec![
            "http://127.0.0.1:4100/api/v1/front/northstar/north/pms/home/hotel-sources/prop1?metric=adr&businessDate=2026-01-01&page=2"
        ]
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    assert_eq!(
        run(port(rec.clone()).get_hotel_sources("prop1", "adr", "2026-01-01", 2)),
        Err(PmsError::NotFound)
    );
    assert_eq!(
        rec.calls().iter().map(|call| call.1.as_str()).collect::<Vec<_>>(),
        vec![
            "http://127.0.0.1:4100/api/v1/front/northstar/north/pms/home/hotel-sources/prop1?metric=adr&businessDate=2026-01-01&page=2"
        ]
    );
    let rec = Rec::new(200, &body("prop1", "adr", 2));
    assert_eq!(
        run(port(rec.clone()).get_hotel_sources("prop9", "adr", "2026-01-01", 2)),
        Err(PmsError::Unavailable(
            "mismatched hotel id in PMS response".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 1);
    assert!(
        rec.calls()[0].1.contains("/hotel-sources/prop9?metric=adr"),
        "{}",
        rec.calls()[0].1
    );
}

#[test]
fn http_list_nights_parse_page_and_day_controls() {
    let controls = r#","dayControls":{"businessDate":"2026-01-01","blockers":[],"openBills":2,"pendingPayments":1,"openShifts":0,"directSalesMinor":1000,"roomChargesMinor":2000,"cashReceivedMinor":3000,"verifiedTransferMinor":0,"stockValueMinor":500,"stockLedgerMinor":500},"permissions":["pms.audit"]"#;
    let body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        controls,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_night_audits(None)).expect("nights");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].state, "completed");
    let day = page.day_controls.as_ref().expect("controls");
    assert_eq!(day.open_bills, 2);
    assert_eq!(day.room_charges_minor, 2000);
    assert!(day.blockers.is_empty());
    assert!(can_start_night(&page));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=night-audit&dayControls=1"
    );
    let broken = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","dayControls":{"businessDate":"2026-01-01","openBills":2},"permissions":["pms.audit"]"#,
    );
    let port = http(Rec::new(200, &broken));
    assert!(matches!(
        run(port.list_night_audits(None)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_today_parse_dashboard() {
    let records = format!(
        "[{},{},{},{}]",
        room_row("r1", room_data()),
        stay_row("s1", stay_data()),
        task_json("t1"),
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":0,"deposit":0}"#
        )
    );
    let body = section_body(
        &records,
        "null",
        r#","permissions":["pms.cashier"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let view = run(port.today()).expect("today");
    assert_eq!(view.business_date, "2026-01-01");
    assert_eq!(view.rooms.len(), 1);
    assert_eq!(view.stays.len(), 1);
    assert_eq!(view.tasks.len(), 1);
    assert_eq!(view.accounts[0].due_minor, Some(1500));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=dashboard"
    );
    let counts = today_counts(&view);
    assert_eq!(counts.guests_in_house, 1);
    assert_eq!(counts.balances_due, Some(1));
}

#[test]
fn http_list_reservations_parse_page() {
    let records = format!(
        "[{},{},{},{}]",
        reservation_json("res1"),
        stay_row(
            "s1",
            r#"{"reservationId":"res1","guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"reserved","prices":[{"date":"2026-01-01","net":100,"service":10,"tax":7,"total":117}]}"#
        ),
        guest_row("g1", "Ada"),
        r#"{"id":"deluxe","kind":"room_type","version":1,"updatedAt":100,"data":{"name":"Deluxe","capacity":2,"amenities":""}},{"id":"rate1","kind":"rate","version":1,"updatedAt":100,"data":{"name":"Standard nightly","typeId":"deluxe","active":true}}"#
    );
    let body = section_body(
        &records,
        &meta(r#"["res1"]"#, true).replace("\"page\":0", "\"page\":1"),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let filter = ReservationFilter::new("confirmed".to_owned(), "R-1".to_owned(), None, None)
        .expect("filter");
    let page = run(port.list_reservations_in(&filter, Some("1"))).expect("reservations");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].number, "R-1");
    assert_eq!(page.items[0].guest_name, "Ada");
    assert!(!page.items[0].has_booking_policy);
    assert_eq!(page.stays.len(), 1);
    assert_eq!(page.stays[0].reservation_id, "res1");
    assert_eq!(page.room_types[0].name, "Deluxe");
    assert_eq!(page.rates[0].type_id, "deluxe");
    assert_eq!(page.next_cursor.as_deref(), Some("2"));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=reservations&status=confirmed&q=R-1&page=1"
    );
}

#[test]
fn http_get_reservation_and_account_details() {
    let records = format!(
        "[{},{},{},{}]",
        reservation_json("res1"),
        stay_row(
            "s1",
            r#"{"reservationId":"res1","guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"reserved","prices":[]}"#
        ),
        guest_row("g1", "Ada"),
        room_row("r1", room_data())
    );
    let body = detail_body(&records, r#"["pms.reservations"]"#);
    let port = http(Rec::new(200, &body));
    let detail = run(port.get_reservation("res1"))
        .expect("reservation")
        .expect("some reservation");
    assert_eq!(detail.reservation.guest_name, "Ada");
    assert_eq!(detail.stays.len(), 1);
    assert_eq!(detail.rooms.len(), 1);
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_reservation("s1")).expect("wrong kind"), None);
    let account_records = format!(
        "[{},{}]",
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}"#
        ),
        entry_json("e1")
    );
    let body = detail_body(&account_records, r#"["pms.cashier"]"#);
    let port = http(Rec::new(200, &body));
    let detail = run(port.get_guest_account("ga1"))
        .expect("account")
        .expect("some account");
    assert_eq!(detail.account.due_minor, Some(1500));
    assert_eq!(detail.entries.len(), 1);
    assert_eq!(detail.entries[0].total_minor, 1053);
    assert_eq!(detail.entries[0].description, "Minibar");
    let body = detail_body(&account_records, r#"["pms.frontdesk"]"#);
    let port = http(Rec::new(200, &body));
    let detail = run(port.get_guest_account("ga1"))
        .expect("account")
        .expect("some account");
    assert_eq!(detail.account.due_minor, None);
    assert!(account_due_line(&detail.account).contains("hidden"));
}

#[test]
fn http_list_accounts_parse_by_role() {
    let records = format!(
        "[{}]",
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}"#
        )
    );
    let body = section_body(
        &records,
        &meta(r#"["ga1"]"#, false),
        r#","permissions":["pms.cashier"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_guest_accounts_in(&AccountFilter::default(), None)).expect("accounts");
    assert_eq!(page.items[0].due_minor, Some(1500));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=guest-accounts"
    );
}

#[test]
fn http_section_action_task_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "t1",
        SectionAction::TaskStart {
            task_id: "t1".to_owned(),
            checked: Vec::new(),
            notes: String::new(),
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=t1"
    );
    assert!(calls[1].0.contains(r#""operation":"task.start""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_night_start_uses_list_facts() {
    let list_body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","permissions":["pms.audit"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=night-audit".to_owned(), ok(200, &list_body))],
        ok(
            200,
            r#"{"data":{"id":"n2","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let intent = section_intent("", SectionAction::NightStart);
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("id").and_then(|value| value.as_str()), Some("n2"));
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=night-audit"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"night.start""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""input":{}"#), "{}", calls[1].0);
}

#[test]
fn http_get_task_and_night_details() {
    let body = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let port = http(Rec::new(200, &body));
    let task = run(port.get_task("t1")).expect("task").expect("some task");
    assert_eq!(task.state, "pending");
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_night("t1")).expect("wrong kind"), None);
    let body = detail_body(&format!("[{}]", night_json("n1")), "[]");
    let port = http(Rec::new(200, &body));
    let night = run(port.get_night("n1")).expect("night").expect("some night");
    assert_eq!(night.date, "2025-12-31");
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_task("gone")).expect("missing"), None);
}

fn route_account(id: &str, reservation_id: &str, state: &str) -> GuestAccount {
    GuestAccount {
        id: id.to_owned(),
        name: format!("Bill {id}"),
        guest_id: "g1".to_owned(),
        reservation_id: reservation_id.to_owned(),
        state: state.to_owned(),
        due_minor: Some(0),
        advance_minor: Some(0),
        deposit_minor: Some(0),
        currency: "THB".to_owned(),
    }
}

fn route_stay(state: &str, reservation_id: &str) -> Stay {
    Stay {
        id: "s1".to_owned(),
        state: state.to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: reservation_id.to_owned(),
        room_id: "r1".to_owned(),
        arrival: "2026-01-01".to_owned(),
        departure: "2026-01-03".to_owned(),
        adults: 2,
        total_minor: 0,
        currency: "THB".to_owned(),
        permissions: vec!["pms.frontdesk".to_owned()],
    }
}

#[test]
fn route_gate_matches_server_stay_states() {
    assert!(can_route_guest_account("reserved"));
    assert!(can_route_guest_account("in_house"));
    for state in ["checked_out", "cancelled", "no_show", "completed", "arrivals", ""] {
        assert!(!can_route_guest_account(state), "{state}");
    }
    assert_eq!(
        StayAction::RouteGuestAccount {
            guest_account_id: "ga2".to_owned()
        }
        .operation(),
        "stay.route_guest_account"
    );
}

#[test]
fn route_account_options_keep_same_booking_open_bills() {
    let stay = route_stay("in_house", "res1");
    let accounts = vec![
        route_account("ga1", "res1", "open"),
        route_account("ga2", "res1", "credit"),
        route_account("ga3", "res1", "closed"),
        route_account("ga4", "res2", "open"),
    ];
    let options = route_account_options(&accounts, &stay);
    let ids: Vec<&str> = options.iter().map(|account| account.id.as_str()).collect();
    assert_eq!(ids, vec!["ga1", "ga2"]);
    assert_eq!(route_account_label(&options[0]), "Bill ga1 · Open");
    let mut unnamed = route_account("ga9", "res1", "open");
    unnamed.name = String::new();
    assert_eq!(route_account_label(&unnamed), "ga9 · Open");
    assert!(route_account_options(&accounts, &route_stay("in_house", "")).is_empty());
    assert!(route_account_options(&[], &stay).is_empty());
}

#[test]
fn build_route_command_matches_server_wire_shape() {
    let want = intent(StayAction::RouteGuestAccount {
        guest_account_id: "ga2".to_owned(),
    });
    let command = build_stay_command("prop1", 3, Some(2), &want).expect("command");
    assert_eq!(
        command,
        serde_json::json!({
            "operation": "stay.route_guest_account",
            "propertyId": "prop1",
            "expectedVersion": 3,
            "input": {"id": "s1", "guestAccountId": "ga2", "expectedStayVersion": 2},
        })
    );
    for bad_id in ["", "ga\n2", "ga\u{1}2"] {
        let bad = intent(StayAction::RouteGuestAccount {
            guest_account_id: bad_id.to_owned(),
        });
        assert_eq!(
            build_stay_command("prop1", 3, Some(2), &bad),
            Err(PmsError::Invalid(
                "choose a guest account for this stay".to_owned()
            )),
            "{bad_id:?}"
        );
    }
    let long = intent(StayAction::RouteGuestAccount {
        guest_account_id: "g".repeat(129),
    });
    assert_eq!(
        build_stay_command("prop1", 3, Some(2), &long),
        Err(PmsError::Invalid(
            "choose a guest account for this stay".to_owned()
        ))
    );
}

#[test]
fn http_route_action_posts_guest_account_route() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = intent(StayAction::RouteGuestAccount {
        guest_account_id: "ga2".to_owned(),
    });
    let data = run(port.stay_action(&want)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"stay.route_guest_account""#));
    assert!(calls[1].0.contains(r#""guestAccountId":"ga2""#));
    assert!(calls[1].0.contains(r#""id":"s1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

fn cashier_shift(id: &str, user_id: &str, state: &str) -> Shift {
    Shift {
        id: id.to_owned(),
        name: "Front till".to_owned(),
        user_id: user_id.to_owned(),
        date: "2026-01-01".to_owned(),
        state: state.to_owned(),
        opening_minor: 50_000,
        cash_minor: 25_000,
        counted_minor: 0,
        variance_minor: 0,
        handover: String::new(),
        reviewed_by: String::new(),
    }
}

fn cashier_page(items: Vec<Shift>, permissions: Vec<String>, user_id: &str) -> CashierPage {
    CashierPage {
        items,
        next_cursor: None,
        permissions,
        user_id: user_id.to_owned(),
        business_date: "2026-01-01".to_owned(),
        property_state: "open".to_owned(),
        currency: "THB".to_owned(),
        staff: vec![StaffOption {
            id: "u1".to_owned(),
            name: "Ada".to_owned(),
        }],
    }
}

#[test]
fn cashier_gates_follow_role_and_shift_state() {
    let own_open = cashier_page(
        vec![cashier_shift("sh1", "u1", "open")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    assert!(own_open_shift(&own_open));
    assert!(!can_open_shift(&own_open));
    let others_open = cashier_page(
        vec![cashier_shift("sh1", "u2", "open")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    assert!(!own_open_shift(&others_open));
    assert!(can_open_shift(&others_open));
    let no_perm = cashier_page(
        vec![cashier_shift("sh1", "u2", "open")],
        vec!["pms.frontdesk".to_owned()],
        "u1",
    );
    assert!(!can_open_shift(&no_perm));
    let no_user = cashier_page(vec![cashier_shift("sh1", "u2", "open")], vec!["pms.cashier".to_owned()], "");
    assert!(!can_open_shift(&no_user));
    assert!(can_shift_close("open"));
    assert!(!can_shift_close("closed"));
    assert!(!can_shift_close("reviewed"));
    assert!(can_shift_review("closed", "u2", "u1"));
    assert!(!can_shift_review("closed", "u1", "u1"));
    assert!(!can_shift_review("open", "u2", "u1"));
    assert!(!can_shift_review("closed", "u2", ""));
    assert!(can_approve(&["pms.approve".to_owned()]));
    assert!(!can_approve(&["pms.cashier".to_owned()]));
    assert_eq!(shift_state_label("open"), "Open");
    assert_eq!(shift_state_label("reviewed"), "Reviewed");
}

#[test]
fn cashier_rows_and_pick_use_page_facts() {
    let page = cashier_page(
        vec![cashier_shift("sh1", "u1", "open")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    let rows = shift_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Front till");
    assert_eq!(rows[0].sub, "2026-01-01 · Open · Ada");
    assert_eq!(rows[0].amount, "250.00 THB");
    assert_eq!(pick_shift(&page, "sh1"), Pick::Show("sh1".to_owned()));
    assert_eq!(pick_shift(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_shift(&page, "sh1").is_some());
    assert!(find_shift(&page, "gone").is_none());
}

#[test]
fn cashier_stale_scope_pick_never_resolves_other_scope_shift() {
    let here = cashier_page(
        vec![cashier_shift("sh1", "u1", "open")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    let there = cashier_page(
        vec![cashier_shift("sh9", "u2", "closed")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    assert_eq!(pick_shift(&here, "sh1"), Pick::Show("sh1".to_owned()));
    assert_eq!(pick_shift(&there, "sh1"), Pick::Missing("sh1".to_owned()));
    assert_eq!(pick_shift(&there, "sh9"), Pick::Show("sh9".to_owned()));
    assert!(find_shift(&there, "sh1").is_none());
    assert!(shift_rows(&there).iter().all(|row| row.id == "sh9"));
    let mock = Mock::sample();
    let live = run(mock.get_shift("sh1")).expect("shift");
    let fetched_stale: (Option<String>, Result<Option<Shift>, PmsError>) =
        (Some("sh1".to_owned()), Ok(live));
    assert!(fresh_record(Some("sh9"), Some(&fetched_stale)).is_none());
    assert!(fresh_record(Some("sh1"), Some(&fetched_stale)).is_some());
    assert!(fresh_record(None, Some(&fetched_stale)).is_none());
    let fetched_missing = (Some("sh9".to_owned()), Ok::<Option<Shift>, PmsError>(None));
    assert!(matches!(
        fresh_record(Some("sh9"), Some(&fetched_missing)),
        Some(Ok(None))
    ));
}

#[test]
fn signed_minor_parses_cash_movements() {
    assert_eq!(parse_signed_minor("-250.50"), Some(-25_050));
    assert_eq!(parse_signed_minor("250.5"), Some(25_050));
    assert_eq!(parse_signed_minor("+3"), Some(300));
    assert_eq!(parse_signed_minor("-0"), Some(0));
    assert_eq!(parse_signed_minor(""), None);
    assert_eq!(parse_signed_minor("abc"), None);
    assert_eq!(parse_signed_minor("1.234"), None);
    assert_eq!(parse_signed_minor("--5"), None);
}

#[test]
fn cashier_section_commands_envelope_and_validation_hold() {
    let open = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::ShiftOpen {
                name: " Front till ".to_owned(),
                opening_minor: 50_000,
            },
        ),
    )
    .expect("shift open");
    assert_eq!(open["operation"], "shift.open");
    assert_eq!(open["input"]["name"], "Front till");
    assert_eq!(open["input"]["opening"], 50_000);
    let cash_move = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "sh1",
            SectionAction::CashMove {
                shift_id: "sh1".to_owned(),
                amount_minor: -25_000,
                reason: " bank deposit ".to_owned(),
            },
        ),
    )
    .expect("cash move");
    assert_eq!(cash_move["operation"], "cash.move");
    assert_eq!(cash_move["input"]["shiftId"], "sh1");
    assert_eq!(cash_move["input"]["amount"], -25_000);
    assert_eq!(cash_move["input"]["reason"], "bank deposit");
    let close = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "sh1",
            SectionAction::ShiftClose {
                shift_id: "sh1".to_owned(),
                counted_minor: 24_900,
                handover: " till counted ".to_owned(),
            },
        ),
    )
    .expect("shift close");
    assert_eq!(close["operation"], "shift.close");
    assert_eq!(close["input"]["id"], "sh1");
    assert_eq!(close["input"]["counted"], 24_900);
    assert_eq!(close["input"]["handover"], "till counted");
    let review = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent("sh1", SectionAction::ShiftReview { shift_id: "sh1".to_owned() }),
    )
    .expect("shift review");
    assert_eq!(review["operation"], "shift.review");
    assert_eq!(review["input"]["id"], "sh1");
    let bad: Vec<(Option<i64>, SectionIntent)> = vec![
        (None, section_intent("", SectionAction::ShiftOpen { name: " ".to_owned(), opening_minor: 0 })),
        (None, section_intent("", SectionAction::ShiftOpen { name: "Till".to_owned(), opening_minor: -1 })),
        (Some(2), section_intent("sh1", SectionAction::CashMove { shift_id: "sh1".to_owned(), amount_minor: 0, reason: "deposit".to_owned() })),
        (Some(2), section_intent("sh1", SectionAction::CashMove { shift_id: "sh1".to_owned(), amount_minor: 1_000_000_000, reason: "deposit".to_owned() })),
        (Some(2), section_intent("sh1", SectionAction::CashMove { shift_id: "sh1".to_owned(), amount_minor: 100, reason: " ".to_owned() })),
        (Some(2), section_intent("sh1", SectionAction::ShiftClose { shift_id: "sh1".to_owned(), counted_minor: -1, handover: String::new() })),
        (Some(2), section_intent("shX", SectionAction::ShiftReview { shift_id: "sh1".to_owned() })),
    ];
    for (version, intent) in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, version, &intent),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {intent:?}"
        );
    }
}

#[test]
fn http_list_cashier_parses_shifts_and_gates() {
    let body = section_body(
        &format!("[{}]", shift_json("sh1")),
        &meta(r#"["sh1"]"#, false),
        r#","permissions":["pms.cashier"],"userId":"u1","staff":[{"id":"u1","name":"Ada"}]"#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_cashier(None)).expect("cashier page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].name, "Front till");
    assert_eq!(page.items[0].cash_minor, 25_000);
    assert_eq!(page.items[0].opening_minor, 50_000);
    assert_eq!(page.user_id, "u1");
    assert_eq!(page.business_date, "2026-01-01");
    assert_eq!(page.staff[0].name, "Ada");
    assert!(own_open_shift(&page));
    assert!(!can_open_shift(&page));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=cashier"
    );
    let broken = section_body(
        &format!("[{}]", shift_json("sh1")),
        &meta(r#"["sh1"]"#, false),
        r#","permissions":["pms.cashier"],"userId":"u1","staff":[]"#,
    );
    let broken = broken.replace(r#""cash":25000"#, "");
    let port = http(Rec::new(200, &broken));
    assert!(matches!(
        run(port.list_cashier(None)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_get_shift_detail_and_wrong_kind() {
    let body = detail_body(&format!("[{}]", shift_json("sh1")), "[]");
    let port = http(Rec::new(200, &body));
    let shift = run(port.get_shift("sh1")).expect("shift").expect("some shift");
    assert_eq!(shift.state, "open");
    assert_eq!(shift.cash_minor, 25_000);
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_night("sh1")).expect("wrong kind"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_shift("gone")).expect("missing"), None);
}

#[test]
fn http_section_action_shift_open_uses_cashier_list_facts() {
    let list_body = section_body(
        "[]",
        &meta("[]", false),
        r#","permissions":["pms.cashier"],"userId":"u1","staff":[]"#,
    );
    let rec = RouteRec::new(
        vec![("section=cashier".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "",
        SectionAction::ShiftOpen {
            name: "Front till".to_owned(),
            opening_minor: 50_000,
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=cashier"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"shift.open""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""name":"Front till""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""opening":50000"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_cash_move_uses_shift_detail_facts() {
    let detail = detail_body(&format!("[{}]", shift_json("sh1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "sh1",
        SectionAction::CashMove {
            shift_id: "sh1".to_owned(),
            amount_minor: -25_000,
            reason: "bank deposit".to_owned(),
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=sh1"
    );
    assert!(calls[1].0.contains(r#""operation":"cash.move""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""shiftId":"sh1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""amount":-25000"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn mock_port_without_cashier_fails_closed() {
    let mock = Bare;
    assert!(matches!(
        run(mock.list_cashier(None)),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        run(mock.get_shift("sh1")),
        Err(PmsError::Invalid(_))
    ));
}

fn guest_full_data() -> &'static str {
    r#"{"name":"Ada","email":"ada@example.com","phone":"+66812345678","nationality":"Thai","documentRef":"Passport-1","notes":"Quiet room","preferredLanguage":"en","roomPreference":"High floor","serviceRequests":[{"id":"sr1","text":"Extra towels","state":"open","createdAt":100,"createdBy":"u1","updatedAt":100,"updatedBy":"u1"},{"id":"sr2","text":"Late checkout","state":"completed","createdAt":100,"createdBy":"u1","updatedAt":100,"updatedBy":"u1"}]}"#
}

fn directory_row(id: &str, data: &str) -> String {
    format!(r#"{{"id":"{id}","kind":"guest","version":1,"updatedAt":100,"data":{data}}}"#)
}

fn guest_save(id: Option<&str>) -> SectionAction {
    SectionAction::GuestSave {
        id: id.map(str::to_owned),
        name: "Ada".to_owned(),
        email: "ada@example.com".to_owned(),
        phone: "+66812345678".to_owned(),
        nationality: "Thai".to_owned(),
        document_ref: "Passport-1".to_owned(),
        notes: "Quiet room".to_owned(),
        preferred_language: Some("en".to_owned()),
        room_preference: Some("High floor".to_owned()),
    }
}

#[test]
fn mock_guest_list_then_pick() {
    let mock = Mock::sample();
    let page = run(mock.list_guests_in(&GuestFilter::default(), None)).expect("guest page");
    let rows = guest_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Ada");
    assert_eq!(rows[0].sub, "Thai · +66812345678 · en");
    assert_eq!(rows[0].amount, "1 open request");
    assert_eq!(pick_guest(&page, "g1"), Pick::Show("g1".to_owned()));
    assert_eq!(pick_guest(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_guest(&page, "g1").is_some());
    let found = run(mock.get_guest("g1")).expect("guest read").expect("some guest");
    assert_eq!(found.email, "ada@example.com");
    assert_eq!(found.requests.len(), 2);
    assert_eq!(open_requests(&found).len(), 1);
    assert_eq!(open_requests(&found)[0].id, "sr1");
    assert_eq!(request_state_label("open"), "Open");
    assert_eq!(request_state_label("completed"), "Done");
    assert_eq!(request_state_label("cancelled"), "Cancelled");
    assert_eq!(request_state_label("weird"), "weird");
    assert_eq!(run(mock.get_guest("gone")).expect("missing read"), None);
}

#[test]
fn guest_gates_and_filter_hold() {
    let none: Vec<String> = Vec::new();
    assert!(!can_guests_view(&none));
    assert!(can_guests_view(&["pms.reservations".to_owned()]));
    assert!(can_guests_view(&["pms.frontdesk".to_owned()]));
    assert!(can_guests_view(&["pms.cashier".to_owned()]));
    assert!(can_guests_view(&["pms.reports".to_owned()]));
    assert!(!can_guests_view(&["pms.housekeeping".to_owned()]));
    assert!(can_guest_save(&["pms.reservations".to_owned()], "open"));
    assert!(can_guest_save(&["pms.reservations".to_owned()], "setup"));
    assert!(!can_guest_save(&["pms.reservations".to_owned()], "closing"));
    assert!(!can_guest_save(&["pms.frontdesk".to_owned()], "open"));
    assert!(!can_guest_save(&none, "open"));
    assert!(can_service_request(&["pms.frontdesk".to_owned()], "open"));
    assert!(!can_service_request(&["pms.frontdesk".to_owned()], "setup"));
    assert!(!can_service_request(&["pms.frontdesk".to_owned()], "closing"));
    assert!(!can_service_request(&["pms.reservations".to_owned()], "open"));
    assert!(can_edit_request("open"));
    assert!(!can_edit_request("completed"));
    assert!(!can_edit_request("cancelled"));
    assert!(GuestFilter::default().is_default());
    let filter = GuestFilter::new("  ada  ".to_owned()).expect("filter");
    assert_eq!(filter.q, "ada");
    assert!(!filter.is_default());
    assert!(matches!(
        GuestFilter::new("x".repeat(201)),
        Err(PmsError::Invalid(_))
    ));
}

#[test]
fn build_guest_save_command_shapes() {
    let update = section_intent("g1", guest_save(Some("g1")));
    let command = build_section_command("prop1", 3, Some(2), &update).expect("update");
    assert_eq!(command["operation"], "guest.save");
    assert_eq!(command["propertyId"], "prop1");
    assert_eq!(command["expectedVersion"], 3);
    assert_eq!(command["input"]["id"], "g1");
    assert_eq!(command["input"]["name"], "Ada");
    assert_eq!(command["input"]["documentRef"], "Passport-1");
    assert_eq!(command["input"]["preferredLanguage"], "en");
    let create = section_intent("", guest_save(None));
    let command = build_section_command("prop1", 3, None, &create).expect("create");
    assert_eq!(command["operation"], "guest.save");
    assert!(command["input"].get("id").is_none());
    let mut bare = guest_save(None);
    if let SectionAction::GuestSave {
        ref mut preferred_language,
        ref mut room_preference,
        ref mut email,
        ..
    } = bare
    {
        *preferred_language = Some("  ".to_owned());
        *room_preference = None;
        email.clear();
    }
    let command =
        build_section_command("prop1", 3, None, &section_intent("", bare)).expect("bare");
    assert_eq!(command["input"]["email"], "");
    assert!(command["input"].get("preferredLanguage").is_none());
    assert!(command["input"].get("roomPreference").is_none());
    let mut bad = guest_save(None);
    if let SectionAction::GuestSave { ref mut name, .. } = bad {
        *name = "  ".to_owned();
    }
    assert!(matches!(
        build_section_command("prop1", 3, None, &section_intent("", bad)),
        Err(PmsError::Invalid(_))
    ));
    let mut bad = guest_save(None);
    if let SectionAction::GuestSave { ref mut email, .. } = bad {
        *email = "ada@nodomain".to_owned();
    }
    assert!(matches!(
        build_section_command("prop1", 3, None, &section_intent("", bad)),
        Err(PmsError::Invalid(_))
    ));
    let mut bad = guest_save(None);
    if let SectionAction::GuestSave {
        ref mut preferred_language,
        ..
    } = bad
    {
        *preferred_language = Some("x".repeat(41));
    }
    assert!(matches!(
        build_section_command("prop1", 3, None, &section_intent("", bad)),
        Err(PmsError::Invalid(_))
    ));
    assert_eq!(update.action.operation(), "guest.save");
    assert_eq!(update.action.target_id(), Some("g1"));
    assert_eq!(update.action.target_kind(), Some("guest"));
    assert_eq!(create.action.target_kind(), None);
}

#[test]
fn build_service_request_command_shapes() {
    let add = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: " Extra towels ".to_owned(),
            state: "open".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(1), &add).expect("add");
    assert_eq!(command["operation"], "guest.service_request");
    assert_eq!(command["input"]["guestId"], "g1");
    assert_eq!(command["input"]["text"], "Extra towels");
    assert_eq!(command["input"]["state"], "open");
    assert!(command["input"].get("requestId").is_none());
    let edit = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: Some("sr1".to_owned()),
            text: "Two towels".to_owned(),
            state: "completed".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(1), &edit).expect("edit");
    assert_eq!(command["input"]["requestId"], "sr1");
    assert_eq!(command["input"]["state"], "completed");
    let new_done = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: "Towels".to_owned(),
            state: "completed".to_owned(),
        },
    );
    assert!(matches!(
        build_section_command("prop1", 3, Some(1), &new_done),
        Err(PmsError::Invalid(_))
    ));
    let blank = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: "  ".to_owned(),
            state: "open".to_owned(),
        },
    );
    assert!(matches!(
        build_section_command("prop1", 3, Some(1), &blank),
        Err(PmsError::Invalid(_))
    ));
    let bad_state = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: Some("sr1".to_owned()),
            text: "Towels".to_owned(),
            state: "pending".to_owned(),
        },
    );
    assert!(matches!(
        build_section_command("prop1", 3, Some(1), &bad_state),
        Err(PmsError::Invalid(_))
    ));
    assert_eq!(edit.action.target_id(), Some("g1"));
    assert_eq!(edit.action.target_kind(), Some("guest"));
}

#[test]
fn http_list_guests_parse_and_url() {
    let records = format!("[{}]", directory_row("g1", guest_full_data()));
    let body = section_body(
        &records,
        &meta(r#"["g1"]"#, true),
        r#","permissions":["pms.reservations","pms.frontdesk"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_guests_in(&GuestFilter::default(), None)).expect("guests");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].name, "Ada");
    assert_eq!(page.items[0].document_ref, "Passport-1");
    assert_eq!(page.items[0].preferred_language, "en");
    assert_eq!(page.items[0].requests.len(), 2);
    assert_eq!(page.items[0].requests[0].state, "open");
    assert_eq!(page.items[0].requests[1].state, "completed");
    assert_eq!(page.next_cursor.as_deref(), Some("1"));
    assert_eq!(page.property_state, "open");
    assert!(page.permissions.contains(&"pms.frontdesk".to_owned()));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=guests"
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let filter = GuestFilter::new("ada".to_owned()).expect("filter");
    let page = run(port.list_guests_in(&filter, Some("2"))).expect("guests");
    assert_eq!(page.items.len(), 1);
    let url = &rec.calls()[0].1;
    assert!(url.contains("section=guests"), "{url}");
    assert!(url.contains("q=ada"), "{url}");
    assert!(url.contains("page=2"), "{url}");
}

#[test]
fn http_list_guests_malformed_rows_fail() {
    let datas = [
        r#"{"email":"ada@example.com"}"#,
        r#"{"name":""}"#,
        r#"{"name":"Ada","email":3}"#,
        r#"{"name":"Ada","serviceRequests":"none"}"#,
        r#"{"name":"Ada","serviceRequests":[{"id":"sr1","text":"Towels","state":"pending"}]}"#,
        r#"{"name":"Ada","serviceRequests":[{"id":"sr1","state":"open"}]}"#,
        r#"{"name":"Ada","serviceRequests":[{"text":"Towels","state":"open"}]}"#,
    ];
    for data in datas {
        let records = format!("[{}]", directory_row("g1", data));
        let body = section_body(
            &records,
            &meta(r#"["g1"]"#, false),
            r#","permissions":["pms.reservations"],"userId":"u1""#,
        );
        let port = http(Rec::new(200, &body));
        let err = unavailable(run(port.list_guests_in(&GuestFilter::default(), None)));
        assert!(matches!(err, PmsError::Unavailable(_)), "data {data} gave {err:?}");
    }
    let records = format!(
        "[{}]",
        directory_row(
            "g1",
            r#"{"name":"Ada","serviceRequests":[{"id":"sr1","text":"Towels","state":"open"}]}"#
        )
    );
    let body = section_body(
        &records,
        &meta(r#"["g1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_guests_in(&GuestFilter::default(), None)).expect("guests");
    assert_eq!(page.items[0].email, "");
    assert_eq!(page.items[0].requests.len(), 1);
}

#[test]
fn http_get_guest_detail() {
    let body = detail_body(
        &format!("[{}]", directory_row("g1", guest_full_data())),
        r#"["pms.reservations"]"#,
    );
    let port = http(Rec::new(200, &body));
    let guest = run(port.get_guest("g1")).expect("guest").expect("some guest");
    assert_eq!(guest.name, "Ada");
    assert_eq!(guest.nationality, "Thai");
    assert_eq!(guest.requests.len(), 2);
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_guest("sr1")).expect("wrong kind"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_guest("gone")).expect("missing"), None);
}

#[test]
fn http_section_action_guest_save_update_uses_detail_facts() {
    let detail = detail_body(
        &format!("[{}]", directory_row("g1", guest_full_data())),
        "[]",
    );
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent("g1", guest_save(Some("g1")));
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=g1"
    );
    assert!(calls[1].0.contains(r#""operation":"guest.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert!(calls[1].0.contains(r#""name":"Ada""#));
    assert!(calls[1].0.contains(r#""documentRef":"Passport-1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_guest_create_uses_list_facts() {
    let records = format!("[{}]", directory_row("g1", guest_full_data()));
    let list_body = section_body(
        &records,
        &meta(r#"["g1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=guests".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent("", guest_save(None));
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=guests"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"guest.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert!(calls[1].0.contains(r#""roomPreference":"High floor""#));
    assert!(!calls[1].0.contains(r#""id":"g1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_service_request_uses_detail_facts() {
    let detail = detail_body(
        &format!("[{}]", directory_row("g1", guest_full_data())),
        "[]",
    );
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: "Extra towels".to_owned(),
            state: "open".to_owned(),
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"guest.service_request""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestId":"g1""#));
    assert!(calls[1].0.contains(r#""text":"Extra towels""#));
    assert!(!calls[1].0.contains("requestId"), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn build_stay_move_room_and_preview_checkout_hold() {
    let preview = build_stay_command("prop1", 3, Some(2), &intent(StayAction::PreviewCheckout))
        .expect("preview checkout");
    assert_eq!(
        preview,
        serde_json::json!({
            "operation": "stay.preview_checkout",
            "propertyId": "prop1",
            "expectedVersion": 3,
            "input": {"id": "s1", "expectedStayVersion": 2},
        })
    );
    let moved = intent(StayAction::MoveRoom {
        room_id: "r9".to_owned(),
        reason: " guest asked ".to_owned(),
    });
    assert_eq!(moved.action.operation(), "stay.move");
    let command = build_stay_command("prop1", 3, Some(2), &moved).expect("move room");
    assert_eq!(command["operation"], "stay.move");
    assert_eq!(command["input"]["roomId"], "r9");
    assert_eq!(command["input"]["reason"], "guest asked");
    assert_eq!(command["input"]["expectedStayVersion"], 2);
    let unversioned = build_stay_command("prop1", 3, None, &moved).expect_err("move requires version");
    assert!(matches!(unversioned, PmsError::Unavailable(_)));
    for action in [
        StayAction::MoveRoom {
            room_id: String::new(),
            reason: "x".to_owned(),
        },
        StayAction::MoveRoom {
            room_id: "r".repeat(201),
            reason: "x".to_owned(),
        },
        StayAction::MoveRoom {
            room_id: "r9".to_owned(),
            reason: "x".repeat(2001),
        },
        StayAction::MoveRoom {
            room_id: "r\n9".to_owned(),
            reason: String::new(),
        },
    ] {
        assert!(
            matches!(
                build_stay_command("prop1", 3, Some(2), &intent(action.clone())),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {action:?}"
        );
    }
}

#[test]
fn build_section_task_complete_inspect_assign_hold() {
    let complete = section_intent(
        "t1",
        SectionAction::TaskComplete {
            task_id: "t1".to_owned(),
            checked: vec![" Bathroom ".to_owned(), "Floor".to_owned()],
            notes: " done ".to_owned(),
        },
    );
    assert_eq!(complete.action.operation(), "task.complete");
    assert_eq!(complete.action.target_id(), Some("t1"));
    assert_eq!(complete.action.target_kind(), Some("task"));
    let command = build_section_command("prop1", 3, Some(2), &complete).expect("task complete");
    assert_eq!(command["operation"], "task.complete");
    assert_eq!(command["input"]["id"], "t1");
    assert_eq!(command["input"]["checked"][0], "Bathroom");
    assert_eq!(command["input"]["checked"][1], "Floor");
    assert_eq!(command["input"]["notes"], "done");
    let inspect = section_intent(
        "t1",
        SectionAction::TaskInspect {
            task_id: "t1".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(2), &inspect).expect("task inspect");
    assert_eq!(
        command,
        serde_json::json!({
            "operation": "task.inspect",
            "propertyId": "prop1",
            "expectedVersion": 3,
            "input": {"id": "t1"},
        })
    );
    let assign = section_intent(
        "t1",
        SectionAction::TaskAssign {
            task_id: "t1".to_owned(),
            assignee_id: "u2".to_owned(),
            priority: "urgent".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(2), &assign).expect("task assign");
    assert_eq!(command["operation"], "task.assign");
    assert_eq!(command["input"]["assigneeId"], "u2");
    assert_eq!(command["input"]["priority"], "urgent");
    let bad: Vec<SectionIntent> = vec![
        section_intent(
            "t1",
            SectionAction::TaskComplete {
                task_id: "t1".to_owned(),
                checked: vec!["x".to_owned(); 201],
                notes: String::new(),
            },
        ),
        section_intent(
            "t1",
            SectionAction::TaskComplete {
                task_id: "t1".to_owned(),
                checked: vec!["x".repeat(2001)],
                notes: String::new(),
            },
        ),
        section_intent(
            "t1",
            SectionAction::TaskComplete {
                task_id: "t1".to_owned(),
                checked: Vec::new(),
                notes: "x".repeat(2001),
            },
        ),
        section_intent(
            "t1",
            SectionAction::TaskAssign {
                task_id: "t1".to_owned(),
                assignee_id: "u2".to_owned(),
                priority: String::new(),
            },
        ),
    ];
    for want in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, Some(2), &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn build_section_maintenance_open_close_night_resume_hold() {
    let open = section_intent(
        "r1",
        SectionAction::MaintenanceOpen {
            room_id: "r1".to_owned(),
            from: "2026-01-01".to_owned(),
            to: "2026-01-01".to_owned(),
            reason: " leak ".to_owned(),
        },
    );
    assert_eq!(open.action.operation(), "maintenance.open");
    assert_eq!(open.action.target_kind(), Some("room"));
    let command = build_section_command("prop1", 3, None, &open).expect("maintenance open");
    assert_eq!(command["operation"], "maintenance.open");
    assert_eq!(command["input"]["roomId"], "r1");
    assert_eq!(command["input"]["from"], "2026-01-01");
    assert_eq!(command["input"]["to"], "2026-01-01");
    assert_eq!(command["input"]["reason"], "leak");
    let edge = section_intent(
        "r1",
        SectionAction::MaintenanceOpen {
            room_id: "r1".to_owned(),
            from: "2026-01-01".to_owned(),
            to: "2028-01-01".to_owned(),
            reason: "leak".to_owned(),
        },
    );
    assert!(
        build_section_command("prop1", 3, None, &edge).is_ok(),
        "730 days must pass"
    );
    let close = section_intent(
        "b1",
        SectionAction::MaintenanceClose {
            block_id: "b1".to_owned(),
        },
    );
    assert_eq!(close.action.operation(), "maintenance.close");
    assert_eq!(close.action.target_id(), Some("b1"));
    assert_eq!(close.action.target_kind(), Some("block"));
    let command = build_section_command("prop1", 3, Some(5), &close).expect("maintenance close");
    assert_eq!(command["input"], serde_json::json!({"id": "b1"}));
    let resume = section_intent(
        "n1",
        SectionAction::NightResume {
            night_id: "n1".to_owned(),
        },
    );
    assert_eq!(resume.action.operation(), "night.resume");
    assert_eq!(resume.action.target_id(), Some("n1"));
    assert_eq!(resume.action.target_kind(), Some("night"));
    let command = build_section_command("prop1", 3, Some(1), &resume).expect("night resume");
    assert_eq!(command["input"], serde_json::json!({"id": "n1"}));
    let bad: Vec<(Option<i64>, SectionIntent)> = vec![
        (
            None,
            section_intent(
                "r1",
                SectionAction::MaintenanceOpen {
                    room_id: "r1".to_owned(),
                    from: "2026-01-01".to_owned(),
                    to: "2026-01-02".to_owned(),
                    reason: " ".to_owned(),
                },
            ),
        ),
        (
            None,
            section_intent(
                "r1",
                SectionAction::MaintenanceOpen {
                    room_id: "r1".to_owned(),
                    from: "2026-02-30".to_owned(),
                    to: "2026-03-01".to_owned(),
                    reason: "leak".to_owned(),
                },
            ),
        ),
        (
            None,
            section_intent(
                "r1",
                SectionAction::MaintenanceOpen {
                    room_id: "r1".to_owned(),
                    from: "2026-01-01".to_owned(),
                    to: "2028-01-02".to_owned(),
                    reason: "leak".to_owned(),
                },
            ),
        ),
        (
            Some(5),
            section_intent(
                "bX",
                SectionAction::MaintenanceClose {
                    block_id: "b1".to_owned(),
                },
            ),
        ),
        (
            Some(1),
            section_intent(
                "nX",
                SectionAction::NightResume {
                    night_id: "n1".to_owned(),
                },
            ),
        ),
    ];
    for (version, want) in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, version, &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn build_section_reservation_no_show_existing_guest_hold() {
    let line = ReservationLineInput {
        type_id: "deluxe".to_owned(),
        rate_id: "rate1".to_owned(),
        arrival: "2026-01-10".to_owned(),
        departure: "2026-01-12".to_owned(),
        adults: 2,
        quantity: 1,
    };
    let no_show = section_intent(
        "res1",
        SectionAction::ReservationNoShow {
            reservation_id: "res1".to_owned(),
            reason: " guest never arrived ".to_owned(),
        },
    );
    assert_eq!(no_show.action.operation(), "reservation.no_show");
    let command = build_section_command("prop1", 3, Some(4), &no_show).expect("reservation no-show");
    assert_eq!(command["operation"], "reservation.no_show");
    assert_eq!(command["input"]["id"], "res1");
    assert_eq!(command["input"]["reason"], "guest never arrived");
    assert_eq!(command["input"]["fee"], 0);
    assert_eq!(command["input"]["expectedReservationVersion"], 4);
    assert_eq!(command["input"].get("expectedVersion"), None);
    let created = section_intent(
        "",
        SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
            guest_id: Some("g1".to_owned()),
            guest: None,
            source: " direct ".to_owned(),
            rooms: vec![line.clone()],
        },
    );
    let command = build_section_command("prop1", 3, None, &created).expect("existing guest reservation");
    assert_eq!(command["operation"], "reservation.create");
    assert_eq!(command["input"]["source"], "direct");
    assert_eq!(command["input"]["guestId"], "g1");
    assert_eq!(command["input"].get("guest"), None);
    assert_eq!(command["input"]["rooms"][0]["typeId"], "deluxe");
    assert_eq!(command["input"]["rooms"][0]["rateId"], "rate1");
    assert_eq!(command["input"]["rooms"][0]["adults"], 2);
    assert_eq!(command["input"]["rooms"][0]["quantity"], 1);
    let mut zero_adults = line.clone();
    zero_adults.adults = 0;
    let mut zero_quantity = line.clone();
    zero_quantity.quantity = 0;
    let mut long_stay = line.clone();
    long_stay.departure = "2028-01-11".to_owned();
    let mut no_type = line.clone();
    no_type.type_id = String::new();
    let guest = ReservationGuestInput {
        name: "Ada".to_owned(),
        email: "ada@example.com".to_owned(),
        phone: "081".to_owned(),
    };
    let bad: Vec<SectionIntent> = vec![
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some("g1".to_owned()),
                guest: Some(guest),
                source: "direct".to_owned(),
                rooms: vec![line.clone()],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some(String::new()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![line.clone()],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: " ".to_owned(),
                rooms: vec![line.clone()],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: Vec::new(),
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![zero_adults],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![zero_quantity],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![long_stay],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![no_type],
            },
        ),
    ];
    for want in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, None, &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn build_section_charge_add_bounds_hold() {
    for price in [1, 99_999_999_999] {
        let want = section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: price,
                description: "Minibar".to_owned(),
            },
        );
        let command = build_section_command("prop1", 3, Some(1), &want).expect("charge bounds");
        assert_eq!(command["operation"], "charge.add");
        assert_eq!(command["input"]["price"], price);
    }
    let bad: Vec<SectionIntent> = vec![
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: -1,
                description: "Minibar".to_owned(),
            },
        ),
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 100_000_000_000,
                description: "Minibar".to_owned(),
            },
        ),
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 100,
                description: " ".to_owned(),
            },
        ),
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 100,
                description: "x".repeat(2001),
            },
        ),
    ];
    for want in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, Some(1), &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn http_stay_action_move_room_posts_with_stay_version() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = intent(StayAction::MoveRoom {
        room_id: "r9".to_owned(),
        reason: "guest asked".to_owned(),
    });
    let data = run(port.stay_action(&want)).expect("move room");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert!(calls[1].0.contains(r#""operation":"stay.move""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""roomId":"r9""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reason":"guest asked""#), "{}", calls[1].0);
    assert!(
        calls[1].0.contains(r#""expectedStayVersion":2"#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let bad = intent(StayAction::MoveRoom {
        room_id: String::new(),
        reason: String::new(),
    });
    assert!(matches!(
        run(port.stay_action(&bad)),
        Err(PmsError::Invalid(_))
    ));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_stay_action_preview_checkout_posts_id_and_stay_version() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"s1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = intent(StayAction::PreviewCheckout);
    let data = run(port.stay_action(&want)).expect("preview checkout");
    assert_eq!(
        data.get("id").and_then(|value| value.as_str()),
        Some("s1")
    );
    assert_eq!(
        data.get("propertyId").and_then(|value| value.as_str()),
        Some("prop1")
    );
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"stay.preview_checkout""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""id":"s1""#), "{}", calls[1].0);
    assert!(!calls[1].0.contains("lateFee"), "{}", calls[1].0);
    assert!(
        calls[1].0.contains(r#""expectedStayVersion":2"#),
        "{}",
        calls[1].0
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_task_complete_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "t1",
        SectionAction::TaskComplete {
            task_id: "t1".to_owned(),
            checked: vec!["Bathroom".to_owned()],
            notes: "done".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task complete");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=t1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"task.complete""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""checked":["Bathroom"]"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""notes":"done""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_task_inspect_assign_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "t1",
        SectionAction::TaskInspect {
            task_id: "t1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task inspect");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"task.inspect""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"t1"}"#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "t1",
        SectionAction::TaskAssign {
            task_id: "t1".to_owned(),
            assignee_id: "u2".to_owned(),
            priority: "urgent".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task assign");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"task.assign""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""assigneeId":"u2""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""priority":"urgent""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_room_targets_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", room_row("r1", room_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "r1",
        SectionAction::TaskCreate {
            room_id: "r1".to_owned(),
            kind: "departure".to_owned(),
            date: "2026-01-01".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task create");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"task.create""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""roomId":"r1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""type":"departure""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""date":"2026-01-01""#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "r1",
        SectionAction::MaintenanceOpen {
            room_id: "r1".to_owned(),
            from: "2026-01-02".to_owned(),
            to: "2026-01-03".to_owned(),
            reason: "leak".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("maintenance open");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"maintenance.open""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""from":"2026-01-02""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""to":"2026-01-03""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reason":"leak""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_maintenance_close_uses_block_detail_facts() {
    let block = r#"{"id":"b1","kind":"block","version":2,"updatedAt":100,"data":{"name":"Repair","roomId":"r1","from":"2026-01-01","to":"2026-01-02","kind":"maintenance","state":"active","quantity":1}}"#;
    let detail = detail_body(&format!("[{block}]"), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "b1",
        SectionAction::MaintenanceClose {
            block_id: "b1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("maintenance close");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=b1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"maintenance.close""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"b1"}"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_night_resume_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", night_json("n1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"n1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "n1",
        SectionAction::NightResume {
            night_id: "n1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("night resume");
    assert_eq!(data.get("id").and_then(|value| value.as_str()), Some("n1"));
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=n1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"night.resume""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"n1"}"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_night_start_rejects_bad_receipts() {
    let list_body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","permissions":["pms.audit"],"userId":"u1""#,
    );
    let bad_replies = [
        r#"{"data":{"ok":true},"context":{}}"#,
        r#"{"data":{"id":"n2","propertyId":"prop2","version":2},"context":{}}"#,
        r#"{"data":{"id":"n2","propertyId":"prop1","version":1},"context":{}}"#,
        r#"{"data":{"id":"n2","propertyId":"prop1","version":3},"context":{}}"#,
        r#"{"data":{"propertyId":"prop1","version":2},"context":{}}"#,
        r#"{"data":{"id":"","propertyId":"prop1","version":2},"context":{}}"#,
        r#"{"data":{"id":"n2","version":2},"context":{}}"#,
        r#"{"data":{"id":"n2","propertyId":"prop1"},"context":{}}"#,
    ];
    for reply in bad_replies {
        let rec = RouteRec::new(
            vec![("section=night-audit".to_owned(), ok(200, &list_body))],
            ok(200, reply),
        );
        let port = route_http(rec.clone());
        let intent = section_intent("", SectionAction::NightStart);
        let err = run(port.section_action(&intent)).expect_err("bad night start receipt must fail");
        assert!(
            matches!(err, PmsError::Conflict(_)),
            "acked bad receipt must conflict: {reply}"
        );
        assert_eq!(rec.calls().len(), 2, "{reply}");
    }
}

#[test]
fn http_section_action_acked_bad_receipt_retry_never_resends() {
    let list_body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","permissions":["pms.audit"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=night-audit".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent("", SectionAction::NightStart);
    assert!(matches!(
        run(port.section_action(&intent)),
        Err(PmsError::Conflict(_))
    ));
    assert_eq!(rec.calls().len(), 2);
    assert!(matches!(
        run(port.section_action(&intent)),
        Err(PmsError::Conflict(_))
    ));
    assert_eq!(rec.calls().len(), 2, "acked intent must never resend");
}

#[test]
fn http_section_action_night_resume_rejects_bad_receipts() {
    let detail = detail_body(&format!("[{}]", night_json("n1")), "[]");
    let bad_replies = [
        r#"{"data":{"ok":true},"context":{}}"#,
        r#"{"data":{"id":"n2","propertyId":"prop1","version":2},"context":{}}"#,
        r#"{"data":{"id":"n1","propertyId":"prop2","version":2},"context":{}}"#,
        r#"{"data":{"id":"n1","propertyId":"prop1","version":1},"context":{}}"#,
        r#"{"data":{"id":"n1","propertyId":"prop1","version":3},"context":{}}"#,
        r#"{"data":{"propertyId":"prop1","version":2},"context":{}}"#,
    ];
    for reply in bad_replies {
        let rec = RouteRec::new(
            vec![("view=detail".to_owned(), ok(200, &detail))],
            ok(200, reply),
        );
        let port = route_http(rec.clone());
        let want = section_intent(
            "n1",
            SectionAction::NightResume {
                night_id: "n1".to_owned(),
            },
        );
        let err = run(port.section_action(&want)).expect_err("bad night resume receipt must fail");
        assert!(
            matches!(err, PmsError::Conflict(_)),
            "acked bad receipt must conflict: {reply}"
        );
        assert_eq!(rec.calls().len(), 2, "{reply}");
    }
}

#[test]
fn http_section_action_night_start_uncertain_retry_reuses_version_and_key() {
    let list_body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","permissions":["pms.audit"],"userId":"u1""#,
    );
    let rec = SeqRec::new(
        vec![("section=night-audit".to_owned(), ok(200, &list_body))],
        vec![
            Err("response lost".to_owned()),
            ok(
                200,
                r#"{"data":{"id":"n2","propertyId":"prop1","version":2},"context":{}}"#,
            ),
        ],
    );
    let port = seq_http(rec.clone());
    let intent = section_intent("", SectionAction::NightStart);
    let err = run(port.section_action(&intent)).expect_err("lost response must fail");
    assert!(
        matches!(err, PmsError::Unavailable(_)),
        "must be unavailable: {err}"
    );
    let data = run(port.section_action(&intent)).expect("retry");
    assert_eq!(data.get("id").and_then(|value| value.as_str()), Some("n2"));
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(calls[0].1.contains("section=night-audit"), "{}", calls[0].1);
    assert_eq!(calls[1].0, calls[2].0);
    assert!(
        calls[1].0.contains(r#""expectedVersion":1"#),
        "{}",
        calls[1].0
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(header(&calls[2].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_night_resume_uncertain_retry_reuses_version_and_key() {
    let detail = detail_body(&format!("[{}]", night_json("n1")), "[]");
    let rec = SeqRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        vec![
            Err("response lost".to_owned()),
            ok(
                200,
                r#"{"data":{"id":"n1","propertyId":"prop1","version":2},"context":{}}"#,
            ),
        ],
    );
    let port = seq_http(rec.clone());
    let want = section_intent(
        "n1",
        SectionAction::NightResume {
            night_id: "n1".to_owned(),
        },
    );
    let err = run(port.section_action(&want)).expect_err("lost response must fail");
    assert!(
        matches!(err, PmsError::Unavailable(_)),
        "must be unavailable: {err}"
    );
    let data = run(port.section_action(&want)).expect("retry");
    assert_eq!(data.get("id").and_then(|value| value.as_str()), Some("n1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(calls[0].1.contains("view=detail"), "{}", calls[0].1);
    assert_eq!(calls[1].0, calls[2].0);
    assert!(
        calls[1].0.contains(r#""operation":"night.resume""#),
        "{}",
        calls[1].0
    );
    assert!(
        calls[1].0.contains(r#""expectedVersion":1"#),
        "{}",
        calls[1].0
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(header(&calls[2].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_night_start_definitive_reply_refetches_on_retry() {
    let list_body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","permissions":["pms.audit"],"userId":"u1""#,
    );
    let rec = SeqRec::new(
        vec![("section=night-audit".to_owned(), ok(200, &list_body))],
        vec![
            ok(
                409,
                r#"{"error":{"code":"PMS_VERSION_CONFLICT","message":"changed"}}"#,
            ),
            ok(
                200,
                r#"{"data":{"id":"n2","propertyId":"prop1","version":2},"context":{}}"#,
            ),
        ],
    );
    let port = seq_http(rec.clone());
    let intent = section_intent("", SectionAction::NightStart);
    let err = run(port.section_action(&intent)).expect_err("conflict must fail");
    assert!(
        matches!(err, PmsError::Conflict(_)),
        "must be conflict: {err}"
    );
    let data = run(port.section_action(&intent)).expect("retry");
    assert_eq!(data.get("id").and_then(|value| value.as_str()), Some("n2"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert!(calls[2].1.contains("section=night-audit"), "{}", calls[2].1);
}

#[test]
fn http_import_apply_uncertain_retry_reuses_pinned_body_and_key() {
    let want = ImportIntent {
        action: ImportAction::Apply {
            id: "batch1".to_owned(),
            expected_version: 2,
            property_id: "prop1".to_owned(),
            property_version: 7,
        },
        key: "key-12345678".to_owned(),
    };
    assert_eq!(
        next_import_intent(Some(want.clone()), want.action.clone(), true),
        Some(want.clone())
    );
    let other = ImportAction::Apply {
        id: "batch2".to_owned(),
        expected_version: 2,
        property_id: "prop1".to_owned(),
        property_version: 7,
    };
    assert!(import_terms_changed(Some(&want), &other, true));
    assert_eq!(
        next_import_intent(Some(want.clone()), other.clone(), true),
        None
    );
    let fresh =
        next_import_intent(Some(want.clone()), other, false).expect("certain change mints");
    assert_ne!(fresh.key, want.key);
    assert_eq!(fresh.key.len(), 32);
    assert!(fresh.key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let rec = SeqRec::new(
        Vec::new(),
        vec![
            Err("response lost".to_owned()),
            ok(
                200,
                r#"{"data":{"id":"batch1","version":3,"state":"applied","propertyId":"prop1","propertyVersion":8},"context":{}}"#,
            ),
        ],
    );
    let port = seq_http(rec.clone());
    let err = run(port.import_action(&want)).expect_err("lost response must fail");
    assert!(
        matches!(err, PmsError::Unavailable(_)),
        "must be unavailable: {err}"
    );
    let data = run(port.import_action(&want)).expect("retry");
    assert_eq!(data.get("id").and_then(|value| value.as_str()), Some("batch1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, calls[1].0);
    assert!(calls[0].0.contains(r#""action":"apply""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""id":"batch1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":2"#),
        "{}",
        calls[0].0
    );
    assert!(calls[0].1.ends_with("/pms/imports"), "{}", calls[0].1);
    assert!(calls[1].1.ends_with("/pms/imports"), "{}", calls[1].1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn night_resume_and_controls_gates_match_server() {
    let controls = DayControls {
        business_date: "2026-01-01".to_owned(),
        open_bills: 0,
        pending_payments: 0,
        open_shifts: 0,
        direct_sales_minor: 0,
        room_charges_minor: 0,
        cash_received_minor: 0,
        verified_transfer_minor: 0,
        stock_value_minor: 0,
        stock_ledger_minor: 0,
        blockers: Vec::new(),
    };
    let page = |property_state: &str, day_controls: Option<DayControls>| NightAuditPage {
        items: Vec::new(),
        next_cursor: None,
        business_date: "2026-01-01".to_owned(),
        property_state: property_state.to_owned(),
        currency: "THB".to_owned(),
        permissions: vec!["pms.audit".to_owned(), "pms.read".to_owned()],
        day_controls,
    };
    let night = |state: &str, date: &str| Night {
        id: "n1".to_owned(),
        date: date.to_owned(),
        state: state.to_owned(),
        message: String::new(),
    };
    let closing = page("closing", None);
    assert!(can_resume_night(&closing, &night("pending", "2026-01-01")));
    assert!(can_resume_night(&closing, &night("blocked", "2026-01-01")));
    assert!(!can_resume_night(&closing, &night("completed", "2026-01-01")));
    assert!(!can_resume_night(&closing, &night("pending", "2025-12-31")));
    assert!(!can_resume_night(
        &page("open", None),
        &night("pending", "2026-01-01")
    ));
    let blocked_controls = DayControls {
        blockers: vec!["open bills".to_owned()],
        ..controls.clone()
    };
    assert!(can_resume_night(
        &page("closing", Some(blocked_controls.clone())),
        &night("blocked", "2026-01-01")
    ));
    assert!(night_controls_ready(&page("open", Some(controls.clone()))));
    assert!(!night_controls_ready(&page("open", Some(blocked_controls))));
    assert!(!night_controls_ready(&page("open", None)));
    let stale = DayControls {
        business_date: "2025-12-31".to_owned(),
        ..controls
    };
    assert!(!night_controls_ready(&page("open", Some(stale))));
}

#[test]
fn http_section_action_reservation_cancel_no_show_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", reservation_json("res1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"res1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "res1",
        SectionAction::ReservationCancel {
            reservation_id: "res1".to_owned(),
            reason: "guest asked".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("reservation cancel");
    assert_eq!(
        data.get("id").and_then(|value| value.as_str()),
        Some("res1")
    );
    assert_eq!(
        data.get("propertyId").and_then(|value| value.as_str()),
        Some("prop1")
    );
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=res1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"reservation.cancel""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""fee":0"#), "{}", calls[1].0);
    assert!(
        calls[1].0.contains(r#""expectedReservationVersion":3"#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"res1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "res1",
        SectionAction::ReservationNoShow {
            reservation_id: "res1".to_owned(),
            reason: "never arrived".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("reservation no-show");
    assert_eq!(
        data.get("id").and_then(|value| value.as_str()),
        Some("res1")
    );
    assert_eq!(
        data.get("propertyId").and_then(|value| value.as_str()),
        Some("prop1")
    );
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"reservation.no_show""#),
        "{}",
        calls[1].0
    );
    assert!(
        calls[1].0.contains(r#""expectedReservationVersion":3"#),
        "{}",
        calls[1].0
    );
    assert!(
        !calls[1].0.contains(r#""expectedVersion":3"#),
        "{}",
        calls[1].0
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_charge_add_uses_account_detail_facts() {
    let detail = detail_body(
        &format!("[{}]", account_row("ga1", r#"{"state":"open"}"#)),
        "[]",
    );
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":2,"state":"open","due":25050,"advance":0,"deposit":0},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "ga1",
        SectionAction::ChargeAdd {
            account_id: "ga1".to_owned(),
            price_minor: 25_050,
            description: "Minibar".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("charge add");
    assert_eq!(
        data.get("id").and_then(|value| value.as_str()),
        Some("pms-entry-1")
    );
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=ga1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"charge.add""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""guestAccountId":"ga1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""price":25050"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""description":"Minibar""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_charge_add_rejects_bad_receipts() {
    let detail = detail_body(
        &format!("[{}]", account_row("ga1", r#"{"state":"open"}"#)),
        "[]",
    );
    let bad_replies = [
        r#"{"data":{"ok":true},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop2","version":2,"state":"open","due":25050,"advance":0,"deposit":0},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":1,"state":"open","due":25050,"advance":0,"deposit":0},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":3,"state":"open","due":25050,"advance":0,"deposit":0},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga2","propertyId":"prop1","version":2,"state":"open","due":25050,"advance":0,"deposit":0},"context":{}}"#,
        r#"{"data":{"accountId":"ga1","propertyId":"prop1","version":2,"state":"open","due":25050,"advance":0,"deposit":0},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":2,"due":25050,"advance":0,"deposit":0},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":2,"state":"open","advance":0,"deposit":0},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":2,"state":"open","due":25050,"deposit":0},"context":{}}"#,
        r#"{"data":{"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":2,"state":"open","due":25050,"advance":0},"context":{}}"#,
    ];
    for reply in bad_replies {
        let rec = RouteRec::new(
            vec![("view=detail".to_owned(), ok(200, &detail))],
            ok(200, reply),
        );
        let port = route_http(rec.clone());
        let want = section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 25_050,
                description: "Minibar".to_owned(),
            },
        );
        let err = run(port.section_action(&want)).expect_err("bad charge receipt must fail");
        assert!(
            matches!(err, PmsError::Conflict(_)),
            "acked bad receipt must conflict: {reply}"
        );
        assert_eq!(rec.calls().len(), 2, "{reply}");
    }
}

#[test]
fn http_section_action_reservation_create_uses_list_facts() {
    let list_body = section_body(
        &format!("[{}]", reservation_json("res1")),
        &meta(r#"["res1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=reservations".to_owned(), ok(200, &list_body))],
        ok(
            200,
            r#"{"data":{"id":"res2","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "",
        SectionAction::ReservationCreate { business_date: "2026-01-01".to_owned(),
            guest_id: Some("g1".to_owned()),
            guest: None,
            source: "direct".to_owned(),
            rooms: vec![ReservationLineInput {
                type_id: "deluxe".to_owned(),
                rate_id: "rate1".to_owned(),
                arrival: "2026-01-10".to_owned(),
                departure: "2026-01-12".to_owned(),
                adults: 2,
                quantity: 1,
            }],
        },
    );
    let data = run(port.section_action(&want)).expect("reservation create");
    assert_eq!(
        data.get("id").and_then(|value| value.as_str()),
        Some("res2")
    );
    assert_eq!(
        data.get("propertyId").and_then(|value| value.as_str()),
        Some("prop1")
    );
    assert_eq!(data.get("version").and_then(|value| value.as_i64()), Some(2));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=reservations"), "{}", calls[0].1);
    assert!(
        calls[1].0.contains(r#""operation":"reservation.create""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""guestId":"g1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""rateId":"rate1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_shift_close_review_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", shift_json("sh1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "sh1",
        SectionAction::ShiftClose {
            shift_id: "sh1".to_owned(),
            counted_minor: 24_900,
            handover: "till counted".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("shift close");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"shift.close""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""counted":24900"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""handover":"till counted""#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "sh1",
        SectionAction::ShiftReview {
            shift_id: "sh1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("shift review");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=sh1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"shift.review""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"sh1"}"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_write_post_failures_map_statuses() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let want = section_intent(
        "t1",
        SectionAction::TaskInspect {
            task_id: "t1".to_owned(),
        },
    );
    let cases: Vec<(Reply, PmsError)> = vec![
        (
            ok(
                401,
                r#"{"error":{"code":"PMS_UNAUTHORIZED","message":"denied"}}"#,
            ),
            PmsError::Unauthorized,
        ),
        (
            ok(
                403,
                r#"{"error":{"code":"PMS_UNAUTHORIZED","message":"denied"}}"#,
            ),
            PmsError::Forbidden,
        ),
        (
            ok(
                404,
                r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
            ),
            PmsError::NotFound,
        ),
        (
            ok(
                409,
                r#"{"error":{"code":"PMS_CONFLICT","message":"stale version"}}"#,
            ),
            PmsError::Conflict("PMS_CONFLICT: stale version".to_owned()),
        ),
        (
            ok(
                422,
                r#"{"error":{"code":"PMS_INVALID","message":"bad terms"}}"#,
            ),
            PmsError::Invalid("bad terms".to_owned()),
        ),
        (
            ok(
                500,
                r#"{"error":{"code":"PMS_INTERNAL","message":"boom"}}"#,
            ),
            PmsError::Unavailable("boom".to_owned()),
        ),
        (
            Err("socket closed".to_owned()),
            PmsError::Unavailable("socket closed".to_owned()),
        ),
    ];
    for (reply, error) in cases {
        let rec = RouteRec::new(
            vec![("view=detail".to_owned(), ok(200, &detail))],
            reply,
        );
        let port = route_http(rec.clone());
        assert_eq!(run(port.section_action(&want)), Err(error));
        assert_eq!(rec.calls().len(), 2);
    }
    let wrong = detail_body(&format!("[{}]", task_json("t2")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &wrong))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    assert_eq!(
        run(port.section_action(&want)),
        Err(PmsError::Unavailable(
            "selected record missing from PMS response".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn default_port_write_actions_fail_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.stay_action(&intent(StayAction::CheckIn))),
        Err(PmsError::Invalid(
            "stay actions are not supported by this port".to_owned()
        ))
    );
    assert_eq!(
        run(mock.section_action(&section_intent(
            "t1",
            SectionAction::TaskInspect {
                task_id: "t1".to_owned(),
            },
        ))),
        Err(PmsError::Invalid(
            "section actions are not supported by this port".to_owned()
        ))
    );
}

fn item_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"item","version":2,"updatedAt":100,"data":{{"name":"Cola","kind":"minibar","productId":"prod-cola","warehouseId":"wh1","price":5000,"clean":10,"issued":0,"laundry":0,"lost":0}}}}"##
    )
}

fn movement_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"movement","version":1,"updatedAt":100,"data":{{"itemId":"i2","roomId":"r1","kind":"linen.issue","quantity":2,"reason":"","date":"2026-01-01"}}}}"##
    )
}

fn lost_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"lost","version":1,"updatedAt":100,"data":{{"description":"Wallet","roomId":"r1","guestId":"g1","location":"Lobby","notes":"","foundDate":"2026-01-01","state":"stored","releasedBy":""}}}}"##
    )
}

fn movement_action(item_id: &str, quantity: i64) -> SectionAction {
    SectionAction::LinenIssue {
        item_id: item_id.to_owned(),
        quantity,
        room_id: "r1".to_owned(),
        guest_account_id: String::new(),
        reason: String::new(),
    }
}

#[test]
fn inventory_gates_match_server() {
    assert!(can_configure(&["pms.configure".to_owned()]));
    assert!(!can_configure(&["pms.housekeeping".to_owned()]));
    assert!(can_item_save(&["pms.configure".to_owned()], "open"));
    assert!(can_item_save(&["pms.configure".to_owned()], "setup"));
    assert!(!can_item_save(&["pms.configure".to_owned()], "closing"));
    assert!(!can_item_save(&["pms.housekeeping".to_owned()], "open"));
    assert!(can_minibar_charge(&["pms.cashier".to_owned()], "open"));
    assert!(!can_minibar_charge(&["pms.cashier".to_owned()], "setup"));
    assert!(!can_minibar_charge(&["pms.housekeeping".to_owned()], "open"));
    assert!(can_stock_move(&["pms.housekeeping".to_owned()], "open"));
    assert!(!can_stock_move(&["pms.housekeeping".to_owned()], "setup"));
    assert!(!can_stock_move(&["pms.cashier".to_owned()], "open"));
    assert!(can_lost_save(&["pms.housekeeping".to_owned()], "setup"));
    assert!(!can_lost_save(&["pms.housekeeping".to_owned()], "closing"));
    assert!(can_lost_release(&["pms.housekeeping".to_owned()], "open", "stored"));
    assert!(!can_lost_release(&["pms.housekeeping".to_owned()], "open", "returned"));
    assert!(!can_lost_release(&["pms.housekeeping".to_owned()], "setup", "stored"));
    let mock = Mock::sample();
    let page = run(mock.list_inventory_in(&InventoryFilter::default(), None)).expect("inventory");
    assert_eq!(pick_item(&page, "i2"), Pick::Show("i2".to_owned()));
    assert_eq!(pick_item(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert_eq!(find_item(&page, "i1").expect("item").name, "Cola");
    assert!(item_counts_line(&page.items[1]).contains("Issued 4"));
    assert_eq!(item_rows(&page)[1].title, "Towel");
    assert_eq!(lost_rows(&page)[0].title, "Wallet");
    assert!(InventoryFilter::new(" Cola ".to_owned()).expect("filter").q == "Cola");
    assert!(InventoryFilter::new("x".repeat(201)).is_err());
}

#[test]
fn build_inventory_commands_envelope_and_validation_hold() {
    let create = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::ItemSave {
                id: None,
                name: " Cola ".to_owned(),
                kind: "minibar".to_owned(),
                product_id: "prod-cola".to_owned(),
                warehouse_id: "wh1".to_owned(),
                price_minor: 5_000,
            },
        ),
    )
    .expect("item create");
    assert_eq!(create["operation"], "item.save");
    assert_eq!(create["propertyId"], "prop1");
    assert_eq!(create["expectedVersion"], 3);
    assert_eq!(create["input"]["name"], "Cola");
    assert_eq!(create["input"]["kind"], "minibar");
    assert_eq!(create["input"]["price"], 5_000);
    assert!(create["input"].get("id").is_none());
    let update = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "i1",
            SectionAction::ItemSave {
                id: Some("i1".to_owned()),
                name: "Cola".to_owned(),
                kind: "minibar".to_owned(),
                product_id: "prod-cola".to_owned(),
                warehouse_id: "wh1".to_owned(),
                price_minor: 5_500,
            },
        ),
    )
    .expect("item update");
    assert_eq!(update["input"]["id"], "i1");
    let charge = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "i1",
            SectionAction::MinibarCharge {
                item_id: "i1".to_owned(),
                quantity: 2,
                room_id: " r1 ".to_owned(),
                guest_account_id: "ga1".to_owned(),
                reason: String::new(),
            },
        ),
    )
    .expect("minibar charge");
    assert_eq!(charge["operation"], "minibar.charge");
    assert_eq!(charge["input"]["itemId"], "i1");
    assert_eq!(charge["input"]["quantity"], 2);
    assert_eq!(charge["input"]["roomId"], "r1");
    assert_eq!(charge["input"]["guestAccountId"], "ga1");
    let loss = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "i2",
            SectionAction::LinenLoss {
                item_id: "i2".to_owned(),
                quantity: 1,
                room_id: String::new(),
                guest_account_id: String::new(),
                reason: " torn ".to_owned(),
            },
        ),
    )
    .expect("linen loss");
    assert_eq!(loss["operation"], "linen.loss");
    assert_eq!(loss["input"]["reason"], "torn");
    let lost = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::LostSave {
                id: None,
                description: " Wallet ".to_owned(),
                room_id: "r1".to_owned(),
                guest_id: "g1".to_owned(),
                location: " Lobby ".to_owned(),
                notes: String::new(),
                found_date: "2026-01-01".to_owned(),
            },
        ),
    )
    .expect("lost save");
    assert_eq!(lost["operation"], "lost.save");
    assert_eq!(lost["input"]["description"], "Wallet");
    assert_eq!(lost["input"]["foundDate"], "2026-01-01");
    let release = build_section_command(
        "prop1",
        3,
        Some(1),
        &section_intent(
            "lost1",
            SectionAction::LostRelease {
                id: "lost1".to_owned(),
                state: "returned".to_owned(),
                notes: " handed over ".to_owned(),
            },
        ),
    )
    .expect("lost release");
    assert_eq!(release["operation"], "lost.release");
    assert_eq!(release["input"]["notes"], "handed over");
}

#[test]
fn inventory_command_rejects_bad_terms() {
    let bad: Vec<(Option<i64>, SectionIntent)> = vec![
        (None, section_intent("", SectionAction::ItemSave { id: None, name: "Cola".to_owned(), kind: "food".to_owned(), product_id: "p1".to_owned(), warehouse_id: "wh1".to_owned(), price_minor: 0 })),
        (None, section_intent("", SectionAction::ItemSave { id: None, name: String::new(), kind: "minibar".to_owned(), product_id: "p1".to_owned(), warehouse_id: "wh1".to_owned(), price_minor: 0 })),
        (None, section_intent("", SectionAction::ItemSave { id: None, name: "Cola".to_owned(), kind: "minibar".to_owned(), product_id: String::new(), warehouse_id: "wh1".to_owned(), price_minor: 0 })),
        (None, section_intent("", SectionAction::ItemSave { id: None, name: "Cola".to_owned(), kind: "minibar".to_owned(), product_id: "p1".to_owned(), warehouse_id: "wh1".to_owned(), price_minor: -1 })),
        (Some(2), section_intent("i1", SectionAction::MinibarCharge { item_id: "i1".to_owned(), quantity: 1, room_id: "r1".to_owned(), guest_account_id: String::new(), reason: String::new() })),
        (Some(2), section_intent("i1", SectionAction::MinibarCharge { item_id: "i1".to_owned(), quantity: 0, room_id: "r1".to_owned(), guest_account_id: "ga1".to_owned(), reason: String::new() })),
        (Some(2), section_intent("i2", movement_action("i2", 100_001))),
        (Some(2), section_intent("i2", movement_action("i2", -1))),
        (Some(2), section_intent("i2", SectionAction::LinenLoss { item_id: "i2".to_owned(), quantity: 1, room_id: String::new(), guest_account_id: String::new(), reason: String::new() })),
        (Some(2), section_intent("iX", movement_action("i2", 1))),
        (None, section_intent("", SectionAction::LostSave { id: None, description: "Wallet".to_owned(), room_id: String::new(), guest_id: String::new(), location: "Lobby".to_owned(), notes: String::new(), found_date: "2026-01-01".to_owned() })),
        (None, section_intent("", SectionAction::LostSave { id: None, description: "Wallet".to_owned(), room_id: "r1".to_owned(), guest_id: String::new(), location: String::new(), notes: String::new(), found_date: "2026-01-01".to_owned() })),
        (None, section_intent("", SectionAction::LostSave { id: None, description: "Wallet".to_owned(), room_id: "r1".to_owned(), guest_id: String::new(), location: "Lobby".to_owned(), notes: String::new(), found_date: "2026-02-30".to_owned() })),
        (Some(1), section_intent("lost1", SectionAction::LostRelease { id: "lost1".to_owned(), state: "lost".to_owned(), notes: "gone".to_owned() })),
        (Some(1), section_intent("lost1", SectionAction::LostRelease { id: "lost1".to_owned(), state: "returned".to_owned(), notes: String::new() })),
    ];
    for (version, intent) in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, version, &intent),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {intent:?}"
        );
    }
}

#[test]
fn http_list_inventory_parses_page() {
    let records = format!(
        "[{},{},{},{},{},{}]",
        item_json("i1"),
        movement_json("mv1"),
        lost_json("lost1"),
        room_row("r1", room_data()),
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}"#
        ),
        guest_row("g1", "Ada")
    );
    let body = section_body(
        &records,
        &meta(r#"["i1"]"#, false),
        r#","permissions":["pms.housekeeping","pms.cashier"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_inventory_in(&InventoryFilter::default(), None)).expect("inventory");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].name, "Cola");
    assert_eq!(page.items[0].price_minor, 5_000);
    assert_eq!(page.movements.len(), 1);
    assert_eq!(page.movements[0].kind, "linen.issue");
    assert_eq!(page.lost_items.len(), 1);
    assert_eq!(page.lost_items[0].state, "stored");
    assert_eq!(page.rooms.len(), 1);
    assert_eq!(page.accounts[0].due_minor, Some(1500));
    assert_eq!(page.guests[0].name, "Ada");
    assert_eq!(page.business_date, "2026-01-01");
    assert_eq!(page.currency, "THB");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=inventory"
    );
    let bad_item = item_json("i1").replace(r#""clean":10,"#, "");
    let broken = section_body(
        &format!("[{bad_item}]"),
        &meta(r#"["i1"]"#, false),
        r#","permissions":[],"userId":"u1""#,
    );
    let port = http(Rec::new(200, &broken));
    assert!(matches!(unavailable(run(port.list_inventory_in(&InventoryFilter::default(), None))), PmsError::Unavailable(_)));
}

#[test]
fn http_get_item_detail_and_wrong_kind() {
    let body = detail_body(&format!("[{}]", item_json("i1")), "[]");
    let port = http(Rec::new(200, &body));
    let item = run(port.get_item("i1")).expect("item").expect("some item");
    assert_eq!(item.kind, "minibar");
    assert_eq!(item.clean, 10);
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_item("r1")).expect("wrong kind"), None);
}

#[test]
fn http_section_action_minibar_uses_item_detail_facts() {
    let detail = detail_body(&format!("[{}]", item_json("i1")), "[]");
    let receipt = r#"{"data":{"id":"mv9","propertyId":"prop1","version":2},"context":{}}"#;
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, receipt),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "i1",
        SectionAction::MinibarCharge {
            item_id: "i1".to_owned(),
            quantity: 2,
            room_id: "r1".to_owned(),
            guest_account_id: "ga1".to_owned(),
            reason: String::new(),
        },
    );
    let data = run(port.section_action(&want)).expect("minibar charge");
    assert_eq!(data["id"], "mv9");
    assert_eq!(data["version"], 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=i1"
    );
    assert!(calls[1].0.contains(r#""operation":"minibar.charge""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestAccountId":"ga1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_lost_and_item_create_use_inventory_list_facts() {
    let list_body = section_body(
        &format!("[{}]", item_json("i1")),
        &meta(r#"["i1"]"#, false),
        r#","permissions":["pms.housekeeping"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=inventory".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"id":"lost9","propertyId":"prop1","version":2},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "",
        SectionAction::LostSave {
            id: None,
            description: "Wallet".to_owned(),
            room_id: "r1".to_owned(),
            guest_id: String::new(),
            location: "Lobby".to_owned(),
            notes: String::new(),
            found_date: "2026-01-01".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("lost save");
    assert_eq!(data["id"], "lost9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=inventory"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"lost.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("section=inventory".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"id":"i9","propertyId":"prop1","version":2},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "",
        SectionAction::ItemSave {
            id: None,
            name: "Soap".to_owned(),
            kind: "supply".to_owned(),
            product_id: "prod-soap".to_owned(),
            warehouse_id: "wh1".to_owned(),
            price_minor: 0,
        },
    );
    let data = run(port.section_action(&want)).expect("item save");
    assert_eq!(data["id"], "i9");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"item.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""kind":"supply""#), "{}", calls[1].0);
}

#[test]
fn http_section_action_linen_and_lost_release_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", item_json("i2")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"id":"mv10","propertyId":"prop1","version":2},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let data = run(port.section_action(&section_intent("i2", movement_action("i2", 3)))).expect("linen issue");
    assert_eq!(data["id"], "mv10");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"linen.issue""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let detail = detail_body(&format!("[{}]", lost_json("lost1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"id":"lost1","propertyId":"prop1","version":2},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "lost1",
        SectionAction::LostRelease {
            id: "lost1".to_owned(),
            state: "returned".to_owned(),
            notes: "handed over".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("lost release");
    assert_eq!(data["id"], "lost1");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=lost1"
    );
    assert!(calls[1].0.contains(r#""operation":"lost.release""#), "{}", calls[1].0);
}

#[test]
fn inventory_write_forbidden_and_replay_hold_same_key() {
    let detail = detail_body(&format!("[{}]", item_json("i1")), "[]");
    let want = section_intent("i1", movement_action("i1", 1));
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ),
    );
    let port = route_http(rec.clone());
    assert_eq!(run(port.section_action(&want)), Err(PmsError::Forbidden));
    assert_eq!(rec.calls().len(), 2);
    let receipt = r#"{"data":{"id":"mv11","propertyId":"prop1","version":2},"context":{}}"#;
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, receipt),
    );
    let port = route_http(rec.clone());
    let first = run(port.section_action(&want)).expect("first post");
    let second = run(port.section_action(&want)).expect("replay post");
    assert_eq!(first, second);
    assert_eq!(first["id"], "mv11");
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[1].0, calls[3].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(header(&calls[3].2, "idempotency-key"), Some("key-12345678"));
    let prev = want.clone();
    let changed = movement_action("i1", 2);
    assert_eq!(next_section_intent(Some(prev.clone()), "i1", changed.clone(), true), None);
    assert!(section_terms_changed(Some(&prev), "i1", &changed, true));
    assert_eq!(
        next_section_intent(Some(prev.clone()), "i1", prev.action.clone(), true),
        Some(prev)
    );
}

#[test]
fn rendered_inventory_rows() {
    let text = screen_text(Inventory, Mock::sample());
    assert!(text.contains("Cola"), "{text}");
    assert!(text.contains("Towel"), "{text}");
    assert!(text.contains("Wallet"), "{text}");
    assert!(text.contains("Add item"), "{text}");
}

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::{Element, VirtualDom};
use erpx_pms_product_ui::screens::{
    Cashier, DocumentRecord, DocumentRecordSection, FRONT_CUSTOMIZE_DENIED_TEXT, FRONT_ERP_DENIED_TEXT,
    FrontAccess as FrontScreen, FrontCompanyChoice, GuestAccountRecordSection, GuestAccounts,
    Guests,
    HotelSetupRecordSection, Housekeeping,
    Inventory, NightAudit, PmsHome, PmsRefundRecord, PmsRefundRecordSection, Reports, ReservationRecord, Reservations, SnapshotEntryRecord,
    RoomList, RoomRecord, RoomsRecordSection, Settings, StayList, StayRecord, Today, View,
    authorized_front_companies,
    fresh_record, front_access_decision, guest_account_record_labels, guest_account_record_target,
    guest_account_section_ok, history_app_ok, home_error, night_scope_key, can_view_night_audit,
    picked_night,
    picked_record, pms_history_denied, record_fresh, stamped, view,
    GuestAccountRecordKindSection, GuestAccountRecordTarget, History,
};

#[derive(Clone)]
struct RootProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    screen: fn(Arc<dyn PmsPort>, String) -> Element,
}

fn root_screen(props: RootProps) -> Element {
    (props.screen)(props.port, props.slug)
}

#[derive(Clone)]
struct RecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    screen: fn(Arc<dyn PmsPort>, String, String) -> Element,
}

fn root_record(props: RecordProps) -> Element {
    (props.screen)(props.port, props.slug, props.id)
}

fn mutation_text(mutations: &Mutations) -> String {
    let mut out = String::new();
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                if !value.starts_with(".pms-root") {
                    out.push_str(value);
                    out.push('\n');
                }
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => {
                out.push_str(value);
                out.push('\n');
            }
            _ => {}
        }
    }
    out
}

fn render_text(mut dom: VirtualDom) -> String {
    let mut out = String::new();
    out.push_str(&mutation_text(&dom.rebuild_to_vec()));
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        out.push_str(&mutation_text(&mutations));
        if done {
            break;
        }
    }
    out
}

fn screen_text(screen: fn(Arc<dyn PmsPort>, String) -> Element, mock: Mock) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(mock);
    render_text(VirtualDom::new_with_props(
        root_screen,
        RootProps {
            port,
            slug: "acme".to_owned(),
            screen,
        },
    ))
}

fn record_text(
    screen: fn(Arc<dyn PmsPort>, String, String) -> Element,
    mock: Mock,
    id: &str,
) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(mock);
    render_text(VirtualDom::new_with_props(
        root_record,
        RecordProps {
            port,
            slug: "acme".to_owned(),
            id: id.to_owned(),
            screen,
        },
    ))
}

#[test]
fn rendered_pms_home_tiles() {
    let text = screen_text(PmsHome, Mock::sample());
    assert!(text.contains("PMS home"), "home title missing:\n{text}");
    assert!(text.contains("Rooms"), "rooms tile missing:\n{text}");
    assert!(
        text.contains("Front desk stays"),
        "stays tile missing:\n{text}"
    );
    assert!(text.contains("First page"), "ready caption missing:\n{text}");
}

#[test]
fn rendered_room_list_rows() {
    let text = screen_text(RoomList, Mock::sample());
    assert!(text.contains("Rooms"), "rooms title missing:\n{text}");
    assert!(text.contains("101"), "room 101 missing:\n{text}");
    assert!(text.contains("102"), "room 102 missing:\n{text}");
}

#[test]
fn rendered_room_record_detail() {
    let text = record_text(RoomRecord, Mock::sample(), "r1");
    assert!(text.contains("Room"), "room title missing:\n{text}");
    assert!(text.contains("101"), "room number missing:\n{text}");
    assert!(text.contains("deluxe"), "room type missing:\n{text}");
    assert!(text.contains("Cleanliness"), "cleanliness missing:\n{text}");
    assert!(text.contains("Active"), "room status missing:\n{text}");
}

#[test]
fn rendered_stay_list_rows() {
    let text = screen_text(StayList, Mock::sample());
    assert!(
        text.contains("Reservations & front desk"),
        "stay title missing:\n{text}"
    );
    assert!(
        text.contains("2026-01-01 · 2026-01-03"),
        "stay dates missing:\n{text}"
    );
    assert!(text.contains("3,978.00 THB"), "stay total missing:\n{text}");
}

#[test]
fn rendered_stay_record_detail() {
    let text = record_text(StayRecord, Mock::sample(), "s1");
    assert!(text.contains("Stay"), "stay title missing:\n{text}");
    assert!(text.contains("in_house"), "stay state missing:\n{text}");
    assert!(text.contains("Nights"), "nights label missing:\n{text}");
    assert!(text.contains("3,978.00 THB"), "stay total missing:\n{text}");
    assert!(text.contains("View room r1"), "room link missing:\n{text}");
}

#[test]
fn rendered_housekeeping_tasks() {
    let text = screen_text(Housekeeping, Mock::sample());
    assert!(text.contains("Housekeeping"), "title missing:\n{text}");
    assert!(
        text.contains("Room 101 · After check-out"),
        "task row missing:\n{text}"
    );
    assert!(text.contains("Urgent"), "task priority missing:\n{text}");
}

#[test]
fn rendered_night_audit_rows() {
    let text = screen_text(NightAudit, Mock::sample());
    assert!(text.contains("Night audit"), "title missing:\n{text}");
    assert!(text.contains("2025-12-31"), "night date missing:\n{text}");
    assert!(text.contains("Completed"), "night state missing:\n{text}");
}

#[test]
fn night_scope_key_changes_on_slug_or_port_switch() {
    let first: Arc<dyn PmsPort> = Arc::new(Mock::sample());
    let second: Arc<dyn PmsPort> = Arc::new(Mock::sample());
    let base = night_scope_key("acme", &first);
    assert_eq!(base, night_scope_key("acme", &first));
    assert_ne!(base, night_scope_key("northstar", &first));
    assert_ne!(base, night_scope_key("acme", &second));
    assert_ne!(base, night_scope_key("", &first));
}

#[test]
fn picked_night_rejects_stale_record_from_other_pick() {
    let night = Night {
        id: "n1".to_owned(),
        date: "2025-12-31".to_owned(),
        state: "blocked".to_owned(),
        message: String::new(),
    };
    assert_eq!(picked_night("n1", Some(&night)), Some(&night));
    assert_eq!(picked_night("n2", Some(&night)), None);
    assert_eq!(picked_night("n1", None), None);
    assert_eq!(picked_night("", Some(&night)), None);
}

#[test]
fn picked_record_gates_stale_none_and_error_on_fetched_id() {
    let night = Night {
        id: "n1".to_owned(),
        date: "2025-12-31".to_owned(),
        state: "blocked".to_owned(),
        message: String::new(),
    };
    let found: Result<Option<Night>, PmsError> = Ok(Some(night.clone()));
    assert!(record_fresh("n1", Some("n1")));
    assert!(!record_fresh("n2", Some("n1")));
    assert!(!record_fresh("n1", None));
    assert!(!record_fresh("", Some("")));
    assert_eq!(picked_record("n1", Some("n1"), &found), Some(&night));
    assert_eq!(picked_record("n2", Some("n1"), &found), None);
    assert_eq!(picked_record("n1", Some("n2"), &found), None);
    let missing: Result<Option<Night>, PmsError> = Ok(None);
    assert!(record_fresh("n2", Some("n2")));
    assert!(!record_fresh("n2", Some("n1")));
    assert_eq!(picked_record("n2", Some("n1"), &missing), None);
    let failed: Result<Option<Night>, PmsError> =
        Err(PmsError::Unavailable("down".to_owned()));
    assert!(record_fresh("n1", Some("n1")));
    assert!(!record_fresh("n2", Some("n1")));
    assert_eq!(picked_record("n2", Some("n1"), &failed), None);
    assert_eq!(picked_record("n1", Some("n1"), &failed), None);
}

#[test]
fn home_stale_workspace_and_failed_reload_never_stay_actionable() {
    let here: Arc<dyn PmsPort> = Arc::new(Mock::sample());
    let there: Arc<dyn PmsPort> = Arc::new(Mock::sample());
    let stamp_here = night_scope_key("acme", &here);
    let stamp_there = night_scope_key("northstar", &there);
    let page = run(here.list_rooms(None)).expect("rooms");
    assert_eq!(page.items.len(), 2);
    let fresh_page = run(here.list_rooms(None)).expect("rooms");
    let own: (Option<String>, Result<RoomPage, PmsError>) =
        (Some(stamp_here.clone()), Ok(fresh_page));
    assert!(stamped(&stamp_here, Some(&own)).is_some());
    let prior: (Option<String>, Result<RoomPage, PmsError>) = (Some(stamp_there.clone()), Ok(page));
    let gated = stamped(&stamp_here, Some(&prior));
    assert!(gated.is_none());
    assert_eq!(home_error(gated), None);
    assert!(matches!(view(gated), View::Wait));
    let expired: (Option<String>, Result<RoomPage, PmsError>) =
        (Some(stamp_here.clone()), Err(PmsError::Unauthorized));
    let reloaded = stamped(&stamp_here, Some(&expired));
    assert_eq!(home_error(reloaded), Some(PmsError::Unauthorized));
    assert!(matches!(view(reloaded), View::Fail(error) if *error == PmsError::Unauthorized));
    let denied: (Option<String>, Result<RoomPage, PmsError>) =
        (Some(stamp_here.clone()), Err(PmsError::Forbidden));
    let denied_now = stamped(&stamp_here, Some(&denied));
    assert_eq!(home_error(denied_now), Some(PmsError::Forbidden));
    assert!(!retryable(&PmsError::Forbidden));
    assert_eq!(
        error_line(&PmsError::Forbidden),
        "Access denied — Your role cannot do this."
    );
    let stale_denied: (Option<String>, Result<RoomPage, PmsError>) =
        (Some(stamp_there), Err(PmsError::Forbidden));
    assert!(stamped(&stamp_here, Some(&stale_denied)).is_none());
    assert_eq!(home_error(stamped(&stamp_here, Some(&stale_denied))), None);
}

#[test]
fn night_uncertain_blocks_new_pick_but_resends_on_switch_back() {
    let prev = SectionIntent {
        target_id: "n1".to_owned(),
        action: SectionAction::NightResume {
            night_id: "n1".to_owned(),
        },
        key: "key-12345678".to_owned(),
    };
    let other = SectionAction::NightResume {
        night_id: "n2".to_owned(),
    };
    assert!(section_terms_changed(Some(&prev), "n2", &other, true));
    assert_eq!(
        next_section_intent(Some(prev.clone()), "n1", prev.action.clone(), true),
        Some(prev.clone())
    );
    let start = SectionIntent {
        target_id: String::new(),
        action: SectionAction::NightStart,
        key: "key-87654321".to_owned(),
    };
    assert_eq!(
        next_section_intent(
            Some(start.clone()),
            "",
            SectionAction::NightStart,
            true
        ),
        Some(start)
    );
}

#[test]
fn rendered_cashier_shifts() {
    let text = screen_text(Cashier, Mock::sample());
    assert!(text.contains("Cashier shifts"), "title missing:\n{text}");
    assert!(text.contains("Morning shift"), "shift row missing:\n{text}");
    assert!(text.contains("125.00 THB"), "shift cash missing:\n{text}");
}

#[test]
fn rendered_cashier_shifts_stay_in_bound_scope() {
    let mut other = Mock::sample();
    other.shifts[0].name = "Northstar till".to_owned();
    let text = screen_text(Cashier, other);
    assert!(text.contains("Northstar till"), "bound shift missing:\n{text}");
    assert!(!text.contains("Morning shift"), "other scope leaked:\n{text}");
}

#[derive(Clone)]
struct FrontProps {
    choices: Vec<FrontCompanyChoice>,
    remembered: Option<String>,
    locations: Vec<String>,
    choose: bool,
    fail: Option<PmsError>,
}

fn front_root(props: FrontProps) -> Element {
    FrontScreen(
        props.choices,
        props.remembered,
        props.locations,
        props.choose,
        props.fail,
    )
}

fn front_text(
    choices: Vec<FrontCompanyChoice>,
    remembered: Option<String>,
    choose: bool,
    fail: Option<PmsError>,
) -> String {
    render_text(VirtualDom::new_with_props(
        front_root,
        FrontProps {
            choices,
            remembered,
            locations: vec!["branches/main".to_owned()],
            choose,
            fail,
        },
    ))
}

fn front_choice(id: &str, label: &str, slug: &str) -> FrontCompanyChoice {
    FrontCompanyChoice {
        id: id.to_owned(),
        label: label.to_owned(),
        holding: "acme".to_owned(),
        slug: slug.to_owned(),
    }
}

#[test]
fn rendered_front_access_choose_picker_and_error_never_redirect() {
    let all = vec![
        front_choice("company:acme:north", "North", "north"),
        front_choice("company:acme:south", "South", "south"),
    ];
    let scoped = authorized_front_companies(
        &all,
        &[
            "company:acme:north".to_owned(),
            "company:acme:south".to_owned(),
        ],
    );
    let picked = front_text(
        scoped.clone(),
        Some("/acme/north/branches/main/".to_owned()),
        true,
        None,
    );
    assert!(picked.contains("North"), "choose picker north missing:\n{picked}");
    assert!(picked.contains("South"), "choose picker south missing:\n{picked}");
    assert!(picked.contains("/acme/north"), "north href missing:\n{picked}");
    assert!(picked.contains("/acme/south"), "south href missing:\n{picked}");
    assert!(
        picked.contains(FRONT_CUSTOMIZE_DENIED_TEXT),
        "customize denial missing:\n{picked}"
    );
    assert!(
        picked.contains(FRONT_ERP_DENIED_TEXT),
        "erp denial missing:\n{picked}"
    );
    assert!(
        !picked.contains("Continue to"),
        "choose must not redirect:\n{picked}"
    );
    let failed = front_text(
        scoped,
        Some("/acme/north/branches/main/".to_owned()),
        false,
        Some(PmsError::Forbidden),
    );
    assert!(failed.contains("Access denied"), "error block missing:\n{failed}");
    assert!(
        !failed.contains("Continue to"),
        "error must not redirect:\n{failed}"
    );
    assert!(
        !failed.contains("/acme/north/branches/main/"),
        "error leaked remembered workspace:\n{failed}"
    );
    assert!(
        !failed.contains("North"),
        "error leaked picker label:\n{failed}"
    );
}

#[test]
fn rendered_today_board() {
    let text = screen_text(Today, Mock::sample());
    assert!(text.contains("Today"), "title missing:\n{text}");
    assert!(
        text.contains("Arrivals waiting"),
        "arrivals tile missing:\n{text}"
    );
    assert!(
        text.contains("Rooms to prepare"),
        "tasks tile missing:\n{text}"
    );
    assert!(
        text.contains("Guests in house"),
        "guests tile missing:\n{text}"
    );
    assert!(text.contains("Occupied"), "room status missing:\n{text}");
    assert!(
        text.contains("No arrivals or departures today."),
        "today work empty missing:\n{text}"
    );
}

#[test]
fn rendered_guest_accounts_rows() {
    let text = screen_text(GuestAccounts, Mock::sample());
    assert!(text.contains("Guest accounts"), "title missing:\n{text}");
    assert!(text.contains("Ada bill"), "account row missing:\n{text}");
    assert!(text.contains("15.00 THB"), "account due missing:\n{text}");
}

#[test]
fn rendered_guests_directory() {
    let text = screen_text(Guests, Mock::sample());
    assert!(text.contains("Guests"), "title missing:\n{text}");
    assert!(text.contains("Ada"), "guest row missing:\n{text}");
    assert!(
        text.contains("1 open request"),
        "open requests missing:\n{text}"
    );
    assert!(text.contains("Thai"), "guest sub missing:\n{text}");
}

#[test]
fn rendered_reservations_rows() {
    let text = screen_text(Reservations, Mock::sample());
    assert!(text.contains("Reservations"), "title missing:\n{text}");
    assert!(text.contains("R-1"), "reservation row missing:\n{text}");
    assert!(text.contains("Confirmed"), "reservation state missing:\n{text}");
}

#[test]
fn rendered_reservation_record_detail() {
    let text = record_text(ReservationRecord, Mock::sample(), "res1");
    assert!(text.contains("Reservation"), "title missing:\n{text}");
    assert!(text.contains("R-1"), "number missing:\n{text}");
    assert!(
        text.contains("101 · in_house"),
        "linked stay missing:\n{text}"
    );
}

#[derive(Clone)]
struct HotelSourceRecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
}

fn hotel_source_record_root(props: HotelSourceRecordProps) -> Element {
    ReservationRecord(props.port, props.slug, props.id)
}

fn hotel_source_record_text(port: Arc<dyn PmsPort>, slug: &str, id: &str) -> String {
    render_text(VirtualDom::new_with_props(
        hotel_source_record_root,
        HotelSourceRecordProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
        },
    ))
}

fn reservation_hotel_detail_body() -> String {
    let records = format!(
        "[{},{},{},{}]",
        reservation_json("res1"),
        stay_row(
            "s1",
            r#"{"reservationId":"res1","guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"reserved","prices":[]}"#
        ),
        guest_row("g1", "Ada"),
        room_row("r1", room_data())
    );
    detail_body(&records, r#"["pms.reservations"]"#)
}

#[test]
fn rendered_reservation_record_http_allowed_wrong_tenant_wrong_id() {
    let rec = Rec::new(200, &reservation_hotel_detail_body());
    let allowed = hotel_source_record_text(Arc::new(http(rec.clone())), "acme", "res1");
    assert!(allowed.contains("Reservation"), "title missing:\n{allowed}");
    assert!(allowed.contains("R-1"), "number missing:\n{allowed}");
    assert!(allowed.contains("Ada"), "guest missing:\n{allowed}");
    assert!(allowed.contains("Confirmed"), "state missing:\n{allowed}");
    assert!(allowed.contains("direct"), "source missing:\n{allowed}");
    assert!(
        !allowed.contains("Reservation not found"),
        "allowed denied:\n{allowed}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=res1"
    );
    let rec = Rec::new(200, &reservation_hotel_detail_body());
    let wrong_id = hotel_source_record_text(Arc::new(http(rec.clone())), "acme", "res9");
    assert!(
        wrong_id.contains("selected reservation missing from PMS response"),
        "wrong id not denied:\n{wrong_id}"
    );
    assert!(!wrong_id.contains("R-1"), "wrong id leaked:\n{wrong_id}");
    assert!(!wrong_id.contains("Ada"), "wrong id leaked:\n{wrong_id}");
    assert_eq!(rec.calls().len(), 1);
    assert!(
        rec.calls()[0].1.contains("view=detail&id=res9"),
        "{}",
        rec.calls()[0].1
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant = hotel_source_record_text(Arc::new(northstar), "northstar", "res1");
    assert!(
        tenant.contains("Reservation not found"),
        "wrong tenant not denied:\n{tenant}"
    );
    assert!(!tenant.contains("R-1"), "wrong tenant leaked:\n{tenant}");
    assert!(!tenant.contains("Ada"), "wrong tenant leaked:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=detail&id=res1"
    );
}

#[test]
fn rendered_pms_home_unauthorized() {
    let mut mock = Mock::sample();
    mock.fail = Some(PmsError::Unauthorized);
    let text = screen_text(PmsHome, mock);
    assert!(
        text.contains("your session has expired"),
        "sign-in error missing:\n{text}"
    );
}

#[test]
fn rendered_room_list_empty() {
    let mut mock = Mock::sample();
    mock.rooms.clear();
    let text = screen_text(RoomList, mock);
    assert!(text.contains("No rooms yet"), "empty state missing:\n{text}");
}

fn range_body() -> String {
    r##"{"data":{"property":{"id":"prop1","name":"Hotel One","branchId":"br1","state":"open","businessDate":"2026-01-02"},"businessDate":"2026-01-02","currency":"THB","from":"2026-01-01","to":"2026-01-02","days":[{"date":"2026-01-01","capacity":10,"sold":5,"roomRevenue":500000,"netRevenue":540000,"tax":37800,"refunds":0,"cancellations":1,"noShows":0},{"date":"2026-01-02","capacity":10,"sold":8,"roomRevenue":800000,"netRevenue":860000,"tax":60200,"refunds":12000,"cancellations":0,"noShows":1}],"totals":{"capacity":20,"sold":13,"roomRevenue":1300000,"netRevenue":1400000,"tax":98000,"refunds":12000,"cancellations":1,"noShows":1,"occupancy":0.65,"adr":100000,"revpar":65000},"flow":{"arrivals":3,"departures":2,"inHouse":7},"balances":{"source":"pms_guest_accounts","due":250000,"advance":40000,"deposit":30000,"totalAccounts":9,"openAccounts":4,"creditAccounts":1,"accountsWithDue":2},"financeBalances":{"receivable":250000,"advance":-40000,"deposit":-30000,"refundPayable":-12000,"unallocated":0},"nightAudit":{"businessDate":"2026-01-02","nightState":null,"jobState":"completed","ready":true,"blockers":[]},"asOf":"2026-01-03T00:00:00Z","pace":{"current":{"asOf":"2026-01-03T00:00:00Z","coverageSince":null,"covered":true,"reservations":12,"roomNights":30,"quotedTotal":3000000},"previous":{"asOf":"2025-12-27T00:00:00Z","coverageSince":"2025-12-01T00:00:00Z","covered":true,"reservations":10,"roomNights":25,"quotedTotal":2400000},"netPickup":{"reservations":2,"roomNights":5,"quotedTotal":600000}},"channels":[{"source":"direct","reservations":8,"roomNights":20,"quotedTotal":2000000,"cancelled":1,"noShows":0,"recentPickup":2,"unknownCreation":0}]},"context":{}}"##.to_owned()
}

fn entries_body() -> String {
    r##"{"data":{"date":"2026-01-02","page":2,"rows":[{"id":"e1","data":{"guestAccountId":"ga1","date":"2026-01-02","description":"Room charge","kind":"charge","reference":"R-1","net":100000,"service":10000,"tax":7700,"total":117700}}],"hasNext":true},"context":{}}"##.to_owned()
}

fn document_body() -> String {
    r##"{"document":{"id":"doc1","property_id":"prop1","guest_account_id":"ga1","kind":"receipt","finance_id":"finance-1","snapshot_json":"{\"total\":1500}","created_at":1767225600000}}"##.to_owned()
}

#[test]
fn http_report_range_parses_report() {
    let rec = Rec::new(200, &range_body());
    let port = http(rec.clone());
    let filter = ReportFilter::new(
        " prop1 ".to_owned(),
        "2026-01-01".to_owned(),
        "2026-01-02".to_owned(),
    )
    .expect("filter");
    let report = run(port.report_range_in(&filter)).expect("range report");
    assert_eq!(report.property_id, "prop1");
    assert_eq!(report.property_name, "Hotel One");
    assert_eq!(report.business_date, "2026-01-02");
    assert_eq!(report.currency, "THB");
    assert_eq!(report.days.len(), 2);
    assert_eq!(report.days[1].sold, 8);
    assert_eq!(report.totals.capacity, 20);
    assert_eq!(report.totals.sold, 13);
    assert_eq!(report.totals.room_revenue, 1_300_000);
    assert!((report.totals.occupancy - 0.65).abs() < f64::EPSILON);
    assert_eq!(report.totals.adr, 100_000);
    assert_eq!(report.totals.revpar, 65_000);
    assert_eq!(report.flow.in_house, 7);
    assert_eq!(report.balances.due, 250_000);
    assert_eq!(report.balances.source, "pms_guest_accounts");
    assert_eq!(report.finance_balances.receivable, 250_000);
    assert_eq!(report.finance_balances.refund_payable, -12_000);
    assert!(report.night_audit.ready);
    assert_eq!(report.night_audit.night_state, None);
    assert_eq!(report.night_audit.job_state.as_deref(), Some("completed"));
    assert_eq!(report.pace.current.expect("pace").reservations, 12);
    assert_eq!(report.pace.net_pickup.expect("pickup").room_nights, 5);
    assert_eq!(report.channels[0].source, "direct");
    assert_eq!(report.channels[0].recent_pickup, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/reports/range?property=prop1&from=2026-01-01&to=2026-01-02"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_report_entries_parses_page() {
    let rec = Rec::new(200, &entries_body());
    let port = http(rec.clone());
    let filter =
        ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 2).expect("filter");
    let page = run(port.report_entries_in(&filter)).expect("entries");
    assert_eq!(page.date, "2026-01-02");
    assert_eq!(page.page, 2);
    assert!(page.has_next);
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].description, "Room charge");
    assert_eq!(page.rows[0].kind, "charge");
    assert_eq!(page.rows[0].total_minor, 117_700);
    assert_eq!(page.rows[0].account_id, "ga1");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/reports/entries?property=prop1&date=2026-01-02&page=2"
    );
}

#[test]
fn report_filter_validation_holds() {
    assert!(ReportFilter::new(
        "prop1".to_owned(),
        "2026-01-01".to_owned(),
        "2026-04-03".to_owned()
    )
    .is_ok());
    assert!(matches!(
        ReportFilter::new(
            "prop1".to_owned(),
            "2026-01-01".to_owned(),
            "2026-04-04".to_owned()
        ),
        Err(PmsError::Invalid(_))
    ));
    assert!(ReportFilter::new(
        "prop1".to_owned(),
        "2026-01-02".to_owned(),
        "2026-01-01".to_owned()
    )
    .is_err());
    assert!(ReportFilter::new(
        "prop1".to_owned(),
        "2026-02-30".to_owned(),
        "2026-03-01".to_owned()
    )
    .is_err());
    assert!(ReportFilter::new(
        "  ".to_owned(),
        "2026-01-01".to_owned(),
        "2026-01-02".to_owned()
    )
    .is_err());
    assert!(ReportFilter::new(
        "x".repeat(201),
        "2026-01-01".to_owned(),
        "2026-01-02".to_owned()
    )
    .is_err());
    assert!(ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 1).is_ok());
    assert!(ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 10_000).is_ok());
    assert!(ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 0).is_err());
    assert!(ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 10_001).is_err());
    assert!(ReportEntriesFilter::new("prop1".to_owned(), "01/02/2026".to_owned(), 1).is_err());
    let rec = Rec::new(200, &document_body());
    let port = http(rec.clone());
    assert!(matches!(
        run(port.get_document("bad id!")),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        run(port.get_document("")),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        run(port.list_document_postings("prop1", "bad id!")),
        Err(PmsError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_report_forbidden_and_not_found_map() {
    let filter = ReportFilter::new(
        "prop1".to_owned(),
        "2026-01-01".to_owned(),
        "2026-01-02".to_owned(),
    )
    .expect("filter");
    let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#;
    let port = http(Rec::new(403, denied));
    assert_eq!(run(port.report_range_in(&filter)), Err(PmsError::Forbidden));
    let missing = r#"{"error":{"code":"PMS_NOT_FOUND","message":"Hotel not found in this workspace."}}"#;
    let port = http(Rec::new(404, missing));
    assert_eq!(run(port.report_range_in(&filter)), Err(PmsError::NotFound));
    let entries = ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 1)
        .expect("filter");
    let port = http(Rec::new(401, denied));
    assert_eq!(
        run(port.report_entries_in(&entries)),
        Err(PmsError::Unauthorized)
    );
    let port = http(Rec::new(403, denied));
    assert_eq!(run(port.get_document("doc1")), Err(PmsError::Forbidden));
    let port = http(Rec::down("socket closed"));
    assert!(matches!(
        unavailable(run(port.report_range_in(&filter))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_report_malformed_fails_closed() {
    let filter = ReportFilter::new(
        "prop1".to_owned(),
        "2026-01-01".to_owned(),
        "2026-01-02".to_owned(),
    )
    .expect("filter");
    let no_adr = range_body().replace(r#""adr":100000,"#, "");
    let port = http(Rec::new(200, &no_adr));
    assert!(matches!(
        unavailable(run(port.report_range_in(&filter))),
        PmsError::Unavailable(_)
    ));
    let short = ReportFilter::new(
        "prop1".to_owned(),
        "2026-01-01".to_owned(),
        "2026-01-03".to_owned(),
    )
    .expect("filter");
    let port = http(Rec::new(200, &range_body()));
    assert!(matches!(
        unavailable(run(port.report_range_in(&short))),
        PmsError::Unavailable(_)
    ));
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        unavailable(run(port.report_range_in(&filter))),
        PmsError::Unavailable(_)
    ));
    let entries = ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 2)
        .expect("filter");
    let bad_total = entries_body().replace(r#""total":117700"#, r#""total":1"#);
    let port = http(Rec::new(200, &bad_total));
    assert!(matches!(
        unavailable(run(port.report_entries_in(&entries))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_get_document_and_postings_parse() {
    let rec = Rec::new(200, &document_body());
    let port = http(rec.clone());
    let document = run(port.get_document("doc1")).expect("document").expect("some");
    assert_eq!(document.kind, "receipt");
    assert_eq!(document.property_id, "prop1");
    assert_eq!(document.guest_account_id, "ga1");
    assert_eq!(document.finance_id.as_deref(), Some("finance-1"));
    assert_eq!(document.created_at, 1_767_225_600_000);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/native-documents/document?id=doc1"
    );
    let port = http(Rec::new(200, r#"{"document":null}"#));
    assert_eq!(run(port.get_document("gone")).expect("absent"), None);
    let port = http(Rec::new(200, "{}"));
    assert!(matches!(
        unavailable(run(port.get_document("doc1"))),
        PmsError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"postings":[{"journal_id":"journal-1"},{"journal_id":"journal-2"}]}"#,
    ));
    assert_eq!(
        run(port.list_document_postings("prop1", "doc1")).expect("postings"),
        Some(vec!["journal-1".to_owned(), "journal-2".to_owned()])
    );
    let rec = Rec::new(200, r#"{"postings":null}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_document_postings("prop1", "doc1")).expect("scoped"),
        None
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/native-documents/postings?property=prop1&id=doc1"
    );
}

#[test]
fn http_get_document_foreign_reply_denied() {
    let foreign = document_body().replace(r#""id":"doc1""#, r#""id":"doc-other""#);
    let rec = Rec::new(200, &foreign);
    let port = http(rec.clone());
    assert_eq!(
        unavailable(run(port.get_document("doc1"))),
        PmsError::Unavailable("mismatched document id in PMS response".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/native-documents/document?id=doc1"
    );
}

struct Bare;

impl PmsPort for Bare {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move { Ok(RoomPage { items: Vec::new(), next_cursor: None }) })
    }
    fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Room>> {
        Box::pin(async move { Ok(None) })
    }
    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move { Ok(StayPage { items: Vec::new(), next_cursor: None }) })
    }
    fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Stay>> {
        Box::pin(async move { Ok(None) })
    }
}

#[test]
fn default_port_report_and_document_reads_fail_closed() {
    let bare = Bare;
    let filter = ReportFilter::new(
        "prop1".to_owned(),
        "2026-01-01".to_owned(),
        "2026-01-02".to_owned(),
    )
    .expect("filter");
    assert_eq!(
        run(bare.report_range_in(&filter)),
        Err(PmsError::Invalid(
            "reports are not supported by this port".to_owned()
        ))
    );
    let entries =
        ReportEntriesFilter::new("prop1".to_owned(), "2026-01-02".to_owned(), 1).expect("filter");
    assert_eq!(
        run(bare.report_entries_in(&entries)),
        Err(PmsError::Invalid(
            "reports are not supported by this port".to_owned()
        ))
    );
    assert_eq!(
        run(bare.get_document("doc1")),
        Err(PmsError::Invalid(
            "documents are not supported by this port".to_owned()
        ))
    );
    assert_eq!(
        run(bare.list_document_postings("prop1", "doc1")),
        Err(PmsError::Invalid(
            "documents are not supported by this port".to_owned()
        ))
    );
}

#[test]
fn report_gates_and_helpers_match_server() {
    let both = vec!["pms.read".to_owned(), "pms.reports".to_owned()];
    assert!(can_reports(&both));
    assert!(!can_reports(&["pms.reports".to_owned()]));
    assert!(!can_reports(&["pms.read".to_owned()]));
    assert!(!can_reports(&[]));
    assert!(can_document_view(&["pms.cashier".to_owned()]));
    assert!(can_document_view(&["pms.reports".to_owned()]));
    assert!(!can_document_view(&["pms.audit".to_owned()]));
    assert!(!can_document_view(&[]));
    assert_eq!(occupancy_line(0.375), "37.5%");
    assert_eq!(occupancy_line(0.0), "0.0%");
    let day = ReportDay {
        date: "2026-01-01".to_owned(),
        capacity: 10,
        sold: 5,
        room_revenue: 500_000,
        net_revenue: 540_000,
        tax: 37_800,
        refunds: 0,
        cancellations: 1,
        no_shows: 0,
    };
    let row = report_day_row(&day, "THB");
    assert_eq!(row.title, "2026-01-01");
    assert_eq!(row.sub, "Sold 5 of 10");
    assert_eq!(row.amount, "5,000.00 THB");
    let channel = ChannelReport {
        source: "direct".to_owned(),
        reservations: 8,
        room_nights: 20,
        quoted_total: 2_000_000,
        cancelled: 1,
        no_shows: 0,
        recent_pickup: 2,
        unknown_creation: 0,
    };
    let row = channel_row(&channel, "THB");
    assert_eq!(row.title, "direct");
    assert_eq!(row.sub, "8 reservations · 20 nights");
    let entry = ReportEntry {
        id: "e1".to_owned(),
        account_id: "ga1".to_owned(),
        date: "2026-01-02".to_owned(),
        description: String::new(),
        kind: "charge".to_owned(),
        reference: "R-1".to_owned(),
        total_minor: 117_700,
    };
    let row = report_entry_row(&entry);
    assert_eq!(row.title, "charge");
    assert_eq!(row.sub, "2026-01-02 · charge · R-1");
    assert_eq!(row.amount, "1,177.00");
    let point = PacePoint {
        as_of: "2026-01-03T00:00:00Z".to_owned(),
        coverage_since: None,
        covered: true,
        reservations: 12,
        room_nights: 30,
        quoted_total: 3_000_000,
    };
    assert_eq!(pace_line(&point), "12 reservations · 30 nights · 30,000.00");
}

#[test]
fn rendered_reports_form() {
    let text = screen_text(Reports, Mock::sample());
    assert!(text.contains("Hotel report"), "form missing:\n{text}");
    assert!(text.contains("Load report"), "submit missing:\n{text}");
    assert!(text.contains("Reports"), "title missing:\n{text}");
}

#[test]
fn rendered_document_record_detail() {
    let text = record_text(DocumentRecord, Mock::sample(), "doc1");
    assert!(text.contains("receipt"), "kind missing:\n{text}");
    assert!(text.contains("finance-1"), "finance link missing:\n{text}");
    assert!(text.contains("journal-1"), "posting missing:\n{text}");
    assert!(text.contains("Related postings"), "postings missing:\n{text}");
}

#[test]
fn rendered_document_record_bill_foreign_and_empty_navigation() {
    let snapshot = r##"{"property":{"name":"Harbor Suites","currency":"THB"},"guest":{"name":"Ben","email":"ben@example.test"},"guestAccount":{"name":"Ben — room 202","due":1800},"amount":5900,"businessDate":"2026-01-02","entries":[{"id":"e-room","data":{"date":"2026-01-02","description":"Room night","kind":"charge","guestAccountId":"ga1","net":4600,"service":500,"tax":800,"total":5900}},{"id":"e-card","data":{"date":"2026-01-02","description":"Card payment","kind":"payment","guestAccountId":"ga1","net":5900,"service":0,"tax":0,"total":5900}}]}"##;
    let mut mock = Mock::sample();
    mock.document = Some(Document {
        id: "doc1".to_owned(),
        property_id: "prop1".to_owned(),
        guest_account_id: "ga1".to_owned(),
        kind: "invoice".to_owned(),
        finance_id: Some("finance-1".to_owned()),
        snapshot_json: snapshot.to_owned(),
        created_at: 1_767_225_600_000,
    });
    let text = record_text(DocumentRecord, mock, "doc1");
    assert!(text.contains("Invoice / expense summary"), "title missing:\n{text}");
    assert!(text.contains("Harbor Suites"), "property missing:\n{text}");
    assert!(text.contains("Ben"), "guest missing:\n{text}");
    assert!(text.contains("ben@example.test"), "contact missing:\n{text}");
    assert!(text.contains("Ben — room 202"), "account missing:\n{text}");
    assert!(text.contains("59.00 THB"), "total missing:\n{text}");
    assert!(text.contains("18.00 THB"), "due missing:\n{text}");
    assert!(text.contains("Room night"), "charge entry missing:\n{text}");
    assert!(text.contains("Net 46.00 THB"), "net missing:\n{text}");
    assert!(text.contains("Service 5.00 THB"), "service missing:\n{text}");
    assert!(text.contains("Tax 8.00 THB"), "tax missing:\n{text}");
    assert!(!text.contains("Card payment"), "payment leaked into invoice:\n{text}");
    let foreign = record_text(DocumentRecord, Mock::sample(), "doc-other");
    assert!(foreign.contains("Document not found"), "foreign not denied:\n{foreign}");
    assert!(
        foreign.contains("another workspace"),
        "foreign reason missing:\n{foreign}"
    );
    assert!(!foreign.contains("finance-1"), "foreign leak:\n{foreign}");
    assert!(!foreign.contains("journal-1"), "foreign posting leak:\n{foreign}");
    let mut denied = Mock::sample();
    denied.fail = Some(PmsError::Forbidden);
    let empty = record_text(DocumentRecord, denied, "");
    assert!(empty.contains("Document not found"), "empty id not cleared:\n{empty}");
    assert!(!empty.contains("Access denied"), "empty id fetched:\n{empty}");
}

#[derive(Clone)]
struct HotelRecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
}

fn hotel_record_root(props: HotelRecordProps) -> Element {
    HotelSetupRecordSection(props.port, props.slug, props.id, props.section)
}

fn hotel_record_text(mock: Mock, id: &str, section: &str) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(mock);
    render_text(VirtualDom::new_with_props(
        hotel_record_root,
        HotelRecordProps {
            port,
            slug: "acme".to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    ))
}

#[test]
fn rendered_hotel_record_allowed_wrong_tenant_wrong_id_and_section() {
    let allowed = hotel_record_text(Mock::sample(), "prop1", "overview");
    assert!(allowed.contains("Hotel setup"), "title missing:\n{allowed}");
    assert!(allowed.contains("Seaside Hotel"), "hotel missing:\n{allowed}");
    assert!(allowed.contains("Asia/Bangkok"), "timezone missing:\n{allowed}");
    assert!(
        !allowed.contains("Hotel not found"),
        "allowed denied:\n{allowed}"
    );
    let wrong_id = hotel_record_text(Mock::sample(), "prop9", "overview");
    assert!(
        wrong_id.contains("Hotel not found"),
        "wrong id not denied:\n{wrong_id}"
    );
    assert!(
        !wrong_id.contains("Seaside Hotel"),
        "wrong id leaked:\n{wrong_id}"
    );
    let mut other_tenant = Mock::sample();
    other_tenant.settings.properties[0].id = "prop2".to_owned();
    other_tenant.settings.properties[0].name = "Other Hotel".to_owned();
    let tenant = hotel_record_text(other_tenant, "prop1", "overview");
    assert!(
        tenant.contains("Hotel not found"),
        "wrong tenant not denied:\n{tenant}"
    );
    assert!(
        !tenant.contains("Seaside Hotel"),
        "wrong tenant leaked:\n{tenant}"
    );
    let mut foreign = Mock::sample();
    let mut summary = foreign.settings.properties[0].clone();
    summary.id = "prop2".to_owned();
    summary.name = "Other Hotel".to_owned();
    foreign.settings.properties.push(summary);
    let property = foreign.settings.property.as_mut().expect("property");
    property.id = "prop2".to_owned();
    property.name = "Foreign Hotel".to_owned();
    let mismatch = hotel_record_text(foreign, "prop1", "overview");
    assert!(
        mismatch.contains("mismatched hotel id in PMS response"),
        "foreign detail not denied:\n{mismatch}"
    );
    assert!(
        !mismatch.contains("Foreign Hotel"),
        "foreign detail leaked:\n{mismatch}"
    );
    assert!(
        !mismatch.contains("Seaside Hotel"),
        "foreign detail leaked:\n{mismatch}"
    );
    let section = hotel_record_text(Mock::sample(), "prop1", "history");
    assert!(
        section.contains("Hotel not found"),
        "bad section not denied:\n{section}"
    );
    assert!(
        !section.contains("Seaside Hotel"),
        "bad section leaked:\n{section}"
    );
    let empty = hotel_record_text(Mock::sample(), "", "overview");
    assert!(
        empty.contains("Hotel not found"),
        "empty id not cleared:\n{empty}"
    );
    assert!(!empty.contains("Seaside Hotel"), "empty id leaked:\n{empty}");
}

#[derive(Clone)]
struct EntryRecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
}

fn entry_record_root(props: EntryRecordProps) -> Element {
    RoomsRecordSection(
        props.port,
        props.slug,
        props.id,
        "pms_entry".to_owned(),
        props.section,
    )
}

fn entry_record_text(port: Arc<dyn PmsPort>, slug: &str, id: &str, section: &str) -> String {
    render_text(VirtualDom::new_with_props(
        entry_record_root,
        EntryRecordProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    ))
}

fn entry_detail_body() -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"e1","kind":"entry","version":1,"data":{"guestAccountId":"ga1","date":"2026-01-01","description":"Minibar","kind":"charge","reference":"r1","net":900,"service":100,"tax":53,"total":1053,"method":"cash","originalId":""}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier"],"userId":"u1"},"context":{}}"#
        .to_owned()
}

#[test]
fn rendered_reports_entry_record_allowed_wrong_tenant_wrong_id_and_section() {
    let rec = Rec::new(200, &entry_detail_body());
    let allowed = entry_record_text(Arc::new(http(rec.clone())), "acme", "e1", "overview");
    assert!(
        allowed.contains("Guest account entry"),
        "title missing:\n{allowed}"
    );
    assert!(allowed.contains("Minibar"), "description missing:\n{allowed}");
    assert!(allowed.contains("2026-01-01"), "date missing:\n{allowed}");
    assert!(allowed.contains("10.53 THB"), "total missing:\n{allowed}");
    assert!(
        !allowed.contains("Entry not found"),
        "allowed denied:\n{allowed}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=e1"
    );
    let rec = Rec::new(200, &entry_detail_body());
    let wrong_id = entry_record_text(Arc::new(http(rec.clone())), "acme", "e9", "overview");
    assert!(
        wrong_id.contains("selected entry missing from PMS response"),
        "wrong id not denied:\n{wrong_id}"
    );
    assert!(!wrong_id.contains("Minibar"), "wrong id leaked:\n{wrong_id}");
    assert_eq!(rec.calls().len(), 1);
    assert!(
        rec.calls()[0].1.contains("view=detail&id=e9"),
        "{}",
        rec.calls()[0].1
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant = entry_record_text(Arc::new(northstar), "northstar", "e1", "overview");
    assert!(
        tenant.contains("Entry not found"),
        "wrong tenant not denied:\n{tenant}"
    );
    assert!(!tenant.contains("Minibar"), "wrong tenant leaked:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=detail&id=e1"
    );
    let rec = Rec::new(200, &entry_detail_body());
    let section = entry_record_text(Arc::new(http(rec.clone())), "acme", "e1", "history");
    assert!(
        section.contains("Entry not found"),
        "bad section not denied:\n{section}"
    );
    assert!(!section.contains("Minibar"), "bad section leaked:\n{section}");
    assert!(rec.calls().is_empty(), "bad section fetched:\n{section}");
}

#[derive(Clone)]
struct SettingsHotelRecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
}

fn settings_hotel_record_root(props: SettingsHotelRecordProps) -> Element {
    RoomsRecordSection(
        props.port,
        props.slug,
        props.id,
        "pms_hotel_record".to_owned(),
        props.section,
    )
}

fn settings_hotel_record_text(port: Arc<dyn PmsPort>, slug: &str, id: &str, section: &str) -> String {
    render_text(VirtualDom::new_with_props(
        settings_hotel_record_root,
        SettingsHotelRecordProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    ))
}

#[test]
fn rendered_settings_hotel_record_http_allowed_wrong_tenant_wrong_id_and_section() {
    let rec = Rec::new(200, &setup_body());
    let allowed = settings_hotel_record_text(Arc::new(http(rec.clone())), "acme", "prop1", "overview");
    assert!(
        allowed.contains("Hotel setup"),
        "title missing:\n{allowed}"
    );
    assert!(allowed.contains("Seaside Hotel"), "hotel missing:\n{allowed}");
    assert!(allowed.contains("Asia/Bangkok"), "timezone missing:\n{allowed}");
    assert!(
        !allowed.contains("Hotel not found"),
        "allowed denied:\n{allowed}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=setup&property=prop1"
    );
    let rec = Rec::new(200, &setup_body());
    let wrong_id = settings_hotel_record_text(Arc::new(http(rec.clone())), "acme", "prop9", "overview");
    assert!(
        wrong_id.contains("mismatched hotel id in PMS response"),
        "wrong id not denied:\n{wrong_id}"
    );
    assert!(!wrong_id.contains("Seaside Hotel"), "wrong id leaked:\n{wrong_id}");
    assert_eq!(rec.calls().len(), 1);
    assert!(
        rec.calls()[0].1.contains("view=setup&property=prop9"),
        "{}",
        rec.calls()[0].1
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant = settings_hotel_record_text(Arc::new(northstar), "northstar", "prop1", "overview");
    assert!(
        tenant.contains("That record was not found."),
        "wrong tenant not denied:\n{tenant}"
    );
    assert!(!tenant.contains("Seaside Hotel"), "wrong tenant leaked:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=setup&property=prop1"
    );
    let rec = Rec::new(200, &setup_body());
    let section = settings_hotel_record_text(Arc::new(http(rec.clone())), "acme", "prop1", "history");
    assert!(
        section.contains("Hotel not found"),
        "bad section not denied:\n{section}"
    );
    assert!(!section.contains("Seaside Hotel"), "bad section leaked:\n{section}");
    assert!(rec.calls().is_empty(), "bad section fetched:\n{section}");
}

#[derive(Clone)]
struct CashierHotelRecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
}

fn cashier_hotel_record_root(props: CashierHotelRecordProps) -> Element {
    HotelSetupRecordSection(props.port, props.slug, props.id, props.section)
}

fn cashier_hotel_record_text(port: Arc<dyn PmsPort>, slug: &str, id: &str, section: &str) -> String {
    render_text(VirtualDom::new_with_props(
        cashier_hotel_record_root,
        CashierHotelRecordProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    ))
}

#[test]
fn rendered_cashier_hotel_record_http_allowed_wrong_tenant_wrong_id_and_section() {
    let rec = Rec::new(200, &setup_body());
    let allowed =
        cashier_hotel_record_text(Arc::new(http(rec.clone())), "acme", "prop1", "overview");
    assert!(allowed.contains("Hotel setup"), "title missing:\n{allowed}");
    assert!(allowed.contains("Seaside Hotel"), "hotel missing:\n{allowed}");
    assert!(allowed.contains("Asia/Bangkok"), "timezone missing:\n{allowed}");
    assert!(
        !allowed.contains("Hotel not found"),
        "allowed denied:\n{allowed}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=setup&property=prop1"
    );
    let rec = Rec::new(200, &setup_body());
    let wrong_id =
        cashier_hotel_record_text(Arc::new(http(rec.clone())), "acme", "prop9", "overview");
    assert!(
        wrong_id.contains("mismatched hotel id in PMS response"),
        "wrong id not denied:\n{wrong_id}"
    );
    assert!(!wrong_id.contains("Seaside Hotel"), "wrong id leaked:\n{wrong_id}");
    assert_eq!(rec.calls().len(), 1);
    assert!(
        rec.calls()[0].1.contains("view=setup&property=prop9"),
        "{}",
        rec.calls()[0].1
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant =
        cashier_hotel_record_text(Arc::new(northstar), "northstar", "prop1", "overview");
    assert!(
        tenant.contains("That record was not found."),
        "wrong tenant not denied:\n{tenant}"
    );
    assert!(!tenant.contains("Seaside Hotel"), "wrong tenant leaked:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=setup&property=prop1"
    );
    let rec = Rec::new(200, &setup_body());
    let section =
        cashier_hotel_record_text(Arc::new(http(rec.clone())), "acme", "prop1", "history");
    assert!(
        section.contains("Hotel not found"),
        "bad section not denied:\n{section}"
    );
    assert!(!section.contains("Seaside Hotel"), "bad section leaked:\n{section}");
    assert!(rec.calls().is_empty(), "bad section fetched:\n{section}");
}

#[derive(Clone)]
struct GuestAccountRecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
}

fn guest_account_record_root(props: GuestAccountRecordProps) -> Element {
    GuestAccountRecordSection(props.port, props.slug, props.id, props.section)
}

fn guest_account_record_text(port: Arc<dyn PmsPort>, slug: &str, id: &str, section: &str) -> String {
    render_text(VirtualDom::new_with_props(
        guest_account_record_root,
        GuestAccountRecordProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    ))
}

fn guest_account_detail_body() -> String {
    let records = format!(
        "[{},{}]",
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}"#
        ),
        entry_json("e1")
    );
    detail_body(&records, r#"["pms.cashier"]"#)
}

#[test]
fn rendered_guest_accounts_record_http_allowed_wrong_tenant_wrong_id_and_section() {
    let rec = Rec::new(200, &guest_account_detail_body());
    let allowed =
        guest_account_record_text(Arc::new(http(rec.clone())), "acme", "ga1", "overview");
    assert!(allowed.contains("Guest account"), "title missing:\n{allowed}");
    assert!(allowed.contains("Ada bill"), "bill name missing:\n{allowed}");
    assert!(allowed.contains("Open"), "state missing:\n{allowed}");
    assert!(
        allowed.contains("Balance due 15.00 THB"),
        "balance missing:\n{allowed}"
    );
    assert!(allowed.contains("Minibar"), "entry missing:\n{allowed}");
    assert!(
        allowed.contains("10.53 THB"),
        "entry total missing:\n{allowed}"
    );
    assert!(
        !allowed.contains("Guest account not found"),
        "allowed denied:\n{allowed}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=ga1"
    );
    let rec = Rec::new(200, &guest_account_detail_body());
    let wrong_id =
        guest_account_record_text(Arc::new(http(rec.clone())), "acme", "ga9", "overview");
    assert!(
        wrong_id.contains("selected guest account missing from PMS response"),
        "wrong id not denied:\n{wrong_id}"
    );
    assert!(!wrong_id.contains("Ada bill"), "wrong id leaked:\n{wrong_id}");
    assert!(!wrong_id.contains("Minibar"), "wrong id leaked:\n{wrong_id}");
    assert_eq!(rec.calls().len(), 1);
    assert!(
        rec.calls()[0].1.contains("view=detail&id=ga9"),
        "{}",
        rec.calls()[0].1
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant =
        guest_account_record_text(Arc::new(northstar), "northstar", "ga1", "overview");
    assert!(
        tenant.contains("Guest account not found"),
        "wrong tenant not denied:\n{tenant}"
    );
    assert!(!tenant.contains("Ada bill"), "wrong tenant leaked:\n{tenant}");
    assert!(!tenant.contains("Minibar"), "wrong tenant leaked:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=detail&id=ga1"
    );
    let rec = Rec::new(200, &guest_account_detail_body());
    let section =
        guest_account_record_text(Arc::new(http(rec.clone())), "acme", "ga1", "history");
    assert!(
        section.contains("Guest account not found"),
        "bad section not denied:\n{section}"
    );
    assert!(!section.contains("Ada bill"), "bad section leaked:\n{section}");
    assert!(!section.contains("Minibar"), "bad section leaked:\n{section}");
    assert!(rec.calls().is_empty(), "bad section fetched:\n{section}");
}

#[derive(Clone)]
struct RoomsRoomRecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
}

fn rooms_room_record_root(props: RoomsRoomRecordProps) -> Element {
    RoomsRecordSection(
        props.port,
        props.slug,
        props.id,
        "pms_record".to_owned(),
        props.section,
    )
}

fn rooms_room_record_text(port: Arc<dyn PmsPort>, slug: &str, id: &str, section: &str) -> String {
    render_text(VirtualDom::new_with_props(
        rooms_room_record_root,
        RoomsRoomRecordProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    ))
}

#[test]
fn rendered_rooms_room_record_http_allowed_wrong_tenant_wrong_id_and_section() {
    let rec = Rec::new(200, &room_detail_body());
    let allowed = rooms_room_record_text(Arc::new(http(rec.clone())), "acme", "r1", "overview");
    assert!(allowed.contains("Room"), "title missing:\n{allowed}");
    assert!(allowed.contains("101"), "room number missing:\n{allowed}");
    assert!(allowed.contains("deluxe"), "room type missing:\n{allowed}");
    assert!(allowed.contains("Cleanliness"), "cleanliness missing:\n{allowed}");
    assert!(allowed.contains("Active"), "room status missing:\n{allowed}");
    assert!(
        !allowed.contains("Room not found"),
        "allowed denied:\n{allowed}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r1"
    );
    let rec = Rec::new(200, &room_detail_body());
    let wrong_id = rooms_room_record_text(Arc::new(http(rec.clone())), "acme", "r9", "overview");
    assert!(
        wrong_id.contains("selected room missing from PMS response"),
        "wrong id not denied:\n{wrong_id}"
    );
    assert!(!wrong_id.contains("101"), "wrong id leaked:\n{wrong_id}");
    assert_eq!(rec.calls().len(), 1);
    assert!(
        rec.calls()[0].1.contains("view=detail&id=r9"),
        "{}",
        rec.calls()[0].1
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant = rooms_room_record_text(Arc::new(northstar), "northstar", "r1", "overview");
    assert!(
        tenant.contains("Room not found"),
        "wrong tenant not denied:\n{tenant}"
    );
    assert!(!tenant.contains("101"), "wrong tenant leaked:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=detail&id=r1"
    );
    let rec = Rec::new(200, &room_detail_body());
    let section = rooms_room_record_text(Arc::new(http(rec.clone())), "acme", "r1", "history");
    assert!(
        section.contains("Room not found"),
        "bad section not denied:\n{section}"
    );
    assert!(!section.contains("101"), "bad section leaked:\n{section}");
    assert!(rec.calls().is_empty(), "bad section fetched:\n{section}");
}

fn full_accounts() -> Vec<(String, String)> {
    ACCOUNT_KEYS
        .iter()
        .map(|key| (key.to_string(), format!("acct-{key}")))
        .collect()
}

fn setup_body() -> String {
    let mut accounts = serde_json::Map::new();
    for key in ACCOUNT_KEYS {
        accounts.insert(
            key.to_owned(),
            serde_json::Value::String(format!("acct-{key}")),
        );
    }
    serde_json::json!({
        "data": {
            "properties": [{
                "id": "prop1",
                "name": "Seaside Hotel",
                "branchId": "b1",
                "state": "setup",
                "businessDate": "2026-01-01"
            }],
            "snapshot": {
                "property": {
                    "id": "prop1",
                    "companyId": "co1",
                    "branchId": "b1",
                    "name": "Seaside Hotel",
                    "businessDate": "2026-01-01",
                    "state": "setup",
                    "version": 3,
                    "config": {
                        "country": "TH",
                        "currency": "THB",
                        "timezone": "Asia/Bangkok",
                        "checkIn": "14:00",
                        "checkOut": "12:00",
                        "cancellationPolicy": "Free cancellation",
                        "chartId": "chart1",
                        "accounts": accounts,
                        "taxBps": 700,
                        "serviceBps": 1000,
                        "taxInclusive": false,
                        "advanceTax": true,
                        "preparedBy": "preparer1",
                        "approvedBy": null,
                        "bookingFees": {"account": "fees1", "preparedBy": "preparer1", "approvedBy": null}
                    }
                },
                "records": [
                    {"id": "deluxe", "kind": "room_type", "version": 1, "updatedAt": 100, "data": {"name": "Deluxe", "capacity": 2}},
                    {"id": "r1", "kind": "room", "version": 1, "updatedAt": 100, "data": {"number": "101", "typeId": "deluxe", "building": "A", "floor": "1", "active": true, "cleanliness": "clean"}}
                ]
            },
            "defaultDate": "2026-01-01",
            "readiness": ["Add room types"],
            "bookingReadiness": {"email": false, "accounting": false, "onlineAccounting": false, "fees": false, "connect": false},
            "canManageSetup": true,
            "permissions": ["pms.read", "pms.configure", "pms.accounting.prepare", "pms.accounting.approve"],
            "userId": "approver1"
        },
        "context": {}
    })
    .to_string()
}

#[test]
fn settings_gates_match_server() {
    let configure = vec!["pms.configure".to_owned()];
    let prepare = vec!["pms.accounting.prepare".to_owned()];
    let approve = vec!["pms.accounting.approve".to_owned()];
    assert!(can_property_create(&configure));
    assert!(!can_property_create(&prepare));
    assert!(can_property_save(&configure, "setup"));
    assert!(can_property_save(&configure, "open"));
    assert!(!can_property_save(&configure, "closing"));
    assert!(can_property_enable(&configure, "setup"));
    assert!(!can_property_enable(&configure, "open"));
    assert!(can_accounting_prepare(&prepare, "setup"));
    assert!(!can_accounting_prepare(&prepare, "closing"));
    assert!(!can_accounting_prepare(&configure, "setup"));
    assert!(can_accounting_approve(&approve, "setup", "preparer1", "approver1"));
    assert!(!can_accounting_approve(&approve, "setup", "approver1", "approver1"));
    assert!(!can_accounting_approve(&approve, "setup", "", "approver1"));
    assert!(!can_accounting_approve(&prepare, "setup", "preparer1", "approver1"));
    assert!(can_booking_fees_prepare(&prepare, "open"));
    assert!(can_booking_fees_approve(&approve, "setup", true, "preparer1", "approver1"));
    assert!(!can_booking_fees_approve(&approve, "setup", false, "", "approver1"));
    assert!(!can_booking_fees_approve(&approve, "setup", true, "approver1", "approver1"));
    assert!(can_online_accounting_prepare(&prepare, "setup"));
    assert!(can_online_accounting_approve(&approve, "open", true, "", "approver1"));
    assert!(!can_online_accounting_approve(&approve, "closing", true, "", "approver1"));
    let mock = Mock::sample();
    let page = run(mock.get_settings(None)).expect("settings");
    assert_eq!(property_rows(&page).len(), 1);
    assert_eq!(property_rows(&page)[0].title, "Seaside Hotel");
    assert!(readiness_line(&page).contains("Add room types"));
    assert_eq!(setup_counts_line(&page), "1 room types · 0 rooms · 0 rates");
    let mut ready = sample_settings();
    ready.readiness.clear();
    assert!(readiness_line(&ready).contains("Ready to open"));
    ready.property.as_mut().expect("property").state = "open".to_owned();
    assert!(readiness_line(&ready).contains("open and ready"));
    let mut empty = sample_settings();
    empty.property = None;
    assert!(readiness_line(&empty).contains("No hotel yet"));
}

#[test]
fn build_settings_commands_envelope_and_validation_hold() {
    let create = build_section_command(
        "",
        0,
        None,
        &section_intent(
            "",
            SectionAction::PropertyCreate {
                name: " Seaside ".to_owned(),
                branch_id: "b1".to_owned(),
                business_date: "2026-01-01".to_owned(),
            },
        ),
    )
    .expect("property create");
    assert_eq!(create["operation"], "property.create");
    assert_eq!(create["propertyId"], "");
    assert_eq!(create["expectedVersion"], 0);
    assert_eq!(create["input"]["name"], "Seaside");
    assert_eq!(create["input"]["branchId"], "b1");
    let save = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::PropertySave {
                name: " Seaside Hotel ".to_owned(),
                country: "TH".to_owned(),
                timezone: " Asia/Bangkok ".to_owned(),
                check_in: "14:00".to_owned(),
                check_out: "12:00".to_owned(),
                cancellation_policy: " Free ".to_owned(),
            },
        ),
    )
    .expect("property save");
    assert_eq!(save["operation"], "property.save");
    assert_eq!(save["expectedVersion"], 3);
    assert_eq!(save["input"]["timezone"], "Asia/Bangkok");
    assert_eq!(save["input"]["cancellationPolicy"], "Free");
    let enable = build_section_command(
        "prop1",
        3,
        None,
        &section_intent("", SectionAction::PropertyEnable),
    )
    .expect("property enable");
    assert_eq!(enable["operation"], "property.enable");
    assert_eq!(enable["input"], serde_json::json!({}));
    let accounting = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::AccountingSave {
                chart_id: "chart1".to_owned(),
                accounts: full_accounts(),
                tax_bps: 700,
                service_bps: 1000,
                tax_inclusive: false,
                advance_tax: true,
            },
        ),
    )
    .expect("accounting save");
    assert_eq!(accounting["operation"], "accounting.save");
    assert_eq!(accounting["input"]["accounts"]["cash"], "acct-cash");
    assert_eq!(accounting["input"]["accounts"]["cashDifference"], "acct-cashDifference");
    assert_eq!(accounting["input"]["taxBps"], 700);
    let bootstrap = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::AccountingBootstrap {
                chart_id: "chart1".to_owned(),
                accounts: vec![("cash".to_owned(), "acct-cash".to_owned())],
                tax_bps: 0,
                service_bps: 0,
                tax_inclusive: false,
                advance_tax: true,
                finance_reviewed: true,
            },
        ),
    )
    .expect("accounting bootstrap");
    assert_eq!(bootstrap["operation"], "accounting.bootstrap");
    assert_eq!(bootstrap["input"]["financeReviewed"], true);
    let fees = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::BookingFeesPrepare {
                account: "fees1".to_owned(),
            },
        ),
    )
    .expect("fees prepare");
    assert_eq!(fees["operation"], "booking_fees.prepare");
    assert_eq!(fees["input"]["account"], "fees1");
    let online = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::OnlineAccountingPrepare {
                refund_payable: "refund1".to_owned(),
                unallocated: "unalloc1".to_owned(),
            },
        ),
    )
    .expect("online prepare");
    assert_eq!(online["operation"], "online_accounting.prepare");
    assert_eq!(online["input"]["unallocated"], "unalloc1");
    let approve = build_section_command(
        "prop1",
        3,
        None,
        &section_intent("", SectionAction::AccountingApprove),
    )
    .expect("accounting approve");
    assert_eq!(approve["operation"], "accounting.approve");
    assert_eq!(approve["input"], serde_json::json!({}));
}

#[test]
fn settings_command_rejects_bad_terms() {
    let mut short_accounts = full_accounts();
    short_accounts.pop();
    let mut blank_account = full_accounts();
    blank_account[0].1 = String::new();
    let mut unknown_account = full_accounts();
    unknown_account.push(("bogus".to_owned(), "acct-bogus".to_owned()));
    let bad: Vec<(&str, i64, SectionIntent)> = vec![
        ("", 0, section_intent("", SectionAction::PropertyCreate { name: String::new(), branch_id: "b1".to_owned(), business_date: "2026-01-01".to_owned() })),
        ("", 0, section_intent("", SectionAction::PropertyCreate { name: "x".repeat(201), branch_id: "b1".to_owned(), business_date: "2026-01-01".to_owned() })),
        ("", 0, section_intent("", SectionAction::PropertyCreate { name: "Hotel".to_owned(), branch_id: String::new(), business_date: "2026-01-01".to_owned() })),
        ("", 0, section_intent("", SectionAction::PropertyCreate { name: "Hotel".to_owned(), branch_id: "b1".to_owned(), business_date: "2026-02-30".to_owned() })),
        ("prop1", 3, section_intent("", SectionAction::PropertySave { name: "Hotel".to_owned(), country: "THA".to_owned(), timezone: "Asia/Bangkok".to_owned(), check_in: "14:00".to_owned(), check_out: "12:00".to_owned(), cancellation_policy: String::new() })),
        ("prop1", 3, section_intent("", SectionAction::PropertySave { name: "Hotel".to_owned(), country: "TH".to_owned(), timezone: String::new(), check_in: "14:00".to_owned(), check_out: "12:00".to_owned(), cancellation_policy: String::new() })),
        ("prop1", 3, section_intent("", SectionAction::PropertySave { name: "Hotel".to_owned(), country: "TH".to_owned(), timezone: "Asia/Bangkok".to_owned(), check_in: "2pm".to_owned(), check_out: "12:00".to_owned(), cancellation_policy: String::new() })),
        ("prop1", 3, section_intent("", SectionAction::PropertySave { name: "Hotel".to_owned(), country: "TH".to_owned(), timezone: "Asia/Bangkok".to_owned(), check_in: "14:00".to_owned(), check_out: "12:00".to_owned(), cancellation_policy: "x".repeat(2001) })),
        ("prop1", 3, section_intent("", SectionAction::AccountingSave { chart_id: String::new(), accounts: full_accounts(), tax_bps: 0, service_bps: 0, tax_inclusive: false, advance_tax: true })),
        ("prop1", 3, section_intent("", SectionAction::AccountingSave { chart_id: "chart1".to_owned(), accounts: short_accounts.clone(), tax_bps: 0, service_bps: 0, tax_inclusive: false, advance_tax: true })),
        ("prop1", 3, section_intent("", SectionAction::AccountingSave { chart_id: "chart1".to_owned(), accounts: blank_account.clone(), tax_bps: 0, service_bps: 0, tax_inclusive: false, advance_tax: true })),
        ("prop1", 3, section_intent("", SectionAction::AccountingSave { chart_id: "chart1".to_owned(), accounts: unknown_account.clone(), tax_bps: 0, service_bps: 0, tax_inclusive: false, advance_tax: true })),
        ("prop1", 3, section_intent("", SectionAction::AccountingSave { chart_id: "chart1".to_owned(), accounts: full_accounts(), tax_bps: 10_001, service_bps: 0, tax_inclusive: false, advance_tax: true })),
        ("prop1", 3, section_intent("", SectionAction::AccountingSave { chart_id: "chart1".to_owned(), accounts: full_accounts(), tax_bps: 0, service_bps: -1, tax_inclusive: false, advance_tax: true })),
        ("prop1", 3, section_intent("", SectionAction::AccountingBootstrap { chart_id: "chart1".to_owned(), accounts: vec![("bogus".to_owned(), "a1".to_owned())], tax_bps: 0, service_bps: 0, tax_inclusive: false, advance_tax: true, finance_reviewed: true })),
        ("prop1", 3, section_intent("", SectionAction::AccountingBootstrap { chart_id: "chart1".to_owned(), accounts: full_accounts(), tax_bps: 0, service_bps: 0, tax_inclusive: false, advance_tax: true, finance_reviewed: false })),
        ("prop1", 3, section_intent("", SectionAction::BookingFeesPrepare { account: String::new() })),
        ("prop1", 3, section_intent("", SectionAction::OnlineAccountingPrepare { refund_payable: "same1".to_owned(), unallocated: "same1".to_owned() })),
        ("prop1", 3, section_intent("", SectionAction::OnlineAccountingPrepare { refund_payable: String::new(), unallocated: "unalloc1".to_owned() })),
        ("prop1", 3, section_intent("prop1", SectionAction::PropertyEnable)),
    ];
    for (property_id, version, intent) in bad {
        assert!(
            matches!(
                build_section_command(property_id, version, None, &intent),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {intent:?}"
        );
    }
    assert!(build_section_command(
        "prop1",
        0,
        None,
        &section_intent("", SectionAction::PropertyEnable)
    )
    .is_err());
    assert!(build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::PropertyCreate {
                name: "Hotel".to_owned(),
                branch_id: "b1".to_owned(),
                business_date: "2026-01-01".to_owned(),
            }
        )
    )
    .is_err());
}

#[test]
fn http_get_settings_parses_setup_page() {
    let rec = Rec::new(200, &setup_body());
    let port = http(rec.clone());
    let page = run(port.get_settings(None)).expect("settings");
    assert_eq!(page.properties.len(), 1);
    assert_eq!(page.properties[0].name, "Seaside Hotel");
    let property = page.property.expect("property");
    assert_eq!(property.id, "prop1");
    assert_eq!(property.version, 3);
    assert_eq!(property.state, "setup");
    assert_eq!(property.country, "TH");
    assert_eq!(property.currency, "THB");
    assert_eq!(property.timezone, "Asia/Bangkok");
    assert_eq!(property.check_in, "14:00");
    assert_eq!(property.chart_id, "chart1");
    assert_eq!(property.accounts.len(), 14);
    assert_eq!(property.accounts[0], ("cash".to_owned(), "acct-cash".to_owned()));
    assert_eq!(property.tax_bps, 700);
    assert_eq!(property.service_bps, 1000);
    assert!(!property.tax_inclusive);
    assert!(property.advance_tax);
    assert_eq!(property.prepared_by, "preparer1");
    assert_eq!(property.approved_by, None);
    assert!(property.booking_fees_prepared);
    assert_eq!(property.booking_fees_prepared_by, "preparer1");
    assert!(!property.online_prepared);
    assert_eq!(page.room_types.len(), 1);
    assert_eq!(page.rooms.len(), 1);
    assert_eq!(page.rates.len(), 0);
    assert_eq!(page.readiness, vec!["Add room types".to_owned()]);
    assert!(page.can_manage_setup);
    assert_eq!(page.user_id, "approver1");
    assert_eq!(page.default_date, "2026-01-01");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=setup"
    );
    let rec = Rec::new(200, &setup_body());
    let port = http(rec.clone());
    let page = run(port.get_settings(Some("prop1"))).expect("settings by property");
    assert_eq!(page.property.expect("property").id, "prop1");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=setup&property=prop1"
    );
    let rec = Rec::new(200, &setup_body());
    let port = http(rec.clone());
    assert!(matches!(
        run(port.get_settings(Some(" prop1 "))),
        Err(PmsError::Unavailable(_))
    ));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=setup&property=%20prop1%20"
    );
    let rec = Rec::new(200, &setup_body());
    let port = http(rec.clone());
    assert!(matches!(
        run(port.get_settings(Some(&"x".repeat(201)))),
        Err(PmsError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_settings_forbidden_malformed_and_absent() {
    let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#;
    let port = http(Rec::new(403, denied));
    assert_eq!(run(port.get_settings(None)), Err(PmsError::Forbidden));
    let port = http(Rec::new(401, denied));
    assert_eq!(run(port.get_settings(None)), Err(PmsError::Unauthorized));
    let port = http(Rec::down("socket closed"));
    assert!(matches!(
        unavailable(run(port.get_settings(None))),
        PmsError::Unavailable(_)
    ));
    let bad_accounts = setup_body().replace(r#""taxBps":700"#, r#""taxBps":"700""#);
    let port = http(Rec::new(200, &bad_accounts));
    assert!(matches!(
        unavailable(run(port.get_settings(None))),
        PmsError::Unavailable(_)
    ));
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        unavailable(run(port.get_settings(None))),
        PmsError::Unavailable(_)
    ));
    let absent = r#"{"data":{"properties":[],"snapshot":null,"defaultDate":"2026-01-01","readiness":[],"canManageSetup":false,"permissions":[],"userId":"u1"},"context":{}}"#;
    let port = http(Rec::new(200, absent));
    let page = run(port.get_settings(None)).expect("absent settings");
    assert!(page.property.is_none());
    assert!(page.properties.is_empty());
    assert_eq!(page.default_date, "2026-01-01");
}

#[test]
fn http_section_action_property_ops_use_setup_facts() {
    let body = setup_body();
    let rec = RouteRec::new(
        vec![("view=setup".to_owned(), ok(200, &body))],
        ok(200, r#"{"data":{"id":"prop1","propertyId":"prop1","version":4},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "",
        SectionAction::PropertySave {
            name: "Seaside Hotel".to_owned(),
            country: "TH".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            check_in: "14:00".to_owned(),
            check_out: "12:00".to_owned(),
            cancellation_policy: "Free".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("property save");
    assert_eq!(data["version"], 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=setup"
    );
    assert!(calls[1].0.contains(r#""operation":"property.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":3"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(
        vec![("view=setup".to_owned(), ok(200, &body))],
        ok(200, r#"{"data":{"id":"prop1","propertyId":"prop1","version":4},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent("", SectionAction::AccountingApprove);
    let data = run(port.section_action(&want)).expect("accounting approve");
    assert_eq!(data["id"], "prop1");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"accounting.approve""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""input":{}"#), "{}", calls[1].0);
    let rec = RouteRec::new(
        Vec::new(),
        ok(200, r#"{"data":{"id":"prop-new","propertyId":"prop-new","version":1},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "",
        SectionAction::PropertyCreate {
            name: "New Hotel".to_owned(),
            branch_id: "b1".to_owned(),
            business_date: "2026-01-01".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("property create");
    assert_eq!(data["id"], "prop-new");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""operation":"property.create""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""propertyId":"""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedVersion":0"#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn settings_write_forbidden_replay_and_bad_receipt_hold() {
    let body = setup_body();
    let want = section_intent("", SectionAction::PropertyEnable);
    let rec = RouteRec::new(
        vec![("view=setup".to_owned(), ok(200, &body))],
        ok(403, r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#),
    );
    let port = route_http(rec.clone());
    assert_eq!(run(port.section_action(&want)), Err(PmsError::Forbidden));
    assert_eq!(rec.calls().len(), 2);
    let receipt = r#"{"data":{"id":"prop1","propertyId":"prop1","version":4},"context":{}}"#;
    let rec = RouteRec::new(
        vec![("view=setup".to_owned(), ok(200, &body))],
        ok(200, receipt),
    );
    let port = route_http(rec.clone());
    let first = run(port.section_action(&want)).expect("first enable");
    let second = run(port.section_action(&want)).expect("replay enable");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[1].0, calls[3].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(header(&calls[3].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(
        vec![("view=setup".to_owned(), ok(200, &body))],
        ok(200, r#"{"data":{"id":"prop1","propertyId":"prop1"},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    assert!(matches!(
        unavailable(run(port.section_action(&want))),
        PmsError::Conflict(_)
    ));
    let rec = RouteRec::new(
        vec![("view=setup".to_owned(), ok(200, &body))],
        ok(200, r#"{"data":{"id":"other1","propertyId":"other1","version":4},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    assert!(matches!(
        unavailable(run(port.section_action(&want))),
        PmsError::Conflict(_)
    ));
    let changed = SectionAction::PropertySave {
        name: "Other Hotel".to_owned(),
        country: "TH".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        check_in: "14:00".to_owned(),
        check_out: "12:00".to_owned(),
        cancellation_policy: String::new(),
    };
    let save_want = section_intent(
        "",
        SectionAction::PropertySave {
            name: "Seaside Hotel".to_owned(),
            country: "TH".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            check_in: "14:00".to_owned(),
            check_out: "12:00".to_owned(),
            cancellation_policy: String::new(),
        },
    );
    assert_eq!(
        next_section_intent(Some(save_want.clone()), "", changed.clone(), true),
        None
    );
    assert!(section_terms_changed(Some(&save_want), "", &changed, true));
    assert_eq!(
        next_section_intent(Some(save_want.clone()), "", save_want.action.clone(), true),
        Some(save_want)
    );
}

#[test]
fn default_port_settings_read_fails_closed() {
    let bare = Bare;
    assert_eq!(
        run(bare.get_settings(None)),
        Err(PmsError::Invalid(
            "settings are not supported by this port".to_owned()
        ))
    );
}

#[test]
fn rendered_settings_form() {
    let text = screen_text(Settings, Mock::sample());
    assert!(text.contains("Hotel settings and setup"), "title missing:\n{text}");
    assert!(text.contains("Seaside Hotel"), "hotel missing:\n{text}");
    assert!(text.contains("Add room types"), "readiness missing:\n{text}");
    assert!(text.contains("Save hotel"), "save missing:\n{text}");
    assert!(text.contains("Accounting setup"), "accounting missing:\n{text}");
    assert!(text.contains("Open hotel"), "enable missing:\n{text}");
}

fn blk_create() -> SectionAction {
    SectionAction::BlockCreate {
        name: "Tour group".to_owned(),
        type_id: "deluxe".to_owned(),
        from: "2026-02-01".to_owned(),
        to: "2026-02-05".to_owned(),
        release_date: "2026-01-20".to_owned(),
        quantity: 12,
    }
}

fn blk_release() -> SectionAction {
    SectionAction::BlockRelease {
        block_id: "blk1".to_owned(),
    }
}

fn blk_block(id: &str, kind: &str, state: &str) -> MaintenanceBlock {
    MaintenanceBlock {
        id: id.to_owned(),
        name: "Tour group".to_owned(),
        room_id: String::new(),
        type_id: "deluxe".to_owned(),
        from: "2026-02-01".to_owned(),
        to: "2026-02-05".to_owned(),
        release_date: "2026-01-20".to_owned(),
        quantity: 12,
        kind: kind.to_owned(),
        state: state.to_owned(),
    }
}

fn blk_json() -> String {
    r#"{"id":"blk1","kind":"block","version":1,"updatedAt":100,"data":{"name":"Tour group","typeId":"deluxe","from":"2026-02-01","to":"2026-02-05","releaseDate":"2026-01-20","quantity":12,"roomId":"","state":"active","kind":"group","pickedStayIds":[]}}"#.to_owned()
}

#[test]
fn block_gates_and_group_filter_hold() {
    let reservations = vec!["pms.reservations".to_owned()];
    assert!(can_block(&reservations, "open"));
    assert!(!can_block(&reservations, "setup"));
    assert!(!can_block(&reservations, "closing"));
    assert!(!can_block(&reservations, ""));
    assert!(!can_block(&["pms.frontdesk".to_owned()], "open"));
    assert!(!can_block(&["pms.cashier".to_owned()], "open"));
    assert!(!can_block(&[], "open"));
    let blocks = vec![
        blk_block("blk1", "group", "active"),
        blk_block("blk2", "group", "released"),
        blk_block("b1", "maintenance", "active"),
    ];
    let active = group_blocks(&blocks);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, "blk1");
    let row = block_row(&active[0]);
    assert_eq!(row.title, "Tour group");
    assert!(row.sub.contains("2026-02-01"), "{}", row.sub);
    assert!(row.sub.contains("2026-01-20"), "{}", row.sub);
    assert_eq!(row.amount, "12 rooms");
}

#[test]
fn build_block_commands_envelope_and_validation_hold() {
    let mut create_action = blk_create();
    if let SectionAction::BlockCreate { name, .. } = &mut create_action {
        *name = "  Tour group  ".to_owned();
    }
    let create = section_intent("", create_action);
    assert_eq!(create.action.operation(), "block.create");
    assert_eq!(create.action.target_id(), None);
    assert_eq!(create.action.target_kind(), None);
    let command = build_section_command("prop1", 3, None, &create).expect("block create");
    assert_eq!(command["operation"], "block.create");
    assert_eq!(command["propertyId"], "prop1");
    assert_eq!(command["expectedVersion"], 3);
    let input = &command["input"];
    assert_eq!(input.as_object().expect("input object").len(), 6);
    assert_eq!(input["name"], "Tour group");
    assert_eq!(input["typeId"], "deluxe");
    assert_eq!(input["from"], "2026-02-01");
    assert_eq!(input["to"], "2026-02-05");
    assert_eq!(input["releaseDate"], "2026-01-20");
    assert_eq!(input["quantity"], 12);
    let release = section_intent("blk1", blk_release());
    assert_eq!(release.action.operation(), "block.release");
    assert_eq!(release.action.target_id(), Some("blk1"));
    assert_eq!(release.action.target_kind(), Some("block"));
    let command = build_section_command("prop1", 3, Some(2), &release).expect("block release");
    assert_eq!(command["operation"], "block.release");
    assert_eq!(command["expectedVersion"], 3);
    assert_eq!(command["input"], serde_json::json!({"id": "blk1"}));
    let bad_create = |action: SectionAction| {
        let want = section_intent("", action);
        assert!(
            matches!(
                build_section_command("prop1", 3, None, &want),
                Err(PmsError::Invalid(_))
            ),
            "must reject locally"
        );
    };
    let mut blank = blk_create();
    if let SectionAction::BlockCreate { name, .. } = &mut blank {
        *name = "  ".to_owned();
    }
    bad_create(blank);
    let mut long = blk_create();
    if let SectionAction::BlockCreate { name, .. } = &mut long {
        *name = "x".repeat(2001);
    }
    bad_create(long);
    let mut no_type = blk_create();
    if let SectionAction::BlockCreate { type_id, .. } = &mut no_type {
        *type_id = String::new();
    }
    bad_create(no_type);
    let mut bad_date = blk_create();
    if let SectionAction::BlockCreate { from, .. } = &mut bad_date {
        *from = "2026-13-01".to_owned();
    }
    bad_create(bad_date);
    let mut same_day = blk_create();
    if let SectionAction::BlockCreate { to, .. } = &mut same_day {
        *to = "2026-02-01".to_owned();
    }
    bad_create(same_day);
    let mut backwards = blk_create();
    if let SectionAction::BlockCreate { to, .. } = &mut backwards {
        *to = "2026-01-31".to_owned();
    }
    bad_create(backwards);
    let mut late_release = blk_create();
    if let SectionAction::BlockCreate { release_date, .. } = &mut late_release {
        *release_date = "2026-02-02".to_owned();
    }
    bad_create(late_release);
    for quantity in [0, -1, 1_001] {
        let mut action = blk_create();
        if let SectionAction::BlockCreate { quantity: held, .. } = &mut action {
            *held = quantity;
        }
        bad_create(action);
    }
    let wrong_target = section_intent("other", blk_release());
    assert!(matches!(
        build_section_command("prop1", 3, Some(2), &wrong_target),
        Err(PmsError::Invalid(_))
    ));
    let blank_target = section_intent("", blk_release());
    assert!(matches!(
        build_section_command("prop1", 3, Some(2), &blank_target),
        Err(PmsError::Invalid(_))
    ));
    let mut bad_key = section_intent("", blk_create());
    bad_key.key = "short".to_owned();
    assert!(matches!(
        build_section_command("prop1", 3, None, &bad_key),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        build_section_command("", 3, None, &section_intent("", blk_create())),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn block_intent_reuse_rules_hold() {
    let prev = section_intent("", blk_create());
    assert_eq!(
        next_section_intent(Some(prev.clone()), "", prev.action.clone(), true),
        Some(prev.clone())
    );
    let mut changed = blk_create();
    if let SectionAction::BlockCreate { quantity, .. } = &mut changed {
        *quantity = 13;
    }
    assert_eq!(next_section_intent(Some(prev.clone()), "", changed.clone(), true), None);
    assert!(section_terms_changed(Some(&prev), "", &changed, true));
    assert!(!section_terms_changed(Some(&prev), "", &changed, false));
    let fresh = next_section_intent(Some(prev.clone()), "", changed, false).expect("certain change mints");
    assert_ne!(fresh.key, prev.key);
    let held_release = section_intent("blk1", blk_release());
    assert_eq!(
        next_section_intent(Some(held_release.clone()), "blk1", blk_release(), true),
        Some(held_release.clone())
    );
    assert!(section_terms_changed(Some(&held_release), "blk2", &blk_release(), true));
}

#[test]
fn http_list_reservations_parses_blocks_and_state() {
    let maintenance = r#"{"id":"b1","kind":"block","version":1,"updatedAt":100,"data":{"name":"Repair","roomId":"r2","from":"2026-01-01","to":"2026-01-02","kind":"maintenance","state":"active","quantity":1}}"#;
    let records = format!("[{},{},{}]", reservation_json("res1"), blk_json(), maintenance);
    let body = section_body(
        &records,
        &meta(r#"["res1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_reservations_in(&ReservationFilter::default(), None))
        .expect("reservations");
    assert_eq!(page.property_state, "open");
    assert_eq!(page.blocks.len(), 2);
    assert_eq!(page.blocks[0].id, "blk1");
    assert_eq!(page.blocks[0].type_id, "deluxe");
    assert_eq!(page.blocks[0].release_date, "2026-01-20");
    assert_eq!(page.blocks[0].quantity, 12);
    assert_eq!(page.blocks[0].kind, "group");
    assert_eq!(page.blocks[1].quantity, 1);
    assert_eq!(group_blocks(&page.blocks).len(), 1);
    assert!(rec.calls()[0].1.contains("section=reservations"), "{}", rec.calls()[0].1);
}

#[test]
fn http_section_action_block_create_uses_list_facts() {
    let list_body = section_body(
        &format!("[{}]", reservation_json("res1")),
        &meta(r#"["res1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=reservations".to_owned(), ok(200, &list_body))],
        ok(
            200,
            r#"{"data":{"id":"blk1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent("", blk_create());
    let data = run(port.section_action(&want)).expect("block create");
    assert_eq!(data["id"], "blk1");
    assert_eq!(data["propertyId"], "prop1");
    assert_eq!(data["version"], 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=reservations"), "{}", calls[0].1);
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms"
    );
    assert!(calls[1].0.contains(r#""operation":"block.create""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""name":"Tour group""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""typeId":"deluxe""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""releaseDate":"2026-01-20""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""quantity":12"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_block_release_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", blk_json()), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"blk1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent("blk1", blk_release());
    let data = run(port.section_action(&want)).expect("block release");
    assert_eq!(data["id"], "blk1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=blk1"
    );
    assert!(calls[1].0.contains(r#""operation":"block.release""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""input":{"id":"blk1"}"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn block_write_forbidden_replay_and_bad_receipt_hold() {
    let detail = detail_body(&format!("[{}]", blk_json()), "[]");
    let want = section_intent("blk1", blk_release());
    let mock = Mock::sample();
    assert_eq!(
        run(mock.section_action(&want)),
        Err(PmsError::Invalid(
            "section actions are not supported by this port".to_owned()
        ))
    );
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ),
    );
    let port = route_http(rec.clone());
    assert_eq!(run(port.section_action(&want)), Err(PmsError::Forbidden));
    assert_eq!(rec.calls().len(), 2);
    let receipt = r#"{"data":{"id":"blk1","propertyId":"prop1","version":2},"context":{}}"#;
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, receipt),
    );
    let port = route_http(rec.clone());
    let first = run(port.section_action(&want)).expect("first post");
    let second = run(port.section_action(&want)).expect("replay post");
    assert_eq!(first, second);
    assert_eq!(first["id"], "blk1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[1].0, calls[3].0);
    assert!(calls[1].0.contains(r#""operation":"block.release""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(header(&calls[3].2, "idempotency-key"), Some("key-12345678"));
    for body in [
        r#"{"data":{"ok":true},"context":{}}"#,
        r#"{"data":{"id":"blk1","propertyId":"other","version":2},"context":{}}"#,
        r#"{"data":{"id":"blk1","propertyId":"prop1","version":9},"context":{}}"#,
        r#"{"data":{"id":"other","propertyId":"prop1","version":2},"context":{}}"#,
    ] {
        let rec = RouteRec::new(
            vec![("view=detail".to_owned(), ok(200, &detail))],
            ok(200, body),
        );
        let port = route_http(rec);
        assert!(
            matches!(run(port.section_action(&want)), Err(PmsError::Conflict(_))),
            "acked bad receipt must conflict: {body}"
        );
    }
}

#[test]
fn rendered_reservations_group_block_form() {
    let mut mock = Mock::sample();
    mock.blocks.push(blk_block("blk1", "group", "active"));
    let text = screen_text(Reservations, mock);
    assert!(text.contains("Group blocks"), "block heading missing:\n{text}");
    assert!(text.contains("Tour group"), "group block row missing:\n{text}");
    assert!(text.contains("12 rooms"), "group block quantity missing:\n{text}");
    assert!(text.contains("Release block"), "release action missing:\n{text}");
    assert!(text.contains("Hold group block"), "create action missing:\n{text}");
}

fn change_command() -> erpx_pms_product_ui::booking::ChangeCommand {
    erpx_pms_product_ui::booking::ChangeCommand {
        property_id: "prop1".to_owned(),
        expected_version: 1,
        expected_reservation_version: Some(3),
        request: erpx_pms_product_ui::booking::ChangeRequest {
            reservation_id: "res1".to_owned(),
            reason: "Guest moved later".to_owned(),
            notes: Some("Quiet".to_owned()),
            group_name: None,
            campaign_code: None,
            rooms: vec![erpx_pms_product_ui::booking::ChangeLine {
                type_id: "deluxe".to_owned(),
                rate_id: "rate1".to_owned(),
                arrival: "2026-02-01".to_owned(),
                departure: "2026-02-03".to_owned(),
                adults: 2,
                child_ages: vec![5],
                quantity: 1,
            }],
        },
    }
}

#[test]
fn http_get_reservation_detail_carries_change_facts() {
    let records = format!(
        "[{},{},{},{},{}]",
        reservation_json("res1"),
        stay_row(
            "s1",
            r#"{"reservationId":"res1","guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"reserved","prices":[{"date":"2026-01-01","net":100,"service":10,"tax":7,"total":117}]}"#
        ),
        guest_row("g1", "Ada"),
        r#"{"id":"deluxe","kind":"room_type","version":1,"updatedAt":100,"data":{"name":"Deluxe","capacity":2,"amenities":""}}"#,
        r#"{"id":"rate1","kind":"rate","version":1,"updatedAt":100,"data":{"name":"Standard nightly","typeId":"deluxe","active":true}}"#
    );
    let body = detail_body(&records, r#"["pms.reservations"]"#);
    let port = http(Rec::new(200, &body));
    let detail = run(port.get_reservation("res1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.property_id, "prop1");
    assert_eq!(detail.property_version, 1);
    assert_eq!(detail.reservation_version, Some(3));
    assert_eq!(detail.business_date, "2026-01-01");
    assert_eq!(detail.room_types.len(), 1);
    assert_eq!(detail.room_types[0].id, "deluxe");
    assert_eq!(detail.rates.len(), 1);
    assert_eq!(detail.rates[0].id, "rate1");
    assert_eq!(detail.rates[0].type_id, "deluxe");
    assert_eq!(detail.stays.len(), 1);
    assert_eq!(detail.stays[0].state, "reserved");
}

#[test]
fn http_reservation_change_posts_flat_and_replays() {
    let receipt = r#"{"data":{"id":"res1","propertyId":"prop1","version":2},"context":{}}"#;
    let rec = RouteRec::new(vec![], ok(200, receipt));
    let port = route_http(rec.clone());
    let command = change_command();
    let first = run(port.reservation_change(&command, "change-key-0001")).expect("change");
    assert_eq!(first.reservation_id, "res1");
    assert_eq!(first.property_id, "prop1");
    assert_eq!(first.version, 2);
    let second = run(port.reservation_change(&command, "change-key-0001")).expect("replay");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/reservation"
    );
    assert_eq!(calls[0].0, calls[1].0);
    assert!(calls[0].0.contains(r#""operation":"reservation.change""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""propertyId":"prop1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedVersion":1"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""reservationId":"res1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedReservationVersion":3"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""typeId":"deluxe""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""rateId":"rate1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""childAges":[5]"#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("change-key-0001"));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("change-key-0001"));
}

#[test]
fn http_reservation_change_denied_bad_receipt_and_bad_key_hold() {
    let command = change_command();
    let mock = Mock::sample();
    assert_eq!(
        run(mock.reservation_change(&command, "change-key-0001")),
        Err(PmsError::Invalid(
            "reservation changes are not supported by this port".to_owned()
        ))
    );
    let rec = RouteRec::new(
        vec![],
        ok(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ),
    );
    let port = route_http(rec.clone());
    assert_eq!(
        run(port.reservation_change(&command, "change-key-0001")),
        Err(PmsError::Forbidden)
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = RouteRec::new(
        vec![],
        ok(
            200,
            r#"{"data":{"id":"other","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    assert!(matches!(
        run(port.reservation_change(&command, "change-key-0001")),
        Err(PmsError::Conflict(_))
    ));
    let rec = RouteRec::new(vec![], ok(200, "{}"));
    let port = route_http(rec.clone());
    assert!(matches!(
        run(port.reservation_change(&command, "not a key")),
        Err(PmsError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn rendered_reservation_record_change_form_allowed() {
    let mut mock = Mock::sample();
    mock.stays[0].state = "reserved".to_owned();
    let text = record_text(ReservationRecord, mock, "res1");
    assert!(text.contains("Change reservation"), "change heading missing:\n{text}");
    assert!(text.contains("Change reason"), "change reason missing:\n{text}");
    assert!(text.contains("Deluxe"), "room type choice missing:\n{text}");
}

#[test]
fn rendered_reservation_record_change_denied_when_stay_moved() {
    let text = record_text(ReservationRecord, Mock::sample(), "res1");
    assert!(
        text.contains("moved beyond reserved"),
        "change denial missing:\n{text}"
    );
    assert!(!text.contains("Change reason"), "change form must stay closed:\n{text}");
}

fn room_save(id: Option<&str>) -> SectionAction {
    SectionAction::RoomSave {
        id: id.map(|value| value.to_owned()),
        number: "103".to_owned(),
        type_id: "deluxe".to_owned(),
        building: "B".to_owned(),
        floor: "2".to_owned(),
        active: true,
    }
}

fn room_detail_body() -> String {
    detail_body(&format!("[{}]", room_row("r1", room_data())), "[]")
}

#[test]
fn room_gates_match_server() {
    let configure = vec!["pms.configure".to_owned()];
    let housekeeping = vec!["pms.housekeeping".to_owned()];
    assert!(can_room_save(&configure, "open"));
    assert!(can_room_save(&configure, "setup"));
    assert!(!can_room_save(&configure, "closing"));
    assert!(!can_room_save(&housekeeping, "open"));
    assert!(!can_room_save(&[], "open"));
    assert!(can_room_dnd(&housekeeping, "open"));
    assert!(can_room_observe(&housekeeping, "open"));
    assert!(!can_room_dnd(&housekeeping, "setup"));
    assert!(!can_room_dnd(&housekeeping, "closing"));
    assert!(!can_room_observe(&configure, "open"));
    assert!(!can_room_observe(&[], "open"));
}

#[test]
fn build_room_commands_envelope_and_validation_hold() {
    let create = section_intent("", room_save(None));
    assert_eq!(create.action.operation(), "room.save");
    assert_eq!(create.action.target_id(), None);
    assert_eq!(create.action.target_kind(), None);
    let command = build_section_command("prop1", 3, None, &create).expect("room create");
    assert_eq!(command["operation"], "room.save");
    assert_eq!(command["propertyId"], "prop1");
    assert_eq!(command["expectedVersion"], 3);
    let input = &command["input"];
    assert_eq!(input.as_object().expect("input object").len(), 5);
    assert_eq!(
        *input,
        serde_json::json!({"number":"103","typeId":"deluxe","building":"B","floor":"2","active":true})
    );
    let mut update_action = room_save(Some("r1"));
    if let SectionAction::RoomSave { number, .. } = &mut update_action {
        *number = " 103 ".to_owned();
    }
    let update = section_intent("r1", update_action);
    assert_eq!(update.action.target_id(), Some("r1"));
    assert_eq!(update.action.target_kind(), Some("room"));
    let command = build_section_command("prop1", 3, Some(2), &update).expect("room update");
    assert_eq!(command["input"]["id"], "r1");
    assert_eq!(command["input"]["number"], "103");
    let dnd = section_intent(
        "r1",
        SectionAction::RoomDnd {
            room_id: "r1".to_owned(),
            dnd: true,
        },
    );
    assert_eq!(dnd.action.operation(), "room.dnd");
    assert_eq!(dnd.action.target_id(), Some("r1"));
    assert_eq!(dnd.action.target_kind(), Some("room"));
    let command = build_section_command("prop1", 3, Some(2), &dnd).expect("room dnd");
    assert_eq!(command["input"], serde_json::json!({"id":"r1","dnd":true}));
    let observe = section_intent(
        "r1",
        SectionAction::RoomObserve {
            room_id: "r1".to_owned(),
            occupied: false,
        },
    );
    assert_eq!(observe.action.operation(), "room.observe");
    let command = build_section_command("prop1", 3, Some(2), &observe).expect("room observe");
    assert_eq!(
        command["input"],
        serde_json::json!({"id":"r1","occupied":false})
    );
    let bad_create = |action: SectionAction| {
        let want = section_intent("", action);
        assert!(
            matches!(
                build_section_command("prop1", 3, None, &want),
                Err(PmsError::Invalid(_))
            ),
            "must reject locally"
        );
    };
    let mut blank_number = room_save(None);
    if let SectionAction::RoomSave { number, .. } = &mut blank_number {
        *number = "  ".to_owned();
    }
    bad_create(blank_number);
    let mut long_number = room_save(None);
    if let SectionAction::RoomSave { number, .. } = &mut long_number {
        *number = "x".repeat(2001);
    }
    bad_create(long_number);
    let mut no_type = room_save(None);
    if let SectionAction::RoomSave { type_id, .. } = &mut no_type {
        *type_id = String::new();
    }
    bad_create(no_type);
    let mut long_type = room_save(None);
    if let SectionAction::RoomSave { type_id, .. } = &mut long_type {
        *type_id = "x".repeat(129);
    }
    bad_create(long_type);
    let mut long_building = room_save(None);
    if let SectionAction::RoomSave { building, .. } = &mut long_building {
        *building = "x".repeat(2001);
    }
    bad_create(long_building);
    let mut long_floor = room_save(None);
    if let SectionAction::RoomSave { floor, .. } = &mut long_floor {
        *floor = "x".repeat(2001);
    }
    bad_create(long_floor);
    let wrong_target = section_intent("r2", room_save(Some("r1")));
    assert!(matches!(
        build_section_command("prop1", 3, Some(2), &wrong_target),
        Err(PmsError::Invalid(_))
    ));
    let wrong_dnd = section_intent(
        "r2",
        SectionAction::RoomDnd {
            room_id: "r1".to_owned(),
            dnd: true,
        },
    );
    assert!(matches!(
        build_section_command("prop1", 3, Some(2), &wrong_dnd),
        Err(PmsError::Invalid(_))
    ));
    let mut bad_key = section_intent("", room_save(None));
    bad_key.key = "short".to_owned();
    assert!(matches!(
        build_section_command("prop1", 3, None, &bad_key),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        build_section_command("", 3, None, &create),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_list_room_parses_dnd_and_fails_closed() {
    let on = r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":true}"#;
    let body = board(
        &format!("[{}]", room_row("r1", on)),
        &meta(r#"["r1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_rooms(None)).expect("rooms");
    assert!(page.items[0].dnd);
    let body = board(
        &format!("[{}]", room_row("r1", room_data())),
        &meta(r#"["r1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_rooms(None)).expect("rooms");
    assert!(!page.items[0].dnd);
    let bad = r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":"on"}"#;
    let body = board(
        &format!("[{}]", room_row("r1", bad)),
        &meta(r#"["r1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        unavailable(run(port.list_rooms(None))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_section_action_room_dnd_uses_detail_facts() {
    let detail = room_detail_body();
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"r1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "r1",
        SectionAction::RoomDnd {
            room_id: "r1".to_owned(),
            dnd: true,
        },
    );
    let data = run(port.section_action(&want)).expect("room dnd");
    assert_eq!(data["id"], "r1");
    assert_eq!(data["propertyId"], "prop1");
    assert_eq!(data["version"], 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r1"
    );
    let body: serde_json::Value = serde_json::from_str(
        calls[1].0.strip_prefix("POST ").expect("post call"),
    )
    .expect("post body");
    assert_eq!(body["operation"], "room.dnd");
    assert_eq!(
        body["input"],
        serde_json::json!({"id": "r1", "dnd": true})
    );
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_room_observe_uses_detail_facts() {
    let detail = room_detail_body();
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"r1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "r1",
        SectionAction::RoomObserve {
            room_id: "r1".to_owned(),
            occupied: false,
        },
    );
    let data = run(port.section_action(&want)).expect("room observe");
    assert_eq!(data["id"], "r1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"room.observe""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""input":{"id":"r1","occupied":false}"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_room_save_update_uses_detail_facts() {
    let detail = room_detail_body();
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            200,
            r#"{"data":{"id":"r1","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent("r1", room_save(Some("r1")));
    let data = run(port.section_action(&want)).expect("room save");
    assert_eq!(data["id"], "r1");
    assert_eq!(data["version"], 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r1"
    );
    let body: serde_json::Value = serde_json::from_str(
        calls[1].0.strip_prefix("POST ").expect("post call"),
    )
    .expect("post body");
    assert_eq!(body["operation"], "room.save");
    assert_eq!(body["propertyId"], "prop1");
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(
        body["input"],
        serde_json::json!({"id":"r1","number":"103","typeId":"deluxe","building":"B","floor":"2","active":true})
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_room_create_uses_list_facts() {
    let list_body = section_body(
        &format!("[{}]", room_row("r1", room_data())),
        &meta(r#"["r1"]"#, false),
        r#","permissions":["pms.configure"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=rooms".to_owned(), ok(200, &list_body))],
        ok(
            200,
            r#"{"data":{"id":"r3","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let want = section_intent("", room_save(None));
    let data = run(port.section_action(&want)).expect("room create");
    assert_eq!(data["id"], "r3");
    assert_eq!(data["version"], 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=rooms"), "{}", calls[0].1);
    let body: serde_json::Value = serde_json::from_str(
        calls[1].0.strip_prefix("POST ").expect("post call"),
    )
    .expect("post body");
    assert_eq!(body["operation"], "room.save");
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(
        body["input"],
        serde_json::json!({"number":"103","typeId":"deluxe","building":"B","floor":"2","active":true})
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_room_save_validation_posts_nothing() {
    let list_body = section_body(
        &format!("[{}]", room_row("r1", room_data())),
        &meta(r#"["r1"]"#, false),
        r#","permissions":["pms.configure"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=rooms".to_owned(), ok(200, &list_body))],
        ok(
            200,
            r#"{"data":{"id":"r3","propertyId":"prop1","version":2},"context":{}}"#,
        ),
    );
    let port = route_http(rec.clone());
    let mut bad = room_save(None);
    if let SectionAction::RoomSave { number, .. } = &mut bad {
        *number = "  ".to_owned();
    }
    let want = section_intent("", bad);
    assert!(matches!(
        run(port.section_action(&want)),
        Err(PmsError::Invalid(_))
    ));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn room_write_forbidden_replay_and_bad_receipt_hold() {
    let want = section_intent(
        "r1",
        SectionAction::RoomDnd {
            room_id: "r1".to_owned(),
            dnd: true,
        },
    );
    let mock = Mock::sample();
    assert_eq!(
        run(mock.section_action(&want)),
        Err(PmsError::Invalid(
            "section actions are not supported by this port".to_owned()
        ))
    );
    let detail = room_detail_body();
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ),
    );
    let port = route_http(rec.clone());
    assert_eq!(run(port.section_action(&want)), Err(PmsError::Forbidden));
    assert_eq!(rec.calls().len(), 2);
    let receipt = r#"{"data":{"id":"r1","propertyId":"prop1","version":2},"context":{}}"#;
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, receipt),
    );
    let port = route_http(rec.clone());
    let first = run(port.section_action(&want)).expect("first post");
    let second = run(port.section_action(&want)).expect("replay post");
    assert_eq!(first, second);
    assert_eq!(first["id"], "r1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[1].0, calls[3].0);
    assert!(calls[1].0.contains(r#""operation":"room.dnd""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(header(&calls[3].2, "idempotency-key"), Some("key-12345678"));
    for body in [
        r#"{"data":{"ok":true},"context":{}}"#,
        r#"{"data":{"id":"r1","propertyId":"other","version":2},"context":{}}"#,
        r#"{"data":{"id":"r1","propertyId":"prop1","version":9},"context":{}}"#,
        r#"{"data":{"id":"r9","propertyId":"prop1","version":2},"context":{}}"#,
    ] {
        let rec = RouteRec::new(
            vec![("view=detail".to_owned(), ok(200, &detail))],
            ok(200, body),
        );
        let port = route_http(rec);
        assert!(
            matches!(run(port.section_action(&want)), Err(PmsError::Conflict(_))),
            "acked bad receipt must conflict: {body}"
        );
    }
}

#[test]
fn rendered_housekeeping_room_panel() {
    let text = screen_text(Housekeeping, Mock::sample());
    assert!(text.contains("Room 101"), "room row missing:\n{text}");
    assert!(text.contains("Room 102"), "room row missing:\n{text}");
    assert!(text.contains("Turn on do-not-disturb"), "dnd start missing:\n{text}");
    assert!(text.contains("Clear do-not-disturb"), "dnd clear missing:\n{text}");
    assert!(text.contains("Looks occupied"), "observe occupied missing:\n{text}");
    assert!(text.contains("Looks vacant"), "observe vacant missing:\n{text}");
    assert!(text.contains("Edit room"), "edit room action missing:\n{text}");
    assert!(text.contains("Add room"), "create room action missing:\n{text}");
    assert!(
        text.contains("Saving rooms needs the configure permission"),
        "configure denial missing:\n{text}"
    );
}

#[test]
fn rendered_housekeeping_rooms_forbidden() {
    let mut mock = Mock::sample();
    mock.hk_permissions = Vec::new();
    let text = screen_text(Housekeeping, mock);
    assert!(text.contains("Access denied"), "rooms forbidden not denied:\n{text}");
    assert!(
        text.contains("Your role cannot do this"),
        "denial reason missing:\n{text}"
    );
    assert!(!text.contains("Room 101"), "forbidden rooms leaked:\n{text}");
    assert!(!text.contains("Find housekeeping work"), "forbidden find leaked:\n{text}");
    assert!(!text.contains("Turn on do-not-disturb"), "dnd must stay closed:\n{text}");
    assert!(!text.contains("Clear do-not-disturb"), "dnd must stay closed:\n{text}");
    assert!(!text.contains("Looks occupied"), "observe must stay closed:\n{text}");
    assert!(!text.contains("Looks vacant"), "observe must stay closed:\n{text}");
    let mut inspect_mock = Mock::sample();
    inspect_mock.hk_permissions = vec!["pms.inspect".to_owned()];
    let inspect_text = screen_text(Housekeeping, inspect_mock);
    assert!(inspect_text.contains("Room 101"), "inspect rooms readable:\n{inspect_text}");
    assert!(
        inspect_text.contains("need the housekeeping permission while the hotel day is open"),
        "housekeeping denial missing:\n{inspect_text}"
    );
    assert!(!inspect_text.contains("Turn on do-not-disturb"), "dnd must stay closed:\n{inspect_text}");
    assert!(!inspect_text.contains("Clear do-not-disturb"), "dnd must stay closed:\n{inspect_text}");
    assert!(!inspect_text.contains("Looks occupied"), "observe must stay closed:\n{inspect_text}");
    assert!(!inspect_text.contains("Looks vacant"), "observe must stay closed:\n{inspect_text}");
}

#[test]
fn http_refund_record_detail_retrieval_isolates_accounts() {
    let body = r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}},{"id":"rf1","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga1","amount":300,"pocket":"advance","reason":"Guest left early","state":"requested","requestedBy":"u2","approvedBy":""}},{"id":"rf2","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga2","amount":100,"pocket":"deposit","reason":"Other bill","state":"approved","requestedBy":"u2","approvedBy":"u3"}},{"id":"rf1","kind":"refund","version":3,"updatedAt":101,"data":{"guestAccountId":"ga2","amount":999,"pocket":"deposit","reason":"Duplicate row","state":"paid","requestedBy":"u9","approvedBy":"u8"}},{"id":"rf3","kind":"refund","version":2,"updatedAt":102,"data":{"guestAccountId":"ga1","amount":150,"pocket":"advance","reason":"Second on same bill","state":"rejected","requestedBy":"u2","approvedBy":"u3"}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1"},"context":{}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let refunds = run(port.list_refunds()).expect("refund read");
    assert_eq!(refunds.len(), 4);
    assert_eq!(
        refunds.iter().filter(|refund| refund.id == "rf1").count(),
        2
    );
    let detail = |want: &str| {
        if want.is_empty() {
            return None;
        }
        let list = run(port.list_refunds()).expect("refund read");
        picked_refund(want, find_refund(&list, want)).cloned()
    };
    let first = detail("rf1").expect("rf1 detail");
    assert_eq!(first.guest_account_id, "ga1");
    assert_eq!(first.amount_minor, 300);
    assert_eq!(first.pocket, "advance");
    assert_eq!(first.state, "requested");
    assert_eq!(first.requested_by, "u2");
    assert_eq!(first.approved_by, "");
    let other = detail("rf2").expect("rf2 detail");
    assert_eq!(other.guest_account_id, "ga2");
    assert_eq!(other.amount_minor, 100);
    assert_eq!(other.pocket, "deposit");
    assert_eq!(other.state, "approved");
    let calls_before_empty = rec.calls().len();
    assert!(detail("").is_none());
    assert_eq!(rec.calls().len(), calls_before_empty);
    assert_eq!(calls_before_empty, 3);
    assert!(detail("rf9").is_none());
    assert!(detail("RF1").is_none());
    let account_ids = |account_id: &str| {
        refunds_for_account(&refunds, account_id)
            .iter()
            .map(|refund| refund.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        account_ids("ga1"),
        vec!["rf1".to_owned(), "rf3".to_owned()]
    );
    assert_eq!(
        account_ids("ga2"),
        vec!["rf2".to_owned(), "rf1".to_owned()]
    );
    assert!(account_ids("ga9").is_empty());
    assert_ne!(other.guest_account_id, first.guest_account_id);
    assert!(
        rec.calls()
            .iter()
            .all(|call| call.0 == "GET" && call.1.contains("guest-accounts"))
    );
    let render = |id: &str| {
        render_text(VirtualDom::new_with_props(
            root_record,
            RecordProps {
                port: Arc::new(http(rec.clone())),
                slug: "acme".to_owned(),
                id: id.to_owned(),
                screen: PmsRefundRecord,
            },
        ))
    };
    let text = render("rf1");
    assert!(text.contains("Requested"), "state missing:\n{text}");
    assert!(text.contains("advance"), "pocket missing:\n{text}");
    assert!(text.contains("3.00"), "amount missing:\n{text}");
    assert!(text.contains("ga1"), "account missing:\n{text}");
    assert!(text.contains("Guest left early"), "reason missing:\n{text}");
    assert!(!text.contains("9.99"), "duplicate amount leaked:\n{text}");
    assert!(
        !text.contains("Duplicate row"),
        "duplicate reason leaked:\n{text}"
    );
    let company_port = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("company context"));
    let missing = render_text(VirtualDom::new_with_props(
        root_record,
        RecordProps {
            port: Arc::new(company_port),
            slug: "acme".to_owned(),
            id: "rf9".to_owned(),
            screen: PmsRefundRecord,
        },
    ));
    assert!(
        missing.contains("Refund not found"),
        "foreign refund not denied:\n{missing}"
    );
    assert!(
        !missing.contains("Guest left early") && !missing.contains("Other bill"),
        "foreign refund leaked:\n{missing}"
    );
    let calls_before_render_empty = rec.calls().len();
    let empty = render("");
    assert!(
        empty.contains("Refund not found"),
        "empty id not cleared:\n{empty}"
    );
    assert_eq!(rec.calls().len(), calls_before_render_empty);
}

#[test]
fn http_counter_refund_detail_isolates_holding_id_and_kind() {
    let co_port = |slug: &str, transport: Rec| {
        HttpPmsPort::new(
            "http://127.0.0.1:4100",
            slug,
            vec![("host".to_owned(), format!("{slug}.jesadakorn.com"))],
            transport,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, None, None).expect("company context"),
        )
    };
    let body = r#"{"data":{"kind":"pms_counter_refund","refundKind":"counter","row":{"id":"crf1","property_id":"prop1","guest_account_id":"ga1","amount_minor":1500,"refund_amount_minor":1200,"refund_state":"requested","last_error":null,"refund_reason":"Guest left early","payer_email":"ada@example.com","name":"Counter payment refund","currency":"THB"}},"context":{}}"#;
    let rec = Rec::new(200, body);
    let port = co_port("acme", rec.clone());
    let got = run(port.get_counter_refund("crf1")).expect("counter refund read");
    assert_eq!(
        got,
        Some(CounterRefund {
            id: "crf1".to_owned(),
            property_id: "prop1".to_owned(),
            guest_account_id: "ga1".to_owned(),
            amount_minor: 1500,
            refund_amount_minor: Some(1200),
            refund_state: "requested".to_owned(),
            last_error: None,
            refund_reason: Some("Guest left early".to_owned()),
            payer_email: Some("ada@example.com".to_owned()),
        })
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/record-details?kind=pms_counter_refund&id=crf1"
    );
    let sparse = r#"{"data":{"kind":"pms_counter_refund","refundKind":"counter","row":{"id":"crf2","property_id":"prop1","guest_account_id":"ga9","amount_minor":700,"refund_amount_minor":null,"refund_state":"failed","last_error":"stripe timeout","refund_reason":null,"payer_email":null,"name":"Counter payment refund","currency":"THB"}},"context":{}}"#;
    let rec = Rec::new(200, sparse);
    let port = co_port("acme", rec.clone());
    let got = run(port.get_counter_refund("crf2")).expect("sparse counter refund read");
    assert_eq!(
        got,
        Some(CounterRefund {
            id: "crf2".to_owned(),
            property_id: "prop1".to_owned(),
            guest_account_id: "ga9".to_owned(),
            amount_minor: 700,
            refund_amount_minor: None,
            refund_state: "failed".to_owned(),
            last_error: Some("stripe timeout".to_owned()),
            refund_reason: None,
            payer_email: None,
        })
    );
    let rec = Rec::new(200, body);
    let port = co_port("acme", rec.clone());
    let err = run(port.get_counter_refund("crf9")).expect_err("foreign id must deny");
    assert!(
        matches!(&err, PmsError::Unavailable(_)),
        "foreign id error: {err:?}"
    );
    assert!(
        err.to_string().contains("id mismatch"),
        "foreign id not denied: {err}"
    );
    let booking = r#"{"data":{"kind":"pms_booking_refund","refundKind":"booking","row":{"id":"crf1","property_id":"prop1","guest_account_id":"ga1","amount_minor":1500,"refund_amount_minor":1200,"refund_state":"requested","last_error":null,"refund_reason":"Guest left early","payer_email":"ada@example.com","name":"Online booking refund","currency":"THB"}},"context":{}}"#;
    let rec = Rec::new(200, booking);
    let port = co_port("acme", rec.clone());
    let err = run(port.get_counter_refund("crf1")).expect_err("booking refund must deny");
    assert!(
        matches!(err, PmsError::Unavailable(_)),
        "booking kind error: {err:?}"
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"REFUND_NOT_FOUND","message":"Refund not found in this company."}}"#,
    );
    let port = co_port("northstar", rec.clone());
    assert_eq!(run(port.get_counter_refund("crf1")), Ok(None));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/record-details?kind=pms_counter_refund&id=crf1"
    );
    let rec = Rec::new(200, body);
    let port = co_port("acme", rec.clone());
    let err = run(port.get_counter_refund("")).expect_err("empty id must deny");
    assert_eq!(
        err,
        PmsError::Invalid("counter refund id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, body);
    let port = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let err = run(port.get_counter_refund("crf1")).expect_err("branch scope must deny");
    assert_eq!(err, PmsError::Forbidden);
    assert!(rec.calls().is_empty());
}

#[test]
fn http_approval_queue_lists_only_pending_decisions() {
    use erpx_pms_product_ui::port::{can_correction_review, can_credit_decide, can_transfer_verify};
    use erpx_pms_product_ui::screens::{pending_corrections, pending_transfers, requested_credits, transfers_for_account};
    let credits_body = r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"cr1","kind":"credit","version":1,"updatedAt":100,"data":{"partyId":"party-1","limit":500000,"terms":30,"state":"requested","requestedBy":"u2","approvedBy":""}},{"id":"cr2","kind":"credit","version":2,"updatedAt":101,"data":{"partyId":"party-2","limit":900000,"terms":14,"state":"approved","requestedBy":"u2","approvedBy":"u3"}},{"id":"cr3","kind":"credit","version":1,"updatedAt":102,"data":{"partyId":"party-1","limit":100,"terms":7,"state":"rejected","requestedBy":"u2","approvedBy":"u3"}}]},"permissions":["pms.cashier","pms.approve"],"userId":"u1","parties":[{"id":"party-1","name":"Acme Travel"},{"id":"party-2","name":""}]},"context":{}}"#;
    let rec = Rec::new(200, credits_body);
    let port = http(rec.clone());
    let page = run(port.list_credits()).expect("credit read");
    assert_eq!(page.items.len(), 3);
    assert_eq!(page.user_id, "u1");
    let awaiting = requested_credits(&page);
    assert_eq!(awaiting.len(), 1);
    let pending_credit = &awaiting[0];
    assert_eq!(pending_credit.id, "cr1");
    assert_eq!(pending_credit.party_id, "party-1");
    assert_eq!(pending_credit.limit_minor, 500000);
    assert_eq!(pending_credit.terms, 30);
    assert_eq!(pending_credit.requested_by, "u2");
    assert!(can_credit_decide(pending_credit, &page.permissions, &page.user_id));
    assert!(!can_credit_decide(pending_credit, &page.permissions, &pending_credit.requested_by));
    let decided = page.items.iter().find(|credit| credit.id == "cr2").expect("cr2");
    assert!(!can_credit_decide(decided, &page.permissions, &page.user_id));
    assert!(page.items.iter().find(|credit| credit.id == "cr9").is_none());
    assert!(page.items.iter().find(|credit| credit.id == "").is_none());
    assert!(rec.calls().iter().all(|call| call.0 == "GET"));
    let corrections_body = r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1","chargeCorrections":[{"id":"c1","entry_id":"e1","guest_account_id":"ga1","status":"pending","version":1,"reason":"Charged twice","requested_by":"u2","reviewed_by":null,"review_reason":null,"reversal_entry_id":null,"created_at":100,"entry_kind":"charge","entry_description":"Minibar","entry_total":1053},{"id":"c2","entry_id":"e2","guest_account_id":"ga1","status":"approved","version":2,"reason":"Already reviewed","requested_by":"u2","reviewed_by":"u3","review_reason":"Confirmed","reversal_entry_id":"e9","created_at":101,"entry_kind":"charge","entry_description":"Cola","entry_total":500}]},"context":{}}"#;
    let rec = Rec::new(200, corrections_body);
    let port = http(rec.clone());
    let page = run(port.list_charge_corrections()).expect("correction read");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.property_state, "open");
    let awaiting = pending_corrections(&page);
    assert_eq!(awaiting.len(), 1);
    let pending_correction = &awaiting[0];
    assert_eq!(pending_correction.id, "c1");
    assert_eq!(pending_correction.guest_account_id, "ga1");
    assert_eq!(pending_correction.entry_total_minor, 1053);
    assert_eq!(pending_correction.requested_by, "u2");
    assert!(can_correction_review(pending_correction, &page.permissions, &page.property_state, &page.user_id));
    assert!(!can_correction_review(pending_correction, &page.permissions, &page.property_state, &pending_correction.requested_by));
    let decided = page.items.iter().find(|correction| correction.id == "c2").expect("c2");
    assert!(!can_correction_review(decided, &page.permissions, &page.property_state, &page.user_id));
    assert!(page.items.iter().find(|correction| correction.id == "c9").is_none());
    assert!(rec.calls().iter().all(|call| call.0 == "GET" && call.1.contains("section=guest-accounts")));
    let transfers_body = r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":0,"deposit":0}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","finance.approve"],"userId":"u1","transferRequests":[{"id":"tr1","guest_account_id":"ga1","shift_id":"sh1","kind":"deposit","business_date":"2026-01-01","currency":"THB","amount_minor":2500,"reference":"bank-ref-9","state":"pending","version":1,"recorded_by":"u2"},{"id":"tr2","guest_account_id":"ga1","shift_id":"sh1","kind":"receipt","business_date":"2026-01-01","currency":"THB","amount_minor":900,"reference":"bank-ref-7","state":"verified","version":2,"recorded_by":"u2"}],"transferBankEvidence":[{"id":"bank1","transaction_date":"2026-01-01","external_id":"bank-ref-9","amount_minor":2500,"currency":"THB","version":4}]},"context":{}}"#;
    let rec = Rec::new(200, transfers_body);
    let port = http(rec.clone());
    let page = run(port.list_transfers()).expect("transfer read");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.business_date, "2026-01-01");
    let awaiting = pending_transfers(&page);
    assert_eq!(awaiting.len(), 1);
    let pending_transfer = &awaiting[0];
    assert_eq!(pending_transfer.id, "tr1");
    assert_eq!(pending_transfer.guest_account_id, "ga1");
    assert_eq!(pending_transfer.amount_minor, 2500);
    assert_eq!(pending_transfer.reference, "bank-ref-9");
    assert_eq!(transfers_for_account(&awaiting, "ga1").len(), 1);
    assert!(transfers_for_account(&awaiting, "ga9").is_empty());
    assert!(can_transfer_verify(pending_transfer, &page.permissions, &page.property_state, &page.business_date, &page.user_id));
    assert!(!can_transfer_verify(pending_transfer, &page.permissions, &page.property_state, &page.business_date, &pending_transfer.recorded_by));
    assert!(!can_transfer_verify(pending_transfer, &page.permissions, &page.property_state, "2026-01-02", &page.user_id));
    let decided = page.items.iter().find(|transfer| transfer.id == "tr2").expect("tr2");
    assert!(!can_transfer_verify(decided, &page.permissions, &page.property_state, &page.business_date, &page.user_id));
    assert!(page.items.iter().find(|transfer| transfer.id == "tr9").is_none());
    assert!(rec.calls().iter().all(|call| call.0 == "GET" && call.1.contains("section=guest-accounts")));
}

#[derive(Clone)]
struct SectionProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
    screen: fn(Arc<dyn PmsPort>, String, String, String) -> Element,
}

fn root_section(props: SectionProps) -> Element {
    (props.screen)(props.port, props.slug, props.id, props.section)
}

fn section_text(
    screen: fn(Arc<dyn PmsPort>, String, String, String) -> Element,
    port: Arc<dyn PmsPort>,
    id: &str,
    section: &str,
) -> String {
    render_text(VirtualDom::new_with_props(
        root_section,
        SectionProps {
            port,
            slug: "acme".to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
            screen,
        },
    ))
}

#[test]
fn rendered_document_record_section_overview_wrong_section_and_forbidden() {
    let port = |mock: Mock| -> Arc<dyn PmsPort> { Arc::new(mock) };
    let allowed = section_text(DocumentRecordSection, port(Mock::sample()), "doc1", "overview");
    assert!(allowed.contains("receipt"), "kind missing:\n{allowed}");
    assert!(allowed.contains("finance-1"), "finance link missing:\n{allowed}");
    assert!(allowed.contains("journal-1"), "posting missing:\n{allowed}");
    let blank = section_text(DocumentRecordSection, port(Mock::sample()), "doc1", "");
    assert!(blank.contains("finance-1"), "blank section must default overview:\n{blank}");
    let wrong = section_text(DocumentRecordSection, port(Mock::sample()), "doc1", "history");
    assert!(wrong.contains("Document not found"), "wrong section not denied:\n{wrong}");
    assert!(!wrong.contains("finance-1"), "wrong section leaked finance:\n{wrong}");
    assert!(!wrong.contains("journal-1"), "wrong section leaked posting:\n{wrong}");
    let mut denied = Mock::sample();
    denied.fail = Some(PmsError::Forbidden);
    let gated = section_text(DocumentRecordSection, port(denied), "doc1", "history");
    assert!(gated.contains("Document not found"), "wrong section must gate before fetch:\n{gated}");
    assert!(!gated.contains("Access denied"), "wrong section fetched:\n{gated}");
    let mut denied = Mock::sample();
    denied.fail = Some(PmsError::Forbidden);
    let refused = section_text(DocumentRecordSection, port(denied), "doc1", "overview");
    assert!(refused.contains("Access denied"), "forbidden not denied:\n{refused}");
    assert!(!refused.contains("finance-1"), "forbidden leaked finance:\n{refused}");
    assert!(!refused.contains("journal-1"), "forbidden leaked posting:\n{refused}");
    let foreign = section_text(DocumentRecordSection, port(Mock::sample()), "doc-other", "overview");
    assert!(foreign.contains("Document not found"), "foreign not denied:\n{foreign}");
    assert!(!foreign.contains("finance-1"), "foreign leaked finance:\n{foreign}");
}

#[test]
fn rendered_document_record_forbidden_hides_detail() {
    let mut denied = Mock::sample();
    denied.fail = Some(PmsError::Forbidden);
    let text = record_text(DocumentRecord, denied, "doc1");
    assert!(text.contains("Access denied"), "forbidden not denied:\n{text}");
    assert!(
        text.contains("Your role cannot do this"),
        "forbidden reason missing:\n{text}"
    );
    assert!(!text.contains("finance-1"), "forbidden leaked finance:\n{text}");
    assert!(!text.contains("journal-1"), "forbidden leaked posting:\n{text}");
}

#[test]
fn rendered_refund_record_section_guests_counter_wrong_section_and_forbidden() {
    let body = r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}},{"id":"rf1","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga1","amount":300,"pocket":"advance","reason":"Guest left early","state":"requested","requestedBy":"u2","approvedBy":""}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1"},"context":{}}"#;
    let rec = Rec::new(200, body);
    let allowed = section_text(PmsRefundRecordSection, Arc::new(http(rec.clone())), "rf1", "overview");
    assert!(allowed.contains("Requested"), "state missing:\n{allowed}");
    assert!(allowed.contains("advance"), "pocket missing:\n{allowed}");
    assert!(allowed.contains("Guest left early"), "reason missing:\n{allowed}");
    assert!(!allowed.contains("Refund not found"), "allowed masked as miss:\n{allowed}");
    let blank = section_text(PmsRefundRecordSection, Arc::new(http(rec.clone())), "rf1", "");
    assert!(blank.contains("Guest left early"), "blank section must default overview:\n{blank}");
    let wrong = section_text(PmsRefundRecordSection, Arc::new(http(rec.clone())), "rf1", "history");
    assert!(wrong.contains("Refund not found"), "wrong section not denied:\n{wrong}");
    assert!(!wrong.contains("Guest left early"), "wrong section leaked reason:\n{wrong}");
    let company = |transport: Rec| {
        HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("company context"))
    };
    let foreign = section_text(PmsRefundRecordSection, Arc::new(company(rec.clone())), "rf9", "overview");
    assert!(foreign.contains("Refund not found"), "foreign not denied:\n{foreign}");
    assert!(!foreign.contains("Guest left early"), "foreign leaked reason:\n{foreign}");
    let denied_body = r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#;
    let denied_rec = Rec::new(403, denied_body);
    let gated = section_text(PmsRefundRecordSection, Arc::new(http(denied_rec.clone())), "rf1", "history");
    assert!(gated.contains("Refund not found"), "wrong section must gate before fetch:\n{gated}");
    assert!(!gated.contains("Access denied"), "wrong section fetched:\n{gated}");
    let refused = section_text(PmsRefundRecordSection, Arc::new(http(denied_rec.clone())), "rf1", "overview");
    assert!(refused.contains("Access denied"), "forbidden not denied:\n{refused}");
    assert!(!refused.contains("Guest left early"), "forbidden leaked reason:\n{refused}");
    let counter_body = r#"{"data":{"kind":"pms_counter_refund","refundKind":"counter","row":{"id":"crf1","property_id":"prop1","guest_account_id":"ga1","amount_minor":1500,"refund_amount_minor":1200,"refund_state":"requested","last_error":null,"refund_reason":"Counter guest left early","payer_email":"ada@example.com","name":"Counter payment refund","currency":"THB"}},"context":{}}"#;
    let counter_rec = Rec::new(200, counter_body);
    let counter = section_text(PmsRefundRecordSection, Arc::new(company(counter_rec.clone())), "crf1", "overview");
    assert!(counter.contains("Counter guest left early"), "counter reason missing:\n{counter}");
    assert!(counter.contains("crf1"), "counter payment missing:\n{counter}");
    assert!(counter.contains("12.00 THB"), "counter amount missing:\n{counter}");
    let counter_wrong = section_text(PmsRefundRecordSection, Arc::new(http(counter_rec.clone())), "crf1", "history");
    assert!(counter_wrong.contains("Refund not found"), "counter wrong section not denied:\n{counter_wrong}");
    assert!(!counter_wrong.contains("Counter guest left early"), "counter wrong section leaked:\n{counter_wrong}");
}

#[test]
fn rendered_snapshot_entry_record_identity_wrong_entry_document_and_forbidden() {
    let snapshot = r##"{"property":{"name":"Harbor Suites","currency":"THB"},"guest":{"name":"Ben","email":"ben@example.test"},"guestAccount":{"name":"Ben — room 202","due":1800},"amount":5900,"businessDate":"2026-01-02","entries":[{"id":"e-room","data":{"date":"2026-01-02","description":"Room night","kind":"charge","guestAccountId":"ga1","net":4600,"service":500,"tax":800,"total":5900}},{"id":"e-card","data":{"date":"2026-01-02","description":"Card payment","kind":"payment","guestAccountId":"ga1","net":5900,"service":0,"tax":0,"total":5900}}]}"##;
    let bill_mock = || {
        let mut mock = Mock::sample();
        mock.document = Some(Document {
            id: "doc1".to_owned(),
            property_id: "prop1".to_owned(),
            guest_account_id: "ga1".to_owned(),
            kind: "invoice".to_owned(),
            finance_id: Some("finance-1".to_owned()),
            snapshot_json: snapshot.to_owned(),
            created_at: 1_767_225_600_000,
        });
        mock
    };
    let port = |mock: Mock| -> Arc<dyn PmsPort> { Arc::new(mock) };
    let allowed = section_text(SnapshotEntryRecord, port(bill_mock()), "e-room", "doc1");
    assert!(allowed.contains("Room night"), "description missing:\n{allowed}");
    assert!(allowed.contains("charge"), "kind missing:\n{allowed}");
    assert!(allowed.contains("59.00 THB"), "total missing:\n{allowed}");
    assert!(allowed.contains("Document"), "document label missing:\n{allowed}");
    assert!(allowed.contains("doc1"), "document id missing:\n{allowed}");
    assert!(!allowed.contains("Card payment"), "sibling entry leaked:\n{allowed}");
    let wrong_entry = section_text(SnapshotEntryRecord, port(bill_mock()), "e9", "doc1");
    assert!(wrong_entry.contains("Entry not found"), "wrong entry not denied:\n{wrong_entry}");
    assert!(!wrong_entry.contains("Room night"), "wrong entry leaked:\n{wrong_entry}");
    let wrong_doc = section_text(SnapshotEntryRecord, port(bill_mock()), "e-room", "doc-other");
    assert!(wrong_doc.contains("Entry not found"), "wrong document not denied:\n{wrong_doc}");
    assert!(!wrong_doc.contains("Room night"), "wrong document leaked entry:\n{wrong_doc}");
    let empty = section_text(SnapshotEntryRecord, port(bill_mock()), "", "doc1");
    assert!(empty.contains("Entry not found"), "empty entry not cleared:\n{empty}");
    let mut denied = bill_mock();
    denied.fail = Some(PmsError::Forbidden);
    let refused = section_text(SnapshotEntryRecord, port(denied), "e-room", "doc1");
    assert!(refused.contains("Access denied"), "forbidden not denied:\n{refused}");
    assert!(!refused.contains("Room night"), "forbidden leaked entry:\n{refused}");
}

struct DocLatch {
    open: Mutex<bool>,
    wakers: Mutex<Vec<Waker>>,
}

struct DocWait {
    latch: Arc<DocLatch>,
}

impl DocLatch {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(false),
            wakers: Mutex::new(Vec::new()),
        })
    }

    fn wait(self: &Arc<Self>) -> DocWait {
        DocWait {
            latch: self.clone(),
        }
    }

    fn release(&self) {
        *self.open.lock().expect("doc latch") = true;
        let wakers = std::mem::take(&mut *self.wakers.lock().expect("doc latch"));
        for waker in wakers {
            waker.wake();
        }
    }
}

impl Future for DocWait {
    type Output = ();

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        if *self.latch.open.lock().expect("doc latch") {
            return Poll::Ready(());
        }
        self.latch
            .wakers
            .lock()
            .expect("doc latch")
            .push(cx.waker().clone());
        if *self.latch.open.lock().expect("doc latch") {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

struct DocCell {
    port: Arc<dyn PmsPort>,
    id: String,
}

#[derive(Clone)]
struct DocSwitchProps {
    current: Arc<Mutex<DocCell>>,
}

fn doc_switch_root(props: DocSwitchProps) -> Element {
    let cell = props.current.lock().expect("doc switch props");
    DocumentRecord(cell.port.clone(), "acme".to_owned(), cell.id.clone())
}

fn frame_text(dom: &mut VirtualDom) -> String {
    let mut out = String::new();
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        out.push_str(&mutation_text(&mutations));
        if done {
            break;
        }
    }
    out
}

#[test]
fn rendered_document_record_stale_id_switch_suppresses_prior_document() {
    let first: Arc<dyn PmsPort> = Arc::new(Mock::sample());
    let cell = Arc::new(Mutex::new(DocCell {
        port: first,
        id: "doc1".to_owned(),
    }));
    let mut dom = VirtualDom::new_with_props(
        doc_switch_root,
        DocSwitchProps {
            current: cell.clone(),
        },
    );
    let mut ready = mutation_text(&dom.rebuild_to_vec());
    ready.push_str(&frame_text(&mut dom));
    assert!(ready.contains("receipt"), "doc1 kind missing:\n{ready}");
    assert!(ready.contains("finance-1"), "doc1 finance missing:\n{ready}");
    assert!(ready.contains("journal-1"), "doc1 posting missing:\n{ready}");
    let latch = DocLatch::new();
    let mut second = Mock::sample();
    second.document = Some(Document {
        id: "doc2".to_owned(),
        property_id: "prop1".to_owned(),
        guest_account_id: "ga1".to_owned(),
        kind: "credit-note".to_owned(),
        finance_id: Some("finance-2".to_owned()),
        snapshot_json: r#"{"total":1500}"#.to_owned(),
        created_at: 1_767_225_600_000,
    });
    second.postings = Some(vec!["journal-2".to_owned()]);
    second.doc_latch = Some(latch.clone());
    let held_port: Arc<dyn PmsPort> = Arc::new(second);
    *cell.lock().expect("doc switch props") = DocCell {
        port: held_port,
        id: "doc2".to_owned(),
    };
    dom.mark_all_dirty();
    let _ = frame_text(&mut dom);
    let held_snapshot = mutation_text(&dom.rebuild_to_vec());
    assert!(!held_snapshot.contains("receipt"), "stale doc1 kind in snapshot:\n{held_snapshot}");
    assert!(!held_snapshot.contains("finance-1"), "stale doc1 finance in snapshot:\n{held_snapshot}");
    assert!(!held_snapshot.contains("journal-1"), "stale doc1 posting in snapshot:\n{held_snapshot}");
    assert!(!held_snapshot.contains("finance-2"), "doc2 arrived before release:\n{held_snapshot}");
    let held = frame_text(&mut dom);
    assert!(!held.contains("receipt"), "stale doc1 kind leaked:\n{held}");
    assert!(!held.contains("finance-1"), "stale doc1 finance leaked:\n{held}");
    assert!(!held.contains("journal-1"), "stale doc1 posting leaked:\n{held}");
    latch.release();
    let settled = frame_text(&mut dom);
    assert!(settled.contains("credit-note"), "doc2 kind missing:\n{settled}");
    assert!(settled.contains("finance-2"), "doc2 finance missing:\n{settled}");
    assert!(settled.contains("journal-2"), "doc2 posting missing:\n{settled}");
    assert!(!settled.contains("finance-1"), "stale doc1 finance survived:\n{settled}");
    assert!(!settled.contains("journal-1"), "stale doc1 posting survived:\n{settled}");
}

#[test]
fn rendered_refund_record_no_section_forbidden_and_counter_forbidden() {
    let denied_body = r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#;
    let render_refund = |port: Arc<dyn PmsPort>, id: &str| {
        render_text(VirtualDom::new_with_props(
            root_record,
            RecordProps {
                port,
                slug: "acme".to_owned(),
                id: id.to_owned(),
                screen: PmsRefundRecord,
            },
        ))
    };
    let denied_rec = Rec::new(403, denied_body);
    let booking = render_refund(Arc::new(http(denied_rec.clone())), "rf1");
    assert!(booking.contains("Access denied"), "booking forbidden not denied:\n{booking}");
    assert!(
        booking.contains("Your role cannot do this"),
        "booking forbidden reason missing:\n{booking}"
    );
    assert!(!booking.contains("Guest left early"), "booking forbidden leaked:\n{booking}");
    assert!(!booking.contains("Refund not found"), "booking forbidden masked as miss:\n{booking}");
    let list_body = r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1"},"context":{}}"#;
    let seq = SeqRec::new(
        vec![
            ("section=guest-accounts".to_owned(), ok(200, list_body)),
            (
                "kind=pms_counter_refund".to_owned(),
                ok(403, denied_body),
            ),
        ],
        Vec::new(),
    );
    let seq_log = seq.clone();
    let counter_port = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        seq,
    )
    .with_context(
        Context::new("co1", "asg1", 7, 3, None, None).expect("company context"),
    );
    let counter = render_refund(Arc::new(counter_port), "crf1");
    assert!(counter.contains("Access denied"), "counter forbidden not denied:\n{counter}");
    assert!(
        !counter.contains("Counter guest left early"),
        "counter forbidden leaked:\n{counter}"
    );
    assert!(!counter.contains("12.00 THB"), "counter forbidden amount leaked:\n{counter}");
    assert!(!counter.contains("Refund not found"), "counter forbidden masked as miss:\n{counter}");
    assert!(
        seq_log
            .calls()
            .iter()
            .any(|call| call.1.contains("kind=pms_counter_refund&id=crf1")),
        "counter fallback not fetched: {:?}",
        seq_log.calls()
    );
}

#[test]
fn rendered_front_today_branch_department_allow_deny_and_failure() {
    let north = front_choice("company:acme:north", "North", "north");
    let south = front_choice("company:acme:south", "South", "south");
    let locations = ["branches/main"];
    assert_eq!(
        front_access_decision(
            vec![north.clone(), south.clone()],
            Some("/acme/north/branches/main/today".to_owned()),
            &locations,
            false,
        ),
        erpx_pms_product_ui::screens::FrontAccess::Redirect(
            "/acme/north/branches/main/today".to_owned()
        )
    );
    assert_eq!(
        front_access_decision(
            vec![north.clone(), south.clone()],
            Some("/acme/north/branches/other/today".to_owned()),
            &locations,
            false,
        ),
        erpx_pms_product_ui::screens::FrontAccess::Picker(vec![north.clone(), south.clone()])
    );
    assert_eq!(
        front_access_decision(Vec::new(), None, &locations, false),
        erpx_pms_product_ui::screens::FrontAccess::Denied
    );
    assert_eq!(
        front_access_decision(
            vec![north],
            Some("/acme/north/branches/other/today".to_owned()),
            &locations,
            true,
        ),
        erpx_pms_product_ui::screens::FrontAccess::Redirect("/acme/north".to_owned())
    );
    let allowed = screen_text(Today, Mock::sample());
    assert!(allowed.contains("Today"), "today title missing:\n{allowed}");
    assert!(
        allowed.contains("Arrivals waiting"),
        "today arrivals missing:\n{allowed}"
    );
    assert!(
        allowed.contains("Rooms to prepare"),
        "today rooms tile missing:\n{allowed}"
    );
    assert!(
        allowed.contains("Guests in house"),
        "today guests missing:\n{allowed}"
    );
    let mut denied = Mock::sample();
    denied.fail = Some(PmsError::Forbidden);
    let forbidden = screen_text(Today, denied);
    assert!(
        forbidden.contains("Access denied"),
        "today forbidden not denied:\n{forbidden}"
    );
    assert!(
        !forbidden.contains("Arrivals waiting"),
        "today forbidden leaked arrivals:\n{forbidden}"
    );
    assert!(
        !forbidden.contains("Guests in house"),
        "today forbidden leaked guests:\n{forbidden}"
    );
    let mut expired = Mock::sample();
    expired.fail = Some(PmsError::Unauthorized);
    let anon = screen_text(Today, expired);
    assert!(
        anon.contains("your session has expired"),
        "today anon not sent to sign-in:\n{anon}"
    );
    assert!(
        !anon.contains("Arrivals waiting"),
        "today anon leaked arrivals:\n{anon}"
    );
}

#[test]
fn rendered_front_rooms_branch_allow_deny_and_failure() {
    let north = front_choice("company:acme:north", "North", "north");
    let locations = ["branches/main", "branches/main/departments/front"];
    assert_eq!(
        front_access_decision(
            vec![north.clone()],
            Some("/acme/north/branches/main/departments/front/rooms".to_owned()),
            &locations,
            false,
        ),
        erpx_pms_product_ui::screens::FrontAccess::Redirect(
            "/acme/north/branches/main/departments/front/rooms".to_owned()
        )
    );
    assert_eq!(
        front_access_decision(
            vec![north.clone()],
            Some("/acme/north/branches/other/rooms".to_owned()),
            &locations,
            false,
        ),
        erpx_pms_product_ui::screens::FrontAccess::Redirect("/acme/north".to_owned())
    );
    assert_eq!(
        front_access_decision(Vec::new(), None, &locations, false),
        erpx_pms_product_ui::screens::FrontAccess::Denied
    );
    let allowed = screen_text(RoomList, Mock::sample());
    assert!(allowed.contains("Rooms"), "rooms title missing:\n{allowed}");
    assert!(allowed.contains("101"), "room 101 missing:\n{allowed}");
    assert!(allowed.contains("102"), "room 102 missing:\n{allowed}");
    let mut denied = Mock::sample();
    denied.fail = Some(PmsError::Forbidden);
    let forbidden = screen_text(RoomList, denied);
    assert!(
        forbidden.contains("Access denied"),
        "rooms forbidden not denied:\n{forbidden}"
    );
    assert!(!forbidden.contains("101"), "rooms forbidden leaked 101:\n{forbidden}");
    assert!(!forbidden.contains("102"), "rooms forbidden leaked 102:\n{forbidden}");
    let mut expired = Mock::sample();
    expired.fail = Some(PmsError::Unauthorized);
    let anon = screen_text(RoomList, expired);
    assert!(
        anon.contains("your session has expired"),
        "rooms anon not sent to sign-in:\n{anon}"
    );
    assert!(!anon.contains("101"), "rooms anon leaked 101:\n{anon}");
}

#[test]
fn rendered_front_history_pms_denied_pos_owned() {
    for app in ["pms", "", "POS", "pos ", "erp", "history"] {
        assert!(!history_app_ok(app), "{app}");
        assert!(pms_history_denied(app), "{app}");
    }
    assert!(history_app_ok("pos"));
    assert!(pms_history_denied("pos"));
    let text = screen_text(History, Mock::sample());
    assert!(text.contains("History"), "history title missing:\n{text}");
    assert!(
        text.contains("may belong to another workspace"),
        "history not denied as pos-owned:\n{text}"
    );
    assert!(!text.contains("101"), "history leaked room:\n{text}");
    assert!(
        !text.contains("Arrivals waiting"),
        "history leaked today data:\n{text}"
    );
    assert!(!text.contains("Ada bill"), "history leaked account:\n{text}");
}

#[derive(Clone)]
struct GuestEntryProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    section: String,
}

fn guest_entry_root(props: GuestEntryProps) -> Element {
    GuestAccountRecordKindSection(
        props.port,
        props.slug,
        props.id,
        "pms_entry".to_owned(),
        props.section,
    )
}

fn guest_entry_text(port: Arc<dyn PmsPort>, slug: &str, id: &str, section: &str) -> String {
    render_text(VirtualDom::new_with_props(
        guest_entry_root,
        GuestEntryProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    ))
}

#[test]
fn rendered_guest_account_entry_overview_allow_wrong_id_forbidden_and_section() {
    assert!(guest_account_section_ok("overview"));
    for section in ["", "history", "entries", "Overview", " overview", "overview "] {
        assert!(!guest_account_section_ok(section), "{section}");
    }
    assert_eq!(
        guest_account_record_target("pms_entry"),
        Some(GuestAccountRecordTarget::Entry)
    );
    assert_eq!(
        guest_account_record_labels("pms_entry"),
        ("Guest account entry", "Entry not found")
    );
    let rec = Rec::new(200, &entry_detail_body());
    let allowed = guest_entry_text(Arc::new(http(rec.clone())), "acme", "e1", "overview");
    assert!(
        allowed.contains("Guest account entry"),
        "entry title missing:\n{allowed}"
    );
    assert!(allowed.contains("Minibar"), "entry description missing:\n{allowed}");
    assert!(allowed.contains("10.53 THB"), "entry total missing:\n{allowed}");
    assert!(
        !allowed.contains("Entry not found"),
        "allowed entry denied:\n{allowed}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=e1"
    );
    let rec = Rec::new(200, &entry_detail_body());
    let wrong_id = guest_entry_text(Arc::new(http(rec.clone())), "acme", "e9", "overview");
    assert!(
        wrong_id.contains("selected entry missing from PMS response"),
        "wrong entry id not denied:\n{wrong_id}"
    );
    assert!(!wrong_id.contains("Minibar"), "wrong entry id leaked:\n{wrong_id}");
    assert_eq!(rec.calls().len(), 1);
    assert!(rec.calls()[0].1.contains("view=detail&id=e9"), "{}", rec.calls()[0].1);
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    );
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant = guest_entry_text(Arc::new(northstar), "northstar", "e1", "overview");
    assert!(
        tenant.contains("Entry not found"),
        "wrong tenant entry not denied:\n{tenant}"
    );
    assert!(!tenant.contains("Minibar"), "wrong tenant entry leaked:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=detail&id=e1"
    );
    let denied_rec = Rec::new(403, r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#);
    let refused = guest_entry_text(Arc::new(http(denied_rec.clone())), "acme", "e1", "overview");
    assert!(
        refused.contains("Access denied"),
        "forbidden entry not denied:\n{refused}"
    );
    assert!(!refused.contains("Minibar"), "forbidden entry leaked:\n{refused}");
    for section in ["history", "", "Overview"] {
        let rec = Rec::new(200, &entry_detail_body());
        let gated = guest_entry_text(Arc::new(http(rec.clone())), "acme", "e1", section);
        assert!(
            gated.contains("Entry not found"),
            "section {section} not denied:\n{gated}"
        );
        assert!(
            !gated.contains("Minibar"),
            "section {section} leaked entry:\n{gated}"
        );
        assert!(rec.calls().is_empty(), "section {section} fetched:\n{gated}");
    }
    let rec = Rec::new(200, &entry_detail_body());
    let empty = guest_entry_text(Arc::new(http(rec.clone())), "acme", "", "overview");
    assert!(
        empty.contains("Entry not found"),
        "empty entry id not denied:\n{empty}"
    );
    assert!(rec.calls().is_empty(), "empty entry id fetched:\n{empty}");
}

use erpx_pms_product_ui::screens::{
    HousekeepingRecordSection, HousekeepingRecordTarget, ReservationsRecordSection,
    ReservationsRecordTarget, front_login_app_ok, housekeeping_record_labels,
    housekeeping_record_section_ok, housekeeping_record_target, pms_front_login_denied,
    reservations_record_labels, reservations_record_section_ok, reservations_record_target,
};

fn front_screen_port_text(
    screen: fn(Arc<dyn PmsPort>, String) -> Element,
    port: Arc<dyn PmsPort>,
    slug: &str,
) -> String {
    render_text(VirtualDom::new_with_props(
        root_screen,
        RootProps {
            port,
            slug: slug.to_owned(),
            screen,
        },
    ))
}

#[derive(Clone)]
struct KindSectionProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    kind: String,
    section: String,
}

fn hk_section_root(props: KindSectionProps) -> Element {
    HousekeepingRecordSection(props.port, props.slug, props.id, props.kind, props.section)
}

fn hk_section_text(
    port: Arc<dyn PmsPort>,
    slug: &str,
    id: &str,
    kind: &str,
    section: &str,
) -> String {
    render_text(VirtualDom::new_with_props(
        hk_section_root,
        KindSectionProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            kind: kind.to_owned(),
            section: section.to_owned(),
        },
    ))
}

fn reservations_section_root(props: KindSectionProps) -> Element {
    ReservationsRecordSection(props.port, props.slug, props.id, props.kind, props.section)
}

fn reservations_section_text(
    port: Arc<dyn PmsPort>,
    slug: &str,
    id: &str,
    kind: &str,
    section: &str,
) -> String {
    render_text(VirtualDom::new_with_props(
        reservations_section_root,
        KindSectionProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            kind: kind.to_owned(),
            section: section.to_owned(),
        },
    ))
}

#[test]
fn rendered_front_cashier_allow_deny_failure() {
    assert!(front_login_app_ok("pms"));
    assert!(!front_login_app_ok("pos"));
    assert!(!front_login_app_ok(""));
    assert!(pms_front_login_denied("pos"));
    assert!(!pms_front_login_denied("pms"));
    let allowed = screen_text(Cashier, Mock::sample());
    assert!(allowed.contains("Cashier shifts"), "title missing:\n{allowed}");
    assert!(allowed.contains("Morning shift"), "shift missing:\n{allowed}");
    assert!(allowed.contains("125.00 THB"), "shift cash missing:\n{allowed}");
    let mut denied_mock = Mock::sample();
    denied_mock.fail = Some(PmsError::Forbidden);
    let denied = screen_text(Cashier, denied_mock);
    assert!(denied.contains("Access denied"), "deny missing:\n{denied}");
    assert!(!denied.contains("Morning shift"), "deny leaked shift:\n{denied}");
    let mut anon = Mock::sample();
    anon.fail = Some(PmsError::Unauthorized);
    let expired = screen_text(Cashier, anon);
    assert!(
        expired.contains("your session has expired"),
        "anon missing:\n{expired}"
    );
    assert!(
        !expired.contains("Morning shift"),
        "anon leaked shift:\n{expired}"
    );
    let rec = Rec::new(403, r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#);
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant = front_screen_port_text(Cashier, Arc::new(northstar), "northstar");
    assert!(tenant.contains("Access denied"), "tenant deny missing:\n{tenant}");
    assert!(!tenant.contains("Morning shift"), "tenant leaked shift:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=list&section=cashier"
    );
}

#[test]
fn rendered_front_holding_reservations_allow_deny_failure() {
    assert!(front_login_app_ok("pms"));
    assert!(!front_login_app_ok("erp"));
    assert!(pms_front_login_denied("erp"));
    let allowed = screen_text(Reservations, Mock::sample());
    assert!(allowed.contains("Reservations"), "title missing:\n{allowed}");
    assert!(allowed.contains("R-1"), "reservation missing:\n{allowed}");
    let mut denied_mock = Mock::sample();
    denied_mock.fail = Some(PmsError::Forbidden);
    let denied = screen_text(Reservations, denied_mock);
    assert!(denied.contains("Access denied"), "deny missing:\n{denied}");
    assert!(!denied.contains("R-1"), "deny leaked reservation:\n{denied}");
    let mut anon = Mock::sample();
    anon.fail = Some(PmsError::Unauthorized);
    let expired = screen_text(Reservations, anon);
    assert!(
        expired.contains("your session has expired"),
        "anon missing:\n{expired}"
    );
    assert!(
        !expired.contains("R-1"),
        "anon leaked reservation:\n{expired}"
    );
    let mut unknown = Mock::sample();
    unknown.fail = Some(PmsError::NotFound);
    let missing = screen_text(Reservations, unknown);
    assert!(
        missing.contains("That record was not found."),
        "unknown missing:\n{missing}"
    );
    assert!(!missing.contains("R-1"), "unknown leaked reservation:\n{missing}");
    let rec = Rec::new(403, r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#);
    let northstar = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let tenant = front_screen_port_text(Reservations, Arc::new(northstar), "northstar");
    assert!(tenant.contains("Access denied"), "tenant deny missing:\n{tenant}");
    assert!(!tenant.contains("R-1"), "tenant leaked reservation:\n{tenant}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=list&section=reservations"
    );
}

#[test]
fn rendered_approvals_hotel_sources_overview_allow_deny_failure() {
    use erpx_pms_product_ui::port::{CashierRecordTarget, can_financial, cashier_record_target};
    assert_eq!(
        cashier_record_target("pms", "pms_hotel_sources", "overview"),
        Ok(CashierRecordTarget::HotelSources)
    );
    assert_eq!(
        cashier_record_target("pos", "pms_hotel_sources", "overview"),
        Err(PmsError::NotFound)
    );
    assert_eq!(
        cashier_record_target("pms", "pms_hotel_sources", "history"),
        Err(PmsError::NotFound)
    );
    assert_eq!(
        cashier_record_target("pms", "bogus", "overview"),
        Err(PmsError::NotFound)
    );
    assert!(can_financial(&["pms.cashier".to_owned()]));
    assert!(can_financial(&["pms.reports".to_owned()]));
    assert!(!can_financial(&["pms.read".to_owned()]));
    assert!(!can_financial(&["pms.frontdesk".to_owned()]));
    assert!(!can_financial(&[]));
    assert!(reservations_record_section_ok("overview"));
    for section in ["", "history", "Overview", " overview", "overview "] {
        assert!(!reservations_record_section_ok(section), "{section}");
    }
    assert_eq!(
        reservations_record_target("pms_hotel_sources"),
        Some(ReservationsRecordTarget::HotelSources)
    );
    assert_eq!(
        reservations_record_labels("pms_hotel_sources"),
        ("Hotel sources", "Hotel sources not found")
    );
    let allowed = reservations_section_text(
        Arc::new(Mock::sample()),
        "acme",
        "src1",
        "pms_hotel_sources",
        "overview",
    );
    assert!(allowed.contains("Reservations"), "title missing:\n{allowed}");
    assert!(allowed.contains("R-1"), "reservation missing:\n{allowed}");
    assert!(
        !allowed.contains("Hotel sources not found"),
        "allowed denied:\n{allowed}"
    );
    for section in ["history", ""] {
        let rec = Rec::new(200, "{}");
        let gated = reservations_section_text(
            Arc::new(http(rec.clone())),
            "acme",
            "src1",
            "pms_hotel_sources",
            section,
        );
        assert!(
            gated.contains("Hotel sources not found"),
            "section {section} not denied:\n{gated}"
        );
        assert!(!gated.contains("R-1"), "section {section} leaked:\n{gated}");
        assert!(rec.calls().is_empty(), "section {section} fetched:\n{gated}");
    }
    let rec = Rec::new(200, "{}");
    let bogus = reservations_section_text(
        Arc::new(http(rec.clone())),
        "acme",
        "src1",
        "bogus",
        "overview",
    );
    assert!(bogus.contains("Record not found"), "bogus kind:\n{bogus}");
    assert!(rec.calls().is_empty(), "bogus kind fetched:\n{bogus}");
    let empty = reservations_section_text(
        Arc::new(Mock::sample()),
        "acme",
        "",
        "pms_hotel_sources",
        "overview",
    );
    assert!(
        empty.contains("Hotel sources not found"),
        "empty id not denied:\n{empty}"
    );
    assert!(!empty.contains("R-1"), "empty id leaked:\n{empty}");
}

#[test]
fn rendered_front_housekeeping_record_overview_allow_deny_failure() {
    assert!(housekeeping_record_section_ok("overview"));
    for section in ["", "history", "Overview", " overview", "overview "] {
        assert!(!housekeeping_record_section_ok(section), "{section}");
    }
    assert_eq!(
        housekeeping_record_target("pms_record"),
        Some(HousekeepingRecordTarget::Task)
    );
    assert_eq!(
        housekeeping_record_target("pms_entry"),
        Some(HousekeepingRecordTarget::Entry)
    );
    assert_eq!(
        housekeeping_record_target("pms_hotel_record"),
        Some(HousekeepingRecordTarget::HotelRecord)
    );
    assert_eq!(
        housekeeping_record_target("pms_hotel_sources"),
        Some(HousekeepingRecordTarget::HotelSources)
    );
    assert_eq!(housekeeping_record_target("bogus"), None);
    assert_eq!(
        housekeeping_record_labels("pms_hotel_record"),
        ("Hotel setup", "Hotel not found")
    );
    assert_eq!(
        housekeeping_record_labels("pms_entry"),
        ("Guest account entry", "Entry not found")
    );
    assert_eq!(
        housekeeping_record_labels("pms_record"),
        ("Housekeeping task", "Task not found")
    );
    assert_eq!(
        housekeeping_record_labels("pms_hotel_sources"),
        ("Hotel sources", "Hotel sources not found")
    );
    let allowed = hk_section_text(
        Arc::new(Mock::sample()),
        "acme",
        "t1",
        "pms_record",
        "overview",
    );
    assert!(allowed.contains("Bathroom"), "task detail missing:\n{allowed}");
    assert!(
        allowed.contains("Housekeeping actions"),
        "task actions missing:\n{allowed}"
    );
    assert!(!allowed.contains("Access denied"), "allowed denied:\n{allowed}");
    assert!(!allowed.contains("Task not found"), "allowed masked:\n{allowed}");
    let rec = Rec::new(200, &entry_detail_body());
    let entry = hk_section_text(Arc::new(http(rec.clone())), "acme", "e1", "pms_entry", "overview");
    assert!(
        entry.contains("Guest account entry"),
        "entry title missing:\n{entry}"
    );
    assert!(entry.contains("Minibar"), "entry detail missing:\n{entry}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=e1"
    );
    let hotel = hk_section_text(
        Arc::new(Mock::sample()),
        "acme",
        "prop1",
        "pms_hotel_record",
        "overview",
    );
    assert!(hotel.contains("Hotel setup"), "hotel title missing:\n{hotel}");
    assert!(hotel.contains("Seaside Hotel"), "hotel missing:\n{hotel}");
    let sources = hk_section_text(
        Arc::new(Mock::sample()),
        "acme",
        "t1",
        "pms_hotel_sources",
        "overview",
    );
    assert!(sources.contains("Housekeeping"), "sources board missing:\n{sources}");
    assert!(
        sources.contains("Room 101 · After check-out"),
        "sources task row missing:\n{sources}"
    );
    assert!(
        !sources.contains("Hotel sources not found"),
        "sources masked:\n{sources}"
    );
    assert!(!sources.contains("Task not found"), "sources task-masked:\n{sources}");
    for kind in ["", "PMS_HOTEL_SOURCES", " pms_hotel_sources", "pms_hotel_sources "] {
        assert_eq!(housekeeping_record_target(kind), None, "{kind}");
    }
    let empty_sources = hk_section_text(
        Arc::new(Mock::sample()),
        "acme",
        "",
        "pms_hotel_sources",
        "overview",
    );
    assert!(
        empty_sources.contains("Hotel sources not found"),
        "empty sources id:\n{empty_sources}"
    );
    assert!(
        !empty_sources.contains("Room 101 · After check-out"),
        "empty sources id leaked:\n{empty_sources}"
    );
    for section in ["history", ""] {
        let rec = Rec::new(200, "{}");
        let gated = hk_section_text(
            Arc::new(http(rec.clone())),
            "acme",
            "t1",
            "pms_hotel_sources",
            section,
        );
        assert!(
            gated.contains("Hotel sources not found"),
            "sources section {section}:\n{gated}"
        );
        assert!(
            !gated.contains("Room 101 · After check-out"),
            "sources section {section} leaked:\n{gated}"
        );
        assert!(
            rec.calls().is_empty(),
            "sources section {section} fetched:\n{gated}"
        );
    }
    let mut sources_denied_mock = Mock::sample();
    sources_denied_mock.hk_permissions = vec!["pms.read".to_owned()];
    let sources_denied = hk_section_text(
        Arc::new(sources_denied_mock),
        "acme",
        "t1",
        "pms_hotel_sources",
        "overview",
    );
    assert!(
        sources_denied.contains("Access denied"),
        "sources deny missing:\n{sources_denied}"
    );
    assert!(
        !sources_denied.contains("Room 101 · After check-out"),
        "sources deny leaked:\n{sources_denied}"
    );
    assert!(
        !sources_denied.contains("Find housekeeping work"),
        "sources deny leaked find:\n{sources_denied}"
    );
    let mut denied_mock = Mock::sample();
    denied_mock.hk_permissions = vec!["pms.read".to_owned()];
    let denied = hk_section_text(
        Arc::new(denied_mock),
        "acme",
        "t1",
        "pms_record",
        "overview",
    );
    assert!(denied.contains("Access denied"), "deny missing:\n{denied}");
    assert!(!denied.contains("Bathroom"), "deny leaked task:\n{denied}");
    let mut anon = Mock::sample();
    anon.fail = Some(PmsError::Unauthorized);
    let expired = hk_section_text(Arc::new(anon), "acme", "t1", "pms_record", "overview");
    assert!(
        expired.contains("your session has expired"),
        "anon missing:\n{expired}"
    );
    assert!(!expired.contains("Bathroom"), "anon leaked task:\n{expired}");
    let empty = hk_section_text(
        Arc::new(Mock::sample()),
        "acme",
        "",
        "pms_record",
        "overview",
    );
    assert!(empty.contains("Task not found"), "empty id:\n{empty}");
    assert!(!empty.contains("Bathroom"), "empty id leaked:\n{empty}");
    for (id, kind, section) in [
        ("t1", "bogus", "overview"),
        ("t1", "pms_record", "history"),
    ] {
        let rec = Rec::new(200, &entry_detail_body());
        let gated = hk_section_text(Arc::new(http(rec.clone())), "acme", id, kind, section);
        assert!(
            gated.contains("Task not found"),
            "kind {kind} section {section} not denied:\n{gated}"
        );
        assert!(
            !gated.contains("Bathroom"),
            "kind {kind} section {section} leaked:\n{gated}"
        );
        assert!(
            rec.calls().is_empty(),
            "kind {kind} section {section} fetched:\n{gated}"
        );
    }
}

#[test]
fn rendered_night_audit_denied_without_audit_permission() {
    let mut denied_mock = Mock::sample();
    denied_mock.night_permissions = vec!["pms.read".to_owned()];
    let page = run(denied_mock.list_night_audits(None)).expect("nights");
    assert!(!can_view_night_audit(&page));
    assert_eq!(pick_night(&page, "n1"), Pick::Show("n1".to_owned()));
    assert_eq!(pick_night(&page, "gone"), Pick::Missing("gone".to_owned()));
    let allowed_page = run(Mock::sample().list_night_audits(None)).expect("nights");
    assert!(can_view_night_audit(&allowed_page));
    let denied = screen_text(NightAudit, denied_mock);
    assert!(denied.contains("Access denied"), "deny missing:\n{denied}");
    assert!(!denied.contains("2025-12-31"), "deny leaked night:\n{denied}");
    assert!(!denied.contains("Completed"), "deny leaked state:\n{denied}");
}

#[test]
fn linen_issue_hint_charged_first_and_excess_once() {
    assert_eq!(
        movement_stock_hint("linen.receive"),
        "Adds clean linen. No warehouse stock is deducted on receipt."
    );
    assert_eq!(
        movement_stock_hint("linen.issue"),
        "Already-charged clean linen is used first, including legacy and recycled units. Only the excess above that deducts warehouse stock once, from fresh units."
    );
    assert_eq!(movement_stock_hint("linen.return"), "Does not deduct warehouse stock.");
    assert_eq!(movement_stock_hint("linen.wash"), "Does not deduct warehouse stock.");
    assert_eq!(movement_stock_hint("linen.clean"), "Does not deduct warehouse stock.");
    assert_eq!(movement_stock_hint("linen.loss"), "Does not deduct warehouse stock.");
    assert_eq!(movement_stock_hint("minibar.charge"), "");
    assert_eq!(movement_stock_hint("supply.consume"), "");
    assert!(!movement_stock_hint("linen.issue").contains("Moves clean linen to issued and deducts"));
    assert_eq!(movement_label("linen.receive"), "Linen received");
    assert_eq!(movement_label("linen.issue"), "Linen issued");
    assert_eq!(movement_label("linen.return"), "Linen returned");
    assert_eq!(movement_label("linen.wash"), "Linen to laundry");
    assert_eq!(movement_label("linen.clean"), "Linen cleaned");
    assert_eq!(movement_label("linen.loss"), "Linen lost");
    let receive = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "i2",
            SectionAction::LinenReceive {
                item_id: "i2".to_owned(),
                quantity: 3,
                room_id: String::new(),
                guest_account_id: String::new(),
                reason: String::new(),
            },
        ),
    )
    .expect("linen receive");
    assert_eq!(receive["operation"], "linen.receive");
    assert_eq!(receive["input"]["quantity"], 3);
    let charged_only = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent("i2", movement_action("i2", 3)),
    )
    .expect("linen issue within already-charged clean");
    assert_eq!(charged_only["operation"], "linen.issue");
    assert_eq!(charged_only["input"]["quantity"], 3);
    let mixed = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent("i2", movement_action("i2", 7)),
    )
    .expect("linen issue above already-charged clean");
    assert_eq!(mixed["operation"], "linen.issue");
    assert_eq!(mixed["input"]["quantity"], 7);
    assert!(!can_stock_move(&["pms.read".to_owned()], "open"));
    assert!(!can_stock_move(&["pms.housekeeping".to_owned()], "setup"));
    assert!(!can_stock_move(&["pms.cashier".to_owned()], "open"));
    assert!(can_stock_move(&["pms.housekeeping".to_owned()], "open"));
}
