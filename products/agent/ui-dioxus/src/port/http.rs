use crate::port::bodies::{
    generate_body, generate_key, malformed_publication, permission_impact_body,
    permission_impact_key, publication_http_error, publish_body, publish_key, review_body,
    review_key, stale_publication, submission_body, submission_key, workspace_error,
    workspace_generate_body, workspace_generate_key, workspace_publication_body,
    workspace_publication_key, workspace_receipt, workspace_reopen_body, workspace_reopen_key,
    workspace_submission_key,
};
use crate::port::parse::{
    data_of, gate_of, generation_of, impact_of, invocations_of, pending_of, published_workspace_of,
    receipt_of, submission_rows_of, workspace_draft_of, workspace_draft_reopen_of,
    workspace_preview_of, workspace_publication_of,
};
use crate::port::types::{
    Fut, GenerateInput, GenerationRecord, InvocationEvidence, MAX_ID_CHARS, MAX_RESPONSE_BYTES,
    MenuEditorError, MenuEditorPort, PUBLISHED_WORKSPACE_UNAVAILABLE, PendingReview,
    PermissionImpact, PermissionImpactInput, PublishGate, PublishInput, ReviewInput, SAFE_INT,
    SubmissionGuard, SubmissionInput, SubmissionReceipt, SubmissionRow, WorkspaceDraftPreview,
    WorkspaceDraftReopen, WorkspaceGenerateInput, WorkspaceGenerationRecord,
    WorkspacePublicationInput, WorkspacePublicationReceipt, WorkspaceReopenInput,
    WorkspaceSubmissionInput, stale_submission, unavailable,
};
use crate::port::validate::{
    binding, bounded, core_ref, menu_id_ok, parse_definition, parse_workspace_document,
};
use erpx_client::wire::{error_code, error_message, escape, public_headers, valid_command_key};
use erpx_client::workspace_submission as ws;
use erpx_client::{Context, Transport, TransportResponse};

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

pub(crate) fn coded(code: &Option<String>, message: &str) -> String {
    match code {
        Some(code) => format!("{code}: {message}"),
        None => message.to_owned(),
    }
}

impl FetchError {
    fn into_error(self) -> MenuEditorError {
        match self {
            FetchError::Transport(message) => MenuEditorError::Unavailable(message),
            FetchError::Invalid(message) => MenuEditorError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => match status {
                401 => MenuEditorError::Unauthorized,
                403 => MenuEditorError::Forbidden(coded(&code, &message)),
                404 => MenuEditorError::NotFound,
                409 => MenuEditorError::Conflict(coded(&code, &message)),
                400 | 422 => MenuEditorError::Invalid(coded(&code, &message)),
                _ => MenuEditorError::Unavailable(message),
            },
        }
    }
}

pub(crate) fn malformed() -> MenuEditorError {
    unavailable("malformed row in menu editor response")
}

fn origin_of_base(base: &str) -> Option<String> {
    let (scheme, rest) = base.split_once("://")?;
    let mut scheme_chars = scheme.chars();
    if !scheme_chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic())
    {
        return None;
    }
    if !scheme
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

pub struct HttpMenuEditorPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    transport: T,
    workspace_context: Option<Context>,
    workspace_actor: Option<String>,
    submit_guard: SubmissionGuard,
}

