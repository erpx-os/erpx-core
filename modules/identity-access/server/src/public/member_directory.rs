//! Identity-owned member-directory reads: Company member ids
//! (Holding assignments) and account name/email rows (Control
//! `"user"`), ported from the retained TS `member-directory` adapter.
pub use crate::adapters::member_directory::{
    ACCOUNTS_SQL, DirectoryAccount, MEMBER_IDS_SQL, accounts_bind, company_directory_member_ids,
    company_directory_member_ids_on, directory_accounts, directory_accounts_on, member_ids_binds,
};
