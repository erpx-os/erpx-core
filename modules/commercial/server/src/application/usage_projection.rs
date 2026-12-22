use crate::domain::usage_projection::{
    ActiveSeat, Coverage, MeterRow, PrincipalAccount, PrincipalEvent, ProjectedSeat,
    ProjectedSeats, ProjectionItem, ProjectionPlan, SeatInterval, UsageBinding, billing_month,
    canonical_seat_intervals, meter_number, month_bounds, shift_month, valid_month,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, IdentifierSource};
use std::future::Future;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SeatMeterUserFact {
    pub user_id: String,
    pub intervals: Vec<SeatInterval>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SeatMeterFact {
    pub measured: bool,
    pub users: Vec<SeatMeterUserFact>,
}

impl SeatMeterFact {
    pub fn unavailable() -> Self {
        Self {
            measured: false,
            users: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectionSnapshot {
    pub holding_id: String,
    pub coverage: Option<Coverage>,
    pub active_now: Option<ActiveSeat>,
    pub items: Vec<ProjectionItem>,
    pub seats: Option<SeatMeterFact>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectionHistory {
    pub ai_earliest: Option<i64>,
    pub storage_earliest: Option<i64>,
    pub existing_months: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectionRunOutcome {
    pub refreshed: i64,
    pub unavailable: Vec<String>,
}

pub trait ProjectionTransaction {
    type Error: From<BusinessError> + Send;
    fn principal_coverage(
        &mut self,
    ) -> impl Future<Output = Result<Option<i64>, Self::Error>> + Send;
    fn principal_accounts(
        &mut self,
        ids: &[String],
    ) -> impl Future<Output = Result<Vec<PrincipalAccount>, Self::Error>> + Send;
    fn principal_events(
        &mut self,
        end: i64,
        ids: &[String],
    ) -> impl Future<Output = Result<Vec<PrincipalEvent>, Self::Error>> + Send;
    fn ensure_header(
        &mut self,
        plan: &ProjectionPlan,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn lock_header(
        &mut self,
        holding_id: &str,
        month: &str,
    ) -> impl Future<Output = Result<Option<i64>, Self::Error>> + Send;
    fn meter(
        &mut self,
        plan: &ProjectionPlan,
        row: &MeterRow,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn prune_meters(
        &mut self,
        plan: &ProjectionPlan,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn seat(
        &mut self,
        plan: &ProjectionPlan,
        seat: &ProjectedSeat,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn prune_seats(
        &mut self,
        plan: &ProjectionPlan,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn finish(
        &mut self,
        plan: &ProjectionPlan,
        source_count: i64,
        seats: &ProjectedSeats,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

pub trait ProjectionSnapshotPort {
    type Error: From<BusinessError> + Send;
    fn snapshot(
        &mut self,
        binding: &UsageBinding,
        month: &str,
    ) -> impl Future<Output = Result<ProjectionSnapshot, Self::Error>> + Send;
}

pub trait ProjectionHistoryPort {
    type Error: From<BusinessError> + Send;
    fn history(
        &mut self,
        binding: &UsageBinding,
    ) -> impl Future<Output = Result<ProjectionHistory, Self::Error>> + Send;
}

pub trait ProjectionSyncPort {
    type Error: From<BusinessError> + Send;
    fn sync(
        &mut self,
        binding: &UsageBinding,
        month: &str,
        snapshot: &ProjectionSnapshot,
        observed_at: i64,
        snapshot_id: String,
        hash: std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

async fn principal_seat_intervals<T: ProjectionTransaction>(
    tx: &mut T,
    holding_id: &str,
    month: &str,
    seats: &SeatMeterFact,
    hash: &(dyn Fn(&str) -> String + Send + Sync),
) -> Result<ProjectedSeats, T::Error> {
    if !seats.measured {
        return Ok(ProjectedSeats::unavailable());
    }
    let (start, end) = month_bounds(month).map_err(T::Error::from)?;
    let Some(since_at) = tx.principal_coverage().await? else {
        return Ok(ProjectedSeats::unavailable());
    };
    if since_at > start {
        return Ok(ProjectedSeats::unavailable());
    }
    let mut seen: Vec<&str> = Vec::new();
    for seat in &seats.users {
        if seat.user_id.is_empty()
            || seat.intervals.is_empty()
            || seen.contains(&seat.user_id.as_str())
        {
            return Ok(ProjectedSeats::unavailable());
        }
        seen.push(seat.user_id.as_str());
        if seat
            .intervals
            .iter()
            .any(|interval| interval[0] < start || interval[1] > end || interval[0] >= interval[1])
            || canonical_seat_intervals(&seat.intervals) != seat.intervals
        {
            return Ok(ProjectedSeats::unavailable());
        }
    }
    if seats.users.is_empty() {
        return Ok(ProjectedSeats::measured(Vec::new()));
    }
    let ids: Vec<String> = seats
        .users
        .iter()
        .map(|seat| seat.user_id.clone())
        .collect();
    let accounts = tx.principal_accounts(&ids).await?;
    if accounts.iter().any(|account| account.status.is_none()) {
        return Ok(ProjectedSeats::unavailable());
    }
    let billable: Vec<String> = accounts
        .iter()
        .filter(|account| !account.platform_identity)
        .map(|account| account.user_id.clone())
        .collect();
    if billable.is_empty() {
        return Ok(ProjectedSeats::measured(Vec::new()));
    }
    let events = tx.principal_events(end, &billable).await?;
    let mut rows: Vec<ProjectedSeat> = Vec::new();
    for seat in &seats.users {
        if !billable.contains(&seat.user_id) {
            continue;
        }
        let timeline: Vec<&PrincipalEvent> = events
            .iter()
            .filter(|event| event.user_id == seat.user_id)
            .collect();
        if timeline.is_empty() {
            return Ok(ProjectedSeats::unavailable());
        }
        let mut active: Vec<SeatInterval> = Vec::new();
        for (index, event) in timeline.iter().enumerate() {
            if event.status != "active" {
                continue;
            }
            let from = start.max(event.effective_at);
            let until = end.min(
                timeline
                    .get(index + 1)
                    .map_or(end, |next| next.effective_at),
            );
            if from < until {
                active.push([from, until]);
            }
        }
        let mut intervals: Vec<SeatInterval> = Vec::new();
        for source in &seat.intervals {
            for principal in &active {
                let from = source[0].max(principal[0]);
                let until = source[1].min(principal[1]);
                if from < until {
                    intervals.push([from, until]);
                }
            }
        }
        let canonical = canonical_seat_intervals(&intervals);
        if !canonical.is_empty() {
            rows.push(ProjectedSeat {
                user_key: hash(&format!(
                    "billing-seat-v1\0{holding_id}\0{month}\0{}",
                    seat.user_id
                )),
                intervals: canonical,
            });
        }
    }
    Ok(ProjectedSeats::measured(rows))
}

pub async fn sync_holding_usage_projection<T: ProjectionTransaction>(
    tx: &mut T,
    binding: &UsageBinding,
    month: &str,
    snapshot: &ProjectionSnapshot,
    observed_at: i64,
    snapshot_id: &str,
    hash: &(dyn Fn(&str) -> String + Send + Sync),
) -> Result<(), T::Error> {
    if snapshot.holding_id != binding.id || !valid_month(month) {
        return Err(invalid(
            "INVALID_USAGE_PROJECTION_SCOPE",
            "Review the Commercial usage projection scope.",
        )
        .into());
    }
    let mut meters: Vec<MeterRow> = Vec::new();
    for item in &snapshot.items {
        if item.holding_id != binding.id
            || item.period != month
            || item.company_id.is_empty()
            || item.id.is_empty()
        {
            return Err(invalid(
                "INVALID_USAGE_PROJECTION_ITEM",
                "Review the Commercial usage projection item.",
            )
            .into());
        }
        let source_key = hash(&format!(
            "{}\0{month}\0{}\0{}",
            binding.id, item.meter_kind, item.id
        ));
        let funding = item.funding_source.as_deref().unwrap_or("unknown");
        if !["erpx", "byok", "local", "simulation", "unknown"].contains(&funding)
            || !["byok", "local", "simulation", "unpriced"].contains(&item.pricing_status.as_str())
        {
            return Err(invalid(
                "INVALID_USAGE_PROJECTION_STATUS",
                "Review the Commercial usage projection status.",
            )
            .into());
        }
        let row = MeterRow {
            holding_id: binding.id.clone(),
            month: month.to_owned(),
            source_key: source_key.clone(),
            company_id: item.company_id.clone(),
            company_name: item.company_name.clone(),
            branch_id: item.branch_id.clone(),
            branch_name: if item.branch_id.is_some() {
                item.branch_name.clone()
            } else {
                None
            },
            meter_kind: item.meter_kind.clone(),
            funding_source: funding.to_owned(),
            pricing_status: item.pricing_status.clone(),
            quantity: meter_number(item.quantity, "quantity").map_err(T::Error::from)?,
            input_tokens: meter_number(item.input_tokens, "input_tokens")
                .map_err(T::Error::from)?,
            output_tokens: meter_number(item.output_tokens, "output_tokens")
                .map_err(T::Error::from)?,
            average_daily_bytes: meter_number(item.average_daily_bytes, "average_daily_bytes")
                .map_err(T::Error::from)?,
            active_at_period_end: item.active_at_period_end.unwrap_or(false),
            request_status: if item.meter_kind == "ai" {
                item.request_status.clone()
            } else {
                None
            },
            gateway_status: if item.meter_kind == "ai" {
                item.gateway_status.clone()
            } else {
                None
            },
            provider: if item.meter_kind == "ai" {
                item.provider.clone()
            } else {
                None
            },
            model: None,
            units_json: if item.meter_kind == "ai" {
                item.units_json.clone()
            } else {
                None
            },
            cost_status: item
                .cost_status
                .clone()
                .unwrap_or_else(|| "unavailable".to_owned()),
            verified_cost_satang: item.verified_cost_satang,
            cost_evidence_key: item.cost_evidence_key.clone(),
            cost_reconciled_at: item.cost_reconciled_at,
            active_from: item.active_from,
            active_until: item.active_until,
            byte_milliseconds: item.byte_milliseconds.clone(),
        };
        if let Some(prior) = meters.iter().find(|row| row.source_key == source_key) {
            if *prior != row {
                return Err(invalid(
                    "CONFLICTING_USAGE_SOURCE",
                    "Review the Commercial usage projection source.",
                )
                .into());
            }
            continue;
        }
        meters.push(row);
    }
    let coverage = snapshot
        .coverage
        .clone()
        .unwrap_or_else(Coverage::partial_default);
    let active_seat = snapshot
        .active_now
        .filter(|active| valid_month(month) && month == billing_month(active.as_of));
    meter_number(
        Some(coverage.unreconciled_originals),
        "unreconciled_originals",
    )
    .map_err(T::Error::from)?;
    let plan = ProjectionPlan {
        binding: binding.clone(),
        month: month.to_owned(),
        snapshot_id: snapshot_id.to_owned(),
        observed_at,
        coverage,
        active_seat,
    };
    tx.ensure_header(&plan).await?;
    let current = tx.lock_header(&binding.id, month).await?;
    if current.is_none() || current.expect("checked") > observed_at {
        return Ok(());
    }
    let seats = snapshot
        .seats
        .clone()
        .unwrap_or_else(SeatMeterFact::unavailable);
    let seat_projection = principal_seat_intervals(tx, &binding.id, month, &seats, hash).await?;
    for row in &meters {
        tx.meter(&plan, row).await?;
    }
    tx.prune_meters(&plan).await?;
    for seat in &seat_projection.rows {
        tx.seat(&plan, seat).await?;
    }
    tx.prune_seats(&plan).await?;
    tx.finish(&plan, meters.len() as i64, &seat_projection)
        .await?;
    Ok(())
}

async fn sync_one<S: ProjectionSyncPort, H: ProjectionSnapshotPort>(
    sync: &mut S,
    snapshots: &mut H,
    binding: &UsageBinding,
    month: &str,
    clock: &dyn Clock,
    identifiers: &mut dyn IdentifierSource,
    hash: &std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>,
) -> Result<(), ()> {
    let observed_at = clock.now().get();
    let snapshot = snapshots.snapshot(binding, month).await.map_err(|_| ())?;
    let snapshot_id = identifiers.next().as_str().to_owned();
    sync.sync(
        binding,
        month,
        &snapshot,
        observed_at,
        snapshot_id,
        hash.clone(),
    )
    .await
    .map_err(|_| ())
}

pub async fn refresh_recent_usage_projections<S: ProjectionSyncPort, H: ProjectionSnapshotPort>(
    sync: &mut S,
    snapshots: &mut H,
    bindings: &[UsageBinding],
    now: i64,
    clock: &dyn Clock,
    identifiers: &mut dyn IdentifierSource,
    hash: &std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>,
) -> ProjectionRunOutcome {
    let current = billing_month(now);
    let previous = match month_bounds(&current) {
        Ok((start, _)) => billing_month(start - 1),
        Err(_) => current.clone(),
    };
    let mut outcome = ProjectionRunOutcome::default();
    for binding in bindings {
        if binding.id == "h003" {
            continue;
        }
        for month in [&previous, &current] {
            match sync_one(sync, snapshots, binding, month, clock, identifiers, hash).await {
                Ok(()) => outcome.refreshed += 1,
                Err(()) => outcome.unavailable.push(format!("{}:{month}", binding.id)),
            }
        }
    }
    outcome
}

pub struct UsageProjectionBootstrap<
    'a,
    S: ProjectionSyncPort,
    H: ProjectionSnapshotPort,
    P: ProjectionHistoryPort,
> {
    pub sync: &'a mut S,
    pub snapshots: &'a mut H,
    pub history: &'a mut P,
    pub bindings: &'a [UsageBinding],
    pub now: i64,
    pub lookback_months: i64,
    pub clock: &'a dyn Clock,
    pub identifiers: &'a mut dyn IdentifierSource,
    pub hash: &'a std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>,
}

pub async fn bootstrap_usage_projection_history<
    S: ProjectionSyncPort,
    H: ProjectionSnapshotPort,
    P: ProjectionHistoryPort,
>(
    request: UsageProjectionBootstrap<'_, S, H, P>,
) -> Result<ProjectionRunOutcome, BusinessError> {
    let UsageProjectionBootstrap {
        sync,
        snapshots,
        history,
        bindings,
        now,
        lookback_months,
        clock,
        identifiers,
        hash,
    } = request;
    if !(1..=24).contains(&lookback_months) {
        return Err(invalid(
            "INVALID_USAGE_BACKFILL_WINDOW",
            "Review the Commercial usage backfill window.",
        ));
    }
    let current = billing_month(now);
    let oldest_allowed = shift_month(&current, 1 - lookback_months)?;
    let recent_start = shift_month(&current, -1)?;
    let mut outcome = ProjectionRunOutcome::default();
    for binding in bindings {
        if binding.id == "h003" {
            continue;
        }
        let facts = match history.history(binding).await {
            Ok(facts) => facts,
            Err(_) => {
                outcome.unavailable.push(format!("{}:history", binding.id));
                continue;
            }
        };
        let Some(first_timestamp) = [facts.ai_earliest, facts.storage_earliest]
            .iter()
            .flatten()
            .min()
            .copied()
        else {
            continue;
        };
        let first_month = billing_month(first_timestamp);
        let start_month = if first_month < oldest_allowed {
            oldest_allowed.clone()
        } else {
            first_month
        };
        let mut month = start_month;
        while month < recent_start {
            if !facts.existing_months.contains(&month) {
                match sync_one(sync, snapshots, binding, &month, clock, identifiers, hash).await {
                    Ok(()) => outcome.refreshed += 1,
                    Err(()) => {
                        outcome.unavailable.push(format!("{}:{month}", binding.id));
                    }
                }
            }
            match shift_month(&month, 1) {
                Ok(next) => month = next,
                Err(_) => break,
            }
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::usage_projection::{Coverage, PrincipalAccount, PrincipalEvent};
    use erpx_platform_shared_server::public::{RecordId, TimestampMillis};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[derive(Default)]
    struct FakeTx {
        since_at: Option<i64>,
        accounts: Vec<PrincipalAccount>,
        events: Vec<PrincipalEvent>,
        locked_refreshed_at: Option<i64>,
        calls: Vec<String>,
        meters: Vec<MeterRow>,
        finish_count: Option<i64>,
        finish_coverage: Option<String>,
        seat_rows: Vec<ProjectedSeat>,
    }

    impl ProjectionTransaction for FakeTx {
        type Error = BusinessError;

        async fn principal_coverage(&mut self) -> Result<Option<i64>, Self::Error> {
            Ok(self.since_at)
        }

        async fn principal_accounts(
            &mut self,
            _ids: &[String],
        ) -> Result<Vec<PrincipalAccount>, Self::Error> {
            Ok(self.accounts.clone())
        }

        async fn principal_events(
            &mut self,
            _end: i64,
            _ids: &[String],
        ) -> Result<Vec<PrincipalEvent>, Self::Error> {
            Ok(self.events.clone())
        }

        async fn ensure_header(&mut self, _plan: &ProjectionPlan) -> Result<(), Self::Error> {
            self.calls.push("ensure".to_owned());
            Ok(())
        }

        async fn lock_header(
            &mut self,
            _holding_id: &str,
            _month: &str,
        ) -> Result<Option<i64>, Self::Error> {
            self.calls.push("lock".to_owned());
            Ok(self.locked_refreshed_at)
        }

        async fn meter(
            &mut self,
            _plan: &ProjectionPlan,
            row: &MeterRow,
        ) -> Result<(), Self::Error> {
            self.calls.push("meter".to_owned());
            self.meters.push(row.clone());
            Ok(())
        }

        async fn prune_meters(&mut self, _plan: &ProjectionPlan) -> Result<(), Self::Error> {
            self.calls.push("prune_meters".to_owned());
            Ok(())
        }

        async fn seat(
            &mut self,
            _plan: &ProjectionPlan,
            seat: &ProjectedSeat,
        ) -> Result<(), Self::Error> {
            self.calls.push("seat".to_owned());
            self.seat_rows.push(seat.clone());
            Ok(())
        }

        async fn prune_seats(&mut self, _plan: &ProjectionPlan) -> Result<(), Self::Error> {
            self.calls.push("prune_seats".to_owned());
            Ok(())
        }

        async fn finish(
            &mut self,
            _plan: &ProjectionPlan,
            source_count: i64,
            seats: &ProjectedSeats,
        ) -> Result<(), Self::Error> {
            self.calls.push("finish".to_owned());
            self.finish_count = Some(source_count);
            self.finish_coverage = Some(seats.coverage().to_owned());
            Ok(())
        }
    }

    fn binding(id: &str) -> UsageBinding {
        UsageBinding {
            id: id.to_owned(),
            slug: format!("{id}-slug"),
            display_name: format!("{id} name"),
        }
    }

    fn item(holding: &str, id: &str) -> ProjectionItem {
        ProjectionItem {
            id: id.to_owned(),
            holding_id: holding.to_owned(),
            company_id: "c1".to_owned(),
            company_name: "Acme".to_owned(),
            branch_id: None,
            branch_name: Some("Ignored".to_owned()),
            meter_kind: "storage".to_owned(),
            period: "2026-09".to_owned(),
            funding_source: None,
            pricing_status: "unpriced".to_owned(),
            quantity: Some(100),
            input_tokens: Some(3),
            output_tokens: Some(4),
            average_daily_bytes: Some(5),
            active_at_period_end: Some(true),
            request_status: Some("failed".to_owned()),
            gateway_status: Some("failed".to_owned()),
            provider: Some("ignored".to_owned()),
            units_json: Some("ignored".to_owned()),
            cost_status: None,
            verified_cost_satang: None,
            cost_evidence_key: None,
            cost_reconciled_at: None,
            active_from: Some(10),
            active_until: None,
            byte_milliseconds: Some("99".to_owned()),
        }
    }

    fn snapshot(items: Vec<ProjectionItem>) -> ProjectionSnapshot {
        ProjectionSnapshot {
            holding_id: "h1".to_owned(),
            coverage: Some(Coverage {
                ai: "measured".to_owned(),
                storage: "measured".to_owned(),
                seat: "measured".to_owned(),
                unreconciled_originals: 0,
            }),
            active_now: None,
            items,
            seats: Some(SeatMeterFact::unavailable()),
        }
    }

    fn recording_hash() -> (
        Arc<std::sync::Mutex<Vec<String>>>,
        impl Fn(&str) -> String + Send + Sync,
    ) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = seen.clone();
        (seen, move |value: &str| {
            recorded.lock().expect("hash lock").push(value.to_owned());
            format!("key:{value}")
        })
    }

    #[tokio::test]
    async fn sync_maps_items_and_orders_writes() {
        let (seen, hash) = recording_hash();
        let mut tx = FakeTx {
            locked_refreshed_at: Some(1),
            ..FakeTx::default()
        };
        sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snapshot(vec![item("h1", "row-1"), item("h1", "row-1")]),
            100,
            "snap-1",
            &hash,
        )
        .await
        .expect("sync");
        assert_eq!(
            tx.calls,
            vec![
                "ensure",
                "lock",
                "meter",
                "prune_meters",
                "prune_seats",
                "finish"
            ]
        );
        assert_eq!(tx.meters.len(), 1);
        let row = &tx.meters[0];
        assert_eq!(
            row.source_key,
            "key:h1\0".to_owned() + "2026-09\0storage\0row-1"
        );
        assert_eq!(row.branch_name, None);
        assert_eq!(row.request_status, None);
        assert_eq!(row.provider, None);
        assert_eq!(row.model, None);
        assert_eq!(row.cost_status, "unavailable");
        assert_eq!(row.funding_source, "unknown");
        assert_eq!(tx.finish_count, Some(1));
        assert_eq!(tx.finish_coverage.as_deref(), Some("unavailable"));
        assert!(
            seen.lock()
                .expect("seen")
                .iter()
                .any(|value| value.starts_with("h1\0"))
        );
    }

    #[tokio::test]
    async fn sync_ai_items_preserve_each_funding_leg_into_meters() {
        let (_, hash) = recording_hash();
        let mut erpx = item("h1", "ai-erpx");
        erpx.meter_kind = "ai".to_owned();
        erpx.funding_source = Some("erpx".to_owned());
        erpx.pricing_status = "unpriced".to_owned();
        erpx.quantity = Some(18);
        erpx.input_tokens = Some(11);
        erpx.output_tokens = Some(7);
        erpx.request_status = Some("succeeded".to_owned());
        erpx.gateway_status = Some("succeeded".to_owned());
        erpx.provider = Some("p1".to_owned());
        erpx.units_json = Some("{}".to_owned());
        erpx.cost_status = Some("reconciled".to_owned());
        erpx.verified_cost_satang = Some(1000);
        erpx.cost_evidence_key = Some("ev-1".to_owned());
        erpx.cost_reconciled_at = Some(50);
        let mut byok = item("h1", "ai-byok");
        byok.meter_kind = "ai".to_owned();
        byok.funding_source = Some("byok".to_owned());
        byok.pricing_status = "byok".to_owned();
        byok.request_status = Some("succeeded".to_owned());
        byok.gateway_status = Some("succeeded".to_owned());
        byok.provider = Some("p2".to_owned());
        byok.cost_status = Some("not_applicable".to_owned());
        let mut local = item("h1", "ai-local");
        local.meter_kind = "ai".to_owned();
        local.funding_source = Some("local".to_owned());
        local.pricing_status = "local".to_owned();
        local.request_status = Some("succeeded".to_owned());
        local.gateway_status = Some("succeeded".to_owned());
        local.cost_status = Some("not_applicable".to_owned());
        let mut tx = FakeTx {
            locked_refreshed_at: Some(1),
            ..FakeTx::default()
        };
        sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snapshot(vec![erpx, byok, local]),
            100,
            "snap-1",
            &hash,
        )
        .await
        .expect("sync");
        assert_eq!(
            tx.calls,
            vec![
                "ensure",
                "lock",
                "meter",
                "meter",
                "meter",
                "prune_meters",
                "prune_seats",
                "finish"
            ]
        );
        assert_eq!(tx.meters.len(), 3);
        let erpx_row = &tx.meters[0];
        assert_eq!(erpx_row.meter_kind, "ai");
        assert_eq!(erpx_row.funding_source, "erpx");
        assert_eq!(erpx_row.pricing_status, "unpriced");
        assert_eq!(
            erpx_row.source_key,
            "key:h1\0".to_owned() + "2026-09\0ai\0ai-erpx"
        );
        assert_eq!(erpx_row.request_status.as_deref(), Some("succeeded"));
        assert_eq!(erpx_row.gateway_status.as_deref(), Some("succeeded"));
        assert_eq!(erpx_row.provider.as_deref(), Some("p1"));
        assert_eq!(erpx_row.input_tokens, 11);
        assert_eq!(erpx_row.output_tokens, 7);
        assert_eq!(erpx_row.cost_status, "reconciled");
        assert_eq!(erpx_row.verified_cost_satang, Some(1000));
        assert_eq!(erpx_row.cost_evidence_key.as_deref(), Some("ev-1"));
        assert_eq!(erpx_row.cost_reconciled_at, Some(50));
        let byok_row = &tx.meters[1];
        assert_eq!(byok_row.funding_source, "byok");
        assert_eq!(byok_row.pricing_status, "byok");
        assert_eq!(
            byok_row.source_key,
            "key:h1\0".to_owned() + "2026-09\0ai\0ai-byok"
        );
        assert_eq!(byok_row.request_status.as_deref(), Some("succeeded"));
        assert_eq!(byok_row.gateway_status.as_deref(), Some("succeeded"));
        assert_eq!(byok_row.cost_status, "not_applicable");
        assert_eq!(byok_row.verified_cost_satang, None);
        let local_row = &tx.meters[2];
        assert_eq!(local_row.funding_source, "local");
        assert_eq!(local_row.pricing_status, "local");
        assert_eq!(
            local_row.source_key,
            "key:h1\0".to_owned() + "2026-09\0ai\0ai-local"
        );
        assert_eq!(local_row.request_status.as_deref(), Some("succeeded"));
        assert_eq!(local_row.gateway_status.as_deref(), Some("succeeded"));
        assert_eq!(local_row.cost_status, "not_applicable");
        assert_eq!(local_row.verified_cost_satang, None);
        assert_eq!(tx.finish_count, Some(3));
    }

    #[tokio::test]
    async fn sync_rejects_foreign_scope_item_status_and_conflicts() {
        let (_, hash) = recording_hash();
        let mut tx = FakeTx::default();
        let foreign = snapshot(vec![item("h1", "row-1")]);
        let mut wrong_holding = foreign.clone();
        wrong_holding.holding_id = "h2".to_owned();
        let error = sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &wrong_holding,
            1,
            "s",
            &hash,
        )
        .await
        .expect_err("scope");
        assert_eq!(error.code, "INVALID_USAGE_PROJECTION_SCOPE");
        let error = sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-13",
            &foreign,
            1,
            "s",
            &hash,
        )
        .await
        .expect_err("month");
        assert_eq!(error.code, "INVALID_USAGE_PROJECTION_SCOPE");
        let error = sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snapshot(vec![item("h2", "row-1")]),
            1,
            "s",
            &hash,
        )
        .await
        .expect_err("item");
        assert_eq!(error.code, "INVALID_USAGE_PROJECTION_ITEM");
        let mut bad_status = item("h1", "row-1");
        bad_status.pricing_status = "estimated".to_owned();
        let error = sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snapshot(vec![bad_status]),
            1,
            "s",
            &hash,
        )
        .await
        .expect_err("status");
        assert_eq!(error.code, "INVALID_USAGE_PROJECTION_STATUS");
        let mut changed = item("h1", "row-1");
        changed.quantity = Some(101);
        let error = sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snapshot(vec![item("h1", "row-1"), changed]),
            1,
            "s",
            &hash,
        )
        .await
        .expect_err("conflict");
        assert_eq!(error.code, "CONFLICTING_USAGE_SOURCE");
        let mut negative = item("h1", "row-1");
        negative.quantity = Some(-1);
        let error = sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snapshot(vec![negative]),
            1,
            "s",
            &hash,
        )
        .await
        .expect_err("negative");
        assert_eq!(error.code, "INVALID_USAGE_METER:quantity");
        assert!(tx.calls.is_empty());
    }

    #[tokio::test]
    async fn sync_stops_when_locked_header_is_newer() {
        let (_, hash) = recording_hash();
        let mut tx = FakeTx {
            locked_refreshed_at: Some(101),
            ..FakeTx::default()
        };
        sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snapshot(vec![item("h1", "row-1")]),
            100,
            "snap-1",
            &hash,
        )
        .await
        .expect("sync");
        assert_eq!(tx.calls, vec!["ensure", "lock"]);
    }

    #[tokio::test]
    async fn sync_principal_projection_intersects_and_hashes() {
        let (seen, hash) = recording_hash();
        let (start, end) = month_bounds("2026-09").expect("bounds");
        let mut snap = snapshot(vec![item("h1", "row-1")]);
        snap.seats = Some(SeatMeterFact {
            measured: true,
            users: vec![
                SeatMeterUserFact {
                    user_id: "u1".to_owned(),
                    intervals: vec![[start, end]],
                },
                SeatMeterUserFact {
                    user_id: "u2".to_owned(),
                    intervals: vec![[start, end]],
                },
            ],
        });
        let mut tx = FakeTx {
            since_at: Some(start),
            locked_refreshed_at: Some(1),
            accounts: vec![
                PrincipalAccount {
                    user_id: "u1".to_owned(),
                    status: Some("active".to_owned()),
                    platform_identity: false,
                },
                PrincipalAccount {
                    user_id: "u2".to_owned(),
                    status: Some("active".to_owned()),
                    platform_identity: true,
                },
            ],
            events: vec![
                PrincipalEvent {
                    id: 1,
                    user_id: "u1".to_owned(),
                    status: "active".to_owned(),
                    effective_at: start - 10,
                },
                PrincipalEvent {
                    id: 2,
                    user_id: "u1".to_owned(),
                    status: "suspended".to_owned(),
                    effective_at: start + 100,
                },
            ],
            ..FakeTx::default()
        };
        sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snap,
            100,
            "snap-1",
            &hash,
        )
        .await
        .expect("sync");
        assert_eq!(tx.finish_coverage.as_deref(), Some("measured"));
        assert_eq!(tx.seat_rows.len(), 1);
        assert_eq!(tx.seat_rows[0].intervals, vec![[start, start + 100]]);
        let expected_key = "billing-seat-v1\0h1\0".to_owned() + "2026-09\0u1";
        assert!(seen.lock().expect("seen").contains(&expected_key));
    }

    #[tokio::test]
    async fn sync_principal_unavailable_without_events_or_coverage() {
        let (_, hash) = recording_hash();
        let (start, end) = month_bounds("2026-09").expect("bounds");
        let mut snap = snapshot(vec![]);
        snap.seats = Some(SeatMeterFact {
            measured: true,
            users: vec![SeatMeterUserFact {
                user_id: "u1".to_owned(),
                intervals: vec![[start, end]],
            }],
        });
        let mut tx = FakeTx {
            since_at: Some(start + 1),
            locked_refreshed_at: Some(1),
            ..FakeTx::default()
        };
        sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snap,
            100,
            "snap-1",
            &hash,
        )
        .await
        .expect("sync");
        assert_eq!(tx.finish_coverage.as_deref(), Some("unavailable"));
        tx.since_at = Some(start);
        tx.accounts = vec![PrincipalAccount {
            user_id: "u1".to_owned(),
            status: Some("active".to_owned()),
            platform_identity: false,
        }];
        sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snap,
            100,
            "snap-2",
            &hash,
        )
        .await
        .expect("sync");
        assert_eq!(tx.finish_coverage.as_deref(), Some("unavailable"));
        snap.seats = Some(SeatMeterFact {
            measured: true,
            users: vec![SeatMeterUserFact {
                user_id: "u1".to_owned(),
                intervals: vec![[start + 10, start + 5]],
            }],
        });
        sync_holding_usage_projection(
            &mut tx,
            &binding("h1"),
            "2026-09",
            &snap,
            100,
            "snap-3",
            &hash,
        )
        .await
        .expect("sync");
        assert_eq!(tx.finish_coverage.as_deref(), Some("unavailable"));
    }

    struct FakeClock(i64);

    impl Clock for FakeClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct FakeIds(u64);

    impl IdentifierSource for FakeIds {
        fn next(&mut self) -> RecordId {
            self.0 += 1;
            RecordId::new(format!("snap-{}", self.0)).expect("id")
        }
    }

    #[derive(Default)]
    struct FakeSnapshots {
        fail: BTreeMap<String, bool>,
        calls: Vec<String>,
    }

    impl ProjectionSnapshotPort for FakeSnapshots {
        type Error = BusinessError;

        async fn snapshot(
            &mut self,
            binding: &UsageBinding,
            month: &str,
        ) -> Result<ProjectionSnapshot, Self::Error> {
            let key = format!("{}:{month}", binding.id);
            self.calls.push(key.clone());
            if self.fail.contains_key(&key) {
                return Err(BusinessError::invalid("FAKE_SNAPSHOT", "fake"));
            }
            Ok(ProjectionSnapshot {
                holding_id: binding.id.clone(),
                coverage: None,
                active_now: None,
                items: Vec::new(),
                seats: None,
            })
        }
    }

    #[derive(Default)]
    struct FakeSync {
        calls: Vec<String>,
    }

    impl ProjectionSyncPort for FakeSync {
        type Error = BusinessError;

        async fn sync(
            &mut self,
            binding: &UsageBinding,
            month: &str,
            _snapshot: &ProjectionSnapshot,
            _observed_at: i64,
            _snapshot_id: String,
            _hash: std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>,
        ) -> Result<(), Self::Error> {
            self.calls.push(format!("{}:{month}", binding.id));
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeHistory {
        facts: BTreeMap<String, ProjectionHistory>,
        fail: Vec<String>,
    }

    impl ProjectionHistoryPort for FakeHistory {
        type Error = BusinessError;

        async fn history(
            &mut self,
            binding: &UsageBinding,
        ) -> Result<ProjectionHistory, Self::Error> {
            if self.fail.contains(&binding.id) {
                return Err(BusinessError::invalid("FAKE_HISTORY", "fake"));
            }
            Ok(self.facts.get(&binding.id).cloned().unwrap_or_default())
        }
    }

    #[tokio::test]
    async fn refresh_skips_h003_and_collects_failures() {
        let (_, hash) = recording_hash();
        let hash: Arc<dyn Fn(&str) -> String + Send + Sync> = Arc::new(hash);
        let (start, _) = month_bounds("2026-09").expect("bounds");
        let now = start + 1000;
        let mut sync = FakeSync::default();
        let mut snapshots = FakeSnapshots {
            fail: BTreeMap::from([("h1:2026-08".to_owned(), true)]),
            ..FakeSnapshots::default()
        };
        let mut ids = FakeIds(0);
        let outcome = refresh_recent_usage_projections(
            &mut sync,
            &mut snapshots,
            &[binding("h1"), binding("h003"), binding("h2")],
            now,
            &FakeClock(now),
            &mut ids,
            &hash,
        )
        .await;
        assert_eq!(outcome.refreshed, 3);
        assert_eq!(outcome.unavailable, vec!["h1:2026-08".to_owned()]);
        assert_eq!(sync.calls, vec!["h1:2026-09", "h2:2026-08", "h2:2026-09"]);
    }

    #[tokio::test]
    async fn bootstrap_validates_window_skips_existing_and_history() {
        let (_, hash) = recording_hash();
        let hash: Arc<dyn Fn(&str) -> String + Send + Sync> = Arc::new(hash);
        let (start, _) = month_bounds("2026-09").expect("bounds");
        let now = start + 1000;
        let mut sync = FakeSync::default();
        let mut snapshots = FakeSnapshots::default();
        let mut ids = FakeIds(0);
        let error = bootstrap_usage_projection_history(UsageProjectionBootstrap {
            sync: &mut sync,
            snapshots: &mut snapshots,
            history: &mut FakeHistory::default(),
            bindings: &[binding("h1")],
            now,
            lookback_months: 0,
            clock: &FakeClock(now),
            identifiers: &mut ids,
            hash: &hash,
        })
        .await
        .expect_err("window");
        assert_eq!(error.code, "INVALID_USAGE_BACKFILL_WINDOW");
        let (june_start, _) = month_bounds("2026-06").expect("june");
        let mut history = FakeHistory {
            facts: BTreeMap::from([
                (
                    "h1".to_owned(),
                    ProjectionHistory {
                        ai_earliest: Some(june_start),
                        storage_earliest: None,
                        existing_months: vec!["2026-07".to_owned()],
                    },
                ),
                ("h2".to_owned(), ProjectionHistory::default()),
            ]),
            fail: vec!["h9".to_owned()],
        };
        let outcome = bootstrap_usage_projection_history(UsageProjectionBootstrap {
            sync: &mut sync,
            snapshots: &mut snapshots,
            history: &mut history,
            bindings: &[binding("h1"), binding("h2"), binding("h9")],
            now,
            lookback_months: 24,
            clock: &FakeClock(now),
            identifiers: &mut ids,
            hash: &hash,
        })
        .await
        .expect("bootstrap");
        assert_eq!(sync.calls, vec!["h1:2026-06"]);
        assert_eq!(outcome.refreshed, 1);
        assert_eq!(outcome.unavailable, vec!["h9:history".to_owned()]);
    }
}
