//! Native member-profile view facts and presentation.
//!
//! Mirrors the retained TypeScript `domain/member-profiles.ts` view rules:
//! an inactive holding member and a missing account both fail with the exact
//! `PROFILE_NOT_FOUND` error, links are the parsed stored JSON passed through
//! verbatim, avatar/cover URLs are `/api/...` paths keyed by profile version,
//! and the post cursor is emitted only when more than eight posts matched.
//! This module never reads another owner's rows; membership, account, Work
//! and post facts arrive as supplied facts at the application boundary.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// One retained `member_profiles` row, exactly as the owner registry reads it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileRow {
    pub user_id: String,
    pub bio: String,
    pub links_json: String,
    pub avatar_key: Option<String>,
    pub cover_key: Option<String>,
    pub avatar_media_type: Option<String>,
    pub cover_media_type: Option<String>,
    pub version: i64,
}

/// Retained active-member fence: anything but an active holding member is the
/// same unavailable-profile error as a missing account.
pub fn assert_active(active: bool) -> Result<(), BusinessError> {
    if active {
        Ok(())
    } else {
        Err(not_found())
    }
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PROFILE_NOT_FOUND",
        "This profile is unavailable.",
    )
}

/// Stored `links_json` that does not parse cannot be presented. The retained
/// TypeScript throws a bare `SyntaxError` here (an unpinned 500 path); the
/// native port fails closed as unavailable instead.
pub fn profile_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_MEMBER_PROFILE_INVALID",
        "The member profile is invalid.",
    )
}

/// One retained Work fact row. Presentation keeps only company and title.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileWorkFact {
    pub company_name: String,
    pub job_title: Option<String>,
}

/// One presented Work entry, in retained key order.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ProfileWorkView {
    pub company: String,
    pub title: Option<String>,
}

/// Supplied post facts. The presentation embeds each post value verbatim and
/// reads only the last post's cursor fields, as the retained code does.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfilePostFact {
    pub id: String,
    pub created_at: i64,
    pub value: Value,
}

/// The retained presentation object, in retained key order.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    pub user_id: String,
    pub name: String,
    pub bio: String,
    pub links: Value,
    #[serde(rename = "avatarUrl")]
    pub avatar_url: Option<String>,
    #[serde(rename = "coverUrl")]
    pub cover_url: Option<String>,
    pub work: Vec<ProfileWorkView>,
    pub version: i64,
    pub own: bool,
    pub posts: Vec<Value>,
    pub next_before: Option<i64>,
    pub next_before_id: Option<String>,
}

#[derive(Clone, Copy)]
pub struct PresentRequest<'a> {
    pub holding_slug: &'a str,
    pub actor_user_id: &'a str,
    pub user_id: &'a str,
    pub account_name: Option<&'a str>,
    pub profile: Option<&'a ProfileRow>,
    pub work: &'a [ProfileWorkFact],
    pub post_ids_len: usize,
    pub posts: &'a [ProfilePostFact],
}

