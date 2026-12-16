use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pms_server::public::pms_http::{
    PmsWorkspaceChoicesKind, PmsWorkspaceListSection, PmsWorkspaceSelection, PmsWorkspaceView,
};
use erpx_pms_server::public::pms_workspace::{
    EmptyPmsWorkspaceCrossOwner, OPERATIONS, PmsOperationsPage, PmsWorkspaceCommandDisposition,
    PmsWorkspaceCommandLoader, PmsWorkspaceRepository, choices_gate, classify, gates,
    ledger_totals, permission, plus_days, pms_workspace, redact_workspace_meta, resolve_list_range,
    section_kind, visible_workspace_records,
};
use erpx_pms_server::public::room_board::{
    PmsBoardActor, PmsBoardEntitlement, PmsBoardEntitlementPort, PmsBoardFuture, PmsBoardSetup,
    PmsListMeta, PmsPropertyRow, PmsRecord, PmsStaff, PmsStaffDirectory,
};
use serde_json::json;
use std::collections::BTreeSet;

fn actor(perms: &[&str]) -> PmsBoardActor {
    PmsBoardActor {
        user_id: "u1".into(),
        company_id: "c1".into(),
        branch_id: None,
        department_id: None,
        permissions: perms.iter().map(|v| (*v).to_owned()).collect(),
        modules: vec!["pms".into()],
        expires_at: i64::MAX,
    }
}

fn property(company: &str) -> PmsPropertyRow {
    PmsPropertyRow {
        id: "prop1".into(),
        company_id: company.into(),
        branch_id: "b1".into(),
        name: "Hotel".into(),
        business_date: "2026-03-15".into(),
        state: "open".into(),
        config_json: json!({
            "chartId": "ch1", "currency": "THB", "minorUnit": 2,
            "approvedBy": "fin1",
            "accounts": {"receivable": "r1", "advance": "a1", "deposit": "d1", "bank": "bank1"}
        })
        .to_string(),
        version: 1,
    }
}

fn rec(id: &str, kind: &str, data: serde_json::Value) -> PmsRecord {
    PmsRecord {
        id: id.into(),
        kind: kind.into(),
        version: 1,
        updated_at: 1,
        data,
    }
}

fn list_selection(section: PmsWorkspaceListSection) -> PmsWorkspaceSelection {
    PmsWorkspaceSelection {
        view: PmsWorkspaceView::List {
            section,
            from: None,
            to: None,
            page: 0,
            q: String::new(),
            status: String::new(),
            building: String::new(),
            floor: String::new(),
            type_id: None,
            selected_id: None,
        },
        ..Default::default()
    }
}

fn with_list(
    section: PmsWorkspaceListSection,
    mutate: impl FnOnce(&mut PmsWorkspaceSelection),
) -> PmsWorkspaceSelection {
    let mut selection = list_selection(section);
    mutate(&mut selection);
    selection
}

#[test]
fn section_parse_roundtrip_and_native_elsewhere_refusal() {
    for section in [
        "reservations",
        "guest-accounts",
        "cashier",
        "inventory",
        "guests",
        "night-audit",
    ] {
        assert!(!PmsWorkspaceListSection::is_native_elsewhere(section));
        assert_eq!(
            PmsWorkspaceListSection::parse(section).map(|s| s.as_str()),
            Some(section)
        );
    }
    for section in ["rooms", "housekeeping", "front-desk"] {
        assert!(PmsWorkspaceListSection::is_native_elsewhere(section));
        assert_eq!(PmsWorkspaceListSection::parse(section), None, "{section}");
    }
    for bogus in [
        "",
        "Rooms",
        "rooms ",
        " reservations",
        "front_desk",
        "unknown",
    ] {
        assert_eq!(PmsWorkspaceListSection::parse(bogus), None, "{bogus:?}");
        assert!(!PmsWorkspaceListSection::is_native_elsewhere(bogus));
    }
}

#[test]
fn choices_kind_parse_is_exact() {
    assert_eq!(
        PmsWorkspaceChoicesKind::parse("guest").map(|k| k.as_str()),
        Some("guest")
    );
    assert_eq!(
        PmsWorkspaceChoicesKind::parse("block").map(|k| k.as_str()),
        Some("block")
    );
    for bogus in ["", "Guest", "guests", "blocks", " guest"] {
        assert_eq!(PmsWorkspaceChoicesKind::parse(bogus), None, "{bogus:?}");
    }
}

