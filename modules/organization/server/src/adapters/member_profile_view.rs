//! PostgreSQL read for the native member-profile view.
//!
//! Executes only the Organization-owned registry statement `member_profile`
//! (`organization_owner_write.rs`, kind `MEMBER_PROFILE`): one user-keyed
//! SELECT over `member_profiles`. Identity membership and account, People
//! Payroll Work and Collaboration post facts are supplied through
//! [`crate::application::member_profile_view::MemberProfileViewPorts`] by
//! composition; their SQL is never reached here. The caller owns the
//! connection, exactly as for the other owner-local reads.
use crate::domain::member_profile_view::ProfileRow;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

/// The registry `member_profile` statement with the single `?` placeholder
/// rewritten to the sqlx `$1` form. A unit test pins this byte-for-byte to
/// the registry text.
pub const SQL_MEMBER_PROFILE: &str = "SELECT user_id,bio,links_json,avatar_key,cover_key,avatar_media_type,cover_media_type,version FROM member_profiles WHERE user_id=$1";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_MEMBER_PROFILE_UNAVAILABLE",
        "The member profile view is unavailable.",
    )
}

fn db(error: sqlx::Error) -> BusinessError {
    let _ = error;
    unavailable()
}

pub struct PgMemberProfileView<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgMemberProfileView<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// `profile(userId)`: the retained owner row or `None`. The registry
    /// statement reads `links_json` as stored JSONB; it is re-serialized to
    /// the retained string shape so the domain parse stays verbatim.
    pub async fn profile_row(
        &mut self,
        user_id: &str,
    ) -> Result<Option<ProfileRow>, BusinessError> {
        let row = sqlx::query(SQL_MEMBER_PROFILE)
            .bind(user_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(db)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let links: sqlx::types::Json<serde_json::Value> =
            row.try_get("links_json").map_err(db)?;
        let links_json = serde_json::to_string(&links.0).map_err(|_| unavailable())?;
        Ok(Some(ProfileRow {
            user_id: row.try_get("user_id").map_err(db)?,
            bio: row.try_get("bio").map_err(db)?,
            links_json,
            avatar_key: row.try_get("avatar_key").map_err(db)?,
            cover_key: row.try_get("cover_key").map_err(db)?,
            avatar_media_type: row.try_get("avatar_media_type").map_err(db)?,
            cover_media_type: row.try_get("cover_media_type").map_err(db)?,
            version: i64::from(row.try_get::<i32, _>("version").map_err(db)?),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::organization_owner_write::{MEMBER_PROFILE, sql_for};
    use serde_json::json;

    #[test]
    fn sql_matches_registry_statement_modulo_placeholder() {
        let registry = sql_for(MEMBER_PROFILE, &[json!("u1")]).expect("registry statement");
        assert_eq!(registry.replace('?', "$1"), SQL_MEMBER_PROFILE);
    }
}
