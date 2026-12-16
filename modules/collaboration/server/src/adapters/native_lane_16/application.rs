//! Owner query port and handler. This module never sees SQL or a connection.

use super::domain::{ReadKind, TaskOrigin, valid_identifier};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::json;
use std::{env, future::Future, pin::Pin};

pub type LaneReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "LANE_16_READ_REQUEST_INVALID",
        "Use one bounded Collaboration sent-notice read.",
    )
}

/// The collaboration owner owns the SQL and the projection behind this port.
pub trait SentNoticeRead: Send + Sync {
    fn task_origin<'a>(
        &'a self,
        company: &'a str,
        task: &'a str,
    ) -> LaneReadFuture<'a, Option<TaskOrigin>>;
    fn notice_delivery_count<'a>(
        &'a self,
        company: &'a str,
        event_key: &'a str,
    ) -> LaneReadFuture<'a, Option<i64>>;
}

impl SentNoticeRead for std::sync::Arc<dyn SentNoticeRead> {
    fn task_origin<'a>(
        &'a self,
        company: &'a str,
        task: &'a str,
    ) -> LaneReadFuture<'a, Option<TaskOrigin>> {
        self.as_ref().task_origin(company, task)
    }
    fn notice_delivery_count<'a>(
        &'a self,
        company: &'a str,
        event_key: &'a str,
    ) -> LaneReadFuture<'a, Option<i64>> {
        self.as_ref().notice_delivery_count(company, event_key)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadRequest {
    pub company: String,
    pub kind: ReadKind,
    pub task_id: Option<String>,
    pub event_key: Option<String>,
}

impl ReadRequest {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_identifier(&self.company) {
            return Err(invalid());
        }
        match self.kind {
            ReadKind::TaskOrigin => {
                if self
                    .task_id
                    .as_deref()
                    .is_none_or(|v| !valid_identifier(v))
                    || self.event_key.is_some()
                {
                    return Err(invalid());
                }
            }
            ReadKind::NoticeDeliveryCount => {
                if self
                    .event_key
                    .as_deref()
                    .is_none_or(|v| !valid_identifier(v))
                    || self.task_id.is_some()
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
}

pub struct SentNoticeService<R: SentNoticeRead> {
    read: R,
}

impl<R: SentNoticeRead> SentNoticeService<R> {
    pub fn new(read: R) -> Self {
        Self { read }
    }

    /// Produce the complete native response. No caller SQL or predicate can
    /// enter this projection; the Company is the routing target.
    pub async fn read(&self, request: ReadRequest) -> Result<serde_json::Value, BusinessError> {
        request.validate()?;
        let company = request.company.as_str();
        let value = match request.kind {
            ReadKind::TaskOrigin => json!({
                "kind": request.kind.as_str(),
                "row": self
                    .read
                    .task_origin(company, request.task_id.as_deref().unwrap())
                    .await?,
            }),
            ReadKind::NoticeDeliveryCount => json!({
                "kind": request.kind.as_str(),
                "n": self
                    .read
                    .notice_delivery_count(company, request.event_key.as_deref().unwrap())
                    .await?
                    .unwrap_or(0),
            }),
        };
        Ok(value)
    }
}

/// Owner port for the three push registration reads. No SQL reaches this layer.
pub trait PushSettingsRead: Send + Sync {
    fn preferences<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
    ) -> LaneReadFuture<'a, Option<serde_json::Value>>;
    fn session_count<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        session: &'a str,
    ) -> LaneReadFuture<'a, Option<i64>>;
    fn endpoint_owner<'a>(
        &'a self,
        company: &'a str,
        hash: &'a str,
    ) -> LaneReadFuture<'a, Option<serde_json::Value>>;
}

impl PushSettingsRead for std::sync::Arc<dyn PushSettingsRead> {
    fn preferences<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
    ) -> LaneReadFuture<'a, Option<serde_json::Value>> {
        self.as_ref().preferences(company, user)
    }
    fn session_count<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        session: &'a str,
    ) -> LaneReadFuture<'a, Option<i64>> {
        self.as_ref().session_count(company, user, session)
    }
    fn endpoint_owner<'a>(
        &'a self,
        company: &'a str,
        hash: &'a str,
    ) -> LaneReadFuture<'a, Option<serde_json::Value>> {
        self.as_ref().endpoint_owner(company, hash)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PushReadRequest {
    pub company: String,
    pub user: String,
    pub kind: super::domain::PushReadKind,
    pub session: Option<String>,
    pub endpoint_hash: Option<String>,
}