#[test]
fn calendar_and_detail_validation_bounds() {
    let ok = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Calendar {
            from: "2026-01-01".into(),
            to: "2026-04-04".into(),
        },
        ..Default::default()
    };
    ok.validate().expect("93 day calendar");
    for (from, to) in [
        ("2026-01-01", "2026-01-01"),
        ("2026-01-02", "2026-01-01"),
        ("2026-01-01", "2026-04-05"),
        ("2026-02-30", "2026-03-01"),
        ("", "2026-03-01"),
    ] {
        let selection = PmsWorkspaceSelection {
            view: PmsWorkspaceView::Calendar {
                from: from.into(),
                to: to.into(),
            },
            ..Default::default()
        };
        assert_eq!(
            selection.validate().expect_err("bad calendar").code,
            "PMS_WORKSPACE_RANGE_INVALID",
            "{from}..{to}"
        );
    }
    let detail = |id: &str| PmsWorkspaceSelection {
        view: PmsWorkspaceView::Detail { id: id.into() },
        ..Default::default()
    };
    detail(&"x".repeat(128)).validate().expect("128 ids");
    detail("   ").validate().expect("ids are untrimmed");
    for bad in [String::new(), "x".repeat(129)] {
        assert_eq!(
            detail(&bad).validate().expect_err("bad id").code,
            "PMS_WORKSPACE_REQUEST_INVALID"
        );
    }
    let mut long_property = PmsWorkspaceSelection::default();
    long_property.property_id = Some("x".repeat(201));
    assert_eq!(
        long_property.validate().expect_err("long property").code,
        "PMS_WORKSPACE_REQUEST_INVALID"
    );
    let mut edge_property = PmsWorkspaceSelection::default();
    edge_property.property_id = Some("x".repeat(200));
    edge_property.validate().expect("200 property scalars");
}

#[test]
fn list_validation_bounds_status_and_ranges() {
    let section = PmsWorkspaceListSection::Reservations;
    list_selection(section).validate().expect("empty list");
    let set = |selection: &mut PmsWorkspaceSelection, f: &dyn Fn(&mut PmsWorkspaceView)| {
        if let PmsWorkspaceView::List { .. } = &mut selection.view {
            f(&mut selection.view);
        }
    };
    let bad_page = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { page, .. } = view {
                *page = 10_001;
            }
        })
    });
    assert_eq!(
        bad_page.validate().expect_err("page").code,
        "PMS_WORKSPACE_REQUEST_INVALID"
    );
    let edge_page = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { page, .. } = view {
                *page = 10_000;
            }
        })
    });
    edge_page.validate().expect("page edge");
    for wanted in ["occupied", "IN_HOUSE", " in_house"] {
        let bad = with_list(section, |s| {
            set(s, &|view| {
                if let PmsWorkspaceView::List { status, .. } = view {
                    *status = wanted.to_owned();
                }
            })
        });
        assert_eq!(
            bad.validate().expect_err("status").code,
            "PMS_WORKSPACE_REQUEST_INVALID",
            "{wanted:?}"
        );
    }
    let long_building = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { building, .. } = view {
                *building = "b".repeat(121);
            }
        })
    });
    assert!(long_building.validate().is_err());
    let padded_building = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { building, .. } = view {
                *building = format!("  {}  ", "b".repeat(120));
            }
        })
    });
    padded_building.validate().expect("trimmed building");
    let long_floor = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { floor, .. } = view {
                *floor = "f".repeat(41);
            }
        })
    });
    assert!(long_floor.validate().is_err());
    let empty_type = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { type_id, .. } = view {
                *type_id = Some(String::new());
            }
        })
    });
    assert!(empty_type.validate().is_err());
    let equal_range = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { from, to, .. } = view {
                *from = Some("2026-03-01".into());
                *to = Some("2026-03-01".into());
            }
        })
    });
    equal_range.validate().expect("list allows equal dates");
    let reversed = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { from, to, .. } = view {
                *from = Some("2026-03-02".into());
                *to = Some("2026-03-01".into());
            }
        })
    });
    assert_eq!(
        reversed.validate().expect_err("reversed").code,
        "PMS_WORKSPACE_RANGE_INVALID"
    );
    let bad_single = with_list(section, |s| {
        set(s, &|view| {
            if let PmsWorkspaceView::List { from, .. } = view {
                *from = Some("2026-02-30".into());
            }
        })
    });
    assert_eq!(
        bad_single.validate().expect_err("single").code,
        "PMS_WORKSPACE_RANGE_INVALID"
    );
}

