//! Application port and pure projection for the native follow-up detail.
use super::domain::request_invalid;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub type DetailFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Scalar identities and permissions resolved by the caller's authority.
#[derive(Clone, Copy, Debug)]
pub struct DetailInput<'a> {
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub followup_id: &'a str,
    pub user_id: &'a str,
    pub can_read: bool,
    pub can_sell: bool,
    pub can_manage: bool,
    /// Explicit per-kind history admission; disabled/shadow mode must be
    /// projected by the trusted purchase authority, never inferred here.
    pub quote_history: bool,
    pub sales_history: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DetailRows {
    pub row: Option<Value>,
    pub history: Vec<Value>,
    pub recipients: Vec<Value>,
}

/// Composition injects the owner connection; the port never opens a
/// transaction and accepts no SQL from the wire.
pub trait FollowupDetailStore: Send + Sync {
    fn read<'a>(&'a self, input: DetailInput<'a>) -> DetailFuture<'a, DetailRows>;
}

/// Validate, execute the owner reads and render the exact retired detail
/// envelope (`{row,history,recipients,canComplete,canManage}`).
pub async fn read_detail(
    store: &dyn FollowupDetailStore,
    input: DetailInput<'_>,
) -> Result<Value, BusinessError> {
    if !input.can_read {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FOLLOWUP_ACCESS_REQUIRED",
            "The current follow-up assignment is not authorized.",
        ));
    }
    if input.company_id.is_empty() || input.user_id.is_empty() || input.followup_id.is_empty() {
        return Err(request_invalid());
    }
    let rows = store.read(input).await?;
    render_detail(rows, input)
}

pub fn render_detail(rows: DetailRows, input: DetailInput<'_>) -> Result<Value, BusinessError> {
    let row = rows.row.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "CUSTOMER_FOLLOWUP_NOT_FOUND",
            "Customer follow-up not found in this scope.",
        )
    })?;
    let open = row.get("status").and_then(Value::as_str) == Some("open");
    let can_complete = open
        && row.get("owner_id").and_then(Value::as_str) == Some(input.user_id)
        && row.get("owner_eligible").and_then(Value::as_i64) == Some(1)
        && input.can_sell;
    let can_manage = open && input.can_sell && input.can_manage;
    Ok(json!({
        "row": row,
        "history": rows.history,
        "recipients": rows.recipients,
        "canComplete": can_complete,
        "canManage": can_manage,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Store {
        seen: Arc<Mutex<Option<String>>>,
    }
    impl FollowupDetailStore for Store {
        fn read<'a>(&'a self, input: DetailInput<'a>) -> DetailFuture<'a, DetailRows> {
            let seen = self.seen.clone();
            let id = input.followup_id.to_owned();
            Box::pin(async move {
                *seen.lock().unwrap() = Some(id);
                Ok(DetailRows {
                    row: Some(
                        json!({"id":"f-1","status":"open","owner_id":"u-2","owner_eligible":1}),
                    ),
                    history: vec![json!({"id":"e-1","version":1,"action":"created"})],
                    recipients: vec![json!({"id":"u-2","name":"Ada"})],
                })
            })
        }
    }

    fn input() -> DetailInput<'static> {
        DetailInput {
            company_id: "co-1",
            branch_id: None,
            department_id: None,
            followup_id: "f-1",
            user_id: "u-2",
            can_read: true,
            can_sell: true,
            can_manage: false,
            quote_history: true,
            sales_history: true,
        }
    }

    #[tokio::test]
    async fn renders_the_exact_retired_detail_envelope() {
        let seen = Arc::new(Mutex::new(None));
        let store = Store { seen: seen.clone() };
        let value = read_detail(&store, input()).await.expect("detail read");
        assert_eq!(value["row"]["id"], "f-1");
        assert_eq!(value["history"][0]["version"], 1);
        assert_eq!(value["recipients"][0]["name"], "Ada");
        assert_eq!(value["canComplete"], true);
        assert_eq!(value["canManage"], false);
        assert_eq!(seen.lock().unwrap().as_deref(), Some("f-1"));
    }

    #[tokio::test]
    async fn unauthorized_fails_closed_before_the_store() {
        let store = Store {
            seen: Arc::new(Mutex::new(None)),
        };
        let denied = DetailInput {
            can_read: false,
            ..input()
        };
        assert_eq!(
            read_detail(&store, denied).await.unwrap_err().code,
            "FOLLOWUP_ACCESS_REQUIRED"
        );
    }

    #[test]
    fn missing_row_is_not_found_and_closed_row_cannot_complete() {
        let missing = render_detail(DetailRows::default(), input()).unwrap_err();
        assert_eq!(missing.code, "CUSTOMER_FOLLOWUP_NOT_FOUND");
        let closed = render_detail(
            DetailRows {
                row: Some(
                    json!({"id":"f-1","status":"completed","owner_id":"u-2","owner_eligible":1}),
                ),
                ..DetailRows::default()
            },
            input(),
        )
        .unwrap();
        assert_eq!(closed["canComplete"], false);
        assert_eq!(closed["canManage"], false);
    }
}
