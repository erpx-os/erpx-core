use erpx_client::wire::escape;
use erpx_client::{Context, ContextIdentity, Transport};
use serde_json::Value;

use super::{
    currency_upper_ok, data_of, req_minor, req_text, valid_date, FetchError, FinanceError,
    HttpFinancePort, IssuedSalesReceipt, SalesReceiptAllocation, SalesReceiptDetail,
    SalesReceiptExportData, MAX_MINOR, STALE_SCOPE,
};

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn sales_receipt_data(&self, id: &str) -> Result<Option<SalesReceiptDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("sales receipt id is required".into()));
        }
        let suffix = format!("/sales/receipts/{}", escape(id));
        match self.send(&suffix) {
            Ok(reply) => {
                let data = data_of(&reply.body)?;
                let malformed = || FinanceError::Unavailable("malformed sales receipt".into());
                let receipt = sales_receipt_detail_of(&data, id).ok_or_else(malformed)?;
                Ok(Some(receipt))
            }
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if code == "RECEIPT_NOT_FOUND" => Ok(None),
            Err(FetchError::Http {
                status: 503,
                code: Some(code),
                ..
            }) if code == "NATIVE_FINANCE_RECEIPT_REQUIRED" => {
                self.field_sales_receipt_data(id)
            }
            Err(error) => Err(error.into_error()),
        }
    }

    pub(super) fn field_receipt_workspace(
        &self,
        id: &str,
    ) -> Result<(Context, String, Value), FinanceError> {
        let stale = || FinanceError::Unavailable(STALE_SCOPE.into());
        let malformed = || FinanceError::Unavailable("malformed sales receipt".into());
        let held = self.held_context().ok_or_else(stale)?;
        if held.company().is_empty() || held.branch().is_some() || held.department().is_some() {
            return Err(stale());
        }
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&Some(held.clone()), user.as_deref());
        let runtime_suffix = format!("/sales/receipts/{}/runtime", escape(id));
        let runtime = self.send(&runtime_suffix).map_err(FetchError::into_error)?;
        if !self.stamp_live(&stamp) {
            return Err(stale());
        }
        let runtime_root: Value =
            serde_json::from_str(&runtime.body).map_err(|_| malformed())?;
        let runtime_data = runtime_root.get("data").ok_or_else(malformed)?;
        if !exact_keys(&runtime_root, &["data"])
            || !exact_keys(runtime_data, &["id", "runtime"])
            || req_text(runtime_data, "id").as_deref() != Some(id)
            || req_text(runtime_data, "runtime").as_deref() != Some("rust")
        {
            return Err(malformed());
        }
        let suffix = format!("/sales/receipts/{}/workspace", escape(id));
        let reply = self.send(&suffix).map_err(FetchError::into_error)?;
        if !self.stamp_live(&stamp) {
            return Err(stale());
        }
        let root: Value = serde_json::from_str(&reply.body).map_err(|_| malformed())?;
        if !field_receipt_context_ok(root.get("context"), &held, user.as_deref()) {
            return Err(stale());
        }
        Ok((held, stamp, root))
    }

    pub(super) fn field_sales_receipt_data(
        &self,
        id: &str,
    ) -> Result<Option<SalesReceiptDetail>, FinanceError> {
        let stale = || FinanceError::Unavailable(STALE_SCOPE.into());
        let malformed = || FinanceError::Unavailable("malformed sales receipt".into());
        let (held, stamp, root) = self.field_receipt_workspace(id)?;
        let detail = field_sales_receipt_of(&root, id, held.company()).ok_or_else(malformed)?;
        if !self.stamp_live(&stamp) {
            return Err(stale());
        }
        Ok(Some(detail))
    }

    pub(super) fn field_sales_receipt_export_data(
        &self,
        id: &str,
    ) -> Result<Option<SalesReceiptExportData>, FinanceError> {
        let stale = || FinanceError::Unavailable(STALE_SCOPE.into());
        let malformed = || FinanceError::Unavailable("malformed sales receipt".into());
        let (held, stamp, root) = self.field_receipt_workspace(id)?;
        let detail = field_sales_receipt_of(&root, id, held.company()).ok_or_else(malformed)?;
        let export = root.get("export").ok_or_else(malformed)?;
        let content = req_text(export, "content").ok_or_else(malformed)?;
        let sha256 = req_text(export, "sha256").ok_or_else(malformed)?;
        let document_number = req_text(export, "document_number").ok_or_else(malformed)?;
        if sha256 != detail.sha256 || document_number != detail.document_number {
            return Err(malformed());
        }
        if !self.stamp_live(&stamp) {
            return Err(stale());
        }
        Ok(Some(SalesReceiptExportData {
            content,
            sha256,
            document_number,
        }))
    }

    pub(super) fn sales_receipt_export_data(
        &self,
        id: &str,
    ) -> Result<Option<SalesReceiptExportData>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("sales receipt id is required".into()));
        }
        let suffix = format!("/sales/receipts/{}/export", escape(id));
        match self.send(&suffix) {
            Ok(reply) => {
                let malformed =
                    || FinanceError::Unavailable("malformed sales receipt export".into());
                let content = reply.body;
                let detail = self.sales_receipt_data(id)?.ok_or_else(malformed)?;
                let sha_ok = detail.sha256.len() == 64
                    && detail
                        .sha256
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
                if content.is_empty()
                    || content.len() > 2 * 1024 * 1024
                    || !content.starts_with("<!doctype html><html lang=\"en\">")
                    || !sha_ok
                    || detail.document_number.is_empty()
                    || !content.contains(&format!(
                        "<title>Receipt {}</title>",
                        html_escape(&detail.document_number)
                    ))
                    || !erpx_client::visit_download::verified(
                        content.as_bytes(),
                        content.len(),
                        &detail.sha256,
                    )
                {
                    return Err(malformed());
                }
                Ok(Some(SalesReceiptExportData {
                    content,
                    sha256: detail.sha256,
                    document_number: detail.document_number,
                }))
            }
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if code == "RECEIPT_NOT_FOUND" => Ok(None),
            Err(FetchError::Http {
                status: 503,
                code: Some(code),
                ..
            }) if code == "NATIVE_FINANCE_RECEIPT_REQUIRED" => {
                self.field_sales_receipt_export_data(id)
            }
            Err(error) => Err(error.into_error()),
        }
    }

    pub(super) fn issue_sales_receipt_record(
        &self,
        payment_id: &str,
        key: &str,
    ) -> Result<IssuedSalesReceipt, FinanceError> {
        let payment_id = payment_id.trim();
        if payment_id.is_empty() {
            return Err(FinanceError::Invalid("payment id is required".into()));
        }
        let suffix = format!("/sales/receipts/{}/issue", escape(payment_id));
        let reply = self.tax_post(&suffix, "{}", key)?;
        issued_sales_receipt_of(&data_of(&reply.body)?, payment_id)
    }
}

