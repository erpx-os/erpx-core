use crate::workspace::workspace_revision_postgres::{PgWorkspaceRevision, WorkspaceRevisionRecord};
use crate::workspace::application_workspace_generation::{
    WORKSPACE_GENERATION_FEATURE, WorkspaceDraftRecord, WorkspaceGenerationStore,
};
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, MenuFieldKind,
};
use crate::workspace::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

pub type WorkspaceGenerationError = PgTransactionError<BusinessError>;

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MONEY_READ_PERMISSION: &str = "agent.menu.money.read";

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_GENERATION_INVALID", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn actor_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_GENERATION_ACTOR_DENIED",
        "The actor is not an active Company member with a current assignment.",
    )
}

fn require_active_actor(member: bool, assigned: bool) -> Result<(), BusinessError> {
    if member && assigned {
        Ok(())
    } else {
        Err(actor_denied())
    }
}

fn require_role_evidence(roles: &BTreeSet<String>) -> Result<(), BusinessError> {
    if roles.iter().any(|role| !bounded(role, 64)) {
        return Err(stored_invalid());
    }
    if roles.is_empty() || roles.len() > 64 {
        return Err(actor_denied());
    }
    Ok(())
}

fn stored_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_GENERATION_STORED_INVALID",
        "The stored supplementary menu snapshot is unavailable.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn hex_at(chars: &[char], start: usize, len: usize) -> Option<u32> {
    if start + len > chars.len() {
        return None;
    }
    let mut value = 0u32;
    for &c in &chars[start..start + len] {
        value = value.checked_mul(16)?.checked_add(c.to_digit(16)?)?;
    }
    Some(value)
}

