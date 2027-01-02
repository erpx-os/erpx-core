pub(crate) mod account_auth;
pub(crate) mod native_r3_front_quick_access;
pub(crate) mod native_r3_account_quick_access;
pub(crate) mod account_credentials;
pub(crate) mod account_profile;
pub(crate) mod account_mail;
pub(crate) mod account_sso;
pub(crate) mod environment;
pub(crate) mod invitation_authority;
pub(crate) mod portal_session;
pub(crate) mod work_context;

pub(crate) mod permission_catalog;

pub mod work_admission;

pub(crate) mod account_time_preference;

pub(crate) mod effective_authority;

pub(crate) mod queued_authority;
pub(crate) mod queued_iam_authority;

pub(crate) mod account_revocation;

pub(crate) mod account_mfa;
pub(crate) mod account_security;
pub(crate) mod account_security_snapshot;
pub(crate) mod command_metadata;
pub(crate) mod recovery;

pub(crate) mod assignment;
pub(crate) mod user_access;

pub(crate) mod directory;
pub(crate) mod directory_provider_values;

pub(crate) mod directory_grants;

pub(crate) mod directory_operation;

#[cfg(feature = "directory-ldaps")]
pub(crate) mod directory_refresh;

pub(crate) mod directory_provenance;
#[cfg(feature = "directory-ldaps")]
pub(crate) mod directory_source_review;

pub(crate) mod directory_runtime;
pub(crate) mod iam_roles;pub(crate) mod iam_console;


pub(crate) mod position_gpo;
pub(crate) mod private_file_denial;
pub(crate) mod directory_field_mapping;
pub(crate) mod directory_operation_input;
pub(crate) mod technology_evidence;
pub(crate) mod technology_overview;
pub(crate) mod technology_provisioning;

pub(crate) mod people_access;
pub(crate) mod people_grants;
pub(crate) mod people_snapshot;

pub(crate) mod user_management;

pub(crate) mod erpx_manage_authority;
pub(crate) mod native_r3_account_work_context;
pub(crate) mod field_sharing;
pub(crate) mod pair_inbox_sync;
pub(crate) mod workflow_access;