impl<T: Transport> HttpMenuEditorPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            transport,
            workspace_context: None,
            workspace_actor: None,
            submit_guard: SubmissionGuard::new(),
        }
    }

    pub fn with_workspace_actor(mut self, context: Context, actor: impl Into<String>) -> Self {
        self.workspace_context = Some(context);
        self.workspace_actor = Some(actor.into());
        self
    }

    pub fn with_submission_guard(mut self, guard: SubmissionGuard) -> Self {
        self.submit_guard = guard;
        self
    }

    fn company_scope(&self) -> Option<String> {
        self.headers
            .iter()
            .rev()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
            .map(|(_, value)| value.clone())
            .filter(|value| !value.trim().is_empty())
    }

    fn check_slug(&self) -> Result<(), MenuEditorError> {
        if erpx_client::slug(&self.slug) {
            Ok(())
        } else {
            Err(MenuEditorError::Invalid("holding slug is required".into()))
        }
    }

    fn check_menu(&self, menu_id: &str) -> Result<(), MenuEditorError> {
        self.check_slug()?;
        if menu_id_ok(menu_id) {
            Ok(())
        } else {
            Err(MenuEditorError::Invalid("menu id is required".into()))
        }
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/agent/supplementary-menus{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn agents_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/agents?view=evidence",
            self.base,
            escape(&self.slug)
        )
    }

    fn publication_url(&self, workspace: &str, rollback: bool) -> String {
        format!(
            "{}/api/v1/holdings/{}/workspaces/{}/{}",
            self.base,
            escape(&self.slug),
            escape(workspace),
            if rollback {
                "rollbacks"
            } else {
                "publications"
            },
        )
    }

    fn publication_headers(
        &self,
        context: &Context,
        actor: &str,
        key: &str,
    ) -> Option<Vec<(String, String)>> {
        let mut stored: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                !lower.starts_with("x-erpx-context-")
                    && lower != "origin"
                    && lower != "content-type"
                    && lower != "idempotency-key"
                    && lower != "x-erpx-receipt-version"
                    && lower != "x-erpx-workspace-branch"
                    && lower != "x-erpx-workspace-department"
            })
            .cloned()
            .collect();
        if let Some(last) = stored
            .iter()
            .rposition(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            let mut index = 0;
            stored.retain(|(name, _)| {
                let keep = index == last || !name.eq_ignore_ascii_case("x-erpx-requested-company");
                index += 1;
                keep
            });
        }
        let mut out = ws::send_headers(&stored, context, actor, key)?;
        out.retain(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-receipt-version"));
        if let Some(origin) = origin_of_base(&self.base) {
            out.push(("origin".to_owned(), origin));
        }
        Some(out)
    }

    fn publication_post(
        &self,
        input: &WorkspacePublicationInput,
        rollback: bool,
    ) -> Result<WorkspacePublicationReceipt, MenuEditorError> {
        self.check_slug()?;
        let unconfigured = if rollback {
            "Workspace rollback is not configured for this workspace."
        } else {
            "Workspace publication is not configured for this workspace."
        };
        let Some(context) = self.workspace_context.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        let Some(actor) = self.workspace_actor.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        }
        let scope = self.company_scope();
        if scope
            .as_deref()
            .is_some_and(|held| held != context.company())
        {
            return Err(MenuEditorError::Invalid(
                "Workspace company scope does not match the current context.".to_owned(),
            ));
        }
        let body = workspace_publication_body(input)?.to_string();
        let key = workspace_publication_key(rollback, &self.slug, &input.workspace, &body);
        if !valid_command_key(&key) {
            return Err(MenuEditorError::Invalid(
                "a valid request key is required".into(),
            ));
        }
        let Some(headers) = self.publication_headers(context, actor, &key) else {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        };
        let stamp = self.submit_guard.stamp();
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        let url = self.publication_url(&input.workspace, rollback);
        let reply = match self.transport.post(&url, &headers, &body) {
            Ok(reply) => reply,
            Err(message) => {
                if !self.submit_guard.is_current(stamp) {
                    return Err(stale_publication(&key));
                }
                return Err(unavailable(&format!("{message} (idempotency-key {key})")));
            }
        };
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        if reply.body.len() > MAX_RESPONSE_BYTES {
            return Err(unavailable(&format!(
                "menu editor response is too large (idempotency-key {key})"
            )));
        }
        if !(200..300).contains(&reply.status) {
            return Err(publication_http_error(reply.status, &reply.body, &key));
        }
        let data = data_of(&reply.body).map_err(|_| malformed_publication(&key))?;
        let receipt =
            workspace_publication_of(&data, input, context.company(), actor, scope.as_deref())
                .ok_or_else(|| malformed_publication(&key))?;
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        Ok(receipt)
    }

    fn workspace_session(
        &self,
        unconfigured: &str,
    ) -> Result<(&Context, &String, Option<String>), MenuEditorError> {
        let Some(context) = self.workspace_context.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        let Some(actor) = self.workspace_actor.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        }
        let scope = self.company_scope();
        if scope
            .as_deref()
            .is_some_and(|held| held != context.company())
        {
            return Err(MenuEditorError::Invalid(
                "Workspace company scope does not match the current context.".to_owned(),
            ));
        }
        Ok((context, actor, scope))
    }

    fn draft_reopen_url(&self, workspace: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/workspaces/{}/reopens",
            self.base,
            escape(&self.slug),
            escape(workspace),
        )
    }

    fn draft_reopen_post(
        &self,
        input: &WorkspaceReopenInput,
    ) -> Result<WorkspaceDraftReopen, MenuEditorError> {
        self.check_slug()?;
        let (context, actor, scope) =
            self.workspace_session("Workspace draft reopen is not configured for this workspace.")?;
        let body = workspace_reopen_body(input)?.to_string();
        let key = workspace_reopen_key(&self.slug, &input.workspace, &body);
        if !valid_command_key(&key) {
            return Err(MenuEditorError::Invalid(
                "a valid request key is required".into(),
            ));
        }
        let Some(headers) = self.publication_headers(context, actor, &key) else {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        };
        let stamp = self.submit_guard.stamp();
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        let url = self.draft_reopen_url(&input.workspace);
        let reply = match self.transport.post(&url, &headers, &body) {
            Ok(reply) => reply,
            Err(message) => {
                if !self.submit_guard.is_current(stamp) {
                    return Err(stale_publication(&key));
                }
                return Err(unavailable(&format!("{message} (idempotency-key {key})")));
            }
        };
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        if reply.body.len() > MAX_RESPONSE_BYTES {
            return Err(unavailable(&format!(
                "menu editor response is too large (idempotency-key {key})"
            )));
        }
        if !(200..300).contains(&reply.status) {
            return Err(publication_http_error(reply.status, &reply.body, &key));
        }
        let data = data_of(&reply.body).map_err(|_| malformed_publication(&key))?;
        let reopened =
            workspace_draft_reopen_of(&data, input, context.company(), actor, scope.as_deref())
                .ok_or_else(|| malformed_publication(&key))?;
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        Ok(reopened)
    }

    fn draft_preview_get(
        &self,
        menu_id: &str,
        version: i64,
    ) -> Result<WorkspaceDraftPreview, MenuEditorError> {
        self.check_menu(menu_id)?;
        if !(1..=SAFE_INT).contains(&version) {
            return Err(MenuEditorError::Invalid(
                "Provide a workspace draft preview version.".to_owned(),
            ));
        }
        self.workspace_session("Workspace draft preview is not configured for this workspace.")?;
        let stamp = self.submit_guard.stamp();
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_submission());
        }
        let suffix = format!("/{}/workspace-preview?version={}", escape(menu_id), version);
        let reply = self.fetch(&suffix, None, None)?;
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_submission());
        }
        let data = data_of(&reply.body)?;
        workspace_preview_of(&data, version).ok_or_else(malformed)
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = public_headers(
            &self.headers,
            &[
                "origin",
                "content-type",
                "idempotency-key",
                "x-erpx-workspace-branch",
                "x-erpx-workspace-department",
            ],
        );
        out.retain(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"));
        if let Some(last) = out
            .iter()
            .rposition(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            let mut index = 0;
            out.retain(|(name, _)| {
                let keep = index == last || !name.eq_ignore_ascii_case("x-erpx-requested-company");
                index += 1;
                keep
            });
        }
        if let Some(origin) = origin_of_base(&self.base) {
            out.push(("origin".to_owned(), origin));
        }
        out
    }

    fn bounded(reply: TransportResponse) -> Result<TransportResponse, MenuEditorError> {
        if reply.body.len() > MAX_RESPONSE_BYTES {
            return Err(unavailable("menu editor response is too large"));
        }
        Ok(reply)
    }

    fn fetch(
        &self,
        suffix: &str,
        key: Option<&str>,
        body: Option<&str>,
    ) -> Result<TransportResponse, MenuEditorError> {
        let url = self.url(suffix);
        self.fetch_url(&url, key, body)
    }

    fn fetch_url(
        &self,
        url: &str,
        key: Option<&str>,
        body: Option<&str>,
    ) -> Result<TransportResponse, MenuEditorError> {
        self.check_slug()?;
        let mut headers = self.send_headers();
        let reply = match body {
            Some(body) => {
                let key = key.ok_or_else(|| {
                    MenuEditorError::Invalid("a valid request key is required".into())
                })?;
                if !valid_command_key(key) {
                    return Err(MenuEditorError::Invalid(
                        "a valid request key is required".into(),
                    ));
                }
                headers.push(("content-type".to_owned(), "application/json".to_owned()));
                headers.push(("idempotency-key".to_owned(), key.to_owned()));
                self.transport
                    .post(url, &headers, body)
                    .map_err(FetchError::Transport)
            }
            None => self
                .transport
                .get(url, &headers)
                .map_err(FetchError::Transport),
        };
        let reply = Self::bounded(reply.map_err(FetchError::into_error)?)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }
}

