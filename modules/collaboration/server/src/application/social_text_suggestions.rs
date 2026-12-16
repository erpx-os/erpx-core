//! Social text suggestions application port (G13), mirroring the retained
//! TypeScript `textSuggestions` in `application/social-text.ts` exactly:
//!
//! - `#`: tag suggestions only, mapped to `{kind:"tag", detail:"Hashtag"}`.
//! - `@`: people (active mention accounts resolved to principals, filtered
//!   by case-insensitive display-name containment, first 8), then the AI
//!   agent when a candidate name contains the needle, then record search
//!   hits (records only, first 8). Order is people, agent, records.
//!
//! The actor is already authorized by the caller (front `pms.read` gate);
//! this port performs no second session resolution. Invalid trigger/query
//! fails closed via `validate_suggestion_query` before any source is read.

use crate::domain::social_text_suggestions::{
    ASSISTANT_ID, PEOPLE_LIMIT, RECORD_LIMIT, Suggestion, SuggestionActor, SuggestionKind,
    SuggestionTrigger, agent_matches, tag_pattern, validate_suggestion_query,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;

/// One principal row (`mentionPrincipals` in TS).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SuggestionPrincipal {
    pub user_id: String,
    pub display_name: String,
}

/// One reference-search hit (`NativeRecordSearchHit` in TS). Only the
/// record variant is consumed by this read; the person variant is carried
/// so the filter behaves exactly as the TS `kind === "record"` filter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SearchHit {
    Record {
        module_id: String,
        id: String,
        title: String,
    },
    Person {
        target_id: String,
        label: String,
    },
}

/// Source reads the application needs. Implementations: the PostgreSQL
/// adapter in this crate (`PgSuggestionSources`) plus the composition
/// record-search port. Failures propagate; nothing fails open to `[]`.
pub trait SuggestionSources {
    fn tag_suggestions(
        &self,
        pattern: &str,
        company_id: &str,
        user_id: &str,
        now_ms: i64,
    ) -> impl Future<Output = Result<Vec<String>, BusinessError>> + Send;

    /// Distinct user ids with an active assignment in the company at
    /// `now_ms` (TS `activeMentionAccounts(companyId, now, now)`).
    fn mention_account_ids(
        &self,
        company_id: &str,
        now_ms: i64,
    ) -> impl Future<Output = Result<Vec<String>, BusinessError>> + Send;

    /// Display names for exactly these ids (TS `mentionPrincipals`).
    fn mention_principals(
        &self,
        ids: &[String],
    ) -> impl Future<Output = Result<Vec<SuggestionPrincipal>, BusinessError>> + Send;

    /// Configured home AI name, if any (TS `assistantName`).
    fn assistant_name(
        &self,
        company_id: &str,
    ) -> impl Future<Output = Result<Option<String>, BusinessError>> + Send;

    /// Reference search (TS `searchReferences(actor, "@"+q, cookie)`).
    /// The full actor is captured by the implementation; composition binds
    /// the records native search here.
    fn search_references(
        &self,
        query: &str,
        cookie: Option<&str>,
    ) -> impl Future<Output = Result<Vec<SearchHit>, BusinessError>> + Send;
}

/// `mentionPeople` in TS: active accounts resolved to principals; empty
/// account list short-circuits without a principal read.
async fn mention_people<S: SuggestionSources>(
    sources: &S,
    actor: &SuggestionActor,
    now_ms: i64,
) -> Result<Vec<SuggestionPrincipal>, BusinessError> {
    let ids = sources.mention_account_ids(&actor.company_id, now_ms).await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sources.mention_principals(&ids).await
}

