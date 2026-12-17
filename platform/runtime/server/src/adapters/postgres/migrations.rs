use super::{
    PersistenceError,
    pool::{DatabasePool, SessionLease},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) const MIGRATION_LOCK_KEY: i64 = 714928001;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MigrationTrack {
    Control,
    ControlRead,
    HoldingWrite,
    HoldingRead,
}
impl MigrationTrack {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::ControlRead => "control-read",
            Self::HoldingWrite => "holding-write",
            Self::HoldingRead => "holding-read",
        }
    }
}
#[derive(Clone, Debug)]
pub struct MigrationFile {
    name: String,
    sql: String,
    checksum: String,
}
impl MigrationFile {
    /// Administrative trusted migration input, never request SQL. Raw UTF-8 is hashed unchanged.
    pub fn from_sql(
        name: impl Into<String>,
        sql: impl Into<String>,
    ) -> Result<Self, PersistenceError> {
        let name = name.into();
        let sql = sql.into();
        if !name.ends_with(".sql")
            || name.len() > 240
            || name
                .bytes()
                .any(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'_' | b'-' | b'.'))
            || name.starts_with('.')
        {
            return Err(PersistenceError::new("INVALID_MIGRATION_NAME"));
        }
        let checksum = hex::encode(Sha256::digest(sql.as_bytes()));
        Ok(Self {
            name,
            sql,
            checksum,
        })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn checksum(&self) -> &str {
        &self.checksum
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationStatus {
    pub track: MigrationTrack,
    pub applied: usize,
    pub pending: Vec<String>,
    pub latest_applied: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationRun {
    pub applied: usize,
    pub skipped: usize,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationPreflight {
    pub track: MigrationTrack,
    pub applied: usize,
    pub pending: Vec<String>,
    pub receipts: usize,
}
pub async fn load_migrations(
    root: impl AsRef<Path>,
    track: MigrationTrack,
) -> Result<Vec<MigrationFile>, PersistenceError> {
    if !root.as_ref().is_absolute() {
        return Err(PersistenceError::new("ABSOLUTE_MIGRATION_ROOT_REQUIRED"));
    }
    let mut entries = tokio::fs::read_dir(root.as_ref().join(track.as_str()))
        .await
        .map_err(|_| PersistenceError::new("MIGRATION_ROOT_UNAVAILABLE"))?;
    let mut migrations = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|_| PersistenceError::new("MIGRATION_ROOT_UNAVAILABLE"))?
    {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| PersistenceError::new("INVALID_MIGRATION_NAME"))?;
        if !name.ends_with(".sql") {
            continue;
        }
        if !entry
            .file_type()
            .await
            .map_err(|_| PersistenceError::new("MIGRATION_FILE_UNAVAILABLE"))?
            .is_file()
        {
            return Err(PersistenceError::new("INVALID_MIGRATION_FILE"));
        }
        let sql = tokio::fs::read_to_string(entry.path())
            .await
            .map_err(|_| PersistenceError::new("MIGRATION_FILE_UNAVAILABLE"))?;
        migrations.push(MigrationFile::from_sql(name, sql)?);
    }
    migrations.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(migrations)
}
fn allowed_predecessor(track: MigrationTrack, file: &MigrationFile, old: &str) -> bool {
    track == MigrationTrack::HoldingWrite
        && match file.name.as_str() {
            "0041_leave_self_service.sql" => {
                old == "fb926c55f087b296c11f0f3356a32c2473bd3c56ea13834f25f186564da9038a"
                    && file.checksum
                        == "0b964e468801e0d410cbcce5e1b8f5d3c4cc85d095d51ec38feaa0d6844e007e"
            }
            "0293_executive_evidence.sql" => {
                old == "250b2bbc409499b500d4dfc3b667c3e9bd849a15d04749cf3047c804563790e9"
                    && file.checksum
                        == "d713f4a01ef10cee409bc5a6cc40471154691a4d98903539cc698bf0bfd3964b"
            }
            _ => false,
        }
}
pub async fn migrate_database(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationRun, PersistenceError> {
    let mut ordered: Vec<_> = files.iter().collect();
    ordered.sort_by(|a, b| a.name.cmp(&b.name));
    if ordered.windows(2).any(|pair| pair[0].name == pair[1].name) {
        return Err(PersistenceError::new("DUPLICATE_MIGRATION_NAME"));
    }
    let mut lease = SessionLease::acquire(pool).await?;
    sqlx::query("SELECT pg_advisory_lock($1::bigint)")
        .bind(MIGRATION_LOCK_KEY)
        .execute(lease.connection())
        .await?;
    let result=async {
        sqlx::query("CREATE TABLE IF NOT EXISTS erpx_migrations(name TEXT PRIMARY KEY,checksum TEXT NOT NULL,applied_at TIMESTAMPTZ NOT NULL DEFAULT now())").execute(lease.connection()).await?;
        let mut run=MigrationRun{applied:0,skipped:0};
        for file in ordered {
            let previous:Option<String>=sqlx::query_scalar("SELECT checksum FROM erpx_migrations WHERE name=$1").bind(&file.name).fetch_optional(lease.connection()).await?;
            if let Some(previous)=previous {
                if previous!=file.checksum && !allowed_predecessor(track,file,&previous) { return Err(PersistenceError::new("MIGRATION_CHANGED").with_context(format!("{}:{}",track.as_str(),file.name))); }
                run.skipped+=1; continue;
            }
            let mut tx=lease.connection().begin().await?;
            // Only reviewed repository migration bytes enter this audited unprepared path.
            // Preserve PL/pgSQL bodies and whole-file transaction atomicity; no semicolon splitting.
            sqlx::raw_sql(AssertSqlSafe(file.sql.as_str())).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO erpx_migrations(name,checksum) VALUES($1,$2)").bind(&file.name).bind(&file.checksum).execute(&mut *tx).await?;
            tx.commit().await?;
            run.applied+=1;
        }
        if track==MigrationTrack::HoldingWrite && sqlx::query_scalar::<_,bool>("SELECT to_regprocedure('ensure_work_cache_coverage()') IS NOT NULL").fetch_one(lease.connection()).await? {
            sqlx::query("SELECT ensure_work_cache_coverage()").execute(lease.connection()).await?;
        }
        Ok(run)
    }.await;
    match sqlx::query_scalar::<_, bool>("SELECT pg_advisory_unlock($1::bigint)")
        .bind(MIGRATION_LOCK_KEY)
        .fetch_one(lease.connection())
        .await
    {
        Ok(true) => lease.dirty = false,
        _ => return Err(PersistenceError::new("MIGRATION_UNLOCK_FAILED")),
    }
    result
}

fn status_from_receipts(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
) -> MigrationStatus {
    let mut applied = 0usize;
    let mut pending = Vec::new();
    let mut latest_applied: Option<&str> = None;
    for file in files {
        let exact = receipts.iter().any(|(name, checksum)| {
            name == &file.name
                && (checksum == &file.checksum || allowed_predecessor(track, file, checksum))
        });
        if exact {
            applied += 1;
            if latest_applied.is_none_or(|latest| file.name.as_str() > latest) {
                latest_applied = Some(file.name.as_str());
            }
        } else {
            pending.push(file.name.clone());
        }
    }
    pending.sort();
    MigrationStatus {
        track,
        applied,
        pending,
        latest_applied: latest_applied.map(str::to_owned),
    }
}
pub async fn inspect_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationStatus, PersistenceError> {
    let receipts: Vec<(String, String)> =
        match sqlx::query_as::<sqlx::Postgres, (String, String)>(
            "SELECT name,checksum FROM erpx_migration_receipts() ORDER BY name",
        )
        .fetch_all(pool.raw())
        .await
        {
            Ok(receipts) => receipts,
            Err(error) => {
                let error = PersistenceError::from(error);
                if !matches!(error.sql_state(), Some("42P01" | "42883")) {
                    return Err(error);
                }
                if sqlx::query_scalar::<_, bool>(
                    "SELECT to_regclass('public.erpx_migrations') IS NOT NULL",
                )
                .fetch_one(pool.raw())
                .await?
                {
                    return Err(PersistenceError::new("MIGRATION_RECEIPTS_UNAVAILABLE"));
                }
                Vec::new()
            }
        };
    Ok(status_from_receipts(track, files, &receipts))
}

fn inventory_len(files: &[MigrationFile]) -> Result<usize, PersistenceError> {
    if files.is_empty() || files.len() > 2048 {
        return Err(PersistenceError::new("MIGRATION_INVENTORY_INVALID"));
    }
    Ok(files.len())
}
fn ordered_files(files: &[MigrationFile]) -> Result<Vec<&MigrationFile>, PersistenceError> {
    inventory_len(files)?;
    let mut ordered: Vec<&MigrationFile> = files.iter().collect();
    ordered.sort_by(|a, b| a.name.cmp(&b.name));
    if ordered.windows(2).any(|pair| pair[0].name == pair[1].name) {
        return Err(PersistenceError::new("MIGRATION_INVENTORY_INVALID"));
    }
    Ok(ordered)
}
fn preflight_core(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
    exact_checksums: bool,
    require_all: bool,
) -> Result<MigrationPreflight, PersistenceError> {
    let ordered = ordered_files(files)?;
    let mut by_name: BTreeMap<String, &MigrationFile> = BTreeMap::new();
    for file in &ordered {
        by_name.insert(file.name.clone(), file);
    }
    let mut receipt_map: BTreeMap<String, String> = BTreeMap::new();
    for (name, checksum) in receipts {
        if receipt_map.insert(name.clone(), checksum.clone()).is_some() {
            return Err(PersistenceError::new("DUPLICATE_MIGRATION_RECEIPT")
                .with_context(format!("{}:{name}", track.as_str())));
        }
    }
    for (name, checksum) in &receipt_map {
        let Some(file) = by_name.get(name).copied() else {
            return Err(PersistenceError::new("MIGRATION_UNKNOWN_FUTURE")
                .with_context(format!("{}:{name}", track.as_str())));
        };
        if checksum != &file.checksum
            && (exact_checksums || !allowed_predecessor(track, file, checksum))
        {
            return Err(PersistenceError::new("MIGRATION_CHANGED")
                .with_context(format!("{}:{name}", track.as_str())));
        }
    }
    let mut applied = 0usize;
    let mut pending: Vec<String> = Vec::new();
    let mut gap = false;
    for file in &ordered {
        if receipt_map.contains_key(&file.name) {
            if gap {
                return Err(PersistenceError::new("MIGRATION_GAP")
                    .with_context(format!("{}:{}", track.as_str(), file.name)));
            }
            applied += 1;
        } else {
            gap = true;
            pending.push(file.name.clone());
        }
    }
    if require_all && !pending.is_empty() {
        return Err(PersistenceError::new("MIGRATION_RESTORE_INCOMPLETE")
            .with_context(format!("{}:{}", track.as_str(), pending[0])));
    }
    Ok(MigrationPreflight {
        track,
        applied,
        pending,
        receipts: receipt_map.len(),
    })
}
pub fn preflight_from_receipts(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
) -> Result<MigrationPreflight, PersistenceError> {
    preflight_core(track, files, receipts, false, false)
}
pub fn validate_restore_from_receipts(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
) -> Result<MigrationPreflight, PersistenceError> {
    preflight_core(track, files, receipts, true, true)
}
fn predecessor_ordered<'a>(
    track: MigrationTrack,
    current: &[MigrationFile],
    previous: &'a [MigrationFile],
) -> Result<Vec<&'a MigrationFile>, PersistenceError> {
    let ordered_current = ordered_files(current)?;
    let ordered_previous = ordered_files(previous)?;
    if ordered_previous.len() >= ordered_current.len() {
        return Err(PersistenceError::new("MIGRATION_NOT_PREDECESSOR"));
    }
    for (prev, curr) in ordered_previous.iter().zip(ordered_current.iter()) {
        if prev.name != curr.name
            || (prev.checksum != curr.checksum
                && !allowed_predecessor(track, curr, &prev.checksum))
        {
            return Err(PersistenceError::new("MIGRATION_NOT_PREDECESSOR")
                .with_context(format!("{}:{}", track.as_str(), prev.name)));
        }
    }
    Ok(ordered_previous)
}
pub fn validate_n_minus_1_from_receipts(
    track: MigrationTrack,
    current_files: &[MigrationFile],
    previous_files: &[MigrationFile],
    receipts: &[(String, String)],
) -> Result<MigrationPreflight, PersistenceError> {
    predecessor_ordered(track, current_files, previous_files)?;
    preflight_core(track, previous_files, receipts, false, false)
}
async fn fetch_receipts(
    pool: &DatabasePool,
    limit: usize,
) -> Result<Vec<(String, String)>, PersistenceError> {
    let limit = i64::try_from(limit)
        .map_err(|_| PersistenceError::new("MIGRATION_INVENTORY_INVALID"))?;
    match sqlx::query_as::<sqlx::Postgres, (String, String)>(
        "SELECT name,checksum FROM erpx_migration_receipts() ORDER BY name LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool.raw())
    .await
    {
        Ok(receipts) => Ok(receipts),
        Err(error) => {
            let error = PersistenceError::from(error);
            if !matches!(error.sql_state(), Some("42P01" | "42883")) {
                return Err(error);
            }
            if sqlx::query_scalar::<_, bool>(
                "SELECT to_regclass('public.erpx_migrations') IS NOT NULL",
            )
            .fetch_one(pool.raw())
            .await?
            {
                return Err(PersistenceError::new("MIGRATION_RECEIPTS_UNAVAILABLE"));
            }
            Ok(Vec::new())
        }
    }
}
pub async fn preflight_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationPreflight, PersistenceError> {
    let count = inventory_len(files)?;
    let receipts = fetch_receipts(pool, count + 1).await?;
    preflight_from_receipts(track, files, &receipts)
}
pub async fn validate_restore_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationPreflight, PersistenceError> {
    let count = inventory_len(files)?;
    let receipts = fetch_receipts(pool, count + 1).await?;
    validate_restore_from_receipts(track, files, &receipts)
}
pub async fn validate_n_minus_1_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    current_files: &[MigrationFile],
    previous_files: &[MigrationFile],
) -> Result<MigrationPreflight, PersistenceError> {
    let previous = predecessor_ordered(track, current_files, previous_files)?;
    let receipts = fetch_receipts(pool, previous.len() + 1).await?;
    validate_n_minus_1_from_receipts(track, current_files, previous_files, &receipts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> MigrationFile {
        MigrationFile::from_sql(name, format!("-- {name}
")).unwrap()
    }

    fn receipt(file: &MigrationFile) -> (String, String) {
        (file.name.clone(), file.checksum.clone())
    }

    #[test]
    fn exact_receipts_only_count_toward_the_track() {
        let first = file("0001_baseline.sql");
        let second = file("0002_next.sql");
        let status = status_from_receipts(
            MigrationTrack::ControlRead,
            &[first.clone(), second.clone()],
            &[
                receipt(&first),
                ("0002_next.sql".to_owned(), "0".repeat(64)),
                ("9999_stray.sql".to_owned(), "1".repeat(64)),
            ],
        );
        assert_eq!(status.applied, 1);
        assert_eq!(status.pending, vec!["0002_next.sql".to_owned()]);
        assert_eq!(status.latest_applied.as_deref(), Some("0001_baseline.sql"));
    }

    #[test]
    fn same_name_different_checksum_is_pending_not_applied() {
        let read_baseline = file("0001_baseline.sql");
        let status = status_from_receipts(
            MigrationTrack::ControlRead,
            &[read_baseline],
            &[("0001_baseline.sql".to_owned(), "f".repeat(64))],
        );
        assert_eq!(status.applied, 0);
        assert_eq!(status.pending, vec!["0001_baseline.sql".to_owned()]);
        assert_eq!(status.latest_applied, None);
    }

    #[test]
    fn allowed_predecessor_counts_as_applied() {
        let predecessor = MigrationFile {
            name: "0041_leave_self_service.sql".to_owned(),
            sql: String::new(),
            checksum: "0b964e468801e0d410cbcce5e1b8f5d3c4cc85d095d51ec38feaa0d6844e007e"
                .to_owned(),
        };
        let status = status_from_receipts(
            MigrationTrack::HoldingWrite,
            &[predecessor],
            &[(
                "0041_leave_self_service.sql".to_owned(),
                "fb926c55f087b296c11f0f3356a32c2473bd3c56ea13834f25f186564da9038a".to_owned(),
            )],
        );
        assert_eq!(status.applied, 1);
        assert!(status.pending.is_empty());
        assert_eq!(
            status.latest_applied.as_deref(),
            Some("0041_leave_self_service.sql")
        );
    }

    #[test]
    fn stray_receipts_never_inflate_applied() {
        let only = file("0001_baseline.sql");
        let mut receipts = vec![receipt(&only)];
        for index in 0..50 {
            receipts.push((format!("{index:04}_stray.sql"), "a".repeat(64)));
        }
        let status = status_from_receipts(MigrationTrack::Control, &[only], &receipts);
        assert_eq!(status.applied, 1);
        let empty = status_from_receipts(MigrationTrack::Control, &[file("0001_baseline.sql")], &[]);
        assert_eq!(empty.applied, 0);
        assert_eq!(empty.pending, vec!["0001_baseline.sql".to_owned()]);
        assert_eq!(empty.latest_applied, None);
    }

    #[test]
    fn preflight_accepts_exact_prefix() {
        let files = [
            file("0001_baseline.sql"),
            file("0002_next.sql"),
            file("0003_tail.sql"),
        ];
        let receipts = vec![receipt(&files[0]), receipt(&files[1])];
        let preflight =
            preflight_from_receipts(MigrationTrack::Control, &files, &receipts).unwrap();
        assert_eq!(preflight.applied, 2);
        assert_eq!(preflight.receipts, 2);
        assert_eq!(preflight.pending, vec!["0003_tail.sql".to_owned()]);
        let fresh =
            preflight_from_receipts(MigrationTrack::Control, &files, &[]).unwrap();
        assert_eq!(fresh.applied, 0);
        assert_eq!(fresh.pending.len(), 3);
    }

    #[test]
    fn preflight_rejects_unknown_future_receipt() {
        let files = [file("0001_baseline.sql")];
        let receipts = vec![
            receipt(&files[0]),
            ("9999_future.sql".to_owned(), "1".repeat(64)),
        ];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &receipts)
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_UNKNOWN_FUTURE");
    }

    #[test]
    fn preflight_rejects_altered_checksum_and_gap() {
        let files = [
            file("0001_baseline.sql"),
            file("0002_next.sql"),
            file("0003_tail.sql"),
        ];
        let altered = vec![(
            "0001_baseline.sql".to_owned(),
            "0".repeat(64),
        )];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &altered)
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_CHANGED");
        let gapped = vec![receipt(&files[2])];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &gapped)
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_GAP");
        let duplicated = vec![receipt(&files[0]), receipt(&files[0])];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &duplicated)
            .unwrap_err();
        assert_eq!(err.code, "DUPLICATE_MIGRATION_RECEIPT");
        let dup_files = [file("0001_baseline.sql"), file("0001_baseline.sql")];
        let err = preflight_from_receipts(MigrationTrack::Control, &dup_files, &[])
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_INVENTORY_INVALID");
    }