#[test]
fn normalize_trims_only_retained_text_fields() {
    let mut choices = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Choices {
            kind: PmsWorkspaceChoicesKind::Guest,
            q: "  alpha  ".into(),
            selected_id: Some("  sel  ".into()),
        },
        ..Default::default()
    };
    choices.normalize();
    match &choices.view {
        PmsWorkspaceView::Choices { q, selected_id, .. } => {
            assert_eq!(q, "alpha");
            assert_eq!(selected_id.as_deref(), Some("  sel  "));
        }
        other => panic!("choices view expected: {other:?}"),
    }
    let mut list = with_list(PmsWorkspaceListSection::Guests, |s| {
        if let PmsWorkspaceView::List {
            q,
            building,
            floor,
            status,
            ..
        } = &mut s.view
        {
            *q = "  search ".into();
            *building = " Main ".into();
            *floor = " 1 ".into();
            *status = " dirty ".into();
        }
    });
    list.normalize();
    match &list.view {
        PmsWorkspaceView::List {
            q,
            building,
            floor,
            status,
            ..
        } => {
            assert_eq!(
                (q.as_str(), building.as_str(), floor.as_str()),
                ("search", "Main", "1")
            );
            assert_eq!(status, " dirty ");
        }
        other => panic!("list view expected: {other:?}"),
    }
    assert!(list.validate().is_err());
    let overlong_q = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Choices {
            kind: PmsWorkspaceChoicesKind::Guest,
            q: format!("  {}  ", "x".repeat(201)),
            selected_id: None,
        },
        ..Default::default()
    };
    assert_eq!(
        overlong_q.validate().expect_err("q").code,
        "PMS_WORKSPACE_REQUEST_INVALID"
    );
    let empty_selected = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Choices {
            kind: PmsWorkspaceChoicesKind::Block,
            q: "alpha".into(),
            selected_id: Some(String::new()),
        },
        ..Default::default()
    };
    assert!(empty_selected.validate().is_err());
}

#[test]
fn day_controls_requested_only_complete_and_night_audit() {
    let mut flags = [
        PmsWorkspaceSelection::default(),
        list_selection(PmsWorkspaceListSection::NightAudit),
        list_selection(PmsWorkspaceListSection::Cashier),
        PmsWorkspaceSelection {
            view: PmsWorkspaceView::Setup,
            ..Default::default()
        },
    ];
    for selection in &mut flags {
        selection.day_controls = true;
    }
    assert!(flags[0].day_controls_requested());
    assert!(flags[1].day_controls_requested());
    assert!(!flags[2].day_controls_requested());
    assert!(!flags[3].day_controls_requested());
    assert!(!PmsWorkspaceSelection::default().day_controls_requested());
}

#[test]
fn gates_fail_closed_without_property_or_permissions() {
    let reader = actor(&["pms.read"]);
    let complete = PmsWorkspaceSelection {
        day_controls: true,
        ..Default::default()
    };
    let gate = gates(&reader, &complete, true);
    assert!(gate.staff);
    assert!(!gate.configuration && !gate.accounting && !gate.branches);
    assert!(!gate.parties && !gate.products && !gate.warehouses);
    assert!(!gate.documents && !gate.ledger && !gate.control_balances);
    assert!(!gate.transfer_requests && !gate.charge_corrections);
    assert!(!gate.booking_delivery && !gate.stripe_connection);
    assert!(!gate.stripe_payments && !gate.counter_refunds);
    assert!(!gate.booking_refunds && !gate.transfer_bank_evidence);
    assert!(!gate.day_controls);
    let full = actor(&[
        "pms.read",
        "pms.configure",
        "pms.cashier",
        "pms.reports",
        "pms.audit",
    ]);
    let no_property = gates(&full, &complete, false);
    assert!(!no_property.documents && !no_property.ledger);
    assert!(!no_property.transfer_requests && !no_property.booking_delivery);
    assert!(!no_property.stripe_payments && !no_property.day_controls);
    assert!(!no_property.counter_refunds && !no_property.booking_refunds);
    let report = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Report,
        ..Default::default()
    };
    let report_gate = gates(&full, &report, false);
    assert!(!report_gate.ledger && !report_gate.control_balances);
    assert!(report_gate.parties);
}

