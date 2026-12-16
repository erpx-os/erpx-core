//! Stable owner surface for the native Account profile read and command.
//!
//! Composition mounts [`account_profile_read_router`] on the private service
//! with one `AccountProfileReadTarget` per registered Holding Host, and builds
//! each reader from [`PgAccountProfileReader`] with the Control pool. The
//! profile/preferences command is mounted from
//! [`account_profile_command_router`] with one
//! [`AccountProfileCommandTarget`] per registered Holding Host; the
//! composition backend opens the single serializable Control transaction and
//! delegates to [`save_account_profile`].

pub use crate::adapters::account_profile_http::{
    AccountProfileCommandFuture, AccountProfileCommandInput, AccountProfileCommandPort,
    AccountProfileCommandTarget, AccountProfilePublicPort, AccountProfilePublicTarget,
    AccountProfileReadTarget, CommandActor, PreferenceCommand, ProfileCommand,
    account_profile_command_router, account_profile_public_router, account_profile_read_router,
    parse_profile_command, save_account_profile,
};
pub use crate::adapters::account_profile_postgres::PgAccountProfileReader;
pub use crate::application::account_profile::{
    AccountProfileFuture, AccountProfileReader, ProfileQuery, read_profile,
};
pub use crate::domain::account_profile::{
    AccountPreferences, AccountProfile, ProfileRecord, project_profile, valid_user_id,
};