    #[test]
    fn preflight_accepts_allowed_predecessor_but_restore_rejects_it() {
        let predecessor = MigrationFile {
            name: "0041_leave_self_service.sql".to_owned(),
            sql: String::new(),
            checksum: "0b964e468801e0d410cbcce5e1b8f5d3c4cc85d095d51ec38feaa0d6844e007e"
                .to_owned(),
        };
        let receipts = vec![(
            "0041_leave_self_service.sql".to_owned(),
            "fb926c55f087b296c11f0f3356a32c2473bd3c56ea13834f25f186564da9038a".to_owned(),
        )];
        let files = [predecessor.clone()];
        let preflight =
            preflight_from_receipts(MigrationTrack::HoldingWrite, &files, &receipts)
                .unwrap();
        assert_eq!(preflight.applied, 1);
        let err = validate_restore_from_receipts(
            MigrationTrack::HoldingWrite,
            &files,
            &receipts,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_CHANGED");
    }

    #[test]
    fn restore_requires_exact_complete_inventory() {
        let files = [file("0001_baseline.sql"), file("0002_next.sql")];
        let complete: Vec<(String, String)> = files.iter().map(receipt).collect();
        let validated = validate_restore_from_receipts(
            MigrationTrack::ControlRead,
            &files,
            &complete,
        )
        .unwrap();
        assert_eq!(validated.applied, 2);
        assert!(validated.pending.is_empty());
        let partial = vec![receipt(&files[0])];
        let err = validate_restore_from_receipts(
            MigrationTrack::ControlRead,
            &files,
            &partial,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_RESTORE_INCOMPLETE");
        let mut future = complete.clone();
        future.push(("0003_future.sql".to_owned(), "2".repeat(64)));
        let err = validate_restore_from_receipts(
            MigrationTrack::ControlRead,
            &files,
            &future,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_UNKNOWN_FUTURE");
    }

    #[test]
    fn n_minus_1_requires_strict_prefix_and_previous_receipts_only() {
        let current = [
            file("0001_baseline.sql"),
            file("0002_next.sql"),
            file("0003_tail.sql"),
        ];
        let previous = [current[0].clone(), current[1].clone()];
        let receipts = vec![receipt(&current[0]), receipt(&current[1])];
        let preflight = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &previous,
            &receipts,
        )
        .unwrap();
        assert_eq!(preflight.applied, 2);
        assert!(preflight.pending.is_empty());
        let beyond = vec![receipt(&current[0]), receipt(&current[2])];
        let err = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &previous,
            &beyond,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_UNKNOWN_FUTURE");
        let err = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &current,
            &receipts,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_NOT_PREDECESSOR");
        let diverged = [current[0].clone(), file("0002_other.sql")];
        let err = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &diverged,
            &receipts,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_NOT_PREDECESSOR");
    }
}