#[test]
fn choices_gate_negative_and_positive_permissions() {
    let reader = actor(&["pms.read"]);
    for kind in [
        PmsWorkspaceChoicesKind::Guest,
        PmsWorkspaceChoicesKind::Block,
    ] {
        let error = choices_gate(&reader, kind).expect_err("reader denied");
        assert_eq!(error.code, "PMS_CHOICES_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }
    let desk = actor(&["pms.read", "pms.frontdesk"]);
    choices_gate(&desk, PmsWorkspaceChoicesKind::Guest).expect("desk guest");
    assert!(choices_gate(&desk, PmsWorkspaceChoicesKind::Block).is_err());
    let reports = actor(&["pms.read", "pms.reports"]);
    assert!(choices_gate(&reports, PmsWorkspaceChoicesKind::Guest).is_err());
    let reservations = actor(&["pms.read", "pms.reservations"]);
    choices_gate(&reservations, PmsWorkspaceChoicesKind::Guest).expect("reservations guest");
    choices_gate(&reservations, PmsWorkspaceChoicesKind::Block).expect("reservations block");
}

#[test]
fn resolve_list_range_defaults_edges_and_rejections() {
    let (from, to) = resolve_list_range("2026-03-15", None, None).expect("defaults");
    assert_eq!((from.as_str(), to.as_str()), ("2026-02-13", "2026-05-14"));
    let (from, to) = resolve_list_range("2026-03-15", Some("2026-01-01"), None).expect("from only");
    assert_eq!((from.as_str(), to.as_str()), ("2026-01-01", "2026-04-01"));
    let (from, to) =
        resolve_list_range("2026-03-15", Some("2026-03-01"), Some("2026-03-01")).expect("equal");
    assert_eq!((from.as_str(), to.as_str()), ("2026-03-01", "2026-03-01"));
    for (bd, from, to) in [
        ("2026-03-15", Some("2026-01-01"), Some("2026-04-05")),
        ("2026-03-15", Some("2026-03-16"), Some("2026-03-15")),
        ("2026-03-15", None, Some("2026-01-01")),
        ("not-a-date", None, None),
        ("2026-03-15", Some("2026-02-30"), None),
    ] {
        assert_eq!(
            resolve_list_range(bd, from, to).expect_err("range").code,
            "PMS_WORKSPACE_RANGE_INVALID",
            "{bd} {from:?} {to:?}"
        );
    }
}

#[test]
fn section_kind_and_plus_days() {
    assert_eq!(
        section_kind(PmsWorkspaceListSection::Reservations),
        "reservation"
    );
    assert_eq!(
        section_kind(PmsWorkspaceListSection::GuestAccounts),
        "guest_account"
    );
    assert_eq!(section_kind(PmsWorkspaceListSection::Cashier), "shift");
    assert_eq!(section_kind(PmsWorkspaceListSection::Inventory), "item");
    assert_eq!(section_kind(PmsWorkspaceListSection::Guests), "guest");
    assert_eq!(section_kind(PmsWorkspaceListSection::NightAudit), "night");
    assert_eq!(plus_days("2026-01-31", 1).as_deref(), Some("2026-02-01"));
    assert_eq!(plus_days("2026-03-01", -1).as_deref(), Some("2026-02-28"));
    assert_eq!(plus_days("2024-03-01", -1).as_deref(), Some("2024-02-29"));
    assert_eq!(plus_days("2026-02-30", 1), None);
    assert_eq!(plus_days("", 1), None);
}

#[test]
fn visible_workspace_records_redacts_by_permission() {
    let rows = vec![
        rec("g1", "guest", json!({})),
        rec("e1", "entry", json!({})),
        rec(
            "ga1",
            "guest_account",
            json!({"due": 9, "advance": 8, "advanceTax": 7, "deposit": 6}),
        ),
        rec("r1", "rate", json!({})),
        rec("i1", "item", json!({"price": 500})),
        rec("b1", "block", json!({"kind": "group"})),
        rec("b2", "block", json!({"kind": "maintenance"})),
        rec(
            "s1",
            "stay",
            json!({"prices": [1], "upgrades": [2], "bookingPolicy": {"x": 1}}),
        ),
    ];
    let reader = actor(&["pms.read"]);
    let visible = visible_workspace_records(&reader, rows.clone()).expect("reader visible");
    assert_eq!(
        visible.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(),
        ["item", "block", "stay"]
    );
    assert_eq!(visible[0].data["price"], json!(0));
    assert_eq!(visible[2].data["prices"], json!([]));
    assert!(visible[2].data.get("upgrades").is_none());
    assert!(visible[2].data.get("bookingPolicy").is_none());
    let desk = actor(&["pms.read", "pms.frontdesk"]);
    let visible = visible_workspace_records(&desk, rows.clone()).expect("desk visible");
    let kinds: Vec<&str> = visible.iter().map(|r| r.kind.as_str()).collect();
    assert!(kinds.contains(&"guest_account") && kinds.contains(&"guest"));
    assert!(!kinds.contains(&"entry") && kinds.contains(&"rate"));
    let account = visible
        .iter()
        .find(|r| r.kind == "guest_account")
        .expect("account");
    assert_eq!(account.data["due"], json!(0));
    assert_eq!(account.data["advanceTax"], json!(0));
    let stay = visible.iter().find(|r| r.kind == "stay").expect("stay");
    assert!(stay.data.get("upgrades").is_some());
    assert_eq!(stay.data["prices"], json!([]));
    let cashier = actor(&["pms.read", "pms.cashier"]);
    let visible = visible_workspace_records(&cashier, rows).expect("cashier visible");
    assert_eq!(visible.len(), 8);
    assert_eq!(visible[4].data["price"], json!(500));
    let account = visible
        .iter()
        .find(|r| r.kind == "guest_account")
        .expect("account");
    assert_eq!(account.data["due"], json!(9));
}

#[test]
fn visible_workspace_records_rejects_invalid_rows() {
    let cashier = actor(&["pms.read", "pms.cashier"]);
    for bad in [
        rec("", "room", json!({})),
        rec("x1", "", json!({})),
        rec("x1", "room", json!([])),
        PmsRecord {
            version: 0,
            ..rec("x1", "room", json!({}))
        },
    ] {
        assert_eq!(
            visible_workspace_records(&cashier, vec![bad])
                .expect_err("invalid row")
                .code,
            "PMS_BOARD_READ_INVALID"
        );
    }
}

#[test]
fn redact_workspace_meta_keeps_only_visible_ids() {
    let records = vec![rec("a1", "item", json!({})), rec("c1", "item", json!({}))];
    let mut meta = PmsListMeta {
        room_summary: None,
        section: "inventory".into(),
        kind: "item".into(),
        ids: vec!["a1".into(), "b1".into(), "c1".into()],
        from: "2026-03-01".into(),
        to: "2026-03-02".into(),
        page: 0,
        q: String::new(),
        status: String::new(),
        building: String::new(),
        floor: String::new(),
        type_id: String::new(),
        has_next: false,
        selected_id: Some("b1".into()),
    };
    redact_workspace_meta(&records, &mut meta);
    assert_eq!(meta.ids, ["a1", "c1"]);
    assert_eq!(meta.selected_id, None);
    meta.selected_id = Some("a1".into());
    redact_workspace_meta(&records, &mut meta);
    assert_eq!(meta.selected_id.as_deref(), Some("a1"));
}

#[test]
fn ledger_totals_empty_unmapped_and_malformed_amounts() {
    let config = json!({"accounts": {"receivable": "r1", "advance": "a1", "deposit": "d1"}});
    let empty = ledger_totals(&config, &[]);
    assert_eq!(empty["debit"], json!(0.0));
    assert_eq!(empty["credit"], json!(0.0));
    assert_eq!(empty["receivable"], json!(0.0));
    let unmapped = ledger_totals(
        &config,
        &[json!({"account_id": "other", "debit": "abc", "credit": 5})],
    );
    assert_eq!(unmapped["debit"], json!(0.0));
    assert_eq!(unmapped["credit"], json!(5.0));
    assert_eq!(unmapped["receivable"], json!(0.0));
    assert_eq!(unmapped["advance"], json!(0.0));
    let no_accounts = ledger_totals(
        &json!({}),
        &[json!({"account_id": "r1", "debit": 10, "credit": 3})],
    );
    assert_eq!(no_accounts["debit"], json!(10.0));
    assert_eq!(no_accounts["receivable"], json!(0.0));
}

#[test]
fn command_registry_classify_permission_and_rejections() {
    let mut seen = BTreeSet::new();
    for command in OPERATIONS {
        assert!(
            seen.insert(command.operation),
            "duplicate {}",
            command.operation
        );
        assert_eq!(command.permission(), permission(command.operation));
    }
    assert_eq!(classify(""), None);
    assert_eq!(classify("NIGHT.STEP"), None);
    assert_eq!(classify("bogus.operation"), None);
    let night_step = classify("night.step").expect("night step");
    assert!(night_step.worker_only);
    assert_eq!(night_step.loader, PmsWorkspaceCommandLoader::Night);
    assert_eq!(
        night_step.disposition,
        PmsWorkspaceCommandDisposition::ExactRejection("PMS_WORKER_ONLY")
    );
    assert!(!classify("night.start").expect("night start").worker_only);
    assert_eq!(
        classify("charge.import_pos").expect("import").disposition,
        PmsWorkspaceCommandDisposition::ExactRejection("PMS_INTERNAL_COMMAND")
    );
    assert_eq!(
        classify("charge.reverse").expect("reverse").disposition,
        PmsWorkspaceCommandDisposition::ExactRejection("PMS_CORRECTION_REQUEST_REQUIRED")
    );
    assert_eq!(
        classify("stay.upgrade").expect("upgrade").disposition,
        PmsWorkspaceCommandDisposition::NotYetNative
    );
    assert_eq!(
        classify("property.create").expect("create").loader,
        PmsWorkspaceCommandLoader::PropertyCreate
    );
    for (operation, expected) in [
        ("guest.service_request", "pms.frontdesk"),
        ("payment.verify_transfer", "finance.approve"),
        ("charge.correction.request", "pms.cashier"),
        ("charge.correction.review", "pms.approve"),
        ("property.create", "pms.configure"),
        ("rate.calendar", "pms.configure"),
        ("accounting.bootstrap", "pms.accounting.prepare"),
        ("accounting.approve", "pms.accounting.approve"),
        ("refund.approve", "pms.approve"),
        ("night.step", "pms.audit"),
        ("task.inspect", "pms.inspect"),
        ("task.start", "pms.housekeeping"),
        ("maintenance.open", "pms.maintenance"),
        ("payment.receive", "pms.cashier"),
        ("stay.check_in", "pms.frontdesk"),
        ("reservation.create", "pms.reservations"),
        ("unknown.external", "pms.reservations"),
    ] {
        assert_eq!(permission(operation), expected, "{operation}");
    }
}

#[derive(Default)]
struct Repo {
    properties: Vec<PmsPropertyRow>,
    records: Vec<PmsRecord>,
    calls: Vec<String>,
}

impl Repo {
    fn page(&self, from: &str, to: &str) -> PmsOperationsPage {
        PmsOperationsPage {
            records: self.records.clone(),
            ids: self.records.iter().map(|r| r.id.clone()).collect(),
            has_next: true,
            from: from.to_owned(),
            to: to.to_owned(),
        }
    }
}

impl PmsWorkspaceRepository for Repo {
    type Error = BusinessError;
    fn properties<'a>(
        &'a mut self,
        _c: &'a str,
        _b: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsPropertyRow>, Self::Error> {
        self.calls.push("properties".into());
        let rows = self.properties.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn dashboard<'a>(
        &'a mut self,
        _p: &'a str,
        _d: &'a str,
    ) -> PmsBoardFuture<'a, (Vec<PmsRecord>, bool), Self::Error> {
        self.calls.push("dashboard".into());
        let rows = self.records.clone();
        Box::pin(async move { Ok((rows, true)) })
    }
    fn operations<'a>(
        &'a mut self,
        _p: &'a str,
        _bd: &'a str,
        _k: &'a str,
        _s: &'a str,
        q: &'a str,
        from: &'a str,
        to: &'a str,
        _page: u32,
        _sel: Option<&'a str>,
    ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error> {
        self.calls.push(format!("operations:{q}"));
        let page = self.page(from, to);
        Box::pin(async move { Ok(page) })
    }
    fn section<'a>(
        &'a mut self,
        _p: &'a str,
        _bd: &'a str,
        _sec: PmsWorkspaceListSection,
        _k: &'a str,
        _s: &'a str,
        q: &'a str,
        _b: &'a str,
        _f: &'a str,
        _t: &'a str,
        from: &'a str,
        to: &'a str,
        _page: u32,
        _sel: Option<&'a str>,
    ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error> {
        self.calls.push(format!("section:{q}"));
        let page = self.page(from, to);
        Box::pin(async move { Ok(page) })
    }
    fn choices<'a>(
        &'a mut self,
        _p: &'a str,
        _k: PmsWorkspaceChoicesKind,
        _q: &'a str,
        _s: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        self.calls.push("choices".into());
        let rows = self.records.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn calendar<'a>(
        &'a mut self,
        _p: &'a str,
        _f: &'a str,
        _t: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        self.calls.push("calendar".into());
        let rows = self.records.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn detail<'a>(
        &'a mut self,
        _p: &'a str,
        _id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        self.calls.push("detail".into());
        let rows = self.records.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn configuration<'a>(
        &'a mut self,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        self.calls.push("configuration".into());
        let rows = self.records.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn all_records<'a>(
        &'a mut self,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        self.calls.push("all_records".into());
        let rows = self.records.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn setup_facts<'a>(
        &'a mut self,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, PmsBoardSetup, Self::Error> {
        self.calls.push("setup_facts".into());
        Box::pin(async move {
            Ok(PmsBoardSetup {
                has_room_types: true,
                has_active_rooms: true,
                has_active_rates: true,
            })
        })
    }
    fn documents<'a>(
        &'a mut self,
        _p: &'a str,
        _ids: Option<Vec<String>>,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        self.calls.push("documents".into());
        Box::pin(async move { Ok(vec![json!({"id": "doc1"})]) })
    }
    fn transfer_requests<'a>(
        &'a mut self,
        _c: &'a str,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }
    fn charge_corrections<'a>(
        &'a mut self,
        _c: &'a str,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }
    fn booking_emails<'a>(
        &'a mut self,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }
    fn stripe_payments<'a>(
        &'a mut self,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }
    fn counter_refunds<'a>(
        &'a mut self,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }
    fn booking_refunds<'a>(
        &'a mut self,
        _c: &'a str,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }
    fn guest_account_sums<'a>(
        &'a mut self,
        _p: &'a str,
    ) -> PmsBoardFuture<'a, serde_json::Value, Self::Error> {
        Box::pin(async move { Ok(json!({"due": 3, "advance": 2, "deposit": 1})) })
    }
}