/// Retained `profilePresentation`: a missing account is unavailable, a
/// missing profile row presents empty bio/links and version 0.
pub fn present(request: &PresentRequest<'_>) -> Result<ProfileView, BusinessError> {
    let holding_slug = request.holding_slug;
    let actor_user_id = request.actor_user_id;
    let user_id = request.user_id;
    let account_name = request.account_name;
    let profile = request.profile;
    let work = request.work;
    let post_ids_len = request.post_ids_len;
    let posts = request.posts;
    let Some(name) = account_name else {
        return Err(not_found());
    };
    let links = match profile {
        Some(row) => serde_json::from_str::<Value>(&row.links_json)
            .map_err(|_| profile_invalid())?,
        None => Value::Array(Vec::new()),
    };
    let media_url = |kind: &str, key: &Option<String>, version: i64| {
        key.as_ref().map(|_| {
            format!(
                "/api/v1/holdings/{}/profiles/{}/media/{}?v={}",
                encode_uri_component(holding_slug),
                encode_uri_component(user_id),
                kind,
                version
            )
        })
    };
    let avatar_url = profile.and_then(|row| media_url("avatar", &row.avatar_key, row.version));
    let cover_url = profile.and_then(|row| media_url("cover", &row.cover_key, row.version));
    let last = posts.last();
    let has_more = post_ids_len > 8;
    Ok(ProfileView {
        user_id: user_id.to_owned(),
        name: name.to_owned(),
        bio: profile.map(|row| row.bio.clone()).unwrap_or_default(),
        links,
        avatar_url,
        cover_url,
        work: work
            .iter()
            .map(|row| ProfileWorkView {
                company: row.company_name.clone(),
                title: row.job_title.clone(),
            })
            .collect(),
        version: profile.map(|row| row.version).unwrap_or(0),
        own: user_id == actor_user_id,
        posts: posts.iter().map(|post| post.value.clone()).collect(),
        next_before: if has_more {
            last.map(|post| post.created_at)
        } else {
            None
        },
        next_before_id: if has_more {
            last.map(|post| post.id.clone())
        } else {
            None
        },
    })
}

