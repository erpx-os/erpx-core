//! Billing target assignment/price read. This is the bounded assignment
//! prerequisite for the target billing period; it does not rate, approve,
//! invoice or read a Holding database.
use crate::domain::target_pricing::{TargetPrice, month_bounds, number};
use erpx_platform_shared_server::public::{BusinessError, HoldingId};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetAssignment {
    pub effective_month: String,
    pub mode: String,
    pub price_id: String,
    pub service_started_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetAssignmentRead {
    pub assignment: Option<TargetAssignment>,
    pub price: Option<TargetPrice>,
}

#[derive(Clone, Debug, Default)]
pub struct TargetAssignmentRow {
    pub holding_id: String,
    pub effective_month: String,
    pub price_id: String,
    pub mode: String,
    pub service_started_at: String,
}

#[derive(Clone, Debug, Default)]
pub struct TargetPriceRow {
    pub id: String,
    pub effective_month: String,
    pub base_monthly_satang: String,
    pub included_original_bytes: String,
    pub storage_satang_per_gb_month: String,
    pub ai_markup_percent: Option<i32>,
    pub seat_terms_status: String,
    pub included_seats: Option<i32>,
    pub seat_monthly_satang: Option<String>,
    pub storage_allowance_mode: String,
    pub rating_enabled: bool,
}

fn invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "The target billing source is invalid.")
}

pub fn map_assignment(row: &TargetAssignmentRow) -> Result<TargetAssignment, BusinessError> {
    if !matches!(row.mode.as_str(), "shadow" | "sandbox_invoice") {
        return Err(invalid("INVALID_TARGET_MODE"));
    }
    let service_started_at = number(&row.service_started_at)?;
    if service_started_at < 1 {
        return Err(invalid("INVALID_SERVICE_START"));
    }
    Ok(TargetAssignment {
        effective_month: row.effective_month.clone(),
        mode: row.mode.clone(),
        price_id: row.price_id.clone(),
        service_started_at,
    })
}

pub fn map_price(row: &TargetPriceRow) -> Result<TargetPrice, BusinessError> {
    if !matches!(row.seat_terms_status.as_str(), "undefined" | "defined")
        || !matches!(
            row.storage_allowance_mode.as_str(),
            "holding_flat" | "per_paid_seat_time"
        )
    {
        return Err(invalid("INVALID_TARGET_PRICE"));
    }
    Ok(TargetPrice {
        id: row.id.clone(),
        effective_month: row.effective_month.clone(),
        base_monthly_satang: number(&row.base_monthly_satang)?,
        included_original_bytes: number(&row.included_original_bytes)?,
        storage_satang_per_gb_month: number(&row.storage_satang_per_gb_month)?,
        ai_markup_percent: row.ai_markup_percent.map(i64::from),
        seat_terms_status: row.seat_terms_status.clone(),
        included_seats: row.included_seats.map(i64::from),
        seat_monthly_satang: row
            .seat_monthly_satang
            .as_deref()
            .map(number)
            .transpose()?,
        storage_allowance_mode: row.storage_allowance_mode.clone(),
        rating_enabled: row.rating_enabled,
    })
}

