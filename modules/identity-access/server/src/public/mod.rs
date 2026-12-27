pub mod account_contracts;
pub mod account_invitation_list_read;
pub mod account_join_postgres;
pub mod account_mail;
pub mod account_profile_read;
pub mod account_sessions;
pub mod account_sso;
pub mod account_time_preference;
pub mod account_time_preference_http;
pub mod iam_grants;
pub mod identity_write;
pub mod identity_write_http;
pub mod native_r3_l15_preferences;
pub mod native_r3_front_quick_access;
pub mod native_r3_account_quick_access;
pub mod native_r3_quick_access_ports;
pub mod portal_session;
#[path = "../application/first_admin.rs"]
pub mod first_admin;
#[path = "../adapters/first_admin_postgres.rs"]
pub mod first_admin_postgres;
pub use first_admin::{
    CreateFirstAdmin, CreatedFirstAdmin, FirstAdmin, FirstAdminRepository,
    first_admin_email_exists, first_admin_exists,
};
pub use first_admin_postgres::PostgresFirstAdmin;
pub mod front_authority;
pub mod private_session_preferences;
pub mod provider_context;
pub use crate::adapters::account_crypto::{
    Argon2Passwords, SystemAccountClock, SystemAuthenticationSecrets,
};
pub use crate::adapters::account_http::account_auth_router;
#[cfg(feature = "contracts")]
pub use crate::adapters::account_http::account_openapi;
pub use crate::adapters::account_postgres::PostgresAccountRepository;
#[cfg(feature = "contracts")]
pub use crate::adapters::account_self_http::account_self_openapi;
pub use crate::adapters::account_self_http::account_self_router;
pub use crate::application::account_auth::{
    AccountAuthentication, InitializedDevice, PresentedSecrets, SelectedAccount, SignedIn,
    UpdatedAccount,
};
pub use crate::application::account_ports::{
    AccountFuture, AccountRepository, AuthenticationSecrets, CompleteSignIn, CompletedSignIn,
    DeviceProof, DeviceSelection, PasswordHashing, ReserveSignIn, SelectedDevice,
    SignInReservation,
};
pub use crate::domain::account_auth::{
    AccountPolicy, AccountSession, AccountUser, CredentialSnapshot, DeviceAccount, DeviceAccounts,
    EmailAddress, HoldingOrigin, ListedSession, MAXIMUM_SAVED_ACCOUNTS, OpaqueSecret, Password,
    PasswordHash, ProductOrigin, RequestAudience, SESSION_FRESH_AGE_MS, SESSION_LIFETIME_MS,
    SecretDigest, SecretPurpose, UserProfileUpdate, session_is_fresh, valid_session_window,
};

pub mod work_context;
pub use crate::adapters::account_credentials_http::account_credentials_router;
#[cfg(feature = "contracts")]
pub use crate::adapters::account_credentials_http::credentials_openapi;
pub use crate::adapters::account_credentials_postgres::PostgresAccountCredentials;
pub use crate::adapters::account_invitations_http::account_invitations_router;
#[cfg(feature = "contracts")]
pub use crate::adapters::account_invitations_http::invitation_openapi;
pub use crate::adapters::account_invitations_postgres::PostgresAccountInvitations;
pub use crate::adapters::account_mail_crypto::{AccountMailKeyring, OpenedAccountMail};
pub use crate::adapters::postgres_invitation_authority::PostgresInvitationCredentialAuthority;
pub use crate::application::account_credentials::{
    AccountCredentialRepository, AccountCredentials, AccountMailCryptography, ChangeCredential,
    CreatedPortalCredential, InvitationCredentialAuthority, InvitationCredentialLease,
    InvitationCredentialQuery, PortalSignupOutcome, PreparedCredentialMail, ResetCredential,
    SignUpCredential, UnavailableInvitationCredentialAuthority, VerifiedCredential,
    VerifyCredential,
};
pub use crate::application::account_invitations::{
    AccountInvitationRepository, AccountInvitations, InvitationAccountState,
};
pub use crate::domain::account_credentials::{
    CREDENTIAL_PROOF_LIFETIME_MS, CredentialProofKind, InvitationCredentialFacts,
    account_return_path, validate_invitation_credential,
};
pub use crate::domain::invitation_authority::{
    DirectInvitationGrant, InvitationGrant, StaffInvitationGrant, invitation_scope_covers,
};