fn sales_receipt_detail_of(data: &Value, id: &str) -> Option<SalesReceiptDetail> {
    let status = req_text(data, "status")?;
    if !matches!(status.as_str(), "issued" | "cancelled") {
        return None;
    }
    let receipt = data.get("receipt")?;
    let snapshot = data.get("snapshot")?;
    let allocations_raw = snapshot.get("allocations")?.as_array()?;
    let mut allocations = Vec::new();
    for row in allocations_raw {
        allocations.push(SalesReceiptAllocation {
            invoice_id: req_text(row, "invoiceId").filter(|value| !value.is_empty())?,
            invoice_number: req_text(row, "invoiceNumber")?,
            amount_minor: req_minor(row, "amountMinor").filter(|value| *value >= 0)?,
        });
    }
    Some(SalesReceiptDetail {
        id: req_text(receipt, "id").filter(|value| !value.is_empty())?,
        payment_id: req_text(receipt, "payment_id")?,
        document_number: req_text(receipt, "document_number")?,
        receipt_date: req_text(receipt, "receipt_date").filter(|value| valid_date(value))?,
        currency: req_text(receipt, "currency").filter(|value| value.chars().count() == 3)?,
        amount_minor: req_minor(receipt, "amount_minor").filter(|value| *value >= 0)?,
        issued_by: req_text(receipt, "issued_by")?,
        payment_version: req_minor(receipt, "payment_version").filter(|value| *value >= 1)?,
        sha256: req_text(data, "sha256")?,
        status,
        company_name: req_text(snapshot, "companyName")?,
        customer_name: req_text(snapshot, "customerName")?,
        customer_code: req_text(snapshot, "customerCode")?,
        snapshot_date: req_text(snapshot, "date")?,
        bank_reference: req_text(snapshot, "bankReference")?,
        journal_id: req_text(snapshot, "journalId")?,
        allocations,
    })
    .filter(|detail| detail.id == id)
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    })
}

