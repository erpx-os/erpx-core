//! DISPOSED (f07 lane L4) — Postgres execution removed.
//!
//! `PgPosts` previously executed the hand-narrowed owner statements
//! from `domain::native_r3_posts`. That SQL diverged from the
//! collaboration registry SQL (no project audience arm, no handover
//! guard, no PMS fence) and from TS error precedence. Every port
//! method now fails closed with `OPERATIONS_POSTS_DISPOSED` without
//! touching a pool, so the narrowed statements are unreachable
//! through this adapter. [`renumber`] is retained only for
//! public-API compatibility until the lead deletes this slice
//! (see the `http` module doc).

use crate::application::native_r3_posts::{
    AiDraftPort, AiOutput, AiProvider, CommentFacts, PostsFuture, PriorDraft, TaskCommandPort,
    TaskCreator, TaskFacts, TaskSourcePort,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

/// The single fail-closed disposal error for this duplicate router.
pub(crate) fn disposed_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_POSTS_DISPOSED",
        "This operations posts router was disposed; the collaboration beta router owns these posts routes.",
    )
}

/// Translate `?` placeholders to sqlx `$n`. Retained for public-API
/// compatibility only; no statement is executed through this adapter.
pub fn renumber(literal: &str) -> String {
    let mut next = 0usize;
    literal
        .chars()
        .map(|c| {
            if c == '?' {
                next += 1;
                format!("${next}")
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Disposed Postgres owner. The constructor signature is retained for
/// public-API compatibility; the pool and injected ports are dropped
/// unused and every port method fails closed (see the module doc).
#[derive(Clone, Debug)]
pub struct PgPosts;

impl PgPosts {
    pub fn new(
        _pool: DatabasePool,
        _creator: Arc<dyn TaskCreator>,
        _provider: Arc<dyn AiProvider>,
    ) -> Self {
        Self
    }
}

impl TaskSourcePort for PgPosts {
    fn published_post<'a>(
        &'a self,
        _company: &'a str,
        _user: &'a str,
        _branch: Option<&'a str>,
        _department: Option<&'a str>,
        _post: &'a str,
        _now: i64,
    ) -> PostsFuture<'a, Option<Value>> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn comments<'a>(
        &'a self,
        _post: &'a str,
        _ids: &'a [String],
    ) -> PostsFuture<'a, Vec<CommentFacts>> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn hash<'a>(&'a self, _serialized: String) -> PostsFuture<'a, String> {
        Box::pin(async { Err(disposed_error()) })
    }
}

impl TaskCommandPort for PgPosts {
    fn post_task<'a>(&'a self, _post: &'a str) -> PostsFuture<'a, Option<String>> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn task<'a>(&'a self, _id: &'a str) -> PostsFuture<'a, Option<TaskFacts>> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn create_task<'a>(
        &'a self,
        _input: Value,
        _source: Value,
        _key: &'a str,
    ) -> PostsFuture<'a, TaskFacts> {
        Box::pin(async { Err(disposed_error()) })
    }
}

impl AiDraftPort for PgPosts {
    fn prior<'a>(&'a self, _id: &'a str, _user: &'a str) -> PostsFuture<'a, Option<PriorDraft>> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn reserve<'a>(&'a self, _values: Value, _now: i64) -> PostsFuture<'a, ()> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn capture<'a>(
        &'a self,
        _column: &'a str,
        _value: &'a str,
        _id: &'a str,
    ) -> PostsFuture<'a, ()> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn finish<'a>(
        &'a self,
        _id: &'a str,
        _result: &'a str,
        _input: i64,
        _output: i64,
    ) -> PostsFuture<'a, ()> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn fail<'a>(&'a self, _id: &'a str) -> PostsFuture<'a, ()> {
        Box::pin(async { Err(disposed_error()) })
    }

    fn generate<'a>(&'a self, _request: Value) -> PostsFuture<'a, AiOutput> {
        Box::pin(async { Err(disposed_error()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renumber_is_retained_for_api_compatibility() {
        assert_eq!(renumber("SELECT ? AND ?"), "SELECT $1 AND $2");
        assert_eq!(renumber("SELECT 1"), "SELECT 1");
    }

    #[tokio::test]
    async fn every_port_fails_closed_disposed() {
        let posts = PgPosts;
        let code = "OPERATIONS_POSTS_DISPOSED";
        assert_eq!(
            posts
                .published_post("c", "u", None, None, "p", 0)
                .await
                .unwrap_err()
                .code,
            code
        );
        assert_eq!(
            posts.comments("p", &["c1".into()]).await.unwrap_err().code,
            code
        );
        assert_eq!(posts.hash("{}".into()).await.unwrap_err().code, code);
        assert_eq!(posts.post_task("p").await.unwrap_err().code, code);
        assert_eq!(posts.task("t").await.unwrap_err().code, code);
        assert_eq!(
            posts
                .create_task(json!({}), json!({}), "k")
                .await
                .unwrap_err()
                .code,
            code
        );
        assert_eq!(posts.prior("id", "u").await.unwrap_err().code, code);
        assert_eq!(posts.reserve(json!({}), 0).await.unwrap_err().code, code);
        assert_eq!(
            posts
                .capture("actor_json", "v", "id")
                .await
                .unwrap_err()
                .code,
            code
        );
        assert_eq!(posts.finish("id", "r", 1, 2).await.unwrap_err().code, code);
        assert_eq!(posts.fail("id").await.unwrap_err().code, code);
        assert_eq!(posts.generate(json!({})).await.unwrap_err().code, code);
    }
}