pub fn read_target_assignment(
    holding: &HoldingId,
    month: &str,
    assignment_row: Option<TargetAssignmentRow>,
    price_row: Option<TargetPriceRow>,
) -> Result<TargetAssignmentRead, BusinessError> {
    let (month_start, month_end) = month_bounds(month)?;
    let _ = (holding, month_start, month_end);
    let assignment = assignment_row.as_ref().map(map_assignment).transpose()?;
    if let Some(assignment) = &assignment
        && assignment.effective_month.as_str() > month
    {
        return Err(invalid("INVALID_TARGET_ASSIGNMENT"));
    }
    let price = price_row.as_ref().map(map_price).transpose()?;
    if let Some(price) = &price
        && (price.effective_month.as_str() > month
            || assignment
                .as_ref()
                .is_some_and(|assignment| assignment.price_id != price.id))
    {
        return Err(invalid("INVALID_TARGET_PRICE"));
    }
    Ok(TargetAssignmentRead { assignment, price })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    fn price_row() -> TargetPriceRow {
        TargetPriceRow {
            id: "price".into(),
            effective_month: "2026-10".into(),
            base_monthly_satang: "149000".into(),
            included_original_bytes: "20000000000".into(),
            storage_satang_per_gb_month: "500".into(),
            ai_markup_percent: Some(10),
            seat_terms_status: "defined".into(),
            included_seats: Some(0),
            seat_monthly_satang: Some("49900".into()),
            storage_allowance_mode: "holding_flat".into(),
            rating_enabled: true,
        }
    }

    #[test]
    fn map_price_missing_cost_text_fails_closed_and_true_zero_passes() {
        for missing in ["", "   "] {
            let mut rows = Vec::new();
            let mut row = price_row();
            row.base_monthly_satang = missing.into();
            rows.push(row);
            let mut row = price_row();
            row.included_original_bytes = missing.into();
            rows.push(row);
            let mut row = price_row();
            row.storage_satang_per_gb_month = missing.into();
            rows.push(row);
            let mut row = price_row();
            row.seat_monthly_satang = Some(missing.into());
            rows.push(row);
            for row in &rows {
                let error = map_price(row).unwrap_err();
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "INVALID_TARGET_NUMBER");
            }
        }
        let mut row = price_row();
        let mut missing_fee = row.clone();
        missing_fee.seat_monthly_satang = None;
        assert_eq!(map_price(&missing_fee).unwrap().seat_monthly_satang, None);
        let mut missing_markup = row.clone();
        missing_markup.ai_markup_percent = None;
        assert_eq!(map_price(&missing_markup).unwrap().ai_markup_percent, None);
        row.base_monthly_satang = "0".into();
        row.included_original_bytes = " 0 ".into();
        row.storage_satang_per_gb_month = "0".into();
        row.seat_monthly_satang = Some("0".into());
        let price = map_price(&row).unwrap();
        assert_eq!(price.base_monthly_satang, 0);
        assert_eq!(price.included_original_bytes, 0);
        assert_eq!(price.storage_satang_per_gb_month, 0);
        assert_eq!(price.seat_monthly_satang, Some(0));
    }

    #[test]
    fn map_assignment_missing_start_fails_closed_and_zero_is_invalid_start() {
        let row = TargetAssignmentRow {
            holding_id: "h001".into(),
            effective_month: "2026-10".into(),
            price_id: "price".into(),
            mode: "shadow".into(),
            service_started_at: "".into(),
        };
        let error = map_assignment(&row).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "INVALID_TARGET_NUMBER");
        let mut zero = row.clone();
        zero.service_started_at = "0".into();
        assert_eq!(
            map_assignment(&zero).unwrap_err().code,
            "INVALID_SERVICE_START"
        );
        let mut started = row;
        started.service_started_at = "1791000000000".into();
        assert_eq!(
            map_assignment(&started).unwrap().service_started_at,
            1_791_000_000_000
        );
    }

    #[test]
    fn read_target_assignment_missing_price_number_fails_closed_and_zero_passes() {
        let holding = HoldingId::new("h001").unwrap();
        let mut missing = price_row();
        missing.base_monthly_satang = "".into();
        let error =
            read_target_assignment(&holding, "2026-10", None, Some(missing)).unwrap_err();
        assert_eq!(error.code, "INVALID_TARGET_NUMBER");
        let mut zero = price_row();
        zero.base_monthly_satang = "0".into();
        zero.included_original_bytes = "0".into();
        zero.storage_satang_per_gb_month = "0".into();
        zero.seat_monthly_satang = Some("0".into());
        let read =
            read_target_assignment(&holding, "2026-10", None, Some(zero)).unwrap();
        assert_eq!(read.price.unwrap().base_monthly_satang, 0);
    }
}