impl<T: Transport + Send + Sync> MenuEditorPort for HttpMenuEditorPort<T> {
    fn generate<'a>(&'a self, input: &'a GenerateInput) -> Fut<'a, GenerationRecord> {
        Box::pin(async move {
            self.check_slug()?;
            let source = parse_definition(&input.source)?;
            let scope = self.company_scope();
            let body = generate_body(input)?.to_string();
            let key = generate_key(&body);
            let reply = self.fetch("/generate", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            generation_of(&data, &source, scope.as_deref())
        })
    }

    fn generate_workspace<'a>(
        &'a self,
        input: &'a WorkspaceGenerateInput,
    ) -> Fut<'a, WorkspaceGenerationRecord> {
        Box::pin(async move {
            self.check_slug()?;
            let menu = parse_definition(&input.source)?;
            let document = parse_workspace_document(&input.workspace_draft, &menu)?;
            let scope = self.company_scope();
            if scope
                .as_deref()
                .is_some_and(|held| held != document.company_id.as_str())
            {
                return Err(MenuEditorError::Invalid(
                    "The supplementary workspace document belongs to another Company scope."
                        .to_owned(),
                ));
            }
            let body = workspace_generate_body(input)?.to_string();
            let key = workspace_generate_key(&body);
            if !valid_command_key(&key) {
                return Err(MenuEditorError::Invalid(
                    "a valid request key is required".into(),
                ));
            }
            let reply = self.fetch("/generate", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            workspace_draft_of(&data, &menu, &document, scope.as_deref())
        })
    }

