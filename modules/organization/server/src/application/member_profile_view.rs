//! Native member-profile view use case.
//!
//! Mirrors the retained TypeScript `application/member-profiles.ts` ordering:
//! the active-holding-member fence runs first, then the account, profile,
//! Work and post-id facts are read, a missing account fails before any post
//! views are fetched, and at most the first eight post ids are presented
//! with a limit of twenty. Foreign facts (identity membership and account,
//! People Payroll Work, Collaboration posts) are supplied through
//! [`MemberProfileViewPorts`]; composition binds them. This layer never
//! opens a transaction and never reads another owner's rows directly.
use crate::domain::member_profile_view::{
    PresentRequest, ProfilePostFact, ProfileRow, ProfileView, ProfileWorkFact, assert_active,
    not_found, present,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type MemberProfileViewFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Minimal fresh actor snapshot for presentation. Composition resolves the
/// Account session and current Work context and supplies it; this crate
/// never mints one.
#[derive(Clone, Debug)]
pub struct ProfileViewActor {
    pub holding_slug: String,
    pub user_id: String,
}

/// One retained account fact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileAccountFact {
    pub id: String,
    pub name: String,
}

/// One retained post-id fact. Presentation needs only the id list and its
/// length; cursor fields come from the presented posts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfilePostIdFact {
    pub id: String,
}

/// Owner fact ports for the profile view, in retained call order.
pub trait MemberProfileViewPorts: Send {
    fn active_member<'a>(
        &'a mut self,
        user_id: &'a str,
        now: i64,
    ) -> MemberProfileViewFuture<'a, bool>;
    fn account<'a>(
        &'a mut self,
        user_id: &'a str,
    ) -> MemberProfileViewFuture<'a, Option<ProfileAccountFact>>;
    fn profile<'a>(
        &'a mut self,
        user_id: &'a str,
    ) -> MemberProfileViewFuture<'a, Option<ProfileRow>>;
    fn work<'a>(
        &'a mut self,
        user_id: &'a str,
    ) -> MemberProfileViewFuture<'a, Vec<ProfileWorkFact>>;
    fn post_ids<'a>(
        &'a mut self,
        user_id: &'a str,
        before: Option<i64>,
        before_id: Option<&'a str>,
    ) -> MemberProfileViewFuture<'a, Vec<ProfilePostIdFact>>;
    fn posts<'a>(
        &'a mut self,
        ids: &'a [String],
        limit: i64,
    ) -> MemberProfileViewFuture<'a, Vec<ProfilePostFact>>;
}