fn text_minor(value: &Value) -> Option<i64> {
    let text = value.as_str()?;
    let bytes = text.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 16
        || !bytes.iter().all(|byte| byte.is_ascii_digit())
        || (bytes.len() > 1 && bytes[0] == b'0')
    {
        return None;
    }
    text.parse::<i64>()
        .ok()
        .filter(|amount| (0..=MAX_MINOR).contains(amount))
}

fn field_receipt_context_ok(context: Option<&Value>, held: &Context, user: Option<&str>) -> bool {
    let Some(context) = context else {
        return false;
    };
    if context.as_object().is_none() {
        return false;
    }
    let texts = |key: &str| {
        context.get(key).and_then(Value::as_array).is_some_and(|items| {
            items
                .iter()
                .all(|item| item.as_str().is_some_and(|text| !text.is_empty()))
        })
    };
    req_text(context, "companyId").as_deref() == Some(held.company())
        && req_text(context, "assignmentId").as_deref() == Some(held.assignment())
        && context.get("revision").and_then(Value::as_i64)
            == i64::try_from(held.revision()).ok()
        && context.get("assignmentVersion").and_then(Value::as_i64)
            == i64::try_from(held.assignment_version()).ok()
        && matches!(context.get("branchId"), Some(Value::Null))
        && matches!(context.get("departmentId"), Some(Value::Null))
        && matches!(context.get("branchSlug"), Some(Value::Null))
        && matches!(context.get("departmentSlug"), Some(Value::Null))
        && req_text(context, "assignmentScopeKind").as_deref() == Some("holding")
        && req_text(context, "userId").is_some_and(|value| {
            !value.is_empty() && user.is_none_or(|want| want == value.as_str())
        })
        && req_text(context, "holdingId").is_some_and(|value| !value.is_empty())
        && req_text(context, "role").is_some_and(|value| !value.is_empty())
        && context
            .get("expiresAt")
            .and_then(Value::as_i64)
            .is_some_and(|value| value >= 1)
        && texts("modules")
        && texts("permissions")
        && context
            .get("permissions")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.as_str() == Some("finance.read"))
            })
}

