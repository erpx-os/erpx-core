//! Support SLA breach-alert work read. The port supplies typed owner rows;
//! this layer owns scope validation and the purchase-flag passthrough and
//! opens no transaction or HTTP request.
use crate::domain::sla_alert_work::{SlaAlertWorkRow, SlaAlertWorkRows, SlaAlertWorkScope};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type SlaAlertWorkFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Every port is a read; no receipt, audit or outbox ledger is involved and no
/// caller SQL crosses the boundary.
pub trait SlaAlertWorkPorts: Send {
    fn alert_rows<'a>(&'a mut self) -> SlaAlertWorkFuture<'a, Vec<SlaAlertWorkRow>>;
}

/// Bounded alert read in the selected scope. Without `support.read` the read
/// is empty and no SQL runs, exactly as the retained `supportAlertWork`
/// permission gate. The `support.sla` settle-existing fact is passed through
/// unchanged (including `None` for disabled/no-purchase mode); intersecting
/// it with the raw `can_ack` counts is the caller's (Work Projection) rule.
pub async fn read_sla_alert_work<P: SlaAlertWorkPorts>(
    ports: &mut P,
    scope: &SlaAlertWorkScope,
) -> Result<SlaAlertWorkRows, BusinessError> {
    let settle_existing = scope.settle_existing;
    if !scope.support_read {
        return Ok(SlaAlertWorkRows {
            rows: Vec::new(),
            settle_existing,
        });
    }
    if scope.company_id.is_empty() || scope.user_id.is_empty() {
        return Err(BusinessError::invalid(
            "SUPPORT_SLA_ALERT_SCOPE_INVALID",
            "Provide a selected Company and actor.",
        ));
    }
    Ok(SlaAlertWorkRows {
        rows: ports.alert_rows().await?,
        settle_existing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            breached_at: 100,
            detected_at: 200,
            version: 1,
            acknowledged_by: None,
            acknowledged_at: None,
            reason: None,
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            can_ack: 1,
            recipients: 1,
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

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("test future unexpectedly pending"),
        }
    }

    #[test]
    fn scoped_rows_pass_through_with_the_settle_flag_unchanged() {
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
            // Raw `can_ack` is preserved even without settle-existing; the
            // caller intersects the flag (Work Projection `support_alert_items`).
            assert_eq!(work.rows[0].can_ack, 1);
            assert_eq!(work.rows[0].recipients, 1);
            assert_eq!(ports.calls, 1);
        }
    }

    #[test]
    fn empty_scope_returns_no_rows_and_skips_sql_without_support_read() {
        let mut ports = Fake::default();
        let mut denied = scope();
        denied.support_read = false;
        denied.settle_existing = Some(false);
        let work = block_on(read_sla_alert_work(&mut ports, &denied)).unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.settle_existing, Some(false));
        assert_eq!(ports.calls, 0);

        let mut ports = Fake::default();
        let work = block_on(read_sla_alert_work(&mut ports, &scope())).unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.settle_existing, Some(true));
        assert_eq!(ports.calls, 1);
    }

    #[test]
    fn blank_company_or_actor_fails_closed_before_sql() {
        let mut ports = Fake::default();
        let mut blank = scope();
        blank.company_id.clear();
        assert_eq!(
            block_on(read_sla_alert_work(&mut ports, &blank))
                .unwrap_err()
                .code,
            "SUPPORT_SLA_ALERT_SCOPE_INVALID"
        );
        let mut blank = scope();
        blank.user_id.clear();
        assert_eq!(
            block_on(read_sla_alert_work(&mut ports, &blank))
                .unwrap_err()
                .code,
            "SUPPORT_SLA_ALERT_SCOPE_INVALID"
        );
        assert_eq!(ports.calls, 0);
    }
}