struct Entitlement {
    enforced: bool,
    history_allowed: bool,
}

impl PmsBoardEntitlementPort for Entitlement {
    type Error = BusinessError;
    fn entitlement<'a>(
        &'a mut self,
        _c: &'a str,
    ) -> PmsBoardFuture<'a, PmsBoardEntitlement, Self::Error> {
        let value = PmsBoardEntitlement {
            enforced: self.enforced,
            history_allowed: self.history_allowed,
        };
        Box::pin(async move { Ok(value) })
    }
}

#[derive(Default)]
struct Staff {
    calls: usize,
}

impl PmsStaffDirectory for Staff {
    type Error = BusinessError;
    fn staff<'a>(
        &'a mut self,
        _c: &'a str,
        _b: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsStaff>, Self::Error> {
        self.calls += 1;
        Box::pin(async move {
            Ok(vec![PmsStaff {
                id: "s1".into(),
                name: "Ann".into(),
            }])
        })
    }
}

fn allowed() -> Entitlement {
    Entitlement {
        enforced: true,
        history_allowed: true,
    }
}

#[tokio::test]
async fn workspace_rejects_actor_beta_before_any_read() {
    let mut repo = Repo {
        properties: vec![property("c1")],
        ..Default::default()
    };
    let mut cross = EmptyPmsWorkspaceCrossOwner;
    let mut staff = Staff::default();
    let mut ent = allowed();
    let denied = actor(&["pms.housekeeping"]);
    let error = pms_workspace(
        &denied,
        false,
        &PmsWorkspaceSelection::default(),
        &mut repo,
        &mut cross,
        &mut staff,
        &mut ent,
        1000,
    )
    .await
    .expect_err("missing pms.read");
    assert_eq!(error.code, "PERMISSION_REQUIRED");
    assert!(repo.calls.is_empty());
    let mut expired = actor(&["pms.read"]);
    expired.expires_at = 1000;
    let error = pms_workspace(
        &expired,
        false,
        &PmsWorkspaceSelection::default(),
        &mut repo,
        &mut cross,
        &mut staff,
        &mut ent,
        1000,
    )
    .await
    .expect_err("expired context");
    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    assert_eq!(error.kind, FailureKind::Conflict);
    assert!(repo.calls.is_empty());
    let ready = actor(&["pms.read"]);
    let error = pms_workspace(
        &ready,
        true,
        &PmsWorkspaceSelection::default(),
        &mut repo,
        &mut cross,
        &mut staff,
        &mut ent,
        1000,
    )
    .await
    .expect_err("beta refused");
    assert_eq!(error.code, "PMS_BRANCH_REQUIRED");
    assert!(repo.calls.is_empty());
}