/// Present one member profile. `now` is the retained clock reading handed to
/// the active-member check.
pub async fn member_profile_view<P: MemberProfileViewPorts>(
    ports: &mut P,
    actor: &ProfileViewActor,
    user_id: &str,
    before: Option<i64>,
    before_id: Option<&str>,
    now: i64,
) -> Result<ProfileView, BusinessError> {
    assert_active(ports.active_member(user_id, now).await?)?;
    let account = ports.account(user_id).await?;
    let profile = ports.profile(user_id).await?;
    let work = ports.work(user_id).await?;
    let post_ids = ports.post_ids(user_id, before, before_id).await?;
    if account.is_none() {
        return Err(not_found());
    }
    let presented_ids: Vec<String> = post_ids.iter().take(8).map(|post| post.id.clone()).collect();
    let posts = ports.posts(&presented_ids, 20).await?;
    present(&PresentRequest {
        holding_slug: &actor.holding_slug,
        actor_user_id: &actor.user_id,
        user_id,
        account_name: account.as_ref().map(|fact| fact.name.as_str()),
        profile: profile.as_ref(),
        work: &work,
        post_ids_len: post_ids.len(),
        posts: &posts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::member_profile_view::ProfileRow;
    use serde_json::json;

    struct Fake {
        calls: Vec<String>,
        active: bool,
        account: Option<ProfileAccountFact>,
        post_ids: Vec<ProfilePostIdFact>,
        now_seen: Vec<i64>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                calls: Vec::new(),
                active: true,
                account: Some(ProfileAccountFact {
                    id: "u1".into(),
                    name: "Ann Example".into(),
                }),
                post_ids: (0..10)
                    .map(|index| ProfilePostIdFact {
                        id: format!("p{index}"),
                    })
                    .collect(),
                now_seen: Vec::new(),
            }
        }
    }

    impl MemberProfileViewPorts for Fake {
        fn active_member<'a>(
            &'a mut self,
            _user_id: &'a str,
            now: i64,
        ) -> MemberProfileViewFuture<'a, bool> {
            Box::pin(async move {
                self.calls.push("active".into());
                self.now_seen.push(now);
                Ok(self.active)
            })
        }

        fn account<'a>(
            &'a mut self,
            _user_id: &'a str,
        ) -> MemberProfileViewFuture<'a, Option<ProfileAccountFact>> {
            Box::pin(async move {
                self.calls.push("account".into());
                Ok(self.account.clone())
            })
        }

        fn profile<'a>(
            &'a mut self,
            _user_id: &'a str,
        ) -> MemberProfileViewFuture<'a, Option<ProfileRow>> {
            Box::pin(async move {
                self.calls.push("profile".into());
                Ok(Some(ProfileRow {
                    user_id: "u1".into(),
                    bio: "hello".into(),
                    links_json: "[]".into(),
                    avatar_key: None,
                    cover_key: None,
                    avatar_media_type: None,
                    cover_media_type: None,
                    version: 1,
                }))
            })
        }

        fn work<'a>(
            &'a mut self,
            _user_id: &'a str,
        ) -> MemberProfileViewFuture<'a, Vec<ProfileWorkFact>> {
            Box::pin(async move {
                self.calls.push("work".into());
                Ok(vec![ProfileWorkFact {
                    company_name: "Acme".into(),
                    job_title: None,
                }])
            })
        }

        fn post_ids<'a>(
            &'a mut self,
            _user_id: &'a str,
            before: Option<i64>,
            before_id: Option<&'a str>,
        ) -> MemberProfileViewFuture<'a, Vec<ProfilePostIdFact>> {
            Box::pin(async move {
                self.calls
                    .push(format!("post_ids:{before:?}:{before_id:?}"));
                Ok(self.post_ids.clone())
            })
        }

        fn posts<'a>(
            &'a mut self,
            ids: &'a [String],
            limit: i64,
        ) -> MemberProfileViewFuture<'a, Vec<ProfilePostFact>> {
            Box::pin(async move {
                self.calls.push(format!("posts:{}:{}", ids.len(), limit));
                Ok(ids
                    .iter()
                    .enumerate()
                    .map(|(index, id)| ProfilePostFact {
                        id: id.clone(),
                        created_at: 100 - index as i64,
                        value: json!({"id": id}),
                    })
                    .collect())
            })
        }
    }

    fn actor() -> ProfileViewActor {
        ProfileViewActor {
            holding_slug: "acme".into(),
            user_id: "u1".into(),
        }
    }

    #[tokio::test]
    async fn view_reads_facts_in_retained_order_and_slices_first_eight() {
        let mut fake = Fake::new();
        let view = member_profile_view(&mut fake, &actor(), "u1", Some(500), Some("p9"), 777)
            .await
            .unwrap();
        assert_eq!(fake.now_seen, vec![777]);
        assert_eq!(
            fake.calls,
            vec![
                "active",
                "account",
                "profile",
                "work",
                "post_ids:Some(500):Some(\"p9\")",
                "posts:8:20",
            ]
        );
        assert_eq!(view.name, "Ann Example");
        assert_eq!(view.posts.len(), 8);
        assert_eq!(view.next_before, Some(93));
        assert_eq!(view.next_before_id.as_deref(), Some("p7"));
    }

    #[tokio::test]
    async fn inactive_member_short_circuits_with_verbatim_error() {
        let mut fake = Fake::new();
        fake.active = false;
        let error = member_profile_view(&mut fake, &actor(), "u1", None, None, 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROFILE_NOT_FOUND");
        assert_eq!(error.message, "This profile is unavailable.");
        assert_eq!(fake.calls, vec!["active"]);
    }

    #[tokio::test]
    async fn missing_account_fails_before_post_views_are_fetched() {
        let mut fake = Fake::new();
        fake.account = None;
        let error = member_profile_view(&mut fake, &actor(), "u1", None, None, 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROFILE_NOT_FOUND");
        assert_eq!(
            fake.calls,
            vec!["active", "account", "profile", "work", "post_ids:None:None"]
        );
    }
}
