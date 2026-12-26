pub(crate) mod account_auth;
pub(crate) mod account_credentials;
pub(crate) mod account_invitations;
pub(crate) mod account_mail;
pub(crate) mod account_ports;
pub(crate) mod account_profile;
pub(crate) mod account_sso;
pub(crate) mod account_time_preference;
pub(crate) mod work_context;

pub(crate) mod effective_authority;

pub(crate) mod account_revocation;

pub(crate) mod account_security;
pub(crate) mod command_metadata;
pub(crate) mod recovery;

pub(crate) mod assignment;
pub(crate) mod user_access;

pub(crate) mod directory;

#[cfg(feature = "directory-ldaps")]
pub(crate) mod directory_refresh;

pub(crate) mod directory_source_admin;

pub(crate) mod selected_command_authority;

pub(crate) mod iam_console;
pub(crate) mod iam_roles;

pub(crate) mod position_gpo;
pub(crate) mod private_file_denial;

pub(crate) mod account_session_ops;
pub(crate) mod field_sharing;
pub(crate) mod people_access;
pub(crate) mod people_grants;
