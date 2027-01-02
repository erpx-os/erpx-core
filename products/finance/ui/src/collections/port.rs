use erpx_client::wire::{escape, text_of};
use erpx_client::{ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, STALE_SCOPE, access_of_body, context_user_id, data_of,
    fixed_nonce_key, opt_str, req_minor, req_text, signed_money_ok, tax_month_ok, tax_rows,
    valid_date,
};


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionInvoice {
    pub id: String,
    pub invoice_number: String,
    pub due_date: String,
    pub currency: String,
    pub outstanding_minor: i64,
    pub version: i64,
    pub party_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionCase {
    pub id: String,
    pub invoice_id: String,
    pub invoice_version: i64,
    pub current_invoice_version: i64,
    pub as_of_date: String,
    pub stage: String,
    pub amount_minor: i64,
    pub currency: String,
    pub message: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
    pub parent_case_id: Option<String>,
    pub revision_number: Option<i64>,
    pub revision_reason: Option<String>,
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionPage {
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionWorkspace {
    pub as_of: String,
    pub invoices: Vec<CollectionInvoice>,
    pub cases: Vec<CollectionCase>,
    pub invoice_page: CollectionPage,
    pub case_page: CollectionPage,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashForecastMonth {
    pub month: String,
    pub movement: String,
    pub closing: String,
    pub invoice_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashForecast {
    pub chart_id: String,
    pub as_of: String,
    pub currency: String,
    pub opening: String,
    pub basis: String,
    pub months: Vec<CashForecastMonth>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionPrepareInput {
    pub invoice_id: String,
    pub expected_version: i64,
    pub as_of: String,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionReviseInput {
    pub expected_version: i64,
    pub expected_invoice_version: i64,
    pub as_of: String,
    pub message: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedCollection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub message: String,
    pub stage: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisedCollection {
    pub id: String,
    pub root_id: String,
    pub parent_id: String,
    pub revision: i64,
    pub version: i64,
    pub status: String,
    pub message: String,
    pub stage: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedCollection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub adapter: Option<String>,
}

fn collection_invoice_of(row: &Value) -> Option<CollectionInvoice> {
    Some(CollectionInvoice {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        invoice_number: req_text(row, "invoice_number")?,
        due_date: req_text(row, "due_date").filter(|value| valid_date(value))?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        outstanding_minor: req_minor(row, "outstanding_minor")
            .filter(|value| *value > 0)?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        party_name: req_text(row, "party_name")?,
    })
}

fn collection_case_of(row: &Value) -> Option<CollectionCase> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "approved" | "test_delivered" | "cancelled" | "superseded"
    ) {
        return None;
    }
    let current = req_minor(row, "current_invoice_version")
        .filter(|value| *value >= 1)
        .or_else(|| req_minor(row, "invoice_version"))?;
    let is_current = match row.get("is_current") {
        None | Some(Value::Null) => true,
        Some(value) => match value.as_i64() {
            Some(0) => false,
            Some(1) => true,
            _ => return None,
        },
    };
    Some(CollectionCase {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        invoice_id: req_text(row, "invoice_id")?,
        invoice_version: req_minor(row, "invoice_version")
            .filter(|value| *value >= 1)?,
        current_invoice_version: current,
        as_of_date: req_text(row, "as_of_date").filter(|value| valid_date(value))?,
        stage: req_text(row, "stage")?,
        amount_minor: req_minor(row, "amount_minor").filter(|value| *value > 0)?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        message: req_text(row, "message")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
        parent_case_id: opt_str(row, "parent_case_id")
            .filter(|value| !value.is_empty()),
        revision_number: match row.get("revision_number") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().filter(|number| *number >= 1)?),
        },
        revision_reason: opt_str(row, "revision_reason")
            .filter(|value| !value.is_empty()),
        is_current,
    })
}

pub(super) fn collection_page_of(row: &Value) -> Option<CollectionPage> {
    Some(CollectionPage {
        next_cursor: opt_str(row, "nextCursor").filter(|value| !value.is_empty()),
        previous_cursor: opt_str(row, "previousCursor")
            .filter(|value| !value.is_empty()),
    })
}

fn collection_context_of(
    body: &str,
    company: Option<&str>,
    user: Option<&str>,
) -> Result<(), FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed collection workspace".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let context = root
        .get("context")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let claimed = text_of(context, "companyId").ok_or_else(malformed)?;
    if company != Some(claimed) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
    }
    if let Some(user) = user {
        if text_of(context, "userId") != Some(user) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
    }
    Ok(())
}

fn collection_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
    as_of: Option<&str>,
    company: Option<&str>,
) -> Result<CollectionWorkspace, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed collection workspace".into());
    let pages = data.get("pages").ok_or_else(malformed)?;
    let case_rows = data
        .get("cases")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    for row in case_rows {
        let owner = req_text(row, "company_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?;
        if company != Some(owner.as_str()) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
    }
    let workspace = CollectionWorkspace {
        as_of: req_text(data, "asOf")
            .filter(|value| valid_date(value))
            .ok_or_else(malformed)?,
        invoices: {
            let invoices =
                tax_rows(data, "invoices", collection_invoice_of).ok_or_else(malformed)?;
            let mut seen = std::collections::HashSet::new();
            if invoices.iter().any(|invoice| !seen.insert(invoice.id.as_str())) {
                return Err(malformed());
            }
            invoices
        },
        cases: {
            let cases = tax_rows(data, "cases", collection_case_of).ok_or_else(malformed)?;
            let mut seen = std::collections::HashSet::new();
            if cases.iter().any(|case| !seen.insert(case.id.as_str())) {
                return Err(malformed());
            }
            cases
        },
        invoice_page: collection_page_of(pages.get("invoices").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        case_page: collection_page_of(pages.get("cases").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        access,
        viewer_id,
    };
    if as_of.is_some_and(|want| workspace.as_of != want.trim()) {
        return Err(malformed());
    }
    Ok(workspace)
}

fn cash_forecast_context_of(
    body: &str,
    company: Option<&str>,
    user: Option<&str>,
) -> Result<(), FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed cash forecast".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let context = match root.get("context") {
        None | Some(Value::Null) => return Ok(()),
        Some(value) => value,
    };
    if !context.is_object() {
        return Err(malformed());
    }
    match context.get("companyId") {
        None | Some(Value::Null) => {}
        Some(Value::String(claimed)) if !claimed.is_empty() => {
            if company.is_some_and(|want| want != claimed.as_str()) {
                return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
            }
        }
        _ => return Err(malformed()),
    }
    match context.get("userId") {
        None | Some(Value::Null) => {}
        Some(Value::String(claimed)) if !claimed.is_empty() => {
            if user.is_some_and(|want| want != claimed.as_str()) {
                return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
            }
        }
        _ => return Err(malformed()),
    }
    Ok(())
}

fn cash_forecast_of(
    data: &Value,
    access: Access,
    chart_id: &str,
    as_of: Option<&str>,
) -> Result<CashForecast, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed cash forecast".into());
    let rows_raw = data
        .get("months")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut months = Vec::new();
    for row in rows_raw {
        let ids_raw = row
            .get("invoiceIds")
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        let mut invoice_ids = Vec::new();
        for id in ids_raw {
            invoice_ids.push(
                id.as_str()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(malformed)?
                    .to_owned(),
            );
        }
        months.push(CashForecastMonth {
            month: req_text(row, "month")
                .filter(|value| tax_month_ok(value))
                .ok_or_else(malformed)?,
            movement: req_text(row, "movement")
                .filter(|value| signed_money_ok(value))
                .ok_or_else(malformed)?,
            closing: req_text(row, "closing")
                .filter(|value| signed_money_ok(value))
                .ok_or_else(malformed)?,
            invoice_ids,
        });
    }
    let forecast = CashForecast {
        chart_id: req_text(data, "chartId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        as_of: req_text(data, "asOf")
            .filter(|value| valid_date(value))
            .ok_or_else(malformed)?,
        currency: req_text(data, "currency")
            .filter(|value| value.chars().count() == 3)
            .ok_or_else(malformed)?,
        opening: req_text(data, "opening")
            .filter(|value| signed_money_ok(value))
            .ok_or_else(malformed)?,
        basis: req_text(data, "basis").ok_or_else(malformed)?,
        months,
        access,
    };
    if forecast.chart_id != chart_id
        || as_of.is_some_and(|want| forecast.as_of != want.trim())
    {
        return Err(malformed());
    }
    Ok(forecast)
}

fn prepared_collection_of(data: &Value) -> Result<PreparedCollection, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared collection".into());
    let prepared = PreparedCollection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        message: req_text(data, "message").ok_or_else(malformed)?,
        stage: req_text(data, "stage").ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn revised_collection_of(
    data: &Value,
    parent_id: &str,
) -> Result<RevisedCollection, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed revised collection".into());
    let revised = RevisedCollection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        root_id: req_text(data, "rootId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        parent_id: req_text(data, "parentId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        revision: req_minor(data, "revision")
            .filter(|value| *value >= 2)
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        message: req_text(data, "message").ok_or_else(malformed)?,
        stage: req_text(data, "stage").ok_or_else(malformed)?,
    };
    if revised.parent_id != parent_id
        || revised.status != "draft"
        || revised.version != 1
        || revised.id == parent_id
    {
        return Err(malformed());
    }
    Ok(revised)
}

