//! Focused application-level test for the native Support SLA breach-alert
//! work read. Register with a `[[test]] name = "sla_alert_work"` entry in
//! `modules/support/server/Cargo.toml` (lead-owned path). The same behaviour
//! is covered by the inline `#[cfg(test)]` modules, which run with `--lib`;
//! scoped/foreign/empty rows against real PostgreSQL are covered by
//! `rust-support-sla-alert-work-postgres.test.rs`.
use erpx_support_server::public::sla_alert_work::{
    read_sla_alert_work, SlaAlertWorkFuture, SlaAlertWorkPorts, SlaAlertWorkRow,
    SlaAlertWorkScope,
};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("test future unexpectedly pending"),
    }
}

fn scope() -> SlaAlertWorkScope {
    SlaAlertWorkScope {
        company_id: "company".into(),
        user_id: "manager".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        support_read: true,
        settle_existing: Some(true),
    }
}

fn row() -> SlaAlertWorkRow {
    SlaAlertWorkRow {
        id: "alert-1".into(),
        ticket_id: "ticket-1".into(),
        title: "Printer offline".into(),
        source_version: 2,
        breached_at: 1_793_757_000_000,
        detected_at: 1_793_757_060_000,
        version: 1,
        acknowledged_by: None,
        acknowledged_at: None,
        reason: None,
        company_id: "company".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        can_ack: 1,
        recipients: 2,
    }
}

#[derive(Default)]
struct Fake {
    rows: Vec<SlaAlertWorkRow>,
    calls: usize,
}

impl SlaAlertWorkPorts for Fake {
    fn alert_rows<'a>(&'a mut self) -> SlaAlertWorkFuture<'a, Vec<SlaAlertWorkRow>> {
        self.calls += 1;
        let rows = self.rows.clone();
        Box::pin(async move { Ok(rows) })
    }
}

#[test]
fn scoped_rows_keep_raw_can_ack_and_pass_the_settle_flag_through() {
    for settle_existing in [Some(true), Some(false), None] {
        let mut ports = Fake {
            rows: vec![row()],
            ..Default::default()
        };
        let mut selected = scope();
        selected.settle_existing = settle_existing;
        let work = block_on(read_sla_alert_work(&mut ports, &selected)).unwrap();
        assert_eq!(work.settle_existing, settle_existing);
        assert_eq!(work.rows.len(), 1);
        let row = &work.rows[0];
        assert_eq!(row.id, "alert-1");
        assert_eq!(row.title, "Printer offline");
        assert_eq!(row.breached_at, 1_793_757_000_000);
        assert_eq!(row.detected_at, 1_793_757_060_000);
        assert_eq!(row.can_ack, 1);
        assert_eq!(row.recipients, 2);
        assert!(!row.acknowledged());
        assert_eq!(ports.calls, 1);
    }
}

#[test]
fn empty_and_unreadable_scopes_return_no_rows_without_extra_sql() {
    let mut ports = Fake::default();
    let work = block_on(read_sla_alert_work(&mut ports, &scope())).unwrap();
    assert!(work.rows.is_empty());
    assert_eq!(work.settle_existing, Some(true));
    assert_eq!(ports.calls, 1);

    let mut ports = Fake {
        rows: vec![row()],
        ..Default::default()
    };
    let mut denied = scope();
    denied.support_read = false;
    denied.settle_existing = Some(false);
    let work = block_on(read_sla_alert_work(&mut ports, &denied)).unwrap();
    assert!(work.rows.is_empty());
    assert_eq!(work.settle_existing, Some(false));
    assert_eq!(ports.calls, 0);
}

#[test]
fn acknowledged_rows_and_blank_scope_fail_closed() {
    let mut acked = row();
    acked.acknowledged_by = Some("manager".into());
    acked.acknowledged_at = Some(1_793_757_120_000);
    acked.version = 2;
    assert!(acked.acknowledged());

    let mut ports = Fake::default();
    let mut blank = scope();
    blank.company_id.clear();
    assert_eq!(
        block_on(read_sla_alert_work(&mut ports, &blank))
            .unwrap_err()
            .code,
        "SUPPORT_SLA_ALERT_SCOPE_INVALID"
    );
    assert_eq!(ports.calls, 0);
}