fn unescape_once(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            let n = chars[i + 1];
            if n == 'u' || n == 'U' {
                if let Some(ch) = hex_at(&chars, i + 2, 4).and_then(char::from_u32) {
                    out.push(ch);
                    i += 6;
                    continue;
                }
            }
            if n == 'x' {
                if let Some(ch) = hex_at(&chars, i + 2, 2).and_then(char::from_u32) {
                    out.push(ch);
                    i += 4;
                    continue;
                }
            }
            out.push(match n {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            });
            i += 2;
            continue;
        }
        if c == '%' && i + 2 < chars.len() {
            if let Some(code) = hex_at(&chars, i + 1, 2)
                .and_then(char::from_u32)
                .filter(|ch| ch.is_ascii_graphic() || *ch == ' ')
            {
                out.push(code);
                i += 3;
                continue;
            }
        }
        if c == '&' {
            let span = 11.min(chars.len() - i);
            if let Some(end) = chars[i..i + span].iter().position(|&ch| ch == ';') {
                let body: String = chars[i + 1..i + end].iter().collect();
                let parsed = body
                    .strip_prefix("#x")
                    .or_else(|| body.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| body.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()));
                if let Some(ch) = parsed.and_then(char::from_u32) {
                    out.push(ch);
                    i += end + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn decoded(text: &str) -> String {
    let mut cur = text.to_owned();
    for _ in 0..4 {
        let next = unescape_once(&cur);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur.chars()
        .filter(|c| {
            !matches!(*c, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{00ad}' | '\u{feff}')
        })
        .map(|c| if c.is_whitespace() && !c.is_ascii() { ' ' } else { c })
        .collect()
}

fn credential_shaped(value: &str) -> bool {
    let lower = value.to_lowercase();
    let decoded_lower = decoded(value).to_lowercase();
    credential_raw(&lower)
        || credential_raw(&decoded_lower)
        || row_example_raw(&lower)
        || row_example_raw(&decoded_lower)
}

fn row_example_raw(lower: &str) -> bool {
    let mut from = 0;
    while let Some(at) = lower[from..].find("synthetic-") {
        let start = from + at + "synthetic-".len();
        let run = lower[start..]
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if run >= 4 {
            return true;
        }
        from = start;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("synthetic ") {
        let start = from + at + "synthetic ".len();
        let rest = lower[start..].as_bytes();
        let name = rest
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count();
        if name > 0
            && rest.get(name) == Some(&b' ')
            && rest[name + 1..]
                .iter()
                .next()
                .is_some_and(|b| b.is_ascii_digit())
        {
            return true;
        }
        from = start;
    }
    false
}

fn credential_raw(lower: &str) -> bool {
    if lower.contains("bearer ")
        || lower.contains("bearer\t")
        || lower.contains("bearer\n")
        || lower.contains("bearer\r")
        || lower.contains("-----begin")
        || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xoxb-", "xoxp-", "xoxa-", "xoxr-"]
            .iter()
            .any(|prefix| lower.contains(prefix))
    {
        return true;
    }
    let mut from = 0;
    while from < lower.len() {
        let start = match (
            lower[from..].find("sk-").map(|at| from + at),
            lower[from..].find("sk_").map(|at| from + at),
        ) {
            (Some(dash), Some(under)) => dash.min(under),
            (Some(start), None) | (None, Some(start)) => start,
            (None, None) => break,
        };
        let tail = lower[start + 3..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .filter(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 16 {
            return true;
        }
        from = start + 3;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("akia") {
        let start = from + at;
        let tail = lower[start + 4..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 12 {
            return true;
        }
        from = start + 4;
    }
    let mut from = 0;
    while let Some(scheme) = lower[from..].find("://") {
        let start = from + scheme;
        let rest = &lower[start + 3..];
        let end = rest.find('/').unwrap_or(rest.len());
        if rest[..end].contains('@') {
            return true;
        }
        from = start + 3;
    }
    fn segment(text: &str) -> usize {
        text.bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
            .count()
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("eyj") {
        let start = from + at;
        let first = segment(&lower[start..]);
        let mut pos = start + first;
        let mut shaped = first >= 8;
        for _ in 0..2 {
            if !shaped || lower.as_bytes().get(pos) != Some(&b'.') {
                shaped = false;
                break;
            }
            let len = segment(&lower[pos + 1..]);
            shaped = len >= 8;
            pos += 1 + len;
        }
        if shaped {
            return true;
        }
        from = start + 3;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("aiza") {
        let start = from + at + 4;
        if segment(&lower[start..]) >= 35 {
            return true;
        }
        from = start;
    }
    const KEYS: [&str; 20] = [
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "access-token",
        "accesskey",
        "auth_token",
        "secret_key",
        "secret-key",
        "secretkey",
        "client_secret",
        "private_key",
        "privatekey",
        "token",
        "secret",
        "authorization",
        "credential",
        "credentials",
    ];
    KEYS.iter().any(|key| {
        let mut from = 0;
        while let Some(at) = lower[from..].find(key) {
            let mut rest = lower[from + at + key.len()..].trim_start();
            if rest.starts_with(['"', '\'', '`']) {
                rest = rest[1..].trim_start();
            }
            if rest.starts_with('=') || rest.starts_with(':') {
                return true;
            }
            from += at + key.len();
        }
        false
    })
}

fn nodes_clean(nodes: &[DocumentNode]) -> bool {
    nodes.iter().all(|node| {
        !credential_shaped(&node.id)
            && !credential_shaped(&node.component)
            && node.field.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.label.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.text.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.props.iter().all(|(key, value)| {
                !credential_shaped(key)
                    && !matches!(value, NodePropValue::Text(text) if credential_shaped(text))
            })
            && nodes_clean(&node.children)
    })
}

fn safe_text(document: &WorkspaceDocument) -> bool {
    !credential_shaped(&document.title)
        && document.pages.iter().all(|page| {
            !credential_shaped(&page.id)
                && !credential_shaped(&page.title)
                && !credential_shaped(&page.route)
                && nodes_clean(&page.children)
        })
}

fn scoped_names(
    snapshot: &MenuDefinition,
    roles: &BTreeSet<String>,
    money_read: bool,
) -> BTreeSet<String> {
    let mut snapshot = snapshot.clone();
    snapshot.materialize_audiences();
    snapshot
        .fields
        .iter()
        .filter(|field| {
            field.read_permitted(roles)
                && (field.kind != MenuFieldKind::Money || money_read)
        })
        .map(|field| field.name.clone())
        .collect()
}

fn bound_fields(nodes: &[DocumentNode], bound: &mut BTreeSet<String>) {
    for node in nodes {
        if let Some(field) = &node.field {
            bound.insert(field.clone());
        }
        if let Some(NodePropValue::Text(field)) = node.props.get("field") {
            bound.insert(field.clone());
        }
        bound_fields(&node.children, bound);
    }
}

fn replay_ok(
    existing: &WorkspaceRevisionRecord,
    document: &WorkspaceDocument,
    actor: &str,
) -> bool {
    existing.document == *document && existing.created_by == actor
}

fn require_not_superseded(active: Option<i64>, version: i64) -> Result<(), BusinessError> {
    if active.is_some_and(|active| active > version) {
        return Err(conflict(
            "WORKSPACE_GENERATION_VERSION_MISMATCH",
            "The generated draft does not match the current active workspace revision.",
        ));
    }
    Ok(())
}

fn replay_after_insert_error(
    existing: Option<&WorkspaceRevisionRecord>,
    draft: &WorkspaceDraftRecord,
    snapshot: &MenuDefinition,
    roles: &BTreeSet<String>,
    money_read: bool,
    actor: &str,
    active: Option<i64>,
) -> Result<bool, BusinessError> {
    existing.map_or(Ok(false), |existing| {
        replay_accepted(existing, draft, snapshot, roles, money_read, actor, active)
    })
}

fn replay_accepted(
    existing: &WorkspaceRevisionRecord,
    draft: &WorkspaceDraftRecord,
    snapshot: &MenuDefinition,
    roles: &BTreeSet<String>,
    money_read: bool,
    actor: &str,
    active: Option<i64>,
) -> Result<bool, BusinessError> {
    if !replay_ok(existing, &draft.definition, actor) {
        return Ok(false);
    }
    require_not_superseded(active, draft.definition.version)?;
    checked(draft, snapshot, roles, money_read)?;
    Ok(true)
}

fn checked(
    draft: &WorkspaceDraftRecord,
    snapshot: &MenuDefinition,
    roles: &BTreeSet<String>,
    money_read: bool,
) -> Result<BTreeSet<String>, BusinessError> {
    let document = &draft.definition;
    let provenance = &draft.provenance;
    if document.state != MenuDefinitionState::Draft {
        return Err(conflict(
            "WORKSPACE_GENERATION_NOT_DRAFT",
            "A generated supplementary workspace draft must remain in draft state.",
        ));
    }
    if snapshot.state == MenuDefinitionState::Disabled {
        return Err(conflict(
            "WORKSPACE_GENERATION_MENU_DISABLED",
            "Generate workspace drafts only for an active supplementary menu.",
        ));
    }
    let snapshot_ok = match &provenance.connection_id {
        Some(connection) => {
            provenance.snapshot_id
                == format!(
                    "conn:{connection}:r{}:s{}",
                    provenance.revision, provenance.settings_version
                )
        }
        None => provenance
            .snapshot_id
            .strip_prefix("deployment:")
            .is_some_and(|digest| !digest.trim().is_empty()),
    };
    if provenance.feature != WORKSPACE_GENERATION_FEATURE
        || !snapshot_ok
        || !bounded(&provenance.snapshot_id, 180)
        || !bounded(&provenance.provider, 180)
        || !bounded(&provenance.model, 180)
        || provenance
            .connection_id
            .as_deref()
            .is_some_and(|connection| !bounded(connection, 180))
        || credential_shaped(&provenance.snapshot_id)
        || credential_shaped(&provenance.provider)
        || credential_shaped(&provenance.model)
        || provenance
            .connection_id
            .as_deref()
            .is_some_and(credential_shaped)
        || !(0..=MAX_SAFE).contains(&provenance.revision)
        || !(0..=MAX_SAFE).contains(&provenance.settings_version)
        || credential_shaped(&document.id)
        || credential_shaped(&document.company_id)
        || credential_shaped(&document.menu_id)
        || !safe_text(document)
    {
        return Err(invalid("Provide a valid workspace generation draft."));
    }
    if snapshot.id != document.menu_id || snapshot.company_id != document.company_id {
        return Err(conflict(
            "WORKSPACE_GENERATION_IDENTITY_MISMATCH",
            "The generated draft does not match the requested supplementary workspace.",
        ));
    }
    if provenance.source_version != document.version || provenance.menu_version != snapshot.version
    {
        return Err(conflict(
            "WORKSPACE_GENERATION_VERSION_MISMATCH",
            "The generated draft does not match the requested supplementary workspace version.",
        ));
    }
    let approved: BTreeSet<String> = snapshot
        .fields
        .iter()
        .map(|field| field.extension_field.clone())
        .collect();
    if approved.len() > MAX_APPROVED_FIELDS {
        return Err(invalid("Provide a valid workspace generation draft."));
    }
    document.validate_for_version(
        snapshot,
        &ApprovedFields::new(approved.iter().cloned()),
        document.version,
    )?;
    let scoped = scoped_names(snapshot, roles, money_read);
    let mut bound = BTreeSet::new();
    for page in &document.pages {
        bound_fields(&page.children, &mut bound);
    }
    if !bound.is_subset(&scoped) {
        return Err(invalid("Provide a valid workspace generation draft."));
    }
    Ok(approved)
}

pub struct PgWorkspaceGeneration<'c> {
    connection: &'c mut PgConnection,
    actor_id: String,
    money_read: bool,
}

impl<'c> PgWorkspaceGeneration<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        actor_id: impl Into<String>,
        money_read: bool,
    ) -> Self {
        Self {
            connection,
            actor_id: actor_id.into(),
            money_read,
        }
    }

    async fn db_now(connection: &mut PgConnection) -> Result<i64, WorkspaceGenerationError> {
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint")
                .fetch_one(&mut *connection)
                .await?;
        if !(1..=MAX_SAFE).contains(&now) {
            return Err(stored_invalid().into());
        }
        Ok(now)
    }

    async fn reload_authority(
        connection: &mut PgConnection,
        company_id: &str,
        actor_id: &str,
        now: i64,
        claimed_money_read: bool,
    ) -> Result<(BTreeSet<String>, bool), WorkspaceGenerationError> {
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.iam_members m WHERE m.company_id=$1 AND m.user_id=$2 AND m.status='active')",
        )
        .bind(company_id)
        .bind(actor_id)
        .fetch_one(&mut *connection)
        .await?;
        let assigned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3))",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .fetch_one(&mut *connection)
        .await?;
        require_active_actor(member, assigned).map_err(WorkspaceGenerationError::from)?;
        let rows = sqlx::query(
            "SELECT DISTINCT a.role FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3)",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .fetch_all(&mut *connection)
        .await?;
        let mut roles = BTreeSet::new();
        for row in rows {
            let role: String = row.try_get(0)?;
            roles.insert(role);
        }
        require_role_evidence(&roles).map_err(WorkspaceGenerationError::from)?;
        let granted_money_read: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3) \
             AND public.iam_role_allows(a.role,$1,$4))",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .bind(MONEY_READ_PERMISSION)
        .fetch_one(&mut *connection)
        .await?;
        Ok((roles, claimed_money_read && granted_money_read))
    }

    async fn lock_workspace(
        connection: &mut PgConnection,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<(), WorkspaceGenerationError> {
        let key = format!("workspace-document:{company_id}:{workspace_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn require_transaction(
        connection: &mut PgConnection,
    ) -> Result<(), WorkspaceGenerationError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("WORKSPACE_GENERATION_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn lock_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<(), WorkspaceGenerationError> {
        let key = format!("supplementary-menu:{company_id}:{menu_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn pending_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<MenuDefinition>, WorkspaceGenerationError> {
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => {
                let value: Value = row.try_get("definition_json")?;
                MenuDefinition::parse(&value)
                    .map(Some)
                    .map_err(|_| stored_invalid().into())
            }
            None => Ok(None),
        }
    }

    async fn published_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<MenuDefinition>, WorkspaceGenerationError> {
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => {
                let value: Value = row.try_get("definition_json")?;
                MenuDefinition::parse(&value)
                    .map(Some)
                    .map_err(|_| stored_invalid().into())
            }
            None => Ok(None),
        }
    }

    async fn snapshot_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<MenuDefinition, WorkspaceGenerationError> {
        Self::lock_menu(connection, company_id, menu_id).await?;
        if let Some(pending) = Self::pending_menu(connection, company_id, menu_id).await? {
            return Ok(pending);
        }
        Self::published_menu(connection, company_id, menu_id)
            .await?
            .ok_or_else(|| {
                not_found(
                    "WORKSPACE_GENERATION_MENU_NOT_FOUND",
                    "No supplementary menu exists for this workspace document.",
                )
                .into()
            })
    }
}

impl WorkspaceGenerationStore for PgWorkspaceGeneration<'_> {
    type Error = WorkspaceGenerationError;

    async fn save_workspace_draft(
        &mut self,
        draft: &WorkspaceDraftRecord,
    ) -> Result<(), WorkspaceGenerationError> {
        Self::require_transaction(&mut *self.connection).await?;
        let document = &draft.definition;
        if !bounded(&self.actor_id, 180)
            || !bounded(&document.company_id, 180)
            || !bounded(&document.id, 180)
            || !bounded(&document.menu_id, 180)
            || !(1..=MAX_SAFE).contains(&document.version)
        {
            return Err(invalid("Provide a valid workspace generation draft.").into());
        }
        let now = Self::db_now(&mut *self.connection).await?;
        let (roles, money_read) = Self::reload_authority(
            &mut *self.connection,
            &document.company_id,
            &self.actor_id,
            now,
            self.money_read,
        )
        .await?;
        Self::lock_workspace(&mut *self.connection, &document.company_id, &document.id).await?;
        let snapshot = Self::snapshot_menu(
            &mut *self.connection,
            &document.company_id,
            &document.menu_id,
        )
        .await?;
        let active = PgWorkspaceRevision::new(&mut *self.connection)
            .active(&document.company_id, &document.id)
            .await?
            .map(|pointer| pointer.version);
        {
            let existing =
                PgWorkspaceRevision::new(&mut *self.connection).revision(
                    &document.company_id,
                    &document.id,
                    document.version,
                ).await?;
            if let Some(existing) = existing {
                if replay_accepted(
                    &existing,
                    draft,
                    &snapshot,
                    &roles,
                    money_read,
                    &self.actor_id,
                    active,
                )? {
                    return Ok(());
                }
                return Err(conflict(
                    "WORKSPACE_REVISION_CONFLICT",
                    "A different workspace document revision already exists at this version.",
                ).into());
            }
        }
        let approved = checked(draft, &snapshot, &roles, money_read)?;
        require_not_superseded(active, document.version)?;
        if let Err(error) = PgWorkspaceRevision::new(&mut *self.connection)
            .insert_revision(
                &WorkspaceRevisionRecord {
                    document: document.clone(),
                    created_by: self.actor_id.clone(),
                    created_at: now,
                },
                &approved,
            )
            .await
        {
            let existing = PgWorkspaceRevision::new(&mut *self.connection)
                .revision(&document.company_id, &document.id, document.version)
                .await
                .ok()
                .flatten();
            if replay_after_insert_error(
                existing.as_ref(),
                draft,
                &snapshot,
                &roles,
                money_read,
                &self.actor_id,
                active,
            )? {
                return Ok(());
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::application_supplementary_menu::MenuGenerationFunding;
    use crate::workspace::application_workspace_generation::WorkspaceDraftProvenance;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuField, MenuFieldKind, MenuStorageBinding};
    use crate::workspace::workspace_document::{
        DocumentNode, NodePropValue, PageDocument, WorkspaceDocument,
    };
    use std::collections::BTreeMap;

    fn menu() -> MenuDefinition {
        let field = |name: &str, label: &str, kind: MenuFieldKind, extension: &str| MenuField {
            name: name.to_owned(),
            label: label.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        };
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                field("note", "Note", MenuFieldKind::Text, "shift.note"),
                field("hours", "Hours", MenuFieldKind::Number, "shift.hours"),
            ],
        }
    }

    fn document(field: &str, label: &str, state: MenuDefinitionState) -> WorkspaceDocument {
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 2,
            state,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![DocumentNode {
                    id: "node-main".to_owned(),
                    component: "section".to_owned(),
                    field: None,
                    label: None,
                    text: None,
                    props: BTreeMap::new(),
                    children: vec![DocumentNode {
                        id: "node-bound".to_owned(),
                        component: "menu_field_value".to_owned(),
                        field: Some(field.to_owned()),
                        label: Some(label.to_owned()),
                        text: None,
                        props: BTreeMap::from([
                            ("field".to_owned(), NodePropValue::Text(field.to_owned())),
                            ("label".to_owned(), NodePropValue::Text(label.to_owned())),
                            ("show_empty".to_owned(), NodePropValue::Boolean(false)),
                        ]),
                        children: Vec::new(),
                    }],
                }],
            }],
        }
    }

    fn draft(document: WorkspaceDocument) -> WorkspaceDraftRecord {
        WorkspaceDraftRecord {
            definition: document,
            provenance: WorkspaceDraftProvenance {
                snapshot_id: "conn:conn-1:r3:s5".to_owned(),
                funding: MenuGenerationFunding::Erpx,
                provider: "api.example.com".to_owned(),
                model: "fixture-model".to_owned(),
                feature: WORKSPACE_GENERATION_FEATURE.to_owned(),
                connection_id: Some("conn-1".to_owned()),
                revision: 3,
                settings_version: 5,
                source_version: 2,
                menu_version: 1,
            },
        }
    }

    fn valid() -> WorkspaceDraftRecord {
        draft(document("note", "Note", MenuDefinitionState::Draft))
    }

    fn roles(tags: &[&str]) -> BTreeSet<String> {
        tags.iter().map(|tag| (*tag).to_owned()).collect()
    }

    #[test]
    fn valid_draft_derives_approved_fields_from_the_snapshot() {
        let approved = checked(&valid(), &menu(), &roles(&[]), false).unwrap();
        assert_eq!(
            approved,
            BTreeSet::from(["shift.hours".to_owned(), "shift.note".to_owned()])
        );
    }

    #[test]
    fn non_draft_states_are_rejected() {
        for state in [
            MenuDefinitionState::Published,
            MenuDefinitionState::Disabled,
        ] {
            let error = checked(&draft(document("note", "Note", state)), &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_NOT_DRAFT");
        }
    }

    #[test]
    fn forged_provenance_is_rejected_without_leaking_facts() {
        let mut wrong_feature = valid();
        wrong_feature.provenance.feature = "menu-generation".to_owned();
        let mut empty_snapshot = valid();
        empty_snapshot.provenance.snapshot_id = "  ".to_owned();
        let mut negative_revision = valid();
        negative_revision.provenance.revision = -1;
        for record in [wrong_feature, empty_snapshot, negative_revision] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("shift.note"));
        }
    }

    #[test]
    fn snapshot_identity_and_version_mismatches_are_rejected() {
        let mut other_company = menu();
        other_company.company_id = "other-company".to_owned();
        let error = checked(&valid(), &other_company, &roles(&[]), false).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_IDENTITY_MISMATCH");
        let mut stale_source = valid();
        stale_source.provenance.source_version = 1;
        let error = checked(&stale_source, &menu(), &roles(&[]), false).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
        let mut moved_menu = menu();
        moved_menu.version = 2;
        let error = checked(&valid(), &moved_menu, &roles(&[]), false).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
    }

    #[test]
    fn actor_gate_rejects_inactive_or_unassigned_actors() {
        require_active_actor(true, true).unwrap();
        for (member, assigned) in [(false, true), (true, false), (false, false)] {
            let error = require_active_actor(member, assigned).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_ACTOR_DENIED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn missing_role_evidence_is_denied_without_widening_fields() {
        require_role_evidence(&roles(&["managers"])).unwrap();
        let error = require_role_evidence(&roles(&[])).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_ACTOR_DENIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let mut many = BTreeSet::new();
        for index in 0..65 {
            many.insert(format!("role-{index}"));
        }
        let error = require_role_evidence(&many).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_ACTOR_DENIED");
        let long_role = "r".repeat(65);
        let error = require_role_evidence(&roles(&[long_role.as_str()])).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_STORED_INVALID");
    }

    #[test]
    fn field_outside_the_snapshot_is_rejected_without_naming_it() {
        let record = draft(document(
            "locked_note",
            "Locked Secret Label",
            MenuDefinitionState::Draft,
        ));
        let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
        assert!(!error.message.contains("locked_note"));
        assert!(!format!("{error:?}").contains("Locked Secret Label"));
    }

    #[test]
    fn credential_shaped_draft_text_is_rejected_without_leaking_it() {
        let mut labelled = draft(document(
            "note",
            "api_key=sk-live-918273645abcdef",
            MenuDefinitionState::Draft,
        ));
        let mut titled = valid();
        titled.definition.title = "Bearer abcdefghij918273645".to_owned();
        let mut prop = valid();
        prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("password: hunter2value918273".to_owned()),
            );
        for record in [labelled, titled, prop] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("918273"));
            assert!(!format!("{error:?}").contains("hunter2value918273"));
        }
    }

    #[test]
    fn credential_shaped_provenance_is_rejected_without_leaking_it() {
        let mut provider = valid();
        provider.provenance.provider =
            "https://user:hunter2value918273@example.com".to_owned();
        let mut model = valid();
        model.provenance.model = "sk-live-918273645abcdef".to_owned();
        let mut connection = valid();
        connection.provenance.connection_id = Some("ghp_918273645abcdef".to_owned());
        for record in [provider, model, connection] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
        }
    }

    #[test]
    fn quoted_json_credential_assignments_are_rejected_without_leaking_them() {
        let json_label = draft(document(
            "note",
            "{\"api_key\":\"hunter2value918273\"}",
            MenuDefinitionState::Draft,
        ));
        let mut quoted_text = valid();
        quoted_text.definition.pages[0].children[0].children[0].text =
            Some("\"password\" = \"hunter2value918273\"".to_owned());
        let mut single_quoted_prop = valid();
        single_quoted_prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("'secret_key' : 'hunter2value918273'".to_owned()),
            );
        let mut token_title = valid();
        token_title.definition.title =
            "{\"token\":\"hunter2value918273\"}".to_owned();
        for record in [json_label, quoted_text, single_quoted_prop, token_title] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("918273"));
            assert!(!format!("{error:?}").contains("hunter2value918273"));
        }
        let clean = draft(document(
            "note",
            "\"Password\" reset help",
            MenuDefinitionState::Draft,
        ));
        checked(&clean, &menu(), &roles(&[]), false).unwrap();
    }

    #[test]
    fn credential_detection_covers_later_matches_and_prop_keys() {
        let later_sk = draft(document(
            "note",
            "sk-short then sk-AAAAAAAAAAAAAAAA1",
            MenuDefinitionState::Draft,
        ));
        let later_akia = draft(document(
            "note",
            "akiaXY then AKIA1234567890AB",
            MenuDefinitionState::Draft,
        ));
        let later_url = draft(document(
            "note",
            "https://example.com/path https://user:latevalue918273@example.com",
            MenuDefinitionState::Draft,
        ));
        let mut prop_key = valid();
        prop_key.definition.pages[0].children[0].children[0].props.insert(
            "api_key=latevalue918273".to_owned(),
            NodePropValue::Boolean(true),
        );
        let mut prop_key_sk = valid();
        prop_key_sk.definition.pages[0].children[0].children[0].props.insert(
            "sk-short sk-AAAAAAAAAAAAAAAA1".to_owned(),
            NodePropValue::Text("Note".to_owned()),
        );
        for record in [later_sk, later_akia, later_url, prop_key, prop_key_sk] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
            assert!(!format!("{error:?}").contains("AAAAAAAAAAAAAAAA"));
        }
        assert!(!credential_shaped(
            "sk-short akiaXY https://example.com/path Password reset help"
        ));
        let clean = draft(document(
            "note",
            "sk-short akiaXY example.com/path Password reset help",
            MenuDefinitionState::Draft,
        ));
        checked(&clean, &menu(), &roles(&[]), false).unwrap();
    }

    #[test]
    fn credential_shaped_identifiers_routes_and_components_are_rejected() {
        let mut document_id = valid();
        document_id.definition.id = "Bearer token918273value".to_owned();
        let mut page_id = valid();
        page_id.definition.pages[0].id = "api_key=token918273".to_owned();
        let mut route = valid();
        route.definition.pages[0].route =
            "https://user:token918273value@example.com/leak".to_owned();
        let mut node_id = valid();
        node_id.definition.pages[0].children[0].id = "Bearer token918273value".to_owned();
        let mut component = valid();
        component.definition.pages[0].children[0].component =
            "Bearer token918273value".to_owned();
        let mut field = valid();
        field.definition.pages[0].children[0].children[0].field =
            Some("api_key=token918273".to_owned());
        for record in [document_id, page_id, route, node_id, component, field] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
        }
    }

    #[test]
    fn underscore_sk_collapsed_keys_and_tab_bearer_are_rejected() {
        let underscored_sk = draft(document(
            "note",
            "sk_live_51H7examplevalue918273",
            MenuDefinitionState::Draft,
        ));
        let mut access_key_title = valid();
        access_key_title.definition.title = "accesskey=latevalue918273".to_owned();
        let mut secret_key_prop = valid();
        secret_key_prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("secretKey=latevalue918273".to_owned()),
            );
        let mut private_key_text = valid();
        private_key_text.definition.pages[0].children[0].children[0].text =
            Some("privateKey: latevalue918273".to_owned());
        let mut tab_bearer = valid();
        tab_bearer.definition.pages[0].children[0].children[0].text =
            Some("Bearer\tlatevalue918273".to_owned());
        for record in [
            underscored_sk,
            access_key_title,
            secret_key_prop,
            private_key_text,
            tab_bearer,
        ] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
        }
        assert!(!credential_shaped("sk_live_short"));
        assert!(!credential_shaped("accesskey login help"));
    }

    #[test]
    fn plain_credential_words_without_values_still_pass() {
        let record = draft(document(
            "note",
            "Password reset help",
            MenuDefinitionState::Draft,
        ));
        checked(&record, &menu(), &roles(&[]), false).unwrap();
    }

    #[test]
    fn denied_and_money_fields_are_not_persisted() {
        let mut restricted = menu();
        restricted.fields[0].read_audience = vec!["managers".to_owned()];
        let record = draft(document(
            "note",
            "Locked Secret Label",
            MenuDefinitionState::Draft,
        ));
        let error = checked(&record, &restricted, &roles(&[]), false).unwrap_err();
        assert!(!error.message.contains("Locked Secret Label"));
        assert!(!format!("{error:?}").contains("Locked Secret Label"));
        let error = checked(&record, &restricted, &roles(&["staff"]), false).unwrap_err();
        assert!(!format!("{error:?}").contains("Locked Secret Label"));
        checked(&record, &restricted, &roles(&["managers"]), false).unwrap();
        let mut legacy = menu();
        legacy.fields[0].audience = vec!["managers".to_owned()];
        assert!(checked(&record, &legacy, &roles(&[]), false).is_err());
        assert!(checked(&record, &legacy, &roles(&["staff"]), false).is_err());
        checked(&record, &legacy, &roles(&["managers"]), false).unwrap();
        let mut money = menu();
        money.fields.push(MenuField {
            name: "amount".to_owned(),
            label: "Amount Label".to_owned(),
            kind: MenuFieldKind::Money,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.amount".to_owned(),
        });
        let record = draft(document(
            "amount",
            "Amount Label",
            MenuDefinitionState::Draft,
        ));
        let error = checked(&record, &money, &roles(&["managers"]), false).unwrap_err();
        assert!(!format!("{error:?}").contains("Amount Label"));
        checked(&record, &money, &roles(&["managers"]), true).unwrap();
    }

    #[test]
    fn export_audience_does_not_restrict_read_permitted_binding() {
        let mut restricted = menu();
        restricted.fields[0].read_audience = vec!["managers".to_owned()];
        restricted.fields[0].export_audience = vec!["auditors".to_owned()];
        let record = draft(document(
            "note",
            "Locked Secret Label",
            MenuDefinitionState::Draft,
        ));
        for result in [
            checked(&record, &restricted, &roles(&[]), false),
            checked(&record, &restricted, &roles(&["staff"]), false),
            checked(&record, &restricted, &roles(&["auditors"]), false),
            checked(&record, &restricted, &roles(&["auditors"]), true),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("Locked Secret Label"));
            assert!(!format!("{error:?}").contains("Locked Secret Label"));
        }
        checked(&record, &restricted, &roles(&["managers"]), false).unwrap();
        checked(&record, &restricted, &roles(&["managers"]), true).unwrap();
        restricted.fields[0].read_audience = Vec::new();
        checked(&record, &restricted, &roles(&[]), false).unwrap();
        checked(&record, &restricted, &roles(&["staff"]), false).unwrap();
        checked(&record, &restricted, &roles(&["auditors"]), false).unwrap();
    }

    #[test]
    fn unrestricted_binding_persists_when_menu_has_money_and_restricted_fields() {
        let mut snapshot = menu();
        snapshot.fields[0].read_audience = vec!["managers".to_owned()];
        snapshot.fields.push(MenuField {
            name: "amount".to_owned(),
            label: "Amount Label".to_owned(),
            kind: MenuFieldKind::Money,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.amount".to_owned(),
        });
        let record = draft(document("hours", "Hours", MenuDefinitionState::Draft));
        let approved = checked(&record, &snapshot, &roles(&[]), false).unwrap();
        assert_eq!(
            approved,
            BTreeSet::from([
                "shift.amount".to_owned(),
                "shift.hours".to_owned(),
                "shift.note".to_owned()
            ])
        );
    }

    #[test]
    fn disabled_snapshot_is_rejected() {
        let mut snapshot = menu();
        snapshot.state = MenuDefinitionState::Disabled;
        let error = checked(&valid(), &snapshot, &roles(&[]), false).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_MENU_DISABLED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn replay_requires_same_document_and_actor() {
        let stored = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Draft),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let same = document("note", "Note", MenuDefinitionState::Draft);
        assert!(replay_ok(&stored, &same, "actor-1"));
        assert!(!replay_ok(&stored, &same, "actor-2"));
        let other = document("hours", "Hours", MenuDefinitionState::Draft);
        assert!(!replay_ok(&stored, &other, "actor-1"));
    }

    #[test]
    fn insert_race_replay_ignores_created_at_but_requires_same_document_and_actor() {
        let stored = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Draft),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let same = valid();
        assert!(
            replay_after_insert_error(Some(&stored), &same, &menu(), &roles(&[]), false, "actor-1", None).unwrap()
        );
        assert!(
            !replay_after_insert_error(Some(&stored), &same, &menu(), &roles(&[]), false, "actor-2", None).unwrap()
        );
        let other = draft(document("hours", "Hours", MenuDefinitionState::Draft));
        assert!(
            !replay_after_insert_error(Some(&stored), &other, &menu(), &roles(&[]), false, "actor-1", None).unwrap()
        );
        assert!(
            !replay_after_insert_error(None, &same, &menu(), &roles(&[]), false, "actor-1", None).unwrap()
        );
    }

    #[test]
    fn insert_race_replay_rejects_private_fields_and_stale_provenance() {
        let stored = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Draft),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let replay = valid();
        let mut read_restricted = menu();
        read_restricted.fields[0].read_audience = vec!["managers".to_owned()];
        let error = replay_after_insert_error(
            Some(&stored),
            &replay,
            &read_restricted,
            &roles(&[]),
            false,
            "actor-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
        assert!(!error.message.contains("Note"));
        let mut export_restricted = menu();
        export_restricted.fields[0].export_audience = vec!["auditors".to_owned()];
        assert!(
            replay_after_insert_error(
                Some(&stored),
                &replay,
                &export_restricted,
                &roles(&[]),
                false,
                "actor-1",
                None,
            )
            .unwrap()
        );
        let mut stale = valid();
        stale.provenance.menu_version = 9;
        let error = replay_after_insert_error(Some(&stored), &stale, &menu(), &roles(&[]), false, "actor-1", None)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
        let mut disabled = menu();
        disabled.state = MenuDefinitionState::Disabled;
        let error =
            replay_after_insert_error(Some(&stored), &replay, &disabled, &roles(&[]), false, "actor-1", None)
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_MENU_DISABLED");
    }

    #[test]
    fn replay_reuse_requires_current_snapshot_validation() {
        let stored = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Draft),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let valid_replay = valid();
        assert!(
            replay_accepted(&stored, &valid_replay, &menu(), &roles(&[]), false, "actor-1", None).unwrap()
        );
        assert!(
            !replay_accepted(&stored, &valid_replay, &menu(), &roles(&[]), false, "actor-2", None).unwrap()
        );
        let mut foreign_provenance = valid();
        foreign_provenance.provenance.provider =
            "https://user:hunter2value918273@example.com".to_owned();
        let error = replay_accepted(&stored, &foreign_provenance, &menu(), &roles(&[]), false, "actor-1", None)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
        assert!(!format!("{error:?}").contains("918273"));
        let mut stale_menu_version = valid();
        stale_menu_version.provenance.menu_version = 9;
        let error = replay_accepted(&stored, &stale_menu_version, &menu(), &roles(&[]), false, "actor-1", None)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
        let mut other_company = menu();
        other_company.company_id = "other-company".to_owned();
        let error = replay_accepted(&stored, &valid_replay, &other_company, &roles(&[]), false, "actor-1", None)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_IDENTITY_MISMATCH");
        let mut disabled = menu();
        disabled.state = MenuDefinitionState::Disabled;
        let error = replay_accepted(&stored, &valid_replay, &disabled, &roles(&[]), false, "actor-1", None)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_MENU_DISABLED");
        let other_document = draft(document("hours", "Hours", MenuDefinitionState::Draft));
        assert!(
            !replay_accepted(&stored, &other_document, &menu(), &roles(&[]), false, "actor-1", None).unwrap()
        );
    }

    #[test]
    fn encoded_credentials_are_rejected_before_persistence_without_leaking_them() {
        let mut percent_title = valid();
        percent_title.definition.title = "%61pi_key%3dhunter2value918273".to_owned();
        let double_encoded_label = draft(document(
            "note",
            "%2561pi_key%3dhunter2value918273",
            MenuDefinitionState::Draft,
        ));
        let mut entity_text = valid();
        entity_text.definition.pages[0].children[0].children[0].text =
            Some("api&#95;key=latevalue918273".to_owned());
        let escaped_label = draft(document(
            "note",
            r"sk\u005flive\u005f51H7examplevalue918273",
            MenuDefinitionState::Draft,
        ));
        let mut zero_width_prop = valid();
        zero_width_prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("api\u{200b}_key=latevalue918273".to_owned()),
            );
        let mut encoded_provider = valid();
        encoded_provider.provenance.provider =
            "%73k_live_51H7examplevalue918273".to_owned();
        for record in [
            percent_title,
            double_encoded_label,
            entity_text,
            escaped_label,
            zero_width_prop,
            encoded_provider,
        ] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("918273"));
            assert!(!format!("{error:?}").contains("918273"));
        }
        assert!(!credential_shaped("50%_complete hours"));
        assert!(!credential_shaped("doc\u{200b}ument help"));
    }

    #[test]
    fn synthetic_row_examples_and_bare_provider_credentials_are_rejected_without_leaking_them() {
        let synthetic_id = draft(document(
            "note",
            "synthetic-9182",
            MenuDefinitionState::Draft,
        ));
        let mut synthetic_text = valid();
        synthetic_text.definition.pages[0].children[0].children[0].text =
            Some("synthetic note 918273".to_owned());
        let mut synthetic_title = valid();
        synthetic_title.definition.title = "Shift synthetic-9182".to_owned();
        let jwt_label = draft(document(
            "note",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3AbCDE",
            MenuDefinitionState::Draft,
        ));
        let mut google_title = valid();
        google_title.definition.title =
            format!("AIza{}", "a1B2c3D4e5".repeat(4));
        let mut nbsp_bearer = valid();
        nbsp_bearer.definition.pages[0].children[0].children[0].text =
            Some("Bearer\u{00a0}latevalue918273".to_owned());
        let mut soft_hyphen_prop = valid();
        soft_hyphen_prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("api\u{00ad}_key=latevalue918273".to_owned()),
            );
        for record in [
            synthetic_id,
            synthetic_text,
            synthetic_title,
            jwt_label,
            google_title,
            nbsp_bearer,
            soft_hyphen_prop,
        ] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("918273"));
            assert!(!format!("{error:?}").contains("918273"));
            assert!(!format!("{error:?}").contains("eyJhbGci"));
            assert!(!format!("{error:?}").contains("synthetic-9182"));
        }
        assert!(!credential_shaped("Synthetic materials overview"));
        assert!(!credential_shaped("synthetic note taking guide"));
        assert!(!credential_shaped("eyJ short"));
        let clean = draft(document(
            "note",
            "Synthetic materials overview",
            MenuDefinitionState::Draft,
        ));
        checked(&clean, &menu(), &roles(&[]), false).unwrap();
    }

    #[test]
    fn snapshot_id_must_match_connection_revision_and_settings() {
        let mut wrong_revision = valid();
        wrong_revision.provenance.snapshot_id = "conn:conn-1:r9:s5".to_owned();
        let mut wrong_connection = valid();
        wrong_connection.provenance.snapshot_id = "conn:conn-2:r3:s5".to_owned();
        let mut wrong_settings = valid();
        wrong_settings.provenance.snapshot_id = "conn:conn-1:r3:s9".to_owned();
        let mut deployment_with_connection = valid();
        deployment_with_connection.provenance.snapshot_id = "deployment:digest-1".to_owned();
        for record in [
            wrong_revision,
            wrong_connection,
            wrong_settings,
            deployment_with_connection,
        ] {
            let error = checked(&record, &menu(), &roles(&[]), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("conn:conn-"));
            assert!(!format!("{error:?}").contains("digest-1"));
        }
        let mut deployment = valid();
        deployment.provenance.connection_id = None;
        deployment.provenance.snapshot_id = "deployment:digest-1".to_owned();
        checked(&deployment, &menu(), &roles(&[]), false).unwrap();
        let mut empty_deployment = valid();
        empty_deployment.provenance.connection_id = None;
        empty_deployment.provenance.snapshot_id = "deployment:".to_owned();
        let error = checked(&empty_deployment, &menu(), &roles(&[]), false).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
        let mut connection_form_without_connection = valid();
        connection_form_without_connection.provenance.connection_id = None;
        let error = checked(&connection_form_without_connection, &menu(), &roles(&[]), false).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
    }

    #[test]
    fn replay_rejects_previous_snapshot_provenance() {
        let stored = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Draft),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let mut stale_snapshot = valid();
        stale_snapshot.provenance.snapshot_id = "conn:conn-9:r1:s1".to_owned();
        let error = replay_accepted(&stored, &stale_snapshot, &menu(), &roles(&[]), false, "actor-1", None)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
        assert!(!format!("{error:?}").contains("conn-9"));
        let error = replay_after_insert_error(
            Some(&stored),
            &stale_snapshot,
            &menu(),
            &roles(&[]),
            false,
            "actor-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
        assert!(!format!("{error:?}").contains("conn-9"));
    }

    #[test]
    fn draft_retry_cannot_publish_or_attach_another_actors_record() {
        let stored_draft = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Draft),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let published_retry =
            draft(document("note", "Note", MenuDefinitionState::Published));
        assert!(
            !replay_accepted(&stored_draft, &published_retry, &menu(), &roles(&[]), false, "actor-1", None)
                .unwrap()
        );
        let stored_published = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Published),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let error =
            replay_accepted(&stored_published, &published_retry, &menu(), &roles(&[]), false, "actor-1", None)
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_NOT_DRAFT");
        let error = replay_after_insert_error(
            Some(&stored_published),
            &published_retry,
            &menu(),
            &roles(&[]),
            false,
            "actor-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_NOT_DRAFT");
        assert!(!replay_accepted(&stored_draft, &valid(), &menu(), &roles(&[]), false, "actor-2", None).unwrap());
        assert!(
            !replay_after_insert_error(
                Some(&stored_draft),
                &published_retry,
                &menu(),
                &roles(&[]),
                false,
                "actor-2",
                None
            )
            .unwrap()
        );
    }

    #[test]
    fn replay_rejects_draft_superseded_by_new_active_revision() {
        let stored = WorkspaceRevisionRecord {
            document: document("note", "Note", MenuDefinitionState::Draft),
            created_by: "actor-1".to_owned(),
            created_at: 111,
        };
        let replay = valid();
        assert!(
            replay_accepted(&stored, &replay, &menu(), &roles(&[]), false, "actor-1", None).unwrap()
        );
        assert!(
            replay_accepted(&stored, &replay, &menu(), &roles(&[]), false, "actor-1", Some(1)).unwrap()
        );
        assert!(
            replay_accepted(&stored, &replay, &menu(), &roles(&[]), false, "actor-1", Some(2)).unwrap()
        );
        assert!(
            !replay_accepted(&stored, &replay, &menu(), &roles(&[]), false, "actor-2", Some(3)).unwrap()
        );
        let error =
            replay_accepted(&stored, &replay, &menu(), &roles(&[]), false, "actor-1", Some(3)).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = replay_after_insert_error(
            Some(&stored),
            &replay,
            &menu(),
            &roles(&[]),
            false,
            "actor-1",
            Some(3),
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        require_not_superseded(None, 2).unwrap();
        require_not_superseded(Some(1), 2).unwrap();
        require_not_superseded(Some(2), 2).unwrap();
        require_not_superseded(Some(3), 4).unwrap();
        let error = require_not_superseded(Some(3), 2).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
    }
}