pub mod permission_catalog;
pub mod permission_catalog_lock;
pub mod quality_recipients;
pub mod quality_scrap_approvers;
pub mod sales_recipient;
pub mod work_admission;
pub mod workflow_access;

pub mod effective_authority;
pub mod field_sharing;
pub mod pair_inbox_sync;
pub mod field_sharing_replay {
    pub use crate::application::field_sharing::{
        QueuedReplayOutcome, QueuedReplayReport, QueuedReplayTrigger, drain_pair_command_queue,
        reconcile_queued_pair_commands,
    };
    pub use crate::domain::field_sharing::{
        CentralCopyRetention, FieldRevocationTombstone, RevocationScope, field_revoked,
        pending_tombstones_since, require_field_not_revoked, revocation_tombstone_invalid,
        validate_revocation_tombstones,
    };
}
pub mod field_sharing_detach {
    pub use crate::application::field_sharing::{
        DetachSuccessorProof, DetachWithClearanceOutcome, detach_installation_pair_with_clearance,
    };
    pub use crate::domain::field_sharing::{
        DetachApproval, DetachClearance, DetachWorkDisposition, DetachWorkItem, DetachWorkKind,
    };
}
pub mod release_reviewers;

pub mod account_revocation;

pub mod command_metadata;

pub mod account_device_http;
pub mod account_security;
pub mod account_security_http;

pub mod assignment;
pub mod assignment_http;
pub mod user_access;
pub mod user_access_http;

pub mod account_holding_bindings;
pub mod account_inbound_http;

pub mod directory;
#[cfg(feature = "directory-ldaps")]
pub mod directory_connection;

pub use crate::adapters::account_http::account_session_router;
pub mod operational_worker;

pub mod oidc_url_values;

pub mod field_service_assignment;

pub mod journal_flow_participants;

pub mod field_service_workspace;

pub mod selected_command_authority;
pub mod service_count_flow_participants;
pub mod service_initial_count_authority;

pub mod collaboration_candidates;

pub mod push_session;

pub mod account_work_roles;

pub mod account_companies;

pub mod account_control_scope;
pub mod platform_commercial_authority;

pub mod account_work_presentation;
pub mod operations_recipients;
pub mod quality_same_person;
pub mod staff_notifications;

pub mod account_entry_http;
pub mod native_r3_account_work_context;
pub mod directory_runtime;
pub mod iam_console;
pub mod iam_console_backend;
pub mod iam_console_http;
pub mod iam_my_access_backend;
pub mod iam_mutation_guards;
pub mod iam_roles;
pub mod iam_roles_http;

pub mod staff_facts;

pub mod pms_social_event_recipients;

pub mod routine_owner;

pub mod position_gpo;

/// Native Position GPO HTTP ingress, re-exported from the owner adapter.
pub mod position_gpo_http {
    pub use crate::adapters::position_gpo_http::*;
}

/// Native Technology provisioning HTTP ingress, re-exported from the owner adapter.
pub mod technology_http {
    pub use crate::adapters::technology_http::*;
}

/// Native Technology overview/provisioning PostgreSQL executors,
/// re-exported from the owner adapter for composition wiring.
pub mod technology_postgres {
    pub use crate::adapters::technology_postgres::{
        Error as TechnologyPostgresError, ProvisioningFreshness, ProvisioningFuture,
        apply_provisioning, drain_provisioning, preview_provisioning, retry_provisioning,
        technology_overview,
    };
}

/// Native Directory field-sync PostgreSQL executor and effect ports,
/// re-exported from the owner adapter for composition wiring.
pub mod directory_field_mapping_postgres {
    pub use crate::adapters::directory_field_mapping_postgres::*;
}

/// Native provisioning-evidence executor and files-prepare port,
/// re-exported from the owner adapter for composition wiring.
pub mod provisioning_evidence {
    pub use crate::adapters::provisioning_evidence_postgres::*;
    pub use crate::domain::technology_evidence::*;
}

/// Native provisioning-evidence HTTP ingress, re-exported from the
/// owner adapter for composition mounting.
pub mod technology_evidence_http {
    pub use crate::adapters::technology_evidence_http::*;
}

/// Portable Technology overview assembly, re-exported from the owner domain.
pub mod technology_overview {
    pub use crate::domain::technology_overview::*;
}

/// Portable Directory field-sync validation and planning, re-exported from
/// the owner domain.
pub mod directory_field_mapping {
    pub use crate::domain::directory_field_mapping::*;
}

