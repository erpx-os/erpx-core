//! Owner query port and handler for the R3 page-layout read. Validation and
//! projection are owned by the domain layer; this layer only dispatches to the
//! injected owner reader. No SQL, transaction or authority lives here.

use crate::adapters::native_r3_page_layouts_read::domain::{
    CommandQuery, ReadQuery, command_hash, project_snapshot, validate, validate_command,
};
use crate::adapters::page_layouts_read::PageLayoutRow;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type ReadFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The owner executes the read on its own Holding-scoped pool. Composition
/// injects the Pg implementation; the HTTP adapter never sees a connection.
pub trait PageLayoutsReadPort: Send + Sync {
    fn read(&self, query: ReadQuery) -> ReadFuture<'_, Vec<PageLayoutRow>>;
}

/// Validate once at the application boundary, then read and project. The port
/// cannot be reached with an unvalidated page key, scope or widget allow-list.
pub async fn handle(
    port: &dyn PageLayoutsReadPort,
    query: ReadQuery,
) -> Result<Value, BusinessError> {
    validate(&query)?;
    let rows = port.read(query.clone()).await?;
    project_snapshot(&rows, &query)
}

/// The owner executes the retained command in one transaction: advisory
/// lock, idempotency receipt, version fence, layout upsert, re-read and
/// receipt insert. Composition injects the Pg implementation; the HTTP
/// adapter never sees a connection.
pub trait PageLayoutsCommandPort: Send + Sync {
    fn command(&self, query: CommandQuery, request_hash: String, now: i64)
    -> ReadFuture<'_, Value>;
}

/// Validate once at the application boundary, hash with the retained
/// preimage, then dispatch to the injected owner writer.
pub async fn handle_command(
    port: &dyn PageLayoutsCommandPort,
    query: CommandQuery,
    now: i64,
) -> Result<Value, BusinessError> {
    validate_command(&query)?;
    let request_hash = command_hash(&query);
    port.command(query, request_hash, now).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    struct Fixed {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl PageLayoutsReadPort for Fixed {
        fn read(&self, query: ReadQuery) -> ReadFuture<'_, Vec<PageLayoutRow>> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(query.page_key.clone());
                Ok(vec![PageLayoutRow {
                    owner_id: "organization".into(),
                    layout_json: Some(
                        r#"{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false}]}"#
                            .into(),
                    ),
                    version: 4,
                }])
            })
        }
    }

    fn query() -> ReadQuery {
        ReadQuery {
            company: "acme-co".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/holdings/acme/people".into(),
            allowed_widget_ids: BTreeSet::from(["w1".to_owned()]),
            can_publish: false,
        }
    }

    #[tokio::test]
    async fn handler_validates_then_projects() {
        let port = Fixed {
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        let value = handle(&port, query()).await.unwrap();
        assert_eq!(value["organization"]["widgets"][0]["id"], "w1");
        assert_eq!(value["organizationVersion"], 4);
        assert_eq!(value["canPublish"], false);
        assert_eq!(port.seen.lock().unwrap().as_slice(), ["people-directory"]);
    }

    #[tokio::test]
    async fn handler_rejects_unknown_page_before_reading() {
        let port = Fixed {
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        let mut bad = query();
        bad.page_key = "not-a-page".into();
        assert!(handle(&port, bad).await.is_err());
        assert!(port.seen.lock().unwrap().is_empty());
    }

    struct FixedCommand {
        seen: Arc<Mutex<Vec<(String, String, i64)>>>,
    }

    impl PageLayoutsCommandPort for FixedCommand {
        fn command(
            &self,
            query: CommandQuery,
            request_hash: String,
            now: i64,
        ) -> ReadFuture<'_, Value> {
            self.seen
                .lock()
                .unwrap()
                .push((query.key.clone(), request_hash, now));
            Box::pin(async move {
                Ok(serde_json::json!({
                    "personal": null,
                    "organization": null,
                    "version": 3,
                    "organizationVersion": 0,
                    "canPublish": true,
                }))
            })
        }
    }

    #[tokio::test]
    async fn command_validates_hashes_and_dispatches() {
        use crate::adapters::native_r3_page_layouts_read::domain::command_hash;
        use crate::domain::page_layouts::{PageLayoutAction, PageLayoutInput};
        let port = FixedCommand {
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        let query = CommandQuery {
            company: "acme-co".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/holdings/acme/people".into(),
            assignment: Some("assignment-1".into()),
            allowed_widget_ids: BTreeSet::from(["w1".to_owned()]),
            can_publish: false,
            guards: crate::adapters::native_r3_page_layouts_read::domain::HoldingsGuardBinds {
                session_id: "session-1".into(),
                revision: 2,
                assignment_version: 3,
                role: "hr_admin".into(),
                branch_id: None,
                department_id: None,
                queued_assignment_version: Some(3),
                identity_version: Some(9),
                emergency_until: None,
                role_revision: Some(13),
                hr_appointment_version: None,
            },
            key: "wp-layout:save:9".into(),
            input: PageLayoutInput {
                action: PageLayoutAction::Reset,
                expected_version: 2,
                layout: None,
            },
        };
        let expected_hash = command_hash(&query);
        let value = handle_command(&port, query, 42).await.unwrap();
        assert_eq!(value["version"], 3);
        assert_eq!(
            port.seen.lock().unwrap().as_slice(),
            [("wp-layout:save:9".to_owned(), expected_hash, 42)]
        );

        let mut bad = CommandQuery {
            company: "acme-co".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/holdings/acme/people".into(),
            assignment: Some("assignment-1".into()),
            allowed_widget_ids: BTreeSet::from(["w1".to_owned()]),
            can_publish: false,
            guards: crate::adapters::native_r3_page_layouts_read::domain::HoldingsGuardBinds {
                session_id: "session-1".into(),
                revision: 2,
                assignment_version: 3,
                role: "hr_admin".into(),
                branch_id: None,
                department_id: None,
                queued_assignment_version: Some(3),
                identity_version: Some(9),
                emergency_until: None,
                role_revision: Some(13),
                hr_appointment_version: None,
            },
            key: "wp-layout:save:bad".into(),
            input: PageLayoutInput {
                action: PageLayoutAction::Publish,
                expected_version: 0,
                layout: None,
            },
        };
        let error = handle_command(&port, bad.clone(), 42).await.unwrap_err();
        assert_eq!(error.code, "LAYOUT_PUBLISH_FORBIDDEN");
        bad.input.action = PageLayoutAction::Save;
        bad.can_publish = true;
        assert_eq!(
            handle_command(&port, bad.clone(), 42)
                .await
                .unwrap_err()
                .code,
            "LAYOUT_REQUIRED"
        );
        assert_eq!(port.seen.lock().unwrap().len(), 1);
        // Guard binds are a pre-dispatch fence: without a captured session
        // the command port is never reached, so no transaction can write.
        bad.guards.session_id.clear();
        bad.input.action = PageLayoutAction::Save;
        bad.input.layout = Some(crate::domain::page_layouts::PageLayout {
            schema_version: 1,
            widgets: vec![],
        });
        bad.can_publish = true;
        assert_eq!(
            handle_command(&port, bad, 42).await.unwrap_err().code,
            "PAGE_LAYOUT_READ_INVALID"
        );
        assert_eq!(port.seen.lock().unwrap().len(), 1);
    }
}