fn decided_collection_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    action: &str,
) -> Result<DecidedCollection, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed collection decision".into());
    let decided = DecidedCollection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        adapter: opt_str(data, "adapter").filter(|value| !value.is_empty()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = match action {
        "approve" => "approved",
        "cancel" => "cancelled",
        _ => "test_delivered",
    };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

fn collection_message_ok(text: &Option<String>) -> bool {
    text.as_ref()
        .is_none_or(|value| (3..=4000).contains(&value.trim().encode_utf16().count()))
}

pub fn validate_collection_prepare(input: &CollectionPrepareInput) -> Result<(), String> {
    if input.invoice_id.trim().is_empty() {
        return Err("Choose the overdue invoice.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the invoice, then prepare the case again.".into());
    }
    if !valid_date(input.as_of.trim()) {
        return Err("Choose a valid as-of date.".into());
    }
    if !collection_message_ok(&input.message) {
        return Err("Give a message of at least 3 characters (at most 4,000), or leave it blank.".into());
    }
    Ok(())
}

pub fn collection_prepare_body(input: &CollectionPrepareInput) -> Result<String, String> {
    validate_collection_prepare(input)?;
    let mut body = serde_json::json!({
        "invoiceId": input.invoice_id.trim(),
        "expectedVersion": input.expected_version,
        "asOf": input.as_of.trim(),
    });
    if let Some(message) = &input.message {
        body["message"] = Value::String(message.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_collection_revise(input: &CollectionReviseInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version)
        || !(1..=9_007_199_254_740_990).contains(&input.expected_invoice_version)
    {
        return Err("Refresh the case and invoice, then revise it again.".into());
    }
    if !valid_date(input.as_of.trim()) {
        return Err("Choose a valid as-of date.".into());
    }
    if !collection_message_ok(&input.message) {
        return Err("Give a message of at least 3 characters (at most 4,000), or leave it blank.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a revision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn collection_revise_body(input: &CollectionReviseInput) -> Result<String, String> {
    validate_collection_revise(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "expectedInvoiceVersion": input.expected_invoice_version,
        "asOf": input.as_of.trim(),
        "reason": input.reason.trim(),
    });
    if let Some(message) = &input.message {
        body["message"] = Value::String(message.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_collection_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the collection case, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn collection_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_collection_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn collection_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-collection-prepare", nonce)
}

pub fn collection_revise_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-collection-revise", nonce)
}

pub fn collection_decision_key(action: &str, nonce: &str) -> Option<String> {
    match action {
        "approve" => fixed_nonce_key("finance-collection-approve", nonce),
        "cancel" => fixed_nonce_key("finance-collection-cancel", nonce),
        "test-deliver" => fixed_nonce_key("finance-collection-test-deliver", nonce),
        _ => None,
    }
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn collection_workspace_data(
        &self,
        as_of: Option<&str>,
        invoice_cursor: Option<&str>,
        case_cursor: Option<&str>,
    ) -> Result<CollectionWorkspace, FinanceError> {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&held, user.as_deref());
        let mut query: Vec<String> = Vec::new();
        if let Some(value) = as_of {
            query.push(format!("asOf={}", escape(value)));
        }
        if let Some(value) = invoice_cursor {
            query.push(format!("invoiceCursor={}", escape(value)));
        }
        if let Some(value) = case_cursor {
            query.push(format!("caseCursor={}", escape(value)));
        }
        let suffix = if query.is_empty() {
            "/collection-cases".to_owned()
        } else {
            format!("/collection-cases?{}", query.join("&"))
        };
        let reply = self.get(&suffix)?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        collection_context_of(&reply.body, company.as_deref(), user.as_deref())?;
        let data = data_of(&reply.body)?;
        collection_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
            as_of,
            company.as_deref(),
        )
    }

    pub(super) fn cash_forecast_data(
        &self,
        chart_id: &str,
        as_of: Option<&str>,
    ) -> Result<CashForecast, FinanceError> {
        let chart_id = chart_id.trim();
        if chart_id.is_empty() {
            return Err(FinanceError::Invalid("chart id is required".into()));
        }
        let mut suffix = format!("/cash-forecast?chartId={}", escape(chart_id));
        if let Some(value) = as_of {
            suffix.push_str(&format!("&asOf={}", escape(value)));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let reply = self.get(&suffix)?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        cash_forecast_context_of(
            &reply.body,
            company.as_deref(),
            self.context_user.as_deref(),
        )?;
        let data = data_of(&reply.body)?;
        cash_forecast_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            chart_id,
            as_of,
        )
    }

    pub(super) fn collection_post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, FinanceError> {
        self.tax_post(suffix, body, key)
    }

    pub(super) fn prepare_collection_record(
        &self,
        input: &CollectionPrepareInput,
        key: &str,
    ) -> Result<PreparedCollection, FinanceError> {
        let body = collection_prepare_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.collection_post("/collection-cases", &body, key)?;
        prepared_collection_of(&data_of(&reply.body)?)
    }

    pub(super) fn revise_collection_record(
        &self,
        id: &str,
        input: &CollectionReviseInput,
        key: &str,
    ) -> Result<RevisedCollection, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("collection case id is required".into()));
        }
        let body = collection_revise_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/collection-cases/{}/revise", escape(id));
        let reply = self.collection_post(&suffix, &body, key)?;
        revised_collection_of(&data_of(&reply.body)?, id)
    }

    pub(super) fn decide_collection_record(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedCollection, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("collection case id is required".into()));
        }
        let action = action.trim();
        if !matches!(action, "approve" | "cancel" | "test-deliver") {
            return Err(FinanceError::Invalid("unknown collection action".into()));
        }
        let body = collection_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/collection-cases/{}/{}", escape(id), action);
        let reply = self.collection_post(&suffix, &body, key)?;
        decided_collection_of(&data_of(&reply.body)?, id, expected_version, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, STALE_SCOPE};
    use erpx_client::wire::valid_command_key;
    use erpx_client::{Context, Transport, TransportResponse};

    struct Fake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    }

    impl Transport for Fake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used here".into())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.seen
                .lock()
                .expect("lock")
                .push((url.to_owned(), body.to_owned(), key));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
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

    struct QueueFake {
        replies: std::sync::Arc<
            std::sync::Mutex<std::collections::VecDeque<Result<TransportResponse, String>>>,
        >,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for QueueFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            self.replies
                .lock()
                .expect("lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".into()))
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn reply(body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: body.to_owned(),
        })
    }


    fn get_port(
        replies: Vec<Result<TransportResponse, String>>,
    ) -> (
        HttpFinancePort<QueueFake>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            QueueFake {
                replies: std::sync::Arc::new(std::sync::Mutex::new(replies.into_iter().collect())),
                seen: seen.clone(),
            },
        );
        (port, seen)
    }

    fn collection_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "asOf": "2026-02-10",
                "invoices": [
                    {"id":"inv-1","invoice_number":"INV-1","due_date":"2026-01-01","currency":"THB","outstanding_minor":107000,"version":3,"party_name":"Acme Co"}
                ],
                "cases": [
                    {"id":"case-1","company_id":"co-a","invoice_id":"inv-1","invoice_version":3,"current_invoice_version":3,"as_of_date":"2026-02-10","stage":"overdue_7","amount_minor":107000,"currency":"THB","message":"Please settle invoice INV-1.","status":"draft","version":1,"prepared_by":"user-1","reviewed_by":null,"review_reason":null,"parent_case_id":null,"revision_number":null,"revision_reason":null,"is_current":1}
                ],
                "pages": {
                    "invoices": {"nextCursor": "inv-next", "previousCursor": null},
                    "cases": {"nextCursor": null, "previousCursor": null}
                }
            },
            "context": {"companyId": "co-a", "permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    #[test]
    fn collection_workspace_parses_pages() {
        let (port, seen) = get_port(vec![reply(&collection_workspace_body())]);
        let port = port.with_context(
            Context::new("co-a", "asg-a", 1, 1, None, None).expect("context"),
        );
        let ws = run(port.get_collection_workspace(Some("2026-02-10"), None, None))
            .expect("workspace");
        assert_eq!(ws.as_of, "2026-02-10");
        assert_eq!(ws.invoices[0].invoice_number, "INV-1");
        assert_eq!(ws.invoices[0].outstanding_minor, 107000);
        assert_eq!(ws.cases[0].status, "draft");
        assert!(ws.cases[0].is_current);
        assert_eq!(ws.invoice_page.next_cursor.as_deref(), Some("inv-next"));
        assert_eq!(ws.case_page.next_cursor, None);
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/collection-cases?asOf=2026-02-10"));
    }

    #[test]
    fn collection_workspace_rejects_duplicate_case_ids() {
        let mut body: serde_json::Value =
            serde_json::from_str(&collection_workspace_body()).expect("body");
        let duplicate = body["data"]["cases"][0].clone();
        body["data"]["cases"]
            .as_array_mut()
            .expect("cases")
            .push(duplicate);
        let port = get_port(vec![reply(&body.to_string())]).0.with_context(
            Context::new("co-a", "asg-a", 1, 1, None, None).expect("context"),
        );
        assert!(matches!(
            run(port.get_collection_workspace(None, None, None)),
            Err(FinanceError::Unavailable(_))
        ));
    }

    #[test]
    fn collection_workspace_rejects_duplicate_invoice_ids() {
        let mut body: serde_json::Value =
            serde_json::from_str(&collection_workspace_body()).expect("body");
        let duplicate = body["data"]["invoices"][0].clone();
        body["data"]["invoices"]
            .as_array_mut()
            .expect("invoices")
            .push(duplicate);
        let port = get_port(vec![reply(&body.to_string())]).0.with_context(
            Context::new("co-a", "asg-a", 1, 1, None, None).expect("context"),
        );
        assert!(matches!(
            run(port.get_collection_workspace(None, None, None)),
            Err(FinanceError::Unavailable(_))
        ));
    }

    #[test]
    fn collection_workspace_rejects_wrong_company_user_row_and_as_of() {
        let stale = FinanceError::Unavailable(STALE_SCOPE.into());
        let held = |body: String| {
            get_port(vec![reply(&body)]).0.with_context(
                Context::new("co-a", "asg-a", 1, 1, None, None).expect("context"),
            )
        };
        let wrong_company = held(collection_workspace_body().replace("co-a", "co-b"));
        assert_eq!(
            run(wrong_company.get_collection_workspace(None, None, None))
                .expect_err("wrong company"),
            stale
        );
        let wrong_user = held(collection_workspace_body()).with_context_user("user-1");
        assert_eq!(
            run(wrong_user.get_collection_workspace(None, None, None))
                .expect_err("wrong user"),
            stale
        );
        let no_held = get_port(vec![reply(&collection_workspace_body())]).0;
        assert_eq!(
            run(no_held.get_collection_workspace(None, None, None))
                .expect_err("no held context"),
            stale
        );
        let mut foreign: serde_json::Value =
            serde_json::from_str(&collection_workspace_body()).expect("body");
        foreign["data"]["cases"][0]["company_id"] = serde_json::json!("co-b");
        let foreign_row = held(foreign.to_string());
        assert_eq!(
            run(foreign_row.get_collection_workspace(None, None, None))
                .expect_err("foreign case row"),
            stale
        );
        for variant in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!(1),
        ] {
            let mut bad_row: serde_json::Value =
                serde_json::from_str(&collection_workspace_body()).expect("body");
            bad_row["data"]["cases"][0]["company_id"] = variant;
            assert_eq!(
                run(held(bad_row.to_string()).get_collection_workspace(None, None, None))
                    .expect_err("invalid case company"),
                FinanceError::Unavailable("malformed collection workspace".to_owned())
            );
        }
        let mut missing: serde_json::Value =
            serde_json::from_str(&collection_workspace_body()).expect("body");
        missing["data"]["cases"][0].as_object_mut().expect("row").remove("company_id");
        assert_eq!(
            run(held(missing.to_string()).get_collection_workspace(None, None, None))
                .expect_err("missing case company"),
            FinanceError::Unavailable("malformed collection workspace".to_owned())
        );
        let wrong_as_of = held(collection_workspace_body());
        assert_eq!(
            run(wrong_as_of.get_collection_workspace(Some("2026-02-11"), None, None))
                .expect_err("wrong as-of"),
            FinanceError::Unavailable("malformed collection workspace".to_owned())
        );
        assert!(collection_context_of(&collection_workspace_body(), Some("co-a"), None).is_ok());
        assert!(collection_context_of(&collection_workspace_body(), Some("co-a"), Some("user-1")).is_err());
        assert!(collection_context_of(r#"{"data":{},"context":{"permissions":[]}}"#, Some("co-a"), None).is_err());
    }

    #[test]
    fn cash_forecast_parses_months() {
        let body = serde_json::json!({
            "data": {
                "chartId": "chart-1",
                "asOf": "2026-02-10",
                "currency": "THB",
                "opening": "500.00",
                "basis": "Due dates and recorded amounts.",
                "months": [
                    {"month":"2026-02","movement":"1070.00","closing":"1570.00","invoiceIds":["inv-1"]},
                    {"month":"2026-03","movement":"-200.00","closing":"1370.00","invoiceIds":[]}
                ]
            },
            "context": {"permissions": ["finance.read"]}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let forecast = run(port.get_cash_forecast("chart-1", Some("2026-02-10"))).expect("forecast");
        assert_eq!(forecast.opening, "500.00");
        assert_eq!(forecast.months.len(), 2);
        assert_eq!(forecast.months[0].invoice_ids, vec!["inv-1".to_owned()]);
        assert_eq!(forecast.months[1].movement, "-200.00");
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/cash-forecast?chartId=chart-1&asOf=2026-02-10"));
    }

    #[test]
    fn cash_forecast_rejects_wrong_scope_reply() {
        let body = |chart_id: &str, as_of: &str| {
            serde_json::json!({
                "data": {
                    "chartId": chart_id,
                    "asOf": as_of,
                    "currency": "THB",
                    "opening": "500.00",
                    "basis": "Due dates and recorded amounts.",
                    "months": []
                },
                "context": {"permissions": ["finance.read"]}
            })
            .to_string()
        };
        let (port, _) = get_port(vec![reply(&body("chart-2", "2026-02-10"))]);
        let err = run(port.get_cash_forecast("chart-1", Some("2026-02-10")))
            .expect_err("wrong chart");
        assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
        let (port, _) = get_port(vec![reply(&body("chart-1", "2026-02-11"))]);
        let err = run(port.get_cash_forecast("chart-1", Some("2026-02-10")))
            .expect_err("wrong as-of");
        assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
        let (port, _) = get_port(vec![reply(&body("chart-1", "2026-02-11"))]);
        let forecast = run(port.get_cash_forecast("chart-1", None)).expect("unscoped as-of");
        assert_eq!(forecast.as_of, "2026-02-11");
    }

    #[test]
    fn cash_forecast_rejects_foreign_envelope_company() {
        fn held_forecast(company_id: Option<&str>) -> HttpFinancePort<QueueFake> {
            let mut context = serde_json::json!({"permissions": ["finance.read"]});
            if let Some(company_id) = company_id {
                context["companyId"] = serde_json::json!(company_id);
            }
            let text = serde_json::json!({
                "data": {
                    "chartId": "chart-1",
                    "asOf": "2026-02-10",
                    "currency": "THB",
                    "opening": "500.00",
                    "basis": "Due dates and recorded amounts.",
                    "months": []
                },
                "context": context
            })
            .to_string();
            get_port(vec![reply(&text)]).0.with_context(
                Context::new("co-a", "asg-a", 1, 1, None, None).expect("context"),
            )
        }
        assert_eq!(
            run(held_forecast(Some("co-b")).get_cash_forecast("chart-1", None))
                .expect_err("foreign envelope company"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        let owned = run(held_forecast(Some("co-a")).get_cash_forecast("chart-1", None))
            .expect("owned envelope company");
        assert_eq!(owned.chart_id, "chart-1");
        let unscoped = run(held_forecast(None).get_cash_forecast("chart-1", None))
            .expect("envelope without company claim");
        assert_eq!(unscoped.chart_id, "chart-1");
    }

    #[test]
    fn cash_forecast_rejects_malformed_envelope_claims() {
        fn forecast_port(context: Value) -> HttpFinancePort<QueueFake> {
            let text = serde_json::json!({
                "data": {
                    "chartId": "chart-1",
                    "asOf": "2026-02-10",
                    "currency": "THB",
                    "opening": "500.00",
                    "basis": "Due dates and recorded amounts.",
                    "months": []
                },
                "context": context
            })
            .to_string();
            get_port(vec![reply(&text)]).0.with_context(
                Context::new("co-a", "asg-a", 1, 1, None, None).expect("context"),
            )
        }
        for claimed in [
            serde_json::json!(""),
            serde_json::json!(123),
            serde_json::json!({"id": "co-a"}),
        ] {
            let err = run(
                forecast_port(serde_json::json!({"companyId": claimed}))
                    .get_cash_forecast("chart-1", None),
            )
            .expect_err("malformed company claim");
            assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
        }
        let err = run(
            forecast_port(serde_json::json!("co-a")).get_cash_forecast("chart-1", None),
        )
        .expect_err("non-object context");
        assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
        let foreign_user = run(
            forecast_port(serde_json::json!({"companyId": "co-a", "userId": "user-2"}))
                .with_context_user("user-1")
                .get_cash_forecast("chart-1", None),
        )
        .expect_err("foreign envelope user");
        assert_eq!(foreign_user, FinanceError::Unavailable(STALE_SCOPE.into()));
        let bad_user = run(
            forecast_port(serde_json::json!({"companyId": "co-a", "userId": 123}))
                .with_context_user("user-1")
                .get_cash_forecast("chart-1", None),
        )
        .expect_err("malformed user claim");
        assert!(matches!(bad_user, FinanceError::Unavailable(_)), "{bad_user}");
        let owned = run(
            forecast_port(serde_json::json!({"companyId": "co-a", "userId": "user-1"}))
                .with_context_user("user-1")
                .get_cash_forecast("chart-1", None),
        )
        .expect("owned envelope company and user");
        assert_eq!(owned.chart_id, "chart-1");
    }

    #[test]
    fn collection_bodies_and_keys_are_exact() {
        let prepare = CollectionPrepareInput {
            invoice_id: "inv-1".to_owned(),
            expected_version: 3,
            as_of: "2026-02-10".to_owned(),
            message: None,
        };
        assert_eq!(
            collection_prepare_body(&prepare).expect("body"),
            r#"{"asOf":"2026-02-10","expectedVersion":3,"invoiceId":"inv-1"}"#
        );
        let mut bad = prepare.clone();
        bad.message = Some("no".to_owned());
        assert!(collection_prepare_body(&bad).is_err());
        let revise = CollectionReviseInput {
            expected_version: 1,
            expected_invoice_version: 3,
            as_of: "2026-02-11".to_owned(),
            message: Some("Revised wording here".to_owned()),
            reason: "Correct the amount".to_owned(),
        };
        assert_eq!(
            collection_revise_body(&revise).expect("body"),
            r#"{"asOf":"2026-02-11","expectedInvoiceVersion":3,"expectedVersion":1,"message":"Revised wording here","reason":"Correct the amount"}"#
        );
        assert_eq!(
            collection_decision_body(1, "  Message checked  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Message checked"}"#
        );
        assert!(collection_decision_body(1, "no").is_err());
        for key in [
            collection_prepare_key("0123456789abcdef0123456789abcdef"),
            collection_revise_key("0123456789abcdef0123456789abcdef"),
            collection_decision_key("approve", "0123456789abcdef0123456789abcdef"),
            collection_decision_key("cancel", "0123456789abcdef0123456789abcdef"),
            collection_decision_key("test-deliver", "0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(collection_decision_key("bogus", "0123456789abcdef0123456789abcdef"), None);
        assert_eq!(collection_prepare_key("short"), None);
    }

    #[test]
    fn prepare_collection_posts_and_decide_rejects_bad_reason() {
        let prepared_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"case-9","message":"Please settle.","stage":"overdue_7","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: prepared_seen.clone(),
            },
        );
        let input = CollectionPrepareInput {
            invoice_id: "inv-1".to_owned(),
            expected_version: 3,
            as_of: "2026-02-10".to_owned(),
            message: None,
        };
        let key = collection_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_collection(&input, &key)).expect("prepared");
        assert_eq!(prepared.id, "case-9");
        assert_eq!(prepared.stage, "overdue_7");
        {
            let calls = prepared_seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/collection-cases"));
            assert_eq!(calls[0].2, key);
        }
        let decide_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 409,
                body: r#"{"error":{"code":"SELF_REVIEW_FORBIDDEN","message":"Another person must approve."},"context":{}}"#
                    .to_owned(),
                seen: decide_seen.clone(),
            },
        );
        let decide_key = collection_decision_key("approve", "0123456789abcdef0123456789abcdef")
            .expect("key");
        let err = run(port.decide_collection("case-1", "approve", 1, "no", &decide_key))
            .expect_err("short");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(decide_seen.lock().expect("lock").is_empty());
        let decided = run(port.decide_collection(
            "case-1",
            "approve",
            1,
            "Message checked",
            &decide_key,
        ));
        assert_eq!(
            decided.expect_err("conflict"),
            FinanceError::Conflict("Another person must approve.".to_owned())
        );
        let calls = decide_seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/collection-cases/case-1/approve"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Message checked"}"#);
        assert_eq!(calls[0].2, decide_key);
    }
}