/// Directory operation dispatch inputs for the Technology catch-all,
/// re-exported from the owner domain.
pub mod directory_operation_input {
    pub use crate::domain::directory_operation_input::*;
}

pub mod private_file_denial;
pub mod private_file_denial_http;

/// Byte-pinned owner plans for TypeScript read fragments retired in this owner.
pub mod native_read_plan {
    pub use crate::adapters::native_read_plan::{
        FINANCE_REFUND_NOTICE_ASSIGNMENT_SQL, plan_sha256,
    };
}

/// Native Control read-plan port: a closed kind resolves to a byte-pinned
/// statement the caller executes on its own Control unit.
pub mod control_read_plan {
    pub use crate::adapters::control_read_plan::{
        ControlReadPlan, ControlReadTarget, PC_CONNECTION_ROUTE, PC_CONTEXT_RECEIPT,
        PC_CURRENT_ASSIGNMENT_POLICY, PC_DELIVERABLE_INVITATION, PC_DIAGNOSIS_ASSIGNMENTS,
        PC_DIAGNOSIS_MEMBER_PROBE, PC_DIAGNOSIS_PLATFORM_ASSIGNMENTS, PC_EMPLOYEE_REQUEST_LIST,
        PC_FRESH_MFA, PC_INVITATION_WAITING, PC_LIFECYCLE_WORK_REVIEWS, PC_MFA_ENABLED,
        PC_PLATFORM_ASSIGNMENTS, PC_POS_HOLDING_ASSIGNMENT_ROLE, PC_PREF_BINDING_PROBE,
        PC_PREF_BINDING_SHARE, PC_PREF_PARENT_BINDING_SHARE, PC_PREF_SESSION_IMAGE,
        PC_PREF_SESSION_SHARE, PC_PROJECT_CURRENT_WORK_AUTHORITY, PC_PROVIDER_CONTEXT,
        PC_ADMIN_WORKSPACE_ACTOR_SCOPE, PC_ADMIN_WORKSPACE_ACTOR_SCOPE_HR,
        PC_QUEUED_ACCOUNT_AUTHORITY, PC_QUEUED_ACCOUNT_AUTHORITY_CONTEXT,
        PC_QUEUED_ACCOUNT_CONTEXT_HR, PC_QUEUED_ACCOUNT_HR,
        IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY, IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
        IA_WORKFORCE_ACTOR_SCOPE_BASE, IA_WORKFORCE_ACTOR_SCOPE_HR,
        PC_QUEUED_ASSIGNMENT_VERSION, PC_QUEUED_PERMISSION_AUTHORITY,
        PC_RETIREMENT_CLEARANCE_OWNER, PC_REVOKED_SESSION,
        PC_STAFF_COMPANY_AUTHORITY, PC_WORKER_STARTUP_EVIDENCE, PC_WORKER_STARTUP_LINKAGE,
        PC_WORKER_STARTUP_MEMBERS, PC_WORKER_STARTUP_RETAINED, PC_WORKFLOW_ACTIVE_CONTEXT,
        PC_WORKSPACE_PREFERENCE, QueuedAccountAuthority, QueuedPermissionAuthority,
        QueuedWorkAuthority, SQL_CONNECTION_ROUTE, SQL_CONTEXT_RECEIPT,
        SQL_CURRENT_ASSIGNMENT_POLICY, SQL_DELIVERABLE_INVITATION, SQL_DIAGNOSIS_ASSIGNMENTS,
        SQL_DIAGNOSIS_MEMBER_PROBE, SQL_DIAGNOSIS_PLATFORM_ASSIGNMENTS, SQL_EMPLOYEE_REQUEST_LIST,
        SQL_FRESH_MFA, SQL_INVITATION_WAITING, SQL_LIFECYCLE_WORK_REVIEWS, SQL_MFA_ENABLED,
        SQL_PLATFORM_ASSIGNMENTS, SQL_POS_HOLDING_ASSIGNMENT_ROLE, SQL_PREF_BINDING_PROBE,
        SQL_PREF_BINDING_SHARE, SQL_PREF_PARENT_BINDING_SHARE, SQL_PREF_SESSION_IMAGE,
        SQL_PREF_SESSION_SHARE, SQL_PROJECT_CURRENT_WORK_AUTHORITY, SQL_PROVIDER_CONTEXT,
        SQL_ADMIN_WORKSPACE_ACTOR_SCOPE, SQL_ADMIN_WORKSPACE_ACTOR_SCOPE_HR,
        SQL_QUEUED_ACCOUNT_AUTHORITY, SQL_QUEUED_ACCOUNT_AUTHORITY_CONTEXT,
        SQL_QUEUED_ACCOUNT_CONTEXT_HR, SQL_QUEUED_ACCOUNT_HR,
        SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY, SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
        SQL_WORKFORCE_ACTOR_SCOPE_BASE, SQL_WORKFORCE_ACTOR_SCOPE_HR,
        SQL_QUEUED_ASSIGNMENT_VERSION, SQL_RETIREMENT_CLEARANCE_OWNER, SQL_REVOKED_SESSION,
        SQL_STAFF_COMPANY_AUTHORITY, SQL_STAFF_COMPANY_AUTHORITY_GUARD,
        SQL_WORKER_STARTUP_EVIDENCE, SQL_WORKER_STARTUP_LINKAGE,
        SQL_WORKER_STARTUP_MEMBERS, SQL_WORKER_STARTUP_RETAINED, SQL_WORKFLOW_ACTIVE_CONTEXT,
        SQL_WORKFLOW_ASSIGNMENT_GUARD,
        SQL_WORKSPACE_PREFERENCE, list_employee_request_candidate_ids, plan, plan_ref,
        queued_assignment_version, require_queued_account_authority,
        require_queued_account_authority_pre_version, require_queued_permission_authority,
        require_queued_permission_authority_pre_version, router_for_holdings,
        router_for_holdings_with_executor,
    };
    pub use crate::adapters::control_read_plan_execute::{
        ControlReadExecuteFuture, ControlReadExecutePort, ControlReadExecuteRequest,
        PgControlReadExecutor, PlanClass, classify, execute_statement, executes_plan,
        pg_sql, placeholder_count, resolves_plan, row_to_json,
    };
    pub const CONTROL_READ_EXECUTE_MAX_ROWS: usize =
        crate::adapters::control_read_plan_execute::MAX_ROWS;
}

