//! Compiled read relation for actual contiguous record binding commands. This
//! supplies no file access or business-write authority. The outer transaction
//! also prepares Workflow's receipt sources before its first source snapshot.
pub const CONTRACT: &str = "files.record-version-receipts.v1";
pub const RECORD_ATTACHMENT_VERSION_STEPS: &str =
    include_str!("../adapters/record_version_receipts.sql");

/// Rust-owned JSON contract carrying the same statement bytes for the
/// TypeScript adapter, which cannot import the sibling `.sql` file under
/// pinned Node. `record_attachment_version_steps` is pinned byte-equal to
/// `RECORD_ATTACHMENT_VERSION_STEPS` minus its trailing newline by test.
pub const RECORD_VERSION_HEAD_SOURCES_JSON: &str =
    include_str!("../adapters/record-version-head-sources.json");

#[derive(serde::Deserialize)]
struct RecordVersionSources {
    #[serde(rename = "recordAttachmentVersionSteps")]
    record_attachment_version_steps: String,
}

static SOURCES: std::sync::OnceLock<RecordVersionSources> = std::sync::OnceLock::new();

fn sources() -> &'static RecordVersionSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(RECORD_VERSION_HEAD_SOURCES_JSON)
            .expect("files record-version head SQL contract must be valid JSON")
    })
}

/// Frozen record-version steps fragment from the JSON contract.
pub fn record_attachment_version_steps() -> &'static str {
    &sources().record_attachment_version_steps
}

pub async fn lock_record_version_sources(
    c: &mut sqlx::PgConnection,
) -> Result<
    (),
    erpx_platform_runtime_server::public::postgres::PgTransactionError<
        erpx_platform_shared_server::public::BusinessError,
    >,
> {
    use sqlx::Connection;
    if !c.is_in_transaction() {
        return Err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "FILES_TRANSACTION_REQUIRED",
            )
            .into(),
        );
    }
    sqlx::query(
        super::native_files_lock_sql::lock_plan("files_lock_record_version_sources")
            .expect("files record-version lock plan"),
    )
        .execute(c)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    const TS_HELPER: &str = include_str!("../adapters/record-version-receipts.ts");

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_literal() {
        let sql = record_attachment_version_steps();
        assert_eq!(
            sha(sql),
            "3e19322e272641da9f3ac3cf65d1315da1a150f1dc633a4ad5e75d75fab963a1"
        );
        assert_eq!(sql.len(), 1255);
        assert_eq!(sql.matches("SELECT ").count(), 1);
        assert!(sql.starts_with("SELECT source.company_id"));
        assert!(sql.ends_with("::text))"));
        for token in [
            "INSERT INTO",
            "DELETE FROM",
            concat!("FOR ", "UPDATE"),
            concat!("LOCK ", "TABLE"),
        ] {
            assert!(!sql.contains(token), "unexpected token {token}");
        }
        assert!(!sql.contains(concat!("UPDATE ", "")));
    }

    #[test]
    fn json_contract_matches_the_sql_const_modulo_trailing_newline() {
        assert!(RECORD_ATTACHMENT_VERSION_STEPS.ends_with('\n'));
        assert_eq!(
            RECORD_ATTACHMENT_VERSION_STEPS.trim_end_matches('\n'),
            record_attachment_version_steps()
        );
    }

    #[test]
    fn typescript_helper_reads_the_json_contract() {
        assert!(TS_HELPER.contains("./record-version-head-sources.json"));
        assert!(TS_HELPER.contains("export const recordAttachmentVersionSteps"));
        assert!(
            TS_HELPER
                .contains("nativeFilesLockContract(FILES_LOCK_RECORD_VERSION_SOURCES,database)")
        );
        assert!(!TS_HELPER.contains("SELECT "));
        assert!(!TS_HELPER.contains(concat!("LOCK ", "TABLE")));
    }
}