#[tokio::test]
async fn workspace_rejects_invalid_selection_and_denied_entitlement() {
    let a = actor(&["pms.read"]);
    let mut repo = Repo {
        properties: vec![property("c1")],
        records: vec![rec("rt1", "room_type", json!({}))],
        ..Default::default()
    };
    let mut cross = EmptyPmsWorkspaceCrossOwner;
    let mut staff = Staff::default();
    let mut ent = allowed();
    let bad_calendar = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Calendar {
            from: "2026-03-01".into(),
            to: "2026-03-01".into(),
        },
        ..Default::default()
    };
    let error = pms_workspace(
        &a,
        false,
        &bad_calendar,
        &mut repo,
        &mut cross,
        &mut staff,
        &mut ent,
        1000,
    )
    .await
    .expect_err("equal calendar dates rejected");
    assert_eq!(error.code, "PMS_WORKSPACE_RANGE_INVALID");
    assert!(repo.calls.is_empty());
    let mut denied = Entitlement {
        enforced: true,
        history_allowed: false,
    };
    let error = pms_workspace(
        &a,
        false,
        &PmsWorkspaceSelection::default(),
        &mut repo,
        &mut cross,
        &mut staff,
        &mut denied,
        1000,
    )
    .await
    .expect_err("package required");
    assert_eq!(error.code, "PACKAGE_REQUIRED");
    assert!(repo.calls.is_empty());
    let mut unenforced = Entitlement {
        enforced: false,
        history_allowed: false,
    };
    let data = pms_workspace(
        &a,
        false,
        &PmsWorkspaceSelection::default(),
        &mut repo,
        &mut cross,
        &mut staff,
        &mut unenforced,
        1000,
    )
    .await
    .expect("unenforced entitlement passes");
    assert_eq!(data.workspace.snapshot.expect("snapshot").records.len(), 1);
    assert!(repo.calls.contains(&"all_records".to_string()));
}