impl PushReadRequest {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !super::domain::valid_identifier(&self.company) {
            return Err(invalid());
        }
        if !matches!(self.kind, super::domain::PushReadKind::EndpointOwner)
            && !super::domain::valid_identifier(&self.user)
        {
            return Err(invalid());
        }
        match self.kind {
            super::domain::PushReadKind::Preferences => {
                if self.session.is_some() || self.endpoint_hash.is_some() {
                    return Err(invalid());
                }
            }
            super::domain::PushReadKind::SessionCount => {
                if self
                    .session
                    .as_deref()
                    .is_none_or(|v| !super::domain::valid_identifier(v))
                    || self.endpoint_hash.is_some()
                {
                    return Err(invalid());
                }
            }
            super::domain::PushReadKind::EndpointOwner => {
                if self
                    .endpoint_hash
                    .as_deref()
                    .is_none_or(|v| !super::domain::valid_identifier(v))
                    || self.session.is_some()
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
}

pub struct PushSettingsService<R: PushSettingsRead> {
    read: R,
}

impl<R: PushSettingsRead> PushSettingsService<R> {
    pub fn new(read: R) -> Self {
        Self { read }
    }

    pub async fn read(&self, request: PushReadRequest) -> Result<serde_json::Value, BusinessError> {
        request.validate()?;
        let company = request.company.as_str();
        let user = request.user.as_str();
        let value = match request.kind {
            super::domain::PushReadKind::Preferences => json!({
                "kind": request.kind.as_str(),
                "row": self.read.preferences(company, user).await?,
            }),
            super::domain::PushReadKind::SessionCount => json!({
                "kind": request.kind.as_str(),
                "n": self
                    .read
                    .session_count(company, user, request.session.as_deref().unwrap())
                    .await?
                    .unwrap_or(0),
            }),
            super::domain::PushReadKind::EndpointOwner => json!({
                "kind": request.kind.as_str(),
                "row": self.read.endpoint_owner(company, request.endpoint_hash.as_deref().unwrap()).await?,
            }),
        };
        Ok(value)
    }
}

/// Mirror of the retired TypeScript `pushConfig` gate for the settings read.
/// Only the public half is exposed; private VAPID material never leaves the
/// owner. `None` reproduces the TS early return of
/// `{available: false, publicKey: null, preferences: null, deviceCount: 0}`.
pub fn configured_public_key() -> Option<String> {
    let public = env::var("ERPX_PUSH_VAPID_PUBLIC_KEY").ok()?;
    let private = env::var("ERPX_PUSH_VAPID_PRIVATE_KEY").ok()?;
    let subject = env::var("ERPX_PUSH_VAPID_SUBJECT").ok()?;
    let sealed = env::var("ERPX_PUSH_DATA_KEY").ok()?;
    let b64url = |v: &str| {
        !v.is_empty()
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    // Node's Buffer.from(value, "base64url") length for an unpadded string.
    let decoded_len = |v: &str| v.len() * 3 / 4;
    if !b64url(&public)
        || !b64url(&private)
        || !b64url(&sealed)
        || !(subject.starts_with("mailto:") || subject.starts_with("https://"))
        || decoded_len(&public) != 65
        || decoded_len(&private) != 32
        || decoded_len(&sealed) != 32
    {
        return None;
    }
    Some(public)
}

/// Bounded query for the composite `GET /push` settings payload. It is a
/// read-only owner query: no transaction, no command ledger and no caller SQL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PushSettingsQuery {
    pub company: String,
    pub user: String,
    pub session: String,
}

impl PushSettingsQuery {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_identifier(&self.company)
            || !valid_identifier(&self.user)
            || !valid_identifier(&self.session)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

/// Owner query handler. SQL execution stays in `PgPushSettingsRead`; this layer
/// only validates the request and assembles the complete parity payload.
pub struct PushSettingsQueryService<R: PushSettingsRead> {
    read: R,
    public_key: Option<String>,
}

impl<R: PushSettingsRead> PushSettingsQueryService<R> {
    pub fn new(read: R, public_key: Option<String>) -> Self {
        Self { read, public_key }
    }

    pub async fn read(&self, query: PushSettingsQuery) -> Result<serde_json::Value, BusinessError> {
        query.validate()?;
        let Some(public_key) = self.public_key.clone() else {
            return Ok(json!({
                "available": false,
                "publicKey": null,
                "preferences": null,
                "deviceCount": 0,
            }));
        };
        let preferences = self
            .read
            .preferences(&query.company, &query.user)
            .await?
            .unwrap_or_else(super::domain::default_preferences);
        let device_count = self
            .read
            .session_count(&query.company, &query.user, &query.session)
            .await?
            .unwrap_or(0);
        Ok(json!({
            "available": true,
            "publicKey": public_key,
            "preferences": preferences,
            "deviceCount": device_count,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ReadRequest {
        ReadRequest {
            company: "company-1".into(),
            kind: ReadKind::TaskOrigin,
            task_id: Some("task-1".into()),
            event_key: None,
        }
    }

    #[test]
    fn task_origin_shape_validates() {
        assert!(request().validate().is_ok());
    }

    #[test]
    fn push_read_shapes_validate_and_reject_cross_kind_fields() {
        use super::super::domain::PushReadKind;
        let base = || PushReadRequest {
            company: "company-1".into(),
            user: "user-1".into(),
            kind: PushReadKind::Preferences,
            session: None,
            endpoint_hash: None,
        };
        assert!(base().validate().is_ok());
        let mut bad = base();
        bad.session = Some("session-1".into());
        assert!(bad.validate().is_err());
        let mut bad = base();
        bad.kind = PushReadKind::SessionCount;
        bad.session = Some("session-1".into());
        assert!(bad.validate().is_ok());
        bad.endpoint_hash = Some("hash-1".into());
        assert!(bad.validate().is_err());
    }

    #[test]
    fn unsafe_task_and_company_values_are_rejected() {
        let mut bad = request();
        bad.task_id = Some("bad/task".into());
        assert!(bad.validate().is_err());
        let mut bad = request();
        bad.company.clear();
        assert!(bad.validate().is_err());
    }

    struct StubPushRead {
        preferences: Option<serde_json::Value>,
        count: Option<i64>,
    }

    impl PushSettingsRead for StubPushRead {
        fn preferences<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
        ) -> LaneReadFuture<'a, Option<serde_json::Value>> {
            let value = self.preferences.clone();
            Box::pin(async move { Ok(value) })
        }
        fn session_count<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
            _session: &'a str,
        ) -> LaneReadFuture<'a, Option<i64>> {
            let value = self.count;
            Box::pin(async move { Ok(value) })
        }
        fn endpoint_owner<'a>(
            &'a self,
            _company: &'a str,
            _hash: &'a str,
        ) -> LaneReadFuture<'a, Option<serde_json::Value>> {
            Box::pin(async { Ok(None) })
        }
    }

    fn query() -> PushSettingsQuery {
        PushSettingsQuery {
            company: "company-1".into(),
            user: "user-1".into(),
            session: "session-1".into(),
        }
    }

    #[tokio::test]
    async fn composite_settings_query_returns_complete_parity_payload() {
        let service = PushSettingsQueryService::new(
            StubPushRead {
                preferences: Some(json!({"enabled": true, "work_enabled": true})),
                count: Some(2),
            },
            Some("vapid-public".into()),
        );
        assert_eq!(
            service.read(query()).await.unwrap(),
            json!({
                "available": true,
                "publicKey": "vapid-public",
                "preferences": {"enabled": true, "work_enabled": true},
                "deviceCount": 2,
            })
        );
    }

    #[tokio::test]
    async fn composite_settings_query_uses_defaults_and_zero_count() {
        let service = PushSettingsQueryService::new(
            StubPushRead {
                preferences: None,
                count: None,
            },
            Some("vapid-public".into()),
        );
        assert_eq!(
            service.read(query()).await.unwrap(),
            json!({
                "available": true,
                "publicKey": "vapid-public",
                "preferences": super::super::domain::default_preferences(),
                "deviceCount": 0,
            })
        );
    }

    #[tokio::test]
    async fn disabled_config_short_circuits_without_executing_reads() {
        let service = PushSettingsQueryService::new(
            StubPushRead {
                preferences: Some(json!({"enabled": true})),
                count: Some(9),
            },
            None,
        );
        assert_eq!(
            service.read(query()).await.unwrap(),
            json!({
                "available": false,
                "publicKey": null,
                "preferences": null,
                "deviceCount": 0,
            })
        );
    }

    #[test]
    fn composite_query_rejects_malformed_scope() {
        let mut bad = query();
        bad.session = String::new();
        assert!(bad.validate().is_err());
    }
}