/// Queued IAM steps 6–7 port: the `loadIamAuthority` re-read,
/// captured-field comparisons, and the `hasPermission` registry
/// re-check, in retained order after the queued plan/context
/// checks and before the assignment-version stamp.
pub mod queued_iam_authority {
    pub use crate::adapters::queued_iam_authority::{
        QueuedIamAuthority, require_queued_iam_authority,
    };
    pub use crate::domain::queued_iam_authority::{
        CapturedIamAuthority, CurrentIamAuthority, compare_queued_iam_fields,
        has_queued_permission, has_queued_permission_in_edition, queued_fresh_until,
        queued_person_user_ids, require_queued_permission,
        require_queued_permission_in_edition,
    };
}

/// Queued source leases (step 0): identity share, organization, and
/// people table locks in retained order, acquired on the caller's
/// transaction before any owner snapshot.
pub mod queued_command_lock {
    pub use crate::adapters::queued_command_lock::lock_queued_command_authority;
}

pub mod people_access;
pub mod person_identity_ids;

/// Native Identity port for People account linking (Control DB `user` plus
/// Holding assignments), composed into the People workforce command.
pub mod people_account_link {
    pub use crate::adapters::people_account_link::{
        into_business, revoke_company_access, verify_person_account_link,
    };
}
pub mod people_access_http;
pub mod people_snapshot {
    pub use crate::adapters::people_snapshot_postgres::{
        load_access_snapshot, load_control_accounts, load_relationships_snapshot,
        load_relationships_snapshot_holding,
    };
    pub use crate::domain::people_snapshot::PeopleSnapshotScope;
}
pub mod people_grants;
pub mod people_grants_http;
pub mod recovery;
pub mod recovery_http;

pub mod user_management;

pub mod directory_operation;
pub mod messaging_people;
pub mod records_principal_search {
    pub use crate::adapters::records_principal_search::{
        active_assignment, active_assignment_on, active_principal_display_name, search_principals,
        search_principals_on,
    };
}
pub mod collaboration_mention_principals;
pub mod erpx_manage_authority;
pub mod iam_overview_pg;
pub mod iam_overview_sources;
pub mod member_directory;
pub mod native_lane_10;
pub mod native_lane_11;
pub mod native_lane_12;
pub mod native_lane_44;
pub mod native_lane_45;
pub mod native_lane_46;
pub mod platform_assignments_active;
pub mod portal_private_session_lease;
pub mod rfq_request_membership;
pub mod rfq_target_authority;