/// Exact JavaScript `encodeURIComponent`: every byte outside
/// `A-Za-z0-9-_.!~*'()` is UTF-8 percent-encoded with uppercase hex.
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row() -> ProfileRow {
        ProfileRow {
            user_id: "u1".into(),
            bio: "hello".into(),
            links_json: r#"[{"label":"Site","url":"https://example.com"}]"#.into(),
            avatar_key: Some("key/avatar.png".into()),
            cover_key: None,
            avatar_media_type: Some("image/png".into()),
            cover_media_type: None,
            version: 3,
        }
    }

    fn work() -> Vec<ProfileWorkFact> {
        vec![ProfileWorkFact {
            company_name: "Acme".into(),
            job_title: Some("Engineer".into()),
        }]
    }

    #[test]
    fn presents_full_profile_with_media_urls_and_own_flag() {
        let view = present(&PresentRequest {
            holding_slug: "acme",
            actor_user_id: "u1",
            user_id: "u1",
            account_name: Some("Ann Example"),
            profile: Some(&row()),
            work: &work(),
            post_ids_len: 2,
            posts: &[ProfilePostFact {
                id: "p1".into(),
                created_at: 42,
                value: json!({"id": "p1"}),
            }],
        })
        .unwrap();
        assert_eq!(view.name, "Ann Example");
        assert_eq!(view.bio, "hello");
        assert_eq!(
            view.links,
            json!([{"label": "Site", "url": "https://example.com"}])
        );
        assert_eq!(
            view.avatar_url.as_deref(),
            Some("/api/v1/holdings/acme/profiles/u1/media/avatar?v=3")
        );
        assert_eq!(view.cover_url, None);
        assert_eq!(view.version, 3);
        assert!(view.own);
        assert_eq!(view.next_before, None);
        assert_eq!(view.next_before_id, None);
        let wire = serde_json::to_value(&view).unwrap();
        assert_eq!(wire["work"][0]["company"], "Acme");
        assert_eq!(wire["work"][0]["title"], "Engineer");
        // Struct serialization keeps declaration order (the retained TS key
        // order) even though `Value` objects sort keys in this crate.
        let text = serde_json::to_string(&view).unwrap();
        let mut last = 0;
        for key in [
            "userId",
            "name",
            "bio",
            "links",
            "avatarUrl",
            "coverUrl",
            "work",
            "version",
            "own",
            "posts",
            "nextBefore",
            "nextBeforeId",
        ] {
            let at = text.find(&format!("\"{key}\"")).unwrap();
            assert!(at > last, "key {key} out of order in {text}");
            last = at;
        }
    }

    #[test]
    fn presents_missing_profile_row_as_empty_defaults() {
        let view = present(&PresentRequest {
            holding_slug: "acme",
            actor_user_id: "u2",
            user_id: "u1",
            account_name: Some("Ann Example"),
            profile: None,
            work: &[],
            post_ids_len: 0,
            posts: &[],
        })
        .unwrap();
        assert_eq!(view.bio, "");
        assert_eq!(view.links, json!([]));
        assert_eq!(view.avatar_url, None);
        assert_eq!(view.cover_url, None);
        assert_eq!(view.version, 0);
        assert!(!view.own);
    }

    #[test]
    fn cursor_only_when_more_than_eight_post_ids_matched() {
        let posts = vec![ProfilePostFact {
            id: "p9".into(),
            created_at: 900,
            value: json!({"id": "p9"}),
        }];
        let more = present(&PresentRequest {
            holding_slug: "acme",
            actor_user_id: "u1",
            user_id: "u1",
            account_name: Some("Ann"),
            profile: Some(&row()),
            work: &[],
            post_ids_len: 9,
            posts: &posts,
        })
        .unwrap();
        assert_eq!(more.next_before, Some(900));
        assert_eq!(more.next_before_id.as_deref(), Some("p9"));
        let exact = present(&PresentRequest {
            holding_slug: "acme",
            actor_user_id: "u1",
            user_id: "u1",
            account_name: Some("Ann"),
            profile: Some(&row()),
            work: &[],
            post_ids_len: 8,
            posts: &posts,
        })
        .unwrap();
        assert_eq!(exact.next_before, None);
        assert_eq!(exact.next_before_id, None);
        let empty = present(&PresentRequest {
            holding_slug: "acme",
            actor_user_id: "u1",
            user_id: "u1",
            account_name: Some("Ann"),
            profile: Some(&row()),
            work: &[],
            post_ids_len: 9,
            posts: &[],
        })
        .unwrap();
        assert_eq!(empty.next_before, None);
        assert_eq!(empty.next_before_id, None);
    }

    #[test]
    fn missing_account_and_inactive_member_share_the_verbatim_error() {
        let error = present(&PresentRequest {
            holding_slug: "acme",
            actor_user_id: "u1",
            user_id: "u1",
            account_name: None,
            profile: Some(&row()),
            work: &[],
            post_ids_len: 0,
            posts: &[],
        })
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "PROFILE_NOT_FOUND");
        assert_eq!(error.message, "This profile is unavailable.");
        let error = assert_active(false).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "PROFILE_NOT_FOUND");
        assert_eq!(error.message, "This profile is unavailable.");
        assert!(assert_active(true).is_ok());
    }

    #[test]
    fn urls_encode_slug_and_user_like_encode_uri_component() {
        let mut row = row();
        row.cover_key = Some("key/cover.png".into());
        let view = present(&PresentRequest {
            holding_slug: "acme holding",
            actor_user_id: "u 1",
            user_id: "u 1/x",
            account_name: Some("Ann"),
            profile: Some(&row),
            work: &[],
            post_ids_len: 0,
            posts: &[],
        })
        .unwrap();
        assert_eq!(
            view.avatar_url.as_deref(),
            Some("/api/v1/holdings/acme%20holding/profiles/u%201%2Fx/media/avatar?v=3")
        );
        assert_eq!(
            view.cover_url.as_deref(),
            Some("/api/v1/holdings/acme%20holding/profiles/u%201%2Fx/media/cover?v=3")
        );
        assert_eq!(encode_uri_component("café"), "caf%C3%A9");
        assert_eq!(encode_uri_component("it's (ok)"), "it's%20(ok)");
    }

    #[test]
    fn malformed_links_json_fails_closed() {
        let mut row = row();
        row.links_json = "not json".into();
        let error = present(&PresentRequest {
            holding_slug: "acme",
            actor_user_id: "u1",
            user_id: "u1",
            account_name: Some("Ann"),
            profile: Some(&row),
            work: &[],
            post_ids_len: 0,
            posts: &[],
        })
        .unwrap_err();
        assert_eq!(error.code, "ORGANIZATION_MEMBER_PROFILE_INVALID");
    }
}