    fn publish_initial<'a>(&'a self, input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_slug()?;
            let draft = parse_definition(&input.draft)?;
            let scope = self.company_scope();
            let body = publish_body(input, true)?.to_string();
            let key = publish_key(true, &body);
            let reply = self.fetch("/publish-initial", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data, &draft.id, Some(&draft.company_id), scope.as_deref())
        })
    }

    fn publish<'a>(&'a self, input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_slug()?;
            let draft = parse_definition(&input.draft)?;
            let scope = self.company_scope();
            let body = publish_body(input, false)?.to_string();
            let key = publish_key(false, &body);
            let reply = self.fetch("/publish", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data, &draft.id, Some(&draft.company_id), scope.as_deref())
        })
    }

    fn invocation_evidence<'a>(&'a self) -> Fut<'a, Vec<InvocationEvidence>> {
        Box::pin(async move {
            self.check_slug()?;
            let scope = self.company_scope();
            let url = self.agents_url();
            let reply = self.fetch_url(&url, None, None)?;
            let data = data_of(&reply.body)?;
            invocations_of(&data, scope.as_deref())
        })
    }

    fn pending_review<'a>(&'a self, menu_id: &'a str) -> Fut<'a, PendingReview> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let scope = self.company_scope();
            let suffix = format!("/{}/pending-review", escape(menu_id));
            let reply = self.fetch(&suffix, None, None)?;
            let data = data_of(&reply.body)?;
            pending_of(&data, menu_id, scope.as_deref())
        })
    }

    fn review_decision<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a ReviewInput,
    ) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let scope = self.company_scope();
            let body = review_body(input)?.to_string();
            let key = review_key(menu_id, &body);
            let suffix = format!("/{}/pending-review/decisions", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data, menu_id, None, scope.as_deref())
        })
    }

    fn permission_impact<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a PermissionImpactInput,
    ) -> Fut<'a, PermissionImpact> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let definition = parse_definition(&input.definition)?;
            let scope = self.company_scope();
            let body = permission_impact_body(input)?.to_string();
            let key = permission_impact_key(menu_id, &body);
            let suffix = format!("/{}/permission-impact", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            impact_of(&data, menu_id, &definition.company_id, scope.as_deref())
        })
    }

    fn submit<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a SubmissionInput,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let scope = self.company_scope();
            let body = submission_body(input)?.to_string();
            let key = submission_key(menu_id, &body);
            let suffix = format!("/{}/submissions", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            receipt_of(&data, menu_id, input.expected_version, scope.as_deref())
        })
    }

    fn submit_workspace_form<'a>(
        &'a self,
        input: &'a WorkspaceSubmissionInput,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            self.check_slug()?;
            let Some(context) = self.workspace_context.as_ref() else {
                return Err(unavailable(
                    "Workspace form submissions are not configured for this workspace.",
                ));
            };
            let Some(actor) = self.workspace_actor.as_ref() else {
                return Err(unavailable(
                    "Workspace form submissions are not configured for this workspace.",
                ));
            };
            if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
                return Err(MenuEditorError::Invalid(
                    "Provide the exact current actor.".to_owned(),
                ));
            }
            if let Some(scope) = self.company_scope() {
                if scope != context.company() {
                    return Err(MenuEditorError::Invalid(
                        "Workspace company scope does not match the current context.".to_owned(),
                    ));
                }
            }
            if !bounded(&input.nonce, MAX_ID_CHARS) {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace submission nonce.".to_owned(),
                ));
            }
            let placeholder = ws::key_for(&self.slug, &input.workspace, &input.form, &input.nonce);
            let Some(prelim) = ws::Req::new(
                self.slug.clone(),
                input.workspace.clone(),
                input.form.clone(),
                input.expected_menu_version,
                input.expected_document_version,
                input.values.clone(),
                placeholder,
            ) else {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace form submission.".to_owned(),
                ));
            };
            let Some(body) = ws::body(&prelim) else {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace form submission.".to_owned(),
                ));
            };
            let key = workspace_submission_key(
                &self.slug,
                &input.workspace,
                &input.form,
                &input.nonce,
                &body,
            );
            if !valid_command_key(&key) {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace submission nonce.".to_owned(),
                ));
            }
            let Some(req) = ws::Req::new(
                self.slug.clone(),
                input.workspace.clone(),
                input.form.clone(),
                input.expected_menu_version,
                input.expected_document_version,
                input.values.clone(),
                key,
            ) else {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace form submission.".to_owned(),
                ));
            };
            let headers = self.send_headers();
            let stamp = self.submit_guard.stamp();
            let guard = self.submit_guard.clone();
            let current = move || guard.is_current(stamp);
            let receipt = ws::submit_if_current(
                &self.transport,
                &self.base,
                &headers,
                context,
                actor,
                &req,
                &current,
            )
            .map_err(workspace_error)?;
            if receipt.company_id != context.company()
                || receipt.version != input.expected_menu_version
                || !binding(&receipt.collection)
                || core_ref(&receipt.collection)
            {
                return Err(MenuEditorError::Unavailable(format!(
                    "malformed row in menu editor response (idempotency-key {})",
                    req.key()
                )));
            }
            Ok(workspace_receipt(receipt))
        })
    }

    fn publish_workspace<'a>(
        &'a self,
        input: &'a WorkspacePublicationInput,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move { self.publication_post(input, false) })
    }

    fn rollback_workspace<'a>(
        &'a self,
        input: &'a WorkspacePublicationInput,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move { self.publication_post(input, true) })
    }

    fn workspace_preview<'a>(
        &'a self,
        menu_id: &'a str,
        version: i64,
    ) -> Fut<'a, WorkspaceDraftPreview> {
        Box::pin(async move { self.draft_preview_get(menu_id, version) })
    }

    fn reopen_workspace_draft<'a>(
        &'a self,
        input: &'a WorkspaceReopenInput,
    ) -> Fut<'a, WorkspaceDraftReopen> {
        Box::pin(async move { self.draft_reopen_post(input) })
    }

    fn submission_guard(&self) -> SubmissionGuard {
        self.submit_guard.clone()
    }

    fn invalidate_submissions(&self) {
        self.submit_guard.invalidate();
    }

    fn list_submissions<'a>(
        &'a self,
        menu_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, Vec<SubmissionRow>> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            if expected_version < 1 {
                return Err(MenuEditorError::Invalid(
                    "Provide the published supplementary menu version.".to_owned(),
                ));
            }
            let scope = self.company_scope();
            let suffix = format!(
                "/{}/submissions?version={}",
                escape(menu_id),
                expected_version
            );
            let reply = self.fetch(&suffix, None, None)?;
            let data = data_of(&reply.body)?;
            submission_rows_of(&data, menu_id, expected_version, scope.as_deref())
        })
    }

    fn published_workspace(&self, menu_id: &str) -> Result<String, String> {
        let unavailable = || PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned();
        self.check_menu(menu_id).map_err(|_| unavailable())?;
        let Some(context) = self.workspace_context.as_ref() else {
            return Err(unavailable());
        };
        let Some(actor) = self.workspace_actor.as_ref() else {
            return Err(unavailable());
        };
        if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
            return Err(unavailable());
        }
        if let Some(scope) = self.company_scope() {
            if scope != context.company() {
                return Err(unavailable());
            }
        }
        let suffix = format!("/{}/published/workspace", escape(menu_id));
        let reply = self.fetch(&suffix, None, None).map_err(|_| unavailable())?;
        let data = data_of(&reply.body).map_err(|_| unavailable())?;
        published_workspace_of(&data).ok_or_else(unavailable)
    }
}