fn field_sales_receipt_of(
    root: &Value,
    id: &str,
    company: &str,
) -> Option<SalesReceiptDetail> {
    if !exact_keys(root, &["data", "export", "context"]) {
        return None;
    }
    let data = root.get("data")?;
    let export = root.get("export")?;
    if !exact_keys(data, &["sha256", "receipt", "snapshot", "status"])
        || !exact_keys(export, &["content", "sha256", "document_number"])
    {
        return None;
    }
    let status = req_text(data, "status")?;
    if !matches!(status.as_str(), "issued" | "cancelled") {
        return None;
    }
    let sha256 = req_text(data, "sha256").filter(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })?;
    let receipt = data.get("receipt")?;
    let snapshot = data.get("snapshot")?;
    if receipt.get("export_html").is_some() {
        return None;
    }
    if receipt.as_object()?.values().any(|value| {
        !matches!(value, Value::Null | Value::String(_) | Value::Number(_))
    }) {
        return None;
    }
    let receipt_id = req_text(receipt, "id").filter(|value| !value.is_empty())?;
    if receipt_id != id || req_text(receipt, "company_id").as_deref() != Some(company) {
        return None;
    }
    let payment_id = req_text(receipt, "payment_id").filter(|value| !value.is_empty())?;
    let document_number =
        req_text(receipt, "document_number").filter(|value| !value.is_empty())?;
    let receipt_date = req_text(receipt, "receipt_date").filter(|value| valid_date(value))?;
    let currency = req_text(receipt, "currency").filter(|value| currency_upper_ok(value))?;
    let amount_minor = req_minor(receipt, "amount_minor").filter(|value| *value >= 0)?;
    let issued_by = req_text(receipt, "issued_by")?;
    req_minor(receipt, "issued_at").filter(|value| *value >= 0)?;
    let payment_version = req_minor(receipt, "payment_version").filter(|value| *value >= 1)?;
    if req_text(receipt, "export_sha256").as_ref() != Some(&sha256) {
        return None;
    }
    let payment_status =
        req_text(receipt, "payment_status").filter(|value| !value.is_empty())?;
    let expected_status = if matches!(
        payment_status.as_str(),
        "cancelled" | "reversed" | "voided"
    ) {
        "cancelled"
    } else {
        "issued"
    };
    if status != expected_status {
        return None;
    }
    let snapshot_json = req_text(receipt, "snapshot_json")?;
    let stored: Value = serde_json::from_str(&snapshot_json).ok()?;
    if stored != *snapshot {
        return None;
    }
    if !exact_keys(
        snapshot,
        &[
            "schema",
            "documentNumber",
            "companyName",
            "customerName",
            "customerCode",
            "date",
            "currency",
            "amountMinor",
            "paymentId",
            "paymentVersion",
            "bankReference",
            "journalId",
            "allocations",
        ],
    ) || req_text(snapshot, "schema").as_deref() != Some("finance.customer-receipt.v1")
    {
        return None;
    }
    let company_name = req_text(snapshot, "companyName").filter(|value| !value.is_empty())?;
    let customer_name = req_text(snapshot, "customerName").filter(|value| !value.is_empty())?;
    let customer_code = req_text(snapshot, "customerCode").filter(|value| !value.is_empty())?;
    let snapshot_date = req_text(snapshot, "date").filter(|value| valid_date(value))?;
    if snapshot_date != receipt_date
        || req_text(snapshot, "documentNumber").as_ref() != Some(&document_number)
        || req_text(snapshot, "currency").as_ref() != Some(&currency)
        || req_text(snapshot, "paymentId").as_ref() != Some(&payment_id)
        || text_minor(snapshot.get("amountMinor")?)? != amount_minor
    {
        return None;
    }
    let snapshot_version =
        req_minor(snapshot, "paymentVersion").filter(|value| *value >= 1)?;
    if snapshot_version > payment_version {
        return None;
    }
    let bank_reference =
        req_text(snapshot, "bankReference").filter(|value| !value.is_empty())?;
    let journal_id = req_text(snapshot, "journalId").filter(|value| !value.is_empty())?;
    let allocations_raw = snapshot.get("allocations")?.as_array()?;
    if allocations_raw.len() > 1000 {
        return None;
    }
    let mut allocations = Vec::new();
    for row in allocations_raw {
        if !exact_keys(row, &["invoiceId", "invoiceNumber", "amountMinor"]) {
            return None;
        }
        allocations.push(SalesReceiptAllocation {
            invoice_id: req_text(row, "invoiceId").filter(|value| !value.is_empty())?,
            invoice_number: req_text(row, "invoiceNumber").filter(|value| !value.is_empty())?,
            amount_minor: text_minor(row.get("amountMinor")?)?,
        });
    }
    let content = req_text(export, "content")?;
    if content.is_empty()
        || content.len() > 2 * 1024 * 1024
        || req_text(export, "sha256").as_ref() != Some(&sha256)
        || req_text(export, "document_number").as_ref() != Some(&document_number)
        || !erpx_client::visit_download::verified(content.as_bytes(), content.len(), &sha256)
    {
        return None;
    }
    Some(SalesReceiptDetail {
        id: receipt_id,
        payment_id,
        document_number,
        receipt_date,
        currency,
        amount_minor,
        issued_by,
        payment_version,
        sha256,
        status,
        company_name,
        customer_name,
        customer_code,
        snapshot_date,
        bank_reference,
        journal_id,
        allocations,
    })
}

fn html_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn issued_sales_receipt_of(
    data: &Value,
    payment_id: &str,
) -> Result<IssuedSalesReceipt, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed issued sales receipt".into());
    let issued = IssuedSalesReceipt {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
    };
    let _ = payment_id;
    Ok(issued)
}