#[tokio::test]
async fn workspace_unknown_and_cross_company_property_fail() {
    let a = actor(&["pms.read"]);
    let mut cross = EmptyPmsWorkspaceCrossOwner;
    let mut staff = Staff::default();
    let mut ent = allowed();
    let mut repo = Repo {
        properties: vec![property("c1")],
        ..Default::default()
    };
    let missing = PmsWorkspaceSelection {
        property_id: Some("nope".into()),
        ..Default::default()
    };
    let error = pms_workspace(
        &a, false, &missing, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
    )
    .await
    .expect_err("unknown property");
    assert_eq!(error.code, "PMS_NOT_FOUND");
    let mut foreign = Repo {
        properties: vec![property("other")],
        ..Default::default()
    };
    let error = pms_workspace(
        &a,
        false,
        &PmsWorkspaceSelection::default(),
        &mut foreign,
        &mut cross,
        &mut staff,
        &mut ent,
        1000,
    )
    .await
    .expect_err("cross company property");
    assert_eq!(error.code, "PMS_BOARD_READ_LIMIT");
}

#[tokio::test]
async fn workspace_choices_gate_and_hidden_detail_fail_closed() {
    let cashier = actor(&["pms.read", "pms.cashier"]);
    let mut repo = Repo {
        properties: vec![property("c1")],
        ..Default::default()
    };
    let mut cross = EmptyPmsWorkspaceCrossOwner;
    let mut staff = Staff::default();
    let mut ent = allowed();
    let block_choices = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Choices {
            kind: PmsWorkspaceChoicesKind::Block,
            q: String::new(),
            selected_id: None,
        },
        ..Default::default()
    };
    let error = pms_workspace(
        &cashier,
        false,
        &block_choices,
        &mut repo,
        &mut cross,
        &mut staff,
        &mut ent,
        1000,
    )
    .await
    .expect_err("block choices forbidden");
    assert_eq!(error.code, "PMS_CHOICES_FORBIDDEN");
    assert!(!repo.calls.contains(&"choices".to_string()));
    let reader = actor(&["pms.read"]);
    let mut hidden = Repo {
        properties: vec![property("c1")],
        records: vec![rec("g1", "guest", json!({}))],
        ..Default::default()
    };
    let detail = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Detail { id: "g1".into() },
        ..Default::default()
    };
    let error = pms_workspace(
        &reader,
        false,
        &detail,
        &mut hidden,
        &mut cross,
        &mut staff,
        &mut ent,
        1000,
    )
    .await
    .expect_err("hidden detail");
    assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
    assert!(hidden.calls.contains(&"detail".to_string()));
}

