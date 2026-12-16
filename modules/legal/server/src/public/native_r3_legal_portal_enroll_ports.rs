//! Public owner ports for Legal portal enrollment composition adapters.
//!
//! Composition pins the packet-E port set from these adapters: the HS256
//! token verifier and static Holding resolver for `PgPortalEnrollAccess`,
//! `PoolLegalEnrollAccount` (the mounted legal-enrollment ingress
//! contract over `AccountCredentials::sign_up_legal`) for
//! `PortalEnrollAccount`, and `PortalEnrollEmailAdapter` / `email_port`
//! (sandbox-or-live selection over composition transports) for
//! `PortalEnrollEmail`. See the adapter module for the full contract.

pub use crate::adapters::native_r3_legal_portal_enroll_ports::{
    ENROLL_TOKEN_MAX_LEN, Hs256PortalEnrollTokenVerify, LEGAL_ENROLL_ACCOUNT_SHARE_SQL,
    LegalEnrollCredentials, LegalEnrollEmailMessage, LegalEnrollEmailTransport,
    PoolLegalEnrollAccount, PortalEnrollEmailAdapter, StaticPortalEnrollHoldingResolve,
    UnconfiguredLegalEnrollEmailTransport, email_port, enroll_email_configured,
    legal_enroll_rejected, legal_enroll_status, legal_enroll_with_email, resend_pair_configured,
    verify_enroll_token,
};