/// The G13 read. `trigger`/`q` are the raw query values (`trigger` query
/// param and `q`, already defaulted to `""` by the caller when absent);
/// validation fails closed exactly like the TS parse.
pub async fn text_suggestions<S: SuggestionSources>(
    sources: &S,
    actor: &SuggestionActor,
    trigger: &str,
    q: &str,
    cookie: Option<&str>,
    now_ms: i64,
) -> Result<Vec<Suggestion>, BusinessError> {
    let trigger = validate_suggestion_query(trigger, q)?;
    if trigger == SuggestionTrigger::Tag {
        let pattern = tag_pattern(q);
        let tags = sources
            .tag_suggestions(&pattern, &actor.company_id, &actor.user_id, now_ms)
            .await?;
        return Ok(tags
            .into_iter()
            .map(|tag| Suggestion {
                kind: SuggestionKind::Tag,
                label: tag.clone(),
                target_id: tag,
                detail: "Hashtag".to_owned(),
            })
            .collect());
    }
    let needle = q.to_lowercase();
    let people: Vec<Suggestion> = mention_people(sources, actor, now_ms)
        .await?
        .into_iter()
        .filter(|p| p.display_name.to_lowercase().contains(&needle))
        .take(PEOPLE_LIMIT)
        .map(|p| Suggestion {
            kind: SuggestionKind::Person,
            label: p.display_name,
            target_id: p.user_id.clone(),
            detail: format!("Person · {}", p.user_id),
        })
        .collect();
    let ai_name = sources
        .assistant_name(&actor.company_id)
        .await?
        .unwrap_or_else(|| "AI".to_owned());
    let agents: Vec<Suggestion> = if agent_matches(&needle, &ai_name) {
        vec![Suggestion {
            kind: SuggestionKind::Agent,
            target_id: ASSISTANT_ID.to_owned(),
            label: ai_name,
            detail: "AI · replies after publishing".to_owned(),
        }]
    } else {
        Vec::new()
    };
    let search_query = if q.is_empty() { "@".to_owned() } else { format!("@{q}") };
    let records: Vec<Suggestion> = sources
        .search_references(&search_query, cookie)
        .await?
        .into_iter()
        .filter_map(|hit| match hit {
            SearchHit::Record { module_id, id, title } => Some(Suggestion {
                kind: SuggestionKind::Record,
                target_id: format!("{module_id}/{id}"),
                label: title,
                detail: format!("{module_id} · {id}"),
            }),
            SearchHit::Person { .. } => None,
        })
        .take(RECORD_LIMIT)
        .collect();
    let mut out = people;
    out.extend(agents);
    out.extend(records);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::social_text_suggestions::SuggestionActor;
    use std::sync::Mutex;

    struct Mock {
        tags: Vec<String>,
        accounts: Vec<String>,
        principals: Vec<SuggestionPrincipal>,
        ai_name: Option<String>,
        hits: Vec<SearchHit>,
        calls: Mutex<Vec<String>>,
    }

    impl Mock {
        fn new() -> Self {
            Self {
                tags: vec![],
                accounts: vec![],
                principals: vec![],
                ai_name: None,
                hits: vec![],
                calls: Mutex::new(vec![]),
            }
        }
    }

    impl SuggestionSources for Mock {
        async fn tag_suggestions(
            &self,
            pattern: &str,
            company_id: &str,
            user_id: &str,
            now_ms: i64,
        ) -> Result<Vec<String>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("tags:{pattern}:{company_id}:{user_id}:{now_ms}"));
            Ok(self.tags.clone())
        }

        async fn mention_account_ids(
            &self,
            company_id: &str,
            now_ms: i64,
        ) -> Result<Vec<String>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("accounts:{company_id}:{now_ms}"));
            Ok(self.accounts.clone())
        }

        async fn mention_principals(
            &self,
            ids: &[String],
        ) -> Result<Vec<SuggestionPrincipal>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("principals:{}", ids.join(",")));
            Ok(self.principals.clone())
        }

        async fn assistant_name(
            &self,
            company_id: &str,
        ) -> Result<Option<String>, BusinessError> {
            self.calls.lock().unwrap().push(format!("ai:{company_id}"));
            Ok(self.ai_name.clone())
        }

        async fn search_references(
            &self,
            query: &str,
            cookie: Option<&str>,
        ) -> Result<Vec<SearchHit>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("search:{query}:{:?}", cookie));
            Ok(self.hits.clone())
        }
    }

    fn actor() -> SuggestionActor {
        SuggestionActor {
            company_id: "c1".to_owned(),
            user_id: "u1".to_owned(),
        }
    }

    #[tokio::test]
    async fn tag_trigger_maps_tags_only() {
        let mut mock = Mock::new();
        mock.tags = vec!["alpha".to_owned()];
        let out = text_suggestions(&mock, &actor(), "#", "Al", None, 42).await.unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, SuggestionKind::Tag);
        assert_eq!(out[0].target_id, "alpha");
        assert_eq!(out[0].label, "alpha");
        assert_eq!(out[0].detail, "Hashtag");
        assert_eq!(mock.calls.lock().unwrap()[0], "tags:al%:c1:u1:42");
    }

    #[tokio::test]
    async fn mention_trigger_orders_people_agent_records_with_limits() {
        let mut mock = Mock::new();
        mock.accounts = vec!["u9".to_owned()];
        mock.principals = vec![
            SuggestionPrincipal { user_id: "u9".to_owned(), display_name: "Ada Lovelace".to_owned() },
            SuggestionPrincipal { user_id: "u8".to_owned(), display_name: "Bob Ray".to_owned() },
        ];
        mock.ai_name = Some("Ada AI".to_owned());
        mock.hits = vec![
            SearchHit::Person { target_id: "x".to_owned(), label: "Nope".to_owned() },
            SearchHit::Record {
                module_id: "pms".to_owned(),
                id: "r1".to_owned(),
                title: "Room 1".to_owned(),
            },
        ];
        let out = text_suggestions(&mock, &actor(), "@", "ada", Some("sess"), 7).await.unwrap();
        let kinds: Vec<_> = out.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, vec![SuggestionKind::Person, SuggestionKind::Agent, SuggestionKind::Record]);
        assert_eq!(out[0].detail, "Person · u9");
        assert_eq!(out[1].target_id, ASSISTANT_ID);
        assert_eq!(out[1].label, "Ada AI");
        assert_eq!(out[1].detail, "AI · replies after publishing");
        assert_eq!(out[2].target_id, "pms/r1");
        assert_eq!(out[2].label, "Room 1");
        assert_eq!(out[2].detail, "pms · r1");
        let calls = mock.calls.lock().unwrap();
        assert!(calls.iter().any(|c| c == "search:@ada:Some(\"sess\")"), "{calls:?}");
    }

    #[tokio::test]
    async fn empty_query_searches_bare_at_and_defaults_ai_name() {
        let mock = Mock::new();
        let out = text_suggestions(&mock, &actor(), "@", "", None, 1).await.unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, SuggestionKind::Agent);
        assert_eq!(out[0].label, "AI");
        let calls = mock.calls.lock().unwrap();
        assert!(calls.iter().any(|c| c == "search:@:None"), "{calls:?}");
        // No accounts => no principal read (TS short-circuit).
        assert!(!calls.iter().any(|c| c.starts_with("principals:")));
    }

    #[tokio::test]
    async fn invalid_query_fails_closed_without_reads() {
        let mock = Mock::new();
        assert!(text_suggestions(&mock, &actor(), "!", "a", None, 1).await.is_err());
        assert!(
            text_suggestions(&mock, &actor(), "@", &"x".repeat(161), None, 1)
                .await
                .is_err()
        );
        assert!(mock.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn people_capped_at_eight_after_filter() {
        let mut mock = Mock::new();
        mock.accounts = (0..10).map(|i| format!("u{i}")).collect();
        mock.principals = (0..10)
            .map(|i| SuggestionPrincipal {
                user_id: format!("u{i}"),
                display_name: format!("Aaa {i}"),
            })
            .collect();
        mock.ai_name = Some("AI".to_owned());
        let out = text_suggestions(&mock, &actor(), "@", "aaa", None, 1).await.unwrap();
        assert_eq!(out.iter().filter(|s| s.kind == SuggestionKind::Person).count(), 8);
    }
}