#[tokio::test]
async fn workspace_list_normalizes_query_and_redacts_meta() {
    let reader = actor(&["pms.read"]);
    let mut repo = Repo {
        properties: vec![property("c1")],
        records: vec![
            rec("e1", "entry", json!({})),
            rec("i1", "item", json!({"price": 500})),
        ],
        ..Default::default()
    };
    let mut cross = EmptyPmsWorkspaceCrossOwner;
    let mut staff = Staff::default();
    let mut ent = allowed();
    let selection = with_list(PmsWorkspaceListSection::Reservations, |s| {
        if let PmsWorkspaceView::List { q, selected_id, .. } = &mut s.view {
            *q = "  alpha  ".into();
            *selected_id = Some("e1".into());
        }
    });
    let data = pms_workspace(
        &reader, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
    )
    .await
    .expect("reservations list");
    assert!(repo.calls.contains(&"operations:alpha".to_string()));
    let snapshot = data.workspace.snapshot.expect("snapshot");
    assert_eq!(snapshot.records.len(), 1);
    assert_eq!(snapshot.records[0].id, "i1");
    assert_eq!(snapshot.records[0].data["price"], json!(0));
    let meta = snapshot.list_meta.expect("meta");
    assert_eq!(meta.ids, ["i1"]);
    assert_eq!(meta.selected_id, None);
    assert_eq!(meta.q, "alpha");
    assert_eq!(
        (meta.from.as_str(), meta.to.as_str()),
        ("2026-02-13", "2026-05-14")
    );
    assert_eq!(meta.section, "reservations");
    assert_eq!(meta.kind, "reservation");
    assert!(meta.has_next);
}

#[tokio::test]
async fn workspace_empty_setup_view_has_no_snapshot() {
    let a = actor(&["pms.read", "pms.configure"]);
    let mut repo = Repo::default();
    let mut cross = EmptyPmsWorkspaceCrossOwner;
    let mut staff = Staff::default();
    let mut ent = allowed();
    let selection = PmsWorkspaceSelection {
        view: PmsWorkspaceView::Setup,
        ..Default::default()
    };
    let data = pms_workspace(
        &a, false, &selection, &mut repo, &mut cross, &mut staff, &mut ent, 1000,
    )
    .await
    .expect("empty setup workspace");
    assert!(data.workspace.snapshot.is_none());
    assert!(data.workspace.properties.is_empty());
    assert!(data.workspace.branches.is_empty());
    assert!(data.workspace.readiness.is_empty());
    assert_eq!(staff.calls, 0);
    assert!(!repo.calls.contains(&"configuration".to_string()));
}
