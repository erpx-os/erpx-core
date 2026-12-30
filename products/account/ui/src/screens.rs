use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccessReceipt, AccessReviewCampaign, AccessReviewCancelInput, AccessReviewDecisionInput,
    AccessReviewItem, AccessReviewReceipt, AccessReviewStartInput, AccessReviews, AccountError,
    AccountPort, Assignment, BUSINESS_ROLES, CreatedFirstAdmin,
    Decision, DeviceAccount, DirectorySignInInput, DeviceAccounts, DeviceInitializeInput,
    DeviceSelection,
    EmergencyAccessRow, EmergencyActivated, EmergencyInput, EmergencyRevoked, EmergencyStatus,
    Family, Invitation, InvitationActionInput, InvitationListItem, InvitationListScope, JoinInput,
    ListedSession, MfaEnrollInput, MfaEnrollment, MfaVerified, MfaVerifyInput, OnboardingInput,
    OnboardingSlot, PasswordChangeInput,
    PasswordResetInput, PasswordResetRequest, Profile, ProfileImageUpdate, ProfileSave,
    ProviderChoice, ProviderContext, QuickAccess, QuickArea, QuickSave, RevokeInput, RevokeScope,
    Revoked, RoleSelected, RoleSelection, RoleVersion, Security, SessionReceipt, SessionInfo,
    SessionRevoke, SignInInput, SignUpInput, SignedUser, SwitcherRole, SwitcherWorkspace,
    TimePreference, TimePreferenceSave, VerificationRequestInput, VerifyEmailTokenInput,
    VerifyPasswordInput, WorkAssignment, WorkChoice, WorkContext, WorkContextQuery, WorkCurrent,
    quick_from_ok, reason_chars, valid_return_path, work_from_ok,
};

const CSS: &str = include_str!("account.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const SECURE_KEY_TEXT: &str = "Secure request key is unavailable. Reload the page, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a AccountError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AccountError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(data)) => View::Ready(data),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn live_view<'a, T>(
    got: &'a Option<(Arc<dyn AccountPort>, Result<T, AccountError>)>,
    port: &Arc<dyn AccountPort>,
) -> View<'a, T> {
    view(
        got.as_ref()
            .filter(|pair| Arc::ptr_eq(&pair.0, port))
            .map(|pair| &pair.1),
    )
}

pub fn error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AccountError::NotFound => "That record was not found.".to_owned(),
        AccountError::Conflict(message) => {
            if message.trim().is_empty() {
                "This record changed. Refresh and review again.".to_owned()
            } else {
                message.clone()
            }
        }
        AccountError::Unavailable(message) => message.clone(),
        AccountError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AccountError) -> bool {
    matches!(
        error,
        AccountError::Unauthorized | AccountError::Conflict(_) | AccountError::Unavailable(_)
    )
}

pub fn clears_attempt(error: &AccountError) -> bool {
    !retryable(error) || matches!(error, AccountError::Conflict(_))
}

pub fn password_issue(existing_account: bool, password: &str, confirm: &str) -> Option<String> {
    if !existing_account && password != confirm {
        return Some("Passwords must match.".to_owned());
    }
    let len = password.encode_utf16().count();
    let min = if existing_account { 1 } else { 12 };
    if len < min || len > 128 {
        return Some(format!("Use a password of {min} to 128 characters."));
    }
    None
}

pub fn reason_issue(reason: &str) -> Option<String> {
    if (3..=1000).contains(&reason_chars(reason)) {
        None
    } else {
        Some("Give a security review reason of at least 3 characters.".to_owned())
    }
}

pub fn profile_issue(name: &str, language: &str, appearance: &str) -> Option<String> {
    let trimmed = name.trim();
    let name_ok = !trimmed.is_empty()
        && trimmed.chars().count() <= 160
        && !trimmed
            .chars()
            .any(|character| character <= '\u{1f}' || character == '\u{7f}');
    if !name_ok
        || !matches!(language, "en" | "th")
        || !matches!(appearance, "system" | "light" | "dark")
    {
        return Some("Review your name, language and theme.".to_owned());
    }
    None
}

pub fn profile_saved_line(profile: &Profile) -> String {
    format!("Profile saved. Preferences version {}.", profile.version)
}

pub fn home_allows(session: &Option<Result<Option<SessionInfo>, AccountError>>) -> bool {
    matches!(session, Some(Ok(Some(info))) if !info.user_id.is_empty())
}

pub fn home_denied_line(
    session: &Option<Result<Option<SessionInfo>, AccountError>>,
) -> Option<String> {
    match session {
        Some(Err(error)) => Some(error_line(error)),
        Some(Ok(None)) => Some(SIGN_IN_TEXT.to_owned()),
        Some(Ok(Some(info))) if info.user_id.is_empty() => Some(SIGN_IN_TEXT.to_owned()),
        _ => None,
    }
}

pub fn home_no_workspace_line() -> String {
    "No workspace is available to your account yet. Set up your company to continue.".to_owned()
}

pub fn home_onboarding_href(
    session: &Option<Result<Option<SessionInfo>, AccountError>>,
    no_links: bool,
) -> Option<&'static str> {
    (home_allows(session) && no_links).then_some("/onboarding")
}

pub fn home_manage_query(
    session: &Option<Result<Option<SessionInfo>, AccountError>>,
    no_links: bool,
) -> Option<WorkContextQuery> {
    (home_allows(session) && no_links).then_some(WorkContextQuery {
        from: "/holdings/erpx/erpx-management".to_owned(),
        company_id: None,
    })
}

pub fn home_manage_href(
    session: &Option<Result<Option<SessionInfo>, AccountError>>,
    no_links: bool,
    work: &Option<Result<WorkContext, AccountError>>,
) -> Option<&'static str> {
    let allowed = matches!(work, Some(Ok(ctx)) if ctx.can_manage_erpx);
    (home_allows(session) && no_links && allowed).then_some("/holdings/erpx/erpx-management")
}

pub fn can_revoke(security: &Security) -> bool {
    security.mfa_enabled && security.mfa_fresh_until.is_some()
}

pub fn code_issue(code: &str) -> Option<String> {
    if code.chars().count() == 6 && code.bytes().all(|byte| byte.is_ascii_digit()) {
        None
    } else {
        Some("Enter a six-digit authenticator code.".to_owned())
    }
}

pub fn enrolled_line(_enrollment: &MfaEnrollment) -> String {
    "Add the setup key to your authenticator, then verify a code.".to_owned()
}

pub fn verified_line(verified: &MfaVerified) -> String {
    format!(
        "Authenticator verified until {}. Sensitive actions are available for five minutes.",
        verified.verified_until
    )
}

pub fn emergency_issue(company_id: &str, reason: &str) -> Option<String> {
    if company_id.trim().is_empty() || company_id.chars().count() > 160 {
        return Some("Choose the Company and Holding for emergency access.".to_owned());
    }
    if !(10..=1000).contains(&reason_chars(reason)) {
        return Some("Describe the reviewed emergency reason.".to_owned());
    }
    None
}

pub fn emergency_row(row: &EmergencyAccessRow) -> Row {
    Row {
        id: match &row.holding_slug {
            Some(slug) => format!("{}:{}", slug, row.company_id),
            None => format!("platform:{}", row.company_id),
        },
        title: row.scope_label.clone(),
        sub: row.reason.clone(),
        amount: row.expires_at.to_string(),
    }
}

pub fn emergency_activated_line(activated: &EmergencyActivated) -> String {
    activated.message.clone()
}

pub fn emergency_deactivate_reason() -> &'static str {
    "Temporary access is no longer required."
}

pub fn emergency_revoked_line(revoked: &EmergencyRevoked) -> String {
    revoked.message.clone()
}

pub fn emergency_unavailable_line(status: &EmergencyStatus) -> Option<String> {
    if status.unavailable_scopes.is_empty() {
        None
    } else {
        Some(format!(
            "Status could not be checked for: {}",
            status.unavailable_scopes.join(", ")
        ))
    }
}

pub fn revoked_line(revoked: &Revoked) -> String {
    let mut line = format!(
        "{} session{} signed out.",
        revoked.count,
        if revoked.count == 1 { "" } else { "s" }
    );
    if revoked.reauthenticate {
        line.push_str(" Sign in again to continue.");
    }
    line
}

pub fn mint_key(namespace: &str, parts: &[&str]) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut parts: Vec<&str> = parts.to_vec();
    parts.push(&nonce);
    let key = erpx_client::wire::command_key(namespace, &parts);
    erpx_client::wire::valid_command_key(&key).then_some(key)
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn family_row(family: &Family) -> Row {
    Row {
        id: family.handle.clone(),
        title: if family.current {
            "Current session".to_owned()
        } else {
            "Session".to_owned()
        },
        sub: family
            .user_agent
            .clone()
            .unwrap_or_else(|| "Unknown device".to_owned()),
        amount: family.expires_at.to_string(),
    }
}

pub fn security_rows(security: &Security) -> Vec<Row> {
    security.families.iter().map(family_row).collect()
}

pub fn device_row(account: &DeviceAccount) -> Row {
    Row {
        id: account.handle.clone(),
        title: account.name.clone(),
        sub: account.email.clone(),
        amount: if account.current {
            "Current account".to_owned()
        } else {
            "Saved account".to_owned()
        },
    }
}

pub fn device_rows(devices: &DeviceAccounts) -> Vec<Row> {
    devices.accounts.iter().map(device_row).collect()
}

pub fn can_select_device(account: &DeviceAccount) -> bool {
    !account.current
}

pub fn device_selection(account: &DeviceAccount, revision: i64, key: &str) -> DeviceSelection {
    DeviceSelection {
        handle: account.handle.clone(),
        revision,
        key: key.to_owned(),
    }
}

pub fn device_selected_line(_devices: &DeviceAccounts) -> String {
    "This device now uses the selected saved account.".to_owned()
}

pub fn device_sign_in_issue(email: &str, password: &str) -> Option<String> {
    sign_in_issue(email, password)
}

pub fn device_signed_in_line(devices: &DeviceAccounts) -> String {
    match devices.accounts.iter().find(|account| account.current) {
        Some(account) => format!(
            "This device now uses {} ({}).",
            account.name, account.email
        ),
        None => "Signed in on this device.".to_owned(),
    }
}

pub fn session_row(session: &ListedSession) -> Row {
    Row {
        id: session.id.clone(),
        title: session
            .user_agent
            .clone()
            .unwrap_or_else(|| "Unknown device".to_owned()),
        sub: session
            .ip_address
            .clone()
            .unwrap_or_else(|| "Unknown network".to_owned()),
        amount: session.expires_at.clone(),
    }
}

pub fn session_rows(sessions: &[ListedSession]) -> Vec<Row> {
    sessions.iter().map(session_row).collect()
}

pub fn can_revoke_others(sessions: &[ListedSession]) -> bool {
    sessions.len() > 1
}

pub fn can_revoke_all(sessions: &[ListedSession]) -> bool {
    !sessions.is_empty()
}

pub fn others_signed_out_line(_receipt: &SessionReceipt) -> String {
    "Other sign-ins signed out. This sign-in stays signed in.".to_owned()
}

pub fn all_signed_out_line(_receipt: &SessionReceipt) -> String {
    "All sign-ins signed out. Sign in again to continue.".to_owned()
}

pub fn current_session_row(info: &SessionInfo) -> Row {
    Row {
        id: info.session_id.clone(),
        title: info.name.clone(),
        sub: info.email.clone(),
        amount: info.expires_at.clone(),
    }
}

pub fn can_sign_out(info: Option<&SessionInfo>) -> bool {
    info.is_some()
}

pub fn signed_out_line() -> String {
    "Signed out on this device. Sign in again to continue.".to_owned()
}

pub fn session_verified_line(info: &SessionInfo) -> String {
    if info.email_verified {
        "Email verified.".to_owned()
    } else {
        "Email not verified yet.".to_owned()
    }
}

pub fn profile_image_issue(image: &str) -> Option<String> {
    let trimmed = image.trim();
    let units = trimmed.encode_utf16().count();
    if !(1..=4096).contains(&units)
        || trimmed
            .chars()
            .any(|character| character.is_whitespace() || character == '\0')
    {
        return Some("Enter a profile image address of 1 to 4096 characters.".to_owned());
    }
    None
}

pub fn profile_image_saved_line(image: Option<&str>) -> String {
    match image {
        Some(_) => "Profile image updated.".to_owned(),
        None => "Profile image removed.".to_owned(),
    }
}

pub fn can_remove_image(info: Option<&SessionInfo>) -> bool {
    info.is_some_and(|info| info.image.is_some())
}

pub fn assignment_row(assignment: &Assignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: assignment.role.clone(),
        sub: join_bits(&[
            &assignment.company,
            &assignment.scope,
            if assignment.active {
                "Active"
            } else {
                "Unavailable"
            },
            &assignment.identity,
        ]),
        amount: assignment.expires_at.to_string(),
    }
}

pub fn assignment_rows(assignments: &[Assignment]) -> Vec<Row> {
    assignments.iter().map(assignment_row).collect()
}

pub fn day_end_ms(value: &str) -> Option<i64> {
    let mut parts = value.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || value.len() != 10
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let yoe = shifted - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day > month_days[(month - 1) as usize] {
        return None;
    }
    Some(days.saturating_mul(86_400_000).saturating_add(86_399_000))
}

pub fn access_review_start_issue(
    name: &str,
    due_at: i64,
    reason: &str,
    now: i64,
) -> Option<String> {
    let trimmed = name.trim();
    let name_ok = (3..=120).contains(&trimmed.encode_utf16().count())
        && !trimmed.chars().any(char::is_control);
    if !name_ok || due_at <= now || due_at > now.saturating_add(366 * 86_400_000) {
        return Some("Name the campaign and choose a due date within the next year.".to_owned());
    }
    reason_issue(reason)
}

pub fn campaign_counts(reviews: &AccessReviews, campaign_id: &str) -> (usize, usize, usize) {
    let mut pending = 0usize;
    let mut decided = 0usize;
    for item in reviews
        .items
        .iter()
        .filter(|item| item.campaign_id == campaign_id)
    {
        if item.decision == "pending" {
            pending += 1;
        } else {
            decided += 1;
        }
    }
    (pending, decided, pending + decided)
}

fn same_person(reviews: &AccessReviews, user_id: &str) -> bool {
    reviews.current_user_id == user_id || reviews.person_user_ids.iter().any(|id| id == user_id)
}

fn holding_review(reviews: &AccessReviews) -> bool {
    reviews.can_review && reviews.scope_kind == "holding"
}

pub fn can_decide_review_item(
    campaign: &AccessReviewCampaign,
    item: &AccessReviewItem,
    reviews: &AccessReviews,
) -> bool {
    holding_review(reviews)
        && campaign.status == "open"
        && item.decision == "pending"
        && !same_person(reviews, &campaign.created_by)
        && !same_person(reviews, &item.user_id)
}

pub fn can_cancel_review(
    campaign: &AccessReviewCampaign,
    reviews: &AccessReviews,
    current_user_id: &str,
) -> bool {
    holding_review(reviews)
        && campaign.status == "open"
        && campaign.created_by == current_user_id
        && campaign_counts(reviews, &campaign.id).1 == 0
}

fn reason_for(rows: &[(String, String)], key: &str) -> String {
    rows.iter()
        .find(|(row_key, _)| row_key == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn reason_set(rows: &mut Vec<(String, String)>, key: &str, value: &str) {
    rows.retain(|(row_key, _)| row_key != key);
    if !value.is_empty() {
        rows.push((key.to_owned(), value.to_owned()));
    }
}

fn reason_clear(rows: &mut Vec<(String, String)>, key: &str) {
    rows.retain(|(row_key, _)| row_key != key);
}

pub fn campaign_row(campaign: &AccessReviewCampaign, reviews: &AccessReviews) -> Row {
    let (pending, decided, total) = campaign_counts(reviews, &campaign.id);
    Row {
        id: campaign.id.clone(),
        title: campaign.name.clone(),
        sub: join_bits(&[
            &campaign.status,
            &format!("{pending} pending"),
            &campaign.reason,
        ]),
        amount: format!("{decided}/{total} certified · due {}", campaign.due_at),
    }
}

pub fn review_item_row(item: &AccessReviewItem) -> Row {
    let named = item.user_name.as_deref().filter(|name| !name.trim().is_empty());
    Row {
        id: item.id.clone(),
        title: named.unwrap_or(&item.user_id).to_owned(),
        sub: join_bits(&[
            if named.is_some() { &item.user_id } else { "" },
            &item.role,
            &item.scope_kind,
            item.scope_node_id.as_deref().unwrap_or_default(),
            &item.source,
            &item.decision,
            item.decision_reason.as_deref().unwrap_or_default(),
        ]),
        amount: format!("until {}", item.valid_until),
    }
}

pub fn access_review_started_line(_receipt: &AccessReviewReceipt) -> String {
    "Access review started. Assignments are frozen for certification.".to_owned()
}

pub fn access_review_decided_line(_receipt: &AccessReviewReceipt) -> String {
    "Certification recorded.".to_owned()
}

pub fn access_review_cancelled_line(_receipt: &AccessReviewReceipt) -> String {
    "Access review cancelled.".to_owned()
}

pub fn assignment_id_issue(id: &str) -> Option<String> {
    let ok = !id.is_empty()
        && id.chars().count() <= 200
        && !id.chars().any(char::is_control)
        && id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        });
    if ok {
        None
    } else {
        Some("Select a current assignment.".to_owned())
    }
}

pub fn assignment_absent_line() -> String {
    "That assignment was not found.".to_owned()
}

pub fn my_access_login_href() -> &'static str {
    "/login?next=%2Fmy-access"
}

pub fn security_login_href() -> &'static str {
    "/login?next=%2Fsecurity"
}

pub fn security_intro_line() -> String {
    "Manage your authenticator and activate protected emergency access.".to_owned()
}

pub fn my_access_intro_line() -> String {
    "Each role is evaluated separately. Select a work role in your workspace to use its permissions."
        .to_owned()
}

pub fn invitation_list_scope(assignments: &[Assignment]) -> Option<InvitationListScope> {
    assignments
        .iter()
        .find(|assignment| assignment.active && assignment.role == "holding_owner")
        .and_then(|assignment| {
            let holding_id = assignment.holding_id.as_deref()?;
            let company_id = assignment.company_id.as_deref()?;
            if assignment_id_issue(holding_id).is_some()
                || assignment_id_issue(company_id).is_some()
            {
                return None;
            }
            Some(InvitationListScope {
                holding_id: holding_id.to_owned(),
                company_id: company_id.to_owned(),
                branch_id: None,
            })
        })
}

pub fn invitation_list_unavailable_line() -> String {
    "Activation invitations are available to the holding owner.".to_owned()
}

pub fn invitation_delivery_label(state: Option<&str>) -> String {
    match state {
        None => "Legacy invitation — no delivery job".to_owned(),
        Some("awaiting_approval") => "Waiting for independent approval".to_owned(),
        Some("queued") => "Queued for email delivery".to_owned(),
        Some("running") => "Sending email".to_owned(),
        Some("sent") => "Email sent".to_owned(),
        Some("failed") => "Email delivery failed".to_owned(),
        Some("cancelled") => "Delivery cancelled".to_owned(),
        Some(other) => other.to_owned(),
    }
}

pub fn invitation_row(item: &InvitationListItem) -> Row {
    let mut sub = invitation_delivery_label(item.delivery_state.as_deref());
    if let Some(attempts) = item.attempts {
        if attempts > 0 {
            sub = format!(
                "{sub} · {attempts} attempt{}",
                if attempts == 1 { "" } else { "s" }
            );
        }
    }
    if let Some(sent_at) = item.sent_at {
        if sent_at > 0 {
            sub = format!("{sub} · {sent_at}");
        }
    }
    if let Some(error) = &item.error {
        sub = format!("{sub} · {}", error.replace('_', " "));
    }
    Row {
        id: item.id.clone(),
        title: item.email.clone(),
        sub,
        amount: item.status.clone(),
    }
}

pub fn invitation_rows(items: &[InvitationListItem]) -> Vec<Row> {
    items.iter().map(invitation_row).collect()
}

pub fn work_context_issue(from: &str, company_id: Option<&str>) -> Option<String> {
    let company_ok = company_id
        .is_none_or(|company| (1..=128).contains(&company.encode_utf16().count()));
    if work_from_ok(from) && company_ok {
        None
    } else {
        Some("Use the current workspace page.".to_owned())
    }
}

pub fn work_status_line(context: &WorkContext) -> String {
    match context.status.as_str() {
        "ready" => "This workspace is ready to use.".to_owned(),
        "role-required" => "Choose a role for this workspace.".to_owned(),
        "workspace-required" => "Choose a workspace to continue.".to_owned(),
        "forbidden" => "This workspace is not available to your account.".to_owned(),
        other => other.to_owned(),
    }
}

pub fn work_current_line(context: &WorkContext) -> Option<String> {
    match &context.current {
        None => None,
        Some(WorkCurrent::Platform) => Some("Platform workspace".to_owned()),
        Some(WorkCurrent::Holding {
            holding_slug,
            company_id,
        }) => Some(format!("{holding_slug} · company {company_id}")),
        Some(WorkCurrent::Branch {
            holding_slug,
            company_id,
            branch_id,
        }) => Some(format!(
            "{holding_slug} · company {company_id} · branch {branch_id}"
        )),
        Some(WorkCurrent::Department {
            holding_slug,
            company_id,
            branch_id,
            department_id,
        }) => Some(match branch_id {
            Some(branch) => format!(
                "{holding_slug} · company {company_id} · branch {branch} · department {department_id}"
            ),
            None => format!(
                "{holding_slug} · company {company_id} · department {department_id}"
            ),
        }),
    }
}

pub fn work_selected_line(context: &WorkContext) -> String {
    match &context.assignment_id {
        Some(id) => format!("Selected role {id} · revision {}.", context.revision),
        None => "No role is selected for this workspace yet.".to_owned(),
    }
}

pub fn work_role_href(from: &str) -> Option<String> {
    quick_from_ok(QuickArea::WorkRole, Some(from))
        .then(|| format!("/work-role?from={}", erpx_client::wire::escape(from)))
}

pub fn work_role_link(context: &WorkContext) -> Option<String> {
    if context.status == "forbidden" {
        return None;
    }
    let required = context.status == "role-required"
        || context
            .problem
            .as_ref()
            .is_some_and(|problem| problem.code == "WORK_ROLE_REQUIRED");
    if required {
        work_role_href(&context.from)
    } else {
        None
    }
}

pub fn work_assignment_row(assignment: &WorkAssignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: assignment.role.clone(),
        sub: join_bits(&[
            assignment.company_id.as_deref().unwrap_or("Platform"),
            &assignment.scope_kind,
            assignment.scope_node_id.as_deref().unwrap_or(""),
        ]),
        amount: assignment.id.clone(),
    }
}

pub fn work_assignment_rows(assignments: &[WorkAssignment]) -> Vec<Row> {
    assignments.iter().map(work_assignment_row).collect()
}

pub fn work_choice_rows(choices: &[WorkChoice]) -> Vec<Row> {
    let mut rows = Vec::new();
    for choice in choices {
        match choice {
            WorkChoice::Platform {
                label,
                destination,
            } => rows.push(Row {
                id: destination.clone(),
                title: label.clone(),
                sub: "Platform".to_owned(),
                amount: destination.clone(),
            }),
            WorkChoice::Holding {
                holding_slug,
                label,
                companies,
            } => {
                if companies.is_empty() {
                    rows.push(Row {
                        id: holding_slug.clone(),
                        title: label.clone(),
                        sub: holding_slug.clone(),
                        amount: "0 companies".to_owned(),
                    });
                }
                for company in companies {
                    let mut parts = vec![holding_slug.as_str()];
                    for branch in &company.branches {
                        parts.push(&branch.label);
                    }
                    for department in &company.departments {
                        parts.push(&department.label);
                    }
                    rows.push(Row {
                        id: format!("{holding_slug}:{}", company.id),
                        title: format!("{label} — {}", company.label),
                        sub: parts.join(" · "),
                        amount: company
                            .destination
                            .clone()
                            .unwrap_or_else(|| holding_slug.clone()),
                    });
                }
            }
        }
    }
    rows
}

pub fn visible_decisions(assignment: &Assignment) -> Vec<&Decision> {
    assignment
        .decisions
        .iter()
        .filter(|decision| decision.result != "unavailable")
        .collect()
}

pub fn decision_line(decision: &Decision) -> String {
    let mut line = format!("{}: {}.", decision.permission, decision.result);
    let reasons = decision.reasons.join(" ");
    if !reasons.trim().is_empty() {
        line = format!("{line} {reasons}");
    }
    let conditions = decision.conditions.join("; ");
    if !conditions.trim().is_empty() {
        line = format!("{line} {conditions}");
    }
    line
}

pub fn workspace_row(workspace: &SwitcherWorkspace) -> Row {
    Row {
        id: workspace.key.clone(),
        title: workspace.label.clone(),
        sub: join_bits(&[
            &workspace.kind,
            &workspace.holding,
            &workspace.company,
            &workspace.workspace,
            workspace.branch.as_deref().unwrap_or(""),
            &workspace.product_id,
        ]),
        amount: workspace.target.clone(),
    }
}

fn path_segment_ok(part: &str) -> bool {
    let mut current = part.to_owned();
    while current.contains('%') {
        let bytes = current.as_bytes();
        let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%' {
                if index + 2 >= bytes.len() {
                    return false;
                }
                let Some(byte) = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .ok()
                    .and_then(|text| u8::from_str_radix(text, 16).ok())
                else {
                    return false;
                };
                decoded.push(byte);
                index += 3;
            } else {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
        let Ok(text) = String::from_utf8(decoded) else {
            return false;
        };
        if text == "." || text == ".." || text.contains('/') || text.contains('\\') {
            return false;
        }
        current = text;
    }
    current != "." && current != ".." && !current.contains('/') && !current.contains('\\')
}

pub fn organization_links(workspaces: &[SwitcherWorkspace]) -> Vec<Row> {
    let mut links: Vec<Row> = Vec::new();
    for workspace in workspaces {
        let target = workspace.target.as_str();
        if !valid_return_path(target) {
            continue;
        }
        let head = target.split('?').next().unwrap_or(target);
        let head = head.split('#').next().unwrap_or(head);
        let mut parts = head.split('/');
        if parts.next() != Some("") || parts.next() != Some("holdings") {
            continue;
        }
        let Some(slug) = parts.next() else {
            continue;
        };
        if slug.is_empty()
            || !slug
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            || !head.split('/').all(path_segment_ok)
        {
            continue;
        }
        if links.iter().any(|link| link.id == slug) {
            continue;
        }
        links.push(Row {
            id: slug.to_owned(),
            title: workspace.holding.clone(),
            sub: join_bits(&[&workspace.company, &workspace.workspace]),
            amount: target.to_owned(),
        });
    }
    links
}

pub fn role_row(role: &SwitcherRole) -> Row {
    Row {
        id: role.id.clone(),
        title: role.label.clone(),
        sub: if role.selected {
            "Selected".to_owned()
        } else {
            "Available".to_owned()
        },
        amount: role.version.line(),
    }
}

pub fn provider_row(provider: &ProviderContext, choice: &ProviderChoice) -> Row {
    Row {
        id: choice.id.clone(),
        title: choice.label.clone(),
        sub: if choice.id == provider.selected_id {
            "Selected".to_owned()
        } else {
            "Available".to_owned()
        },
        amount: choice.version.clone(),
    }
}

pub fn provider_selection(provider: &ProviderContext, choice: &ProviderChoice) -> RoleSelection {
    RoleSelection {
        workspace_key: "provider".to_owned(),
        assignment_id: choice.id.clone(),
        revision: provider.revision,
        version: RoleVersion::Text(choice.version.clone()),
        account_key: provider.account_key.clone(),
        key: String::new(),
    }
}

pub fn role_selected_line(selected: &RoleSelected) -> String {
    match &selected.href {
        Some(href) => format!("Role selected. Continue: {href}"),
        None => "Role selected. Return to your workspace to continue.".to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuickItem {
    pub id: &'static str,
    pub title: &'static str,
    pub desc: Option<&'static str>,
    pub href: &'static str,
}

pub fn quick_items(area: QuickArea, has_workspace: bool, has_roles: bool) -> Vec<QuickItem> {
    match area {
        QuickArea::MyAccess => {
            let mut items = vec![
                QuickItem {
                    id: "roles",
                    title: "Roles & permissions",
                    desc: Some("Review your current assignments"),
                    href: "/my-access?widget=account-roles",
                },
                QuickItem {
                    id: "security",
                    title: "Account security",
                    desc: Some("Authenticator and sessions"),
                    href: "/security",
                },
            ];
            if has_workspace {
                items.push(QuickItem {
                    id: "workspace",
                    title: "Open workspace",
                    desc: None,
                    href: "/",
                });
            }
            items
        }
        QuickArea::Security => {
            let mut items = vec![
                QuickItem {
                    id: "authenticator",
                    title: "Authenticator & sessions",
                    desc: Some("Manage sign-in protection"),
                    href: "/security?widget=account-security-controls",
                },
                QuickItem {
                    id: "access",
                    title: "My access",
                    desc: Some("Roles and permissions"),
                    href: "/my-access",
                },
            ];
            if has_workspace {
                items.push(QuickItem {
                    id: "workspace",
                    title: "Open workspace",
                    desc: None,
                    href: "/",
                });
            }
            items
        }
        QuickArea::WorkRole => {
            let mut items = Vec::new();
            if has_roles {
                items.push(QuickItem {
                    id: "choose-role",
                    title: "Choose a role",
                    desc: Some("Select an active work assignment"),
                    href: "#role-picker",
                });
            }
            if has_workspace {
                items.push(QuickItem {
                    id: "workspaces",
                    title: "Available workspaces",
                    desc: None,
                    href: "#available-workspaces",
                });
            }
            items.push(QuickItem {
                id: "access",
                title: "My access",
                desc: Some("Review your assignments"),
                href: "/my-access",
            });
            items.push(QuickItem {
                id: "security",
                title: "Account security",
                desc: None,
                href: "/security",
            });
            items
        }
    }
}

pub fn quick_pins(pref: &QuickAccess) -> Vec<String> {
    pref.pinned_ids.clone().unwrap_or_default()
}

pub fn quick_row(item: &QuickItem) -> Row {
    Row {
        id: item.id.to_owned(),
        title: item.title.to_owned(),
        sub: item.desc.unwrap_or(item.href).to_owned(),
        amount: item.href.to_owned(),
    }
}

pub fn toggle_pin(selected: &[String], pin: &str) -> Vec<String> {
    let mut next = selected.to_vec();
    if let Some(pos) = next.iter().position(|seen| seen == pin) {
        next.remove(pos);
    } else if next.len() < 6 {
        next.push(pin.to_owned());
    }
    next
}

pub fn quick_issue(pins: &[String], items: &[QuickItem]) -> Option<String> {
    if pins.len() > 6 {
        return Some("Choose at most 6 shortcuts.".to_owned());
    }
    let mut seen: Vec<&String> = Vec::with_capacity(pins.len());
    for pin in pins {
        let length = pin.encode_utf16().count();
        if length == 0
            || length > 200
            || seen.contains(&pin)
            || !items.iter().any(|item| item.id == pin.as_str())
        {
            return Some("Review your selected shortcuts.".to_owned());
        }
        seen.push(pin);
    }
    None
}

pub fn quick_dirty(saved: &[String], selected: &[String]) -> bool {
    saved != selected
}

pub fn quick_saved_line(pref: &QuickAccess) -> String {
    format!("Shortcuts saved. Version {}.", pref.version)
}

fn time_zone_ok(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 80 {
        return false;
    }
    let chars_ok = value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-' | b'+' | b'.')
    });
    (value == "UTC" || value.contains('/')) && chars_ok
}

pub fn time_issue(mode: &str, time_zone: Option<&str>, hour_cycle: &str) -> Option<String> {
    if !matches!(mode, "system" | "manual") || !matches!(hour_cycle, "h12" | "h23") {
        return Some("Review your time settings.".to_owned());
    }
    let zone_msg = "Choose a valid IANA timezone for Manual mode.".to_owned();
    match mode {
        "system" => time_zone.is_some().then_some(zone_msg),
        _ => match time_zone {
            Some(zone) if time_zone_ok(zone) => None,
            _ => Some(zone_msg),
        },
    }
}

pub fn time_saved_line(preference: &TimePreference) -> String {
    format!("Time settings saved. Version {}.", preference.version)
}

pub fn first_admin_created_line(created: &CreatedFirstAdmin) -> String {
    format!(
        "First administrator created for assignment {}.",
        created.assignment_id
    )
}

fn email_ok(email: &str) -> bool {
    if !email.is_ascii() {
        return false;
    }
    let value = email.trim().to_lowercase();
    let mut pieces = value.split('@');
    let local = pieces.next().unwrap_or_default();
    let domain = pieces.next().unwrap_or_default();
    if value.len() > 320
        || local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || !domain.contains('.')
        || pieces.next().is_some()
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let local_allowed =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'+' | b'-');
    let local_valid = local
        .split('.')
        .all(|piece| !piece.is_empty() && piece.bytes().all(local_allowed))
        && local
            .as_bytes()
            .last()
            .is_some_and(|byte| local_allowed(*byte) && *byte != b'\'');
    let mut labels = domain.rsplit('.');
    let top = labels.next().unwrap_or_default();
    let tail = labels.collect::<Vec<_>>();
    local_valid
        && top.len() >= 2
        && top.bytes().all(|byte| byte.is_ascii_alphabetic())
        && !tail.is_empty()
        && tail.iter().all(|label| {
            !label.is_empty()
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

pub fn first_admin_issue(name: &str, email: &str, password: &str, confirm: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control)
    {
        return Some("Enter a name of at most 100 characters.".to_owned());
    }
    if !email_ok(email) {
        return Some("Enter a valid email address.".to_owned());
    }
    if password != confirm {
        return Some("Passwords must match.".to_owned());
    }
    if password.encode_utf16().count() < 12 {
        return Some("Use at least 12 characters.".to_owned());
    }
    if password.encode_utf16().count() > 128 {
        return Some("Use a password of at most 128 characters.".to_owned());
    }
    None
}

pub fn email_issue(email: &str) -> Option<String> {
    if email_ok(email) {
        None
    } else {
        Some("Enter a valid email address.".to_owned())
    }
}

pub fn reset_token_ok(token: &str) -> bool {
    token.len() == 64
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn join_issue(holding: &str, token: &str) -> Option<String> {
    let holding_ok = (1..=50).contains(&holding.encode_utf16().count());
    let token_ok = token.encode_utf16().count() == 64;
    if holding_ok && token_ok {
        None
    } else {
        Some("Open the current invitation link.".to_owned())
    }
}

pub fn reset_link_sent_line() -> String {
    "Check your email for the next step.".to_owned()
}

pub fn verification_sent_line() -> String {
    "Check your email for the next step.".to_owned()
}

pub fn password_changed_line() -> String {
    "Password changed. You can sign in.".to_owned()
}

pub fn joined_line() -> String {
    "Joined this company. Open your workspace to continue.".to_owned()
}

pub fn reset_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => {
            "This link expired, was replaced or was already used. Request a new link.".to_owned()
        }
        other => error_line(other),
    }
}

pub fn forgot_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => {
            "This request was declined. Check your details and try again.".to_owned()
        }
        other => error_line(other),
    }
}

pub fn forgot_clears_attempt(error: &AccountError) -> bool {
    !retryable(error) || matches!(error, AccountError::Unauthorized)
}

pub fn signup_issue(
    name: &str,
    email: &str,
    password: &str,
    confirm: &str,
    invitation_token: &str,
) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control)
    {
        return Some("Enter a name of at most 100 characters.".to_owned());
    }
    if let Some(message) = email_issue(email) {
        return Some(message);
    }
    if let Some(message) = password_issue(false, password, confirm) {
        return Some(message);
    }
    if !reset_token_ok(invitation_token) {
        return Some("Enter the invitation code from your invitation email.".to_owned());
    }
    None
}

pub fn signup_sent_line() -> String {
    "Check your email for the next step.".to_owned()
}

pub fn signup_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => {
            "Use a current approved invitation to create an Account.".to_owned()
        }
        other => error_line(other),
    }
}

pub fn change_password_issue(current: &str, new_password: &str, confirm: &str) -> Option<String> {
    if current.is_empty() || current.encode_utf16().count() > 128 || current.len() > 4096 {
        return Some("Enter your current password.".to_owned());
    }
    password_issue(false, new_password, confirm)
}

pub fn password_change_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => "Check your current password, or sign in again.".to_owned(),
        other => error_line(other),
    }
}

pub fn verify_password_issue(password: &str) -> Option<String> {
    if password.encode_utf16().count() > 128 {
        return Some("Use a password of at most 128 characters.".to_owned());
    }
    if password.is_empty() || password.len() > 4096 {
        return Some("Enter your password.".to_owned());
    }
    None
}

pub fn password_verified_line(_receipt: &SessionReceipt) -> String {
    "Password confirmed.".to_owned()
}

pub fn verify_password_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => "Check your password, or sign in again.".to_owned(),
        other => error_line(other),
    }
}

pub fn sign_in_issue(email: &str, password: &str) -> Option<String> {
    if let Some(message) = email_issue(email) {
        return Some(message);
    }
    if password.encode_utf16().count() > 128 {
        return Some("Use a password of at most 128 characters.".to_owned());
    }
    if password.is_empty() || password.len() > 4096 {
        return Some("Enter your password.".to_owned());
    }
    None
}

pub fn sign_in_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => {
            "Check your email, password or approved Directory sign-in.".to_owned()
        }
        other => error_line(other),
    }
}

pub fn signed_in_line(user: &SignedUser) -> String {
    format!("Signed in as {}.", user.name)
}

pub fn directory_mode_available(mode: &str) -> bool {
    mode == "ldaps"
}

pub fn directory_unavailable_line() -> String {
    "Corporate single sign-on is unavailable here. Sign in with your email instead.".to_owned()
}

fn directory_connection_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    let shaped = bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    });
    if !shaped {
        return false;
    }
    value.eq_ignore_ascii_case("00000000-0000-0000-0000-000000000000")
        || value == "ffffffff-ffff-ffff-ffff-ffffffffffff"
        || (matches!(bytes[14], b'1'..=b'8')
            && matches!(bytes[19], b'8' | b'9' | b'a' | b'A' | b'b' | b'B'))
}

pub fn directory_issue(connection_id: &str, username: &str, password: &str) -> Option<String> {
    if !directory_connection_ok(connection_id) {
        return Some("Choose an approved directory connection.".to_owned());
    }
    if username.is_empty() || username.encode_utf16().count() > 200 {
        return Some("Enter your directory credentials.".to_owned());
    }
    if password.is_empty() || password.encode_utf16().count() > 1024 {
        return Some("Enter your directory credentials.".to_owned());
    }
    None
}

pub fn directory_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => {
            "Directory sign-in failed. Check your credentials and approved access.".to_owned()
        }
        other => error_line(other),
    }
}

pub fn directory_signed_line() -> String {
    "Signed in with your directory account.".to_owned()
}

pub fn continue_href(next: Option<&str>) -> String {
    match next {
        Some(value) if valid_return_path(value) => value.to_owned(),
        _ => "/".to_owned(),
    }
}

pub fn continue_label(href: &str) -> &'static str {
    if href == "/" {
        "Open workspace"
    } else {
        "Continue"
    }
}

pub fn sso_authorize_href(transaction: &str, state: &str, challenge: &str) -> Option<String> {
    let transaction_ok = transaction.chars().count() == 36
        && transaction
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-'));
    let state_ok = state.chars().count() == 43
        && state
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    let challenge_ok = challenge.chars().count() == 43
        && challenge
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if transaction_ok && state_ok && challenge_ok {
        Some(format!(
            "/sso/authorize?transaction={transaction}&state={state}&challenge={challenge}"
        ))
    } else {
        None
    }
}

pub fn sso_login_href(transaction: &str, state: &str, challenge: &str) -> Option<String> {
    sso_authorize_href(transaction, state, challenge)?;
    Some(format!(
        "/login?sso={transaction}&state={state}&challenge={challenge}"
    ))
}

pub fn sso_expired_line() -> String {
    "This sign-in link expired or could not be verified. Start again from your Holding."
        .to_owned()
}

pub fn sso_sign_in_line() -> String {
    "Sign in with your Account, then continue to your workspace.".to_owned()
}

pub fn sso_continue_line(info: &SessionInfo) -> String {
    format!(
        "Signed in as {} ({}). Continue to open your workspace.",
        info.name, info.email
    )
}

pub fn verify_link_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => {
            "This link expired, was replaced or was already used. Request a new link.".to_owned()
        }
        other => error_line(other),
    }
}

pub fn onboarding_issue(company_name: &str, branch_name: &str, slug: &str) -> Option<String> {
    let name_ok = |value: &str| {
        let trimmed = value.trim();
        (2..=100).contains(&trimmed.chars().count())
            && !trimmed.chars().any(char::is_control)
            && value.chars().count() <= 4096
    };
    let slug_bytes = slug.as_bytes();
    let slug_ok = (3..=40).contains(&slug_bytes.len())
        && slug_bytes
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && slug_bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-');
    if !name_ok(company_name) || !name_ok(branch_name) || !slug_ok {
        return Some("Provide a company name, branch name and company URL.".to_owned());
    }
    None
}

pub fn onboarding_input(company_name: &str, branch_name: &str, slug: &str) -> OnboardingInput {
    OnboardingInput {
        company_name: company_name.trim().to_owned(),
        branch_name: branch_name.trim().to_owned(),
        slug: slug.to_owned(),
    }
}

pub fn onboarding_slot_slug_ok(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

pub fn onboarding_active_href(slot: &OnboardingSlot) -> Option<String> {
    if slot.state != "active" || !onboarding_slot_slug_ok(&slot.slug) {
        return None;
    }
    let href = format!("/holdings/{}/home", slot.slug);
    (valid_return_path(&href) && work_from_ok(&href)).then_some(href)
}

pub fn onboarding_submit_href(href: &str, slug: &str) -> Option<String> {
    if href != format!("/holdings/{slug}/home") {
        return None;
    }
    (valid_return_path(href) && work_from_ok(href)).then_some(href.to_owned())
}

pub fn onboarding_login_href() -> &'static str {
    "/login?next=%2Fonboarding"
}

pub fn onboarding_intro_line() -> String {
    "Start with your company and first branch, then invite your team. Your workspace starts empty."
        .to_owned()
}

pub fn onboarding_unverified_line() -> String {
    "Open the verification link in your email before continuing.".to_owned()
}

pub fn onboarding_unavailable_line() -> String {
    "Company onboarding is temporarily unavailable. Try again shortly.".to_owned()
}

pub fn onboarding_closed_line() -> String {
    "Public registration is closed.".to_owned()
}

pub fn onboarding_waitlist_line() -> String {
    "The first 20 company spaces are full. You are on the waiting list.".to_owned()
}

pub fn onboarding_unknown_line() -> String {
    "Your workspace status could not be confirmed. Refresh and try again.".to_owned()
}

pub fn onboarding_verified(
    session: &Option<Result<Option<SessionInfo>, AccountError>>,
) -> bool {
    matches!(session, Some(Ok(Some(info))) if !info.user_id.is_empty() && info.email_verified)
}

fn head(title: &str) -> Element {
    rsx! {
        header { class: "acc-head",
            p { class: "acc-eyebrow", "Account" }
            h1 { class: "acc-title", "{title}" }
        }
    }
}

fn fail_block(error: &AccountError, retry: Callback<()>) -> Element {
    let line = error_line(error);
    rsx! {
        div { class: "acc-load-error",
            p { class: "acc-error", role: "alert", "{line}" }
            if retryable(error) {
                div { class: "acc-tools",
                    button {
                        class: "acc-btn",
                        onclick: move |_| retry.call(()),
                        "Retry"
                    }
                }
            }
        }
    }
}

fn field(label: &str, value: &str) -> Element {
    rsx! {
        div { class: "acc-field",
            dt { "{label}" }
            dd { "{value}" }
        }
    }
}

fn invitation_block(invitation: &Invitation) -> Element {
    let existing = if invitation.existing_account {
        "Existing account"
    } else {
        "New account"
    };
    rsx! {
        p { class: "acc-muted", "{invitation.name} · {invitation.email}" }
        p { "{existing}" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileSaveAttempt {
    input: ProfileSave,
}

#[allow(non_snake_case)]
pub fn ProfileRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let profile = use_resource(move || {
        async move {
            let p = live.read().clone();
            let result = p.get_profile().await;
            (p, result)
        }
    });
    let security_res = use_resource(move || {
        async move {
            let p = live.read().clone();
            let result = p.get_security().await;
            (p, result)
        }
    });
    let session_res = use_resource(move || {
        async move {
            let p = live.read().clone();
            let result = p.get_current_session().await;
            (p, result)
        }
    });
    let attempt = use_signal(|| None::<ProfileSaveAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let draft_name = use_signal(String::new);
    let draft_language = use_signal(String::new);
    let draft_appearance = use_signal(String::new);
    let dirty = use_signal(|| false);
    let save_write = use_resource(move || {
        async move {
            let p = live.read().clone();
            let outcome = match attempt.read().clone() {
                Some(current) => {
                    Some((current.input.clone(), p.save_profile(&current.input).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        if attempt.read().is_some() || dirty.read().clone() {
            return;
        }
        let live_port = live.read().clone();
        let got = profile.read();
        let shown = (*got)
            .as_ref()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live_port))
            .map(|pair| &pair.1);
        if let View::Ready(current) = view(shown) {
            if draft_name.read().clone() != current.name {
                let mut n = draft_name;
                n.set(current.name.clone());
            }
            if draft_language.read().clone() != current.language {
                let mut l = draft_language;
                l.set(current.language.clone());
            }
            if draft_appearance.read().clone() != current.appearance {
                let mut a = draft_appearance;
                a.set(current.appearance.clone());
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*save_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came, result)))) = outcome else {
            return;
        };
        if came != current.input {
            return;
        }
        match result {
            Ok(saved) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(profile_saved_line(&saved)));
                let mut f = failed;
                f.set(None);
                let mut d = dirty;
                d.set(false);
                let mut r = profile;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut r = profile;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
        let mut dn = draft_name;
        dn.set(String::new());
        let mut dl = draft_language;
        dl.set(String::new());
        let mut da = draft_appearance;
        da.set(String::new());
        let mut d = dirty;
        d.set(false);
        let mut r = profile;
        r.restart();
        let mut s = security_res;
        s.restart();
        let mut h = session_res;
        h.restart();
        let mut w = save_write;
        w.restart();
    }
    let got = profile.read();
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let dirty_now = dirty.read().clone();
    let retry_write = Callback::new(move |_: ()| {
        let mut w = save_write;
        w.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = profile;
        r.restart();
    });
    let retry_home = Callback::new(move |_: ()| {
        let mut s = session_res;
        s.restart();
        let mut r = profile;
        r.restart();
    });
    let locked = busy || held;
    let security_now = (*security_res.read())
        .clone()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port))
        .map(|pair| pair.1);
    let session_now = (*session_res.read())
        .clone()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port))
        .map(|pair| pair.1);
    let account_key_now = match (&security_now, &session_now) {
        (Some(Ok(security)), Some(Ok(Some(_))))
            if security.account_key.len() == 64
                && security
                    .account_key
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) =>
        {
            Some(security.account_key.clone())
        }
        _ => None,
    };
    let key_blocked_line = match &security_now {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("My profile")}
            section { class: "acc-card", aria_label: "Account profile",
                if let Some(line) = home_denied_line(&session_now) {
                    p { class: "acc-error", role: "alert", "{line}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn", href: "/login?next=%2Fmy-profile", "Sign in to continue" }
                        if matches!(session_now, Some(Err(_))) {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_home.call(()),
                                "Retry"
                            }
                        }
                    }
                } else if !home_allows(&session_now) {
                    p { class: "acc-muted", "Loading…" }
                } else {
                    match live_view(&*got, &port) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(current) => {
                        let version = current.version.to_string();
                        let baseline_name = current.name.clone();
                        let baseline_version = current.version;
                        let eff_name = if dirty_now {
                            draft_name.read().clone()
                        } else {
                            baseline_name.clone()
                        };
                        let eff_language = if dirty_now {
                            draft_language.read().clone()
                        } else {
                            current.language.clone()
                        };
                        let eff_appearance = if dirty_now {
                            draft_appearance.read().clone()
                        } else {
                            current.appearance.clone()
                        };
                        let submit = {
                            let account_key = account_key_now.clone();
                            let submit_language = eff_language.clone();
                            let submit_appearance = eff_appearance.clone();
                            Callback::new(move |_: ()| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                let Some(account_key) = account_key.clone() else {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Unauthorized));
                                    return;
                                };
                                let name = if dirty.read().clone() {
                                    draft_name.read().clone()
                                } else {
                                    baseline_name.clone()
                                };
                                let language = if dirty.read().clone() {
                                    draft_language.read().clone()
                                } else {
                                    submit_language.clone()
                                };
                                let appearance = if dirty.read().clone() {
                                    draft_appearance.read().clone()
                                } else {
                                    submit_appearance.clone()
                                };
                                if let Some(message) = profile_issue(&name, &language, &appearance) {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Invalid(message)));
                                    return;
                                }
                                let Some(key) = mint_key(
                                    "account-profile-save",
                                    &[
                                        &account_key,
                                        &name,
                                        &language,
                                        &appearance,
                                        &baseline_name,
                                        &baseline_version.to_string(),
                                    ],
                                ) else {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Unavailable(
                                        SECURE_KEY_TEXT.to_owned(),
                                    )));
                                    return;
                                };
                                let mut a = attempt;
                                a.set(Some(ProfileSaveAttempt {
                                    input: ProfileSave {
                                        account_key: account_key.clone(),
                                        name,
                                        expected_name: baseline_name.clone(),
                                        language,
                                        appearance,
                                        expected_version: baseline_version,
                                        key,
                                    },
                                }));
                                let mut f = failed;
                                f.set(None);
                                let mut n = notice;
                                n.set(None);
                            })
                        };
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Email", &current.email)}
                                {field("Preferences version", &version)}
                            }
                            label { class: "acc-label", r#for: "acc-profile-name", "Name" }
                            input {
                                id: "acc-profile-name",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "name",
                                maxlength: "160",
                                required: true,
                                disabled: locked,
                                value: "{eff_name}",
                                aria_label: "Name",
                                oninput: move |e| {
                                    let mut n = draft_name;
                                    n.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                onkeydown: move |e| {
                                    if e.key() == Key::Named(NamedKey::Enter)
                                        && dirty.read().clone()
                                    {
                                        e.prevent_default();
                                        submit.call(());
                                    }
                                },
                            }
                            label { class: "acc-label", r#for: "acc-profile-language", "Language" }
                            select {
                                id: "acc-profile-language",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Language",
                                onchange: move |e| {
                                    let mut l = draft_language;
                                    l.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "en", selected: eff_language == "en", "en" }
                                option { value: "th", selected: eff_language == "th", "th" }
                            }
                            label { class: "acc-label", r#for: "acc-profile-appearance", "Appearance" }
                            select {
                                id: "acc-profile-appearance",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Appearance",
                                onchange: move |e| {
                                    let mut a = draft_appearance;
                                    a.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "system", selected: eff_appearance == "system", "system" }
                                option { value: "light", selected: eff_appearance == "light", "light" }
                                option { value: "dark", selected: eff_appearance == "dark", "dark" }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: locked || !dirty_now || account_key_now.is_none(),
                                    onclick: move |_| submit.call(()),
                                    "Save profile"
                                }
                                if held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| retry_write.call(()),
                                        "Retry original profile save"
                                    }
                                }
                            }
                            if let Some(line) = &key_blocked_line {
                                p { class: "acc-error", role: "alert", "{line}" }
                            }
                            if busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                        }
                        }
                    }
                }
            }
            {OrganizationsRecord(port.clone())}
        }
    }
}

#[allow(non_snake_case)]
pub fn OrganizationsRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let orgs = use_resource(move || {
        async move {
            let p = live.read().clone();
            let result = p.get_switcher_context(None).await;
            (p, result)
        }
    });
    let session_res = use_resource(move || {
        async move {
            let p = live.read().clone();
            let result = p.get_current_session().await;
            (p, result)
        }
    });
    let mut work_query = use_signal(|| None::<WorkContextQuery>);
    let work = use_resource(move || {
        let p = live.read().clone();
        let query = work_query.read().clone();
        async move {
            let result = match &query {
                Some(query) => p.get_work_context(query).await,
                None => Err(AccountError::Invalid(
                    "Use the current workspace page.".to_owned(),
                )),
            };
            (p, query, result)
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = orgs;
        r.restart();
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut r = orgs;
        r.restart();
        let mut s = session_res;
        s.restart();
        let mut w = work;
        w.restart();
    }
    let session_now = (*session_res.read())
        .clone()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port))
        .map(|pair| pair.1);
    let org_now = (*orgs.read())
        .clone()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port))
        .map(|pair| pair.1);
    let no_links = matches!(
        &org_now,
        Some(Ok(ctx)) if organization_links(&ctx.workspaces).is_empty()
    );
    let query = home_manage_query(&session_now, no_links);
    if work_query.read().clone() != query {
        let mut w = work_query;
        w.set(query);
    }
    let work_now = (*work.read())
        .clone()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == *work_query.read())
        .map(|pair| pair.2);
    if !home_allows(&session_now) {
        return rsx! {};
    }
    let got = orgs.read();
    match live_view(&*got, &port) {
        View::Wait => rsx! {},
        View::Fail(error) => rsx! {
            section { class: "acc-card", aria_label: "Your organizations",
                {fail_block(error, retry)}
            }
        },
        View::Ready(ctx) => {
            let links = organization_links(&ctx.workspaces);
            if links.is_empty() && home_allows(&session_now) {
                if let Some(href) = home_manage_href(&session_now, true, &work_now) {
                    rsx! {
                        section { class: "acc-card", aria_label: "No workspace yet",
                            h2 { class: "acc-title", "No workspace yet" }
                            p { class: "acc-muted", "{home_no_workspace_line()}" }
                            div { class: "acc-tools",
                                a { class: "acc-btn", href: "{href}", "Manage ERPX" }
                            }
                        }
                    }
                } else if work_now.is_none() {
                    rsx! {
                        section { class: "acc-card", aria_label: "No workspace yet",
                            p { class: "acc-muted", "Loading…" }
                        }
                    }
                } else if let Some(href) = home_onboarding_href(&session_now, true) {
                    rsx! {
                        section { class: "acc-card", aria_label: "No workspace yet",
                            h2 { class: "acc-title", "No workspace yet" }
                            p { class: "acc-muted", "{home_no_workspace_line()}" }
                            div { class: "acc-tools",
                                a { class: "acc-btn", href: "{href}", "Set up your company" }
                            }
                        }
                    }
                } else {
                    rsx! {}
                }
            } else {
                rsx! {
                    section { class: "acc-card", aria_label: "Your organizations",
                        h2 { class: "acc-title", "Your organizations" }
                        nav { class: "acc-rows", aria_label: "Choose an organization",
                            for link in links {
                                div { class: "acc-row", key: "{link.id}",
                                    a { class: "acc-row-title", href: "{link.amount}", "{link.title}" }
                                    span { class: "acc-row-sub", "{link.sub}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TimeSaveAttempt {
    input: TimePreferenceSave,
}

#[allow(non_snake_case)]
pub fn TimePreferenceRecord(port: Arc<dyn AccountPort>, user_id: String) -> Element {
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| user_id.clone());
    let preference = use_resource(move || {
        let p = live.read().clone();
        let u = want.read().clone();
        async move {
            let result = p.get_time_preference(&u).await;
            (p, u, result)
        }
    });
    let attempt = use_signal(|| None::<TimeSaveAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let draft_mode = use_signal(String::new);
    let draft_zone = use_signal(String::new);
    let draft_hour = use_signal(String::new);
    let dirty = use_signal(|| false);
    let save_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.clone(),
                    p.save_time_preference(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        if attempt.read().is_some() || dirty.read().clone() {
            return;
        }
        let live_port = live.read().clone();
        let got = preference.read();
        let shown = (*got)
            .as_ref()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live_port) && pair.1 == *want.read())
            .map(|pair| &pair.2);
        if let View::Ready(current) = view(shown) {
            if draft_mode.read().clone() != current.mode {
                let mut m = draft_mode;
                m.set(current.mode.clone());
            }
            let zone = current.time_zone.clone().unwrap_or_default();
            if draft_zone.read().clone() != zone {
                let mut z = draft_zone;
                z.set(zone);
            }
            if draft_hour.read().clone() != current.hour_cycle {
                let mut h = draft_hour;
                h.set(current.hour_cycle.clone());
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*save_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came, result)))) = outcome else {
            return;
        };
        if came != current.input {
            return;
        }
        match result {
            Ok(saved) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(time_saved_line(&saved)));
                let mut f = failed;
                f.set(None);
                let mut d = dirty;
                d.set(false);
                let mut r = preference;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut r = preference;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if want.read().clone() != user_id || !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut w = want;
        w.set(user_id.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
        let mut m = draft_mode;
        m.set(String::new());
        let mut z = draft_zone;
        z.set(String::new());
        let mut h = draft_hour;
        h.set(String::new());
        let mut d = dirty;
        d.set(false);
    }
    let got = preference.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == *want.read())
        .map(|pair| &pair.2);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let dirty_now = dirty.read().clone();
    let retry_write = Callback::new(move |_: ()| {
        let mut w = save_write;
        w.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = preference;
        r.restart();
    });
    let locked = busy || held;
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Time settings")}
            section { class: "acc-card", aria_label: "Time settings",
                match view(shown) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(current) => {
                        let version = current.version.to_string();
                        let baseline_mode = current.mode.clone();
                        let baseline_zone = current.time_zone.clone().unwrap_or_default();
                        let baseline_hour = current.hour_cycle.clone();
                        let baseline_version = current.version;
                        let eff_mode = if dirty_now {
                            draft_mode.read().clone()
                        } else {
                            baseline_mode.clone()
                        };
                        let eff_zone = if dirty_now {
                            draft_zone.read().clone()
                        } else {
                            baseline_zone.clone()
                        };
                        let eff_hour = if dirty_now {
                            draft_hour.read().clone()
                        } else {
                            baseline_hour.clone()
                        };
                        let submit = {
                            let submit_user = user_id.clone();
                            let submit_mode = eff_mode.clone();
                            let submit_zone = eff_zone.clone();
                            let submit_hour = eff_hour.clone();
                            Callback::new(move |_: ()| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                let mode = if dirty.read().clone() {
                                    draft_mode.read().clone()
                                } else {
                                    submit_mode.clone()
                                };
                                let zone_text = if dirty.read().clone() {
                                    draft_zone.read().clone()
                                } else {
                                    submit_zone.clone()
                                };
                                let hour = if dirty.read().clone() {
                                    draft_hour.read().clone()
                                } else {
                                    submit_hour.clone()
                                };
                                let zone_opt = if mode == "manual" {
                                    Some(zone_text)
                                } else {
                                    None
                                };
                                if let Some(message) =
                                    time_issue(&mode, zone_opt.as_deref(), &hour)
                                {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Invalid(message)));
                                    return;
                                }
                                let Some(key) = mint_key(
                                    "account-time-preference",
                                    &[
                                        &submit_user,
                                        &mode,
                                        zone_opt.as_deref().unwrap_or(""),
                                        &hour,
                                        &baseline_version.to_string(),
                                    ],
                                ) else {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Unavailable(
                                        SECURE_KEY_TEXT.to_owned(),
                                    )));
                                    return;
                                };
                                let mut a = attempt;
                                a.set(Some(TimeSaveAttempt {
                                    input: TimePreferenceSave {
                                        user_id: submit_user.clone(),
                                        mode,
                                        time_zone: zone_opt,
                                        hour_cycle: hour,
                                        expected_version: baseline_version,
                                        key,
                                    },
                                }));
                                let mut f = failed;
                                f.set(None);
                                let mut n = notice;
                                n.set(None);
                            })
                        };
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Time settings version", &version)}
                            }
                            label { class: "acc-label", r#for: "acc-time-mode", "Mode" }
                            select {
                                id: "acc-time-mode",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Mode",
                                onchange: move |e| {
                                    let mut m = draft_mode;
                                    m.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "system", selected: eff_mode == "system", "System" }
                                option { value: "manual", selected: eff_mode == "manual", "Manual" }
                            }
                            label { class: "acc-label", r#for: "acc-time-zone", "Time zone" }
                            input {
                                id: "acc-time-zone",
                                class: "acc-input",
                                r#type: "text",
                                placeholder: "Asia/Bangkok",
                                maxlength: "80",
                                disabled: locked || eff_mode == "system",
                                value: "{eff_zone}",
                                aria_label: "Time zone",
                                oninput: move |e| {
                                    let mut z = draft_zone;
                                    z.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                onkeydown: move |e| {
                                    if e.key() == Key::Named(NamedKey::Enter)
                                        && dirty.read().clone()
                                    {
                                        e.prevent_default();
                                        submit.call(());
                                    }
                                },
                            }
                            label { class: "acc-label", r#for: "acc-time-hour", "Hour cycle" }
                            select {
                                id: "acc-time-hour",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Hour cycle",
                                onchange: move |e| {
                                    let mut h = draft_hour;
                                    h.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "h23", selected: eff_hour == "h23", "24 hour" }
                                option { value: "h12", selected: eff_hour == "h12", "12 hour" }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: locked || !dirty_now,
                                    onclick: move |_| submit.call(()),
                                    "Save time settings"
                                }
                                if held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| retry_write.call(()),
                                        "Retry original time settings save"
                                    }
                                }
                            }
                            if busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RevokeAttempt {
    input: RevokeInput,
}

fn revoke_cb(
    attempt: Signal<Option<RevokeAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    reason: Signal<String>,
    security: &Security,
    family: Option<String>,
) -> Callback<()> {
    let account_key = security.account_key.clone();
    let revision = security.revision.clone();
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let text = reason.read().clone();
        if let Some(message) = reason_issue(&text) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let scope = if family.is_some() {
            RevokeScope::Family
        } else {
            RevokeScope::All
        };
        let Some(key) = mint_key(
            "account-security-revoke",
            &[
                &account_key,
                &revision,
                scope.wire(),
                family.as_deref().unwrap_or(""),
            ],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(RevokeAttempt {
            input: RevokeInput {
                account_key: account_key.clone(),
                expected_revision: revision.clone(),
                scope,
                family: family.clone(),
                reason: text,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MfaEnrollAttempt {
    seq: u32,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MfaVerifyAttempt {
    code: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EmergencyAttempt {
    input: EmergencyInput,
    activate: bool,
}

fn emergency_cb(
    attempt: Signal<Option<EmergencyAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    holding_slug: Option<String>,
    company_id: String,
    reason: String,
    activate: bool,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        if let Some(message) = emergency_issue(&company_id, &reason) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let namespace = if activate {
            "account-emergency-activate"
        } else {
            "account-emergency-revoke"
        };
        let Some(key) = mint_key(
            namespace,
            &[
                holding_slug.as_deref().unwrap_or(""),
                &company_id,
                reason.trim(),
            ],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(EmergencyAttempt {
            input: EmergencyInput {
                holding_slug: holding_slug.clone(),
                company_id: company_id.clone(),
                reason: reason.clone(),
                key,
            },
            activate,
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn SecurityRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let security = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_security().await;
            (p, result)
        }
    });
    let attempt = use_signal(|| None::<RevokeAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let reason = use_signal(String::new);
    let revoke_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.revoke_security(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*revoke_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(revoked) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(revoked_line(&revoked)));
                let mut r = reason;
                r.set(String::new());
                let mut f = failed;
                f.set(None);
                let mut s = security;
                s.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = security;
                    s.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let emergency = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_emergency().await;
            (p, result)
        }
    });
    let enroll_attempt = use_signal(|| None::<MfaEnrollAttempt>);
    let enroll_seq = use_signal(|| 0u32);
    let enroll_failed = use_signal(|| None::<AccountError>);
    let enroll_notice = use_signal(|| None::<String>);
    let secret = use_signal(|| None::<MfaEnrollment>);
    let enroll_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match enroll_attempt.read().clone() {
                Some(current) => {
                    let input = MfaEnrollInput {
                        key: current.key.clone(),
                    };
                    Some((current.seq, p.enroll_mfa(&input).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = enroll_attempt.read().clone() else {
            return;
        };
        let outcome = (*enroll_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_seq, result)))) = outcome else {
            return;
        };
        if came_seq != current.seq {
            return;
        }
        match result {
            Ok(enrolled) => {
                let mut a = enroll_attempt;
                a.set(None);
                let mut s = secret;
                s.set(Some(enrolled.clone()));
                let mut n = enroll_notice;
                n.set(Some(enrolled_line(&enrolled)));
                let mut f = enroll_failed;
                f.set(None);
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = enroll_attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = security;
                    s.restart();
                }
                let mut f = enroll_failed;
                f.set(Some(error));
            }
        }
    });
    let code = use_signal(String::new);
    let verify_attempt = use_signal(|| None::<MfaVerifyAttempt>);
    let verify_failed = use_signal(|| None::<AccountError>);
    let verify_notice = use_signal(|| None::<String>);
    let verify_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match verify_attempt.read().clone() {
                Some(current) => {
                    let input = MfaVerifyInput {
                        code: current.code.clone(),
                        key: current.key.clone(),
                    };
                    Some((current.key.clone(), p.verify_mfa(&input).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = verify_attempt.read().clone() else {
            return;
        };
        let outcome = (*verify_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(verified) => {
                let mut a = verify_attempt;
                a.set(None);
                let mut s = secret;
                s.set(None);
                let mut n = verify_notice;
                n.set(Some(verified_line(&verified)));
                let mut f = verify_failed;
                f.set(None);
                let mut sec = security;
                sec.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = verify_attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = security;
                    s.restart();
                }
                let mut f = verify_failed;
                f.set(Some(error));
            }
        }
    });
    let em_attempt = use_signal(|| None::<EmergencyAttempt>);
    let em_failed = use_signal(|| None::<AccountError>);
    let em_notice = use_signal(|| None::<String>);
    let em_company = use_signal(String::new);
    let em_holding = use_signal(String::new);
    let em_reason = use_signal(String::new);
    let em_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match em_attempt.read().clone() {
                Some(current) => {
                    let result = if current.activate {
                        p.activate_emergency(&current.input)
                            .await
                            .map(|done| emergency_activated_line(&done))
                    } else {
                        p.revoke_emergency(&current.input)
                            .await
                            .map(|done| emergency_revoked_line(&done))
                    };
                    Some(((current.activate, current.input.key.clone()), result))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = em_attempt.read().clone() else {
            return;
        };
        let outcome = (*em_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came, result)))) = outcome else {
            return;
        };
        if came != (current.activate, current.input.key.clone()) {
            return;
        }
        match result {
            Ok(line) => {
                let was_activate = current.activate;
                let mut a = em_attempt;
                a.set(None);
                if was_activate {
                    let mut c = em_company;
                    c.set(String::new());
                    let mut h = em_holding;
                    h.set(String::new());
                    let mut r = em_reason;
                    r.set(String::new());
                }
                let mut n = em_notice;
                n.set(Some(line));
                let mut f = em_failed;
                f.set(None);
                let mut e = emergency;
                e.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = em_attempt;
                    a.set(None);
                }
                if conflict {
                    let mut e = emergency;
                    e.restart();
                }
                let mut f = em_failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
        let mut r = reason;
        r.set(String::new());
        let mut ea = enroll_attempt;
        ea.set(None);
        let mut ef = enroll_failed;
        ef.set(None);
        let mut en = enroll_notice;
        en.set(None);
        let mut s = secret;
        s.set(None);
        let mut va = verify_attempt;
        va.set(None);
        let mut vf = verify_failed;
        vf.set(None);
        let mut vn = verify_notice;
        vn.set(None);
        let mut c = code;
        c.set(String::new());
        let mut ma = em_attempt;
        ma.set(None);
        let mut mf = em_failed;
        mf.set(None);
        let mut mn = em_notice;
        mn.set(None);
        let mut mc = em_company;
        mc.set(String::new());
        let mut mh = em_holding;
        mh.set(String::new());
        let mut mr = em_reason;
        mr.set(String::new());
    }
    let got = security.read();
    let ready = match live_view(&*got, &port) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let can = ready.as_ref().is_some_and(can_revoke);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let reason_now = reason.read().clone();
    let reason_ok = reason_issue(&reason_now).is_none();
    let notice_now = notice.read().clone();
    let retry_write = Callback::new(move |_: ()| {
        let mut w = revoke_write;
        w.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = security;
        r.restart();
    });
    let enroll_failed_now = enroll_failed.read().clone();
    let enroll_busy = enroll_attempt.read().is_some() && enroll_failed_now.is_none();
    let enroll_held =
        enroll_attempt.read().is_some() && enroll_failed_now.as_ref().is_some_and(retryable);
    let enroll_notice_now = enroll_notice.read().clone();
    let secret_now = secret.read().clone();
    let code_now = code.read().clone();
    let verify_failed_now = verify_failed.read().clone();
    let verify_busy = verify_attempt.read().is_some() && verify_failed_now.is_none();
    let verify_held =
        verify_attempt.read().is_some() && verify_failed_now.as_ref().is_some_and(retryable);
    let verify_notice_now = verify_notice.read().clone();
    let em_failed_now = em_failed.read().clone();
    let em_busy = em_attempt.read().is_some() && em_failed_now.is_none();
    let em_held = em_attempt.read().is_some() && em_failed_now.as_ref().is_some_and(retryable);
    let em_notice_now = em_notice.read().clone();
    let em_company_now = em_company.read().clone();
    let em_holding_now = em_holding.read().clone();
    let em_reason_now = em_reason.read().clone();
    let em_issue = emergency_issue(&em_company_now, &em_reason_now);
    let em_locked = em_busy || em_held;
    let mfa_locked = enroll_busy || enroll_held || verify_busy || verify_held;
    let em_got = emergency.read();
    let enroll_retry = Callback::new(move |_: ()| {
        let mut w = enroll_write;
        w.restart();
    });
    let verify_retry = Callback::new(move |_: ()| {
        let mut w = verify_write;
        w.restart();
    });
    let em_retry_write = Callback::new(move |_: ()| {
        let mut w = em_write;
        w.restart();
    });
    let em_retry = Callback::new(move |_: ()| {
        let mut e = emergency;
        e.restart();
    });
    let enroll_cb = Callback::new(move |_: ()| {
        if enroll_attempt.read().is_some() {
            return;
        }
        let Some(key) = mint_key("account-mfa-enroll", &[]) else {
            let mut f = enroll_failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let seq = enroll_seq.read().clone() + 1;
        let mut s = enroll_seq;
        s.set(seq);
        let mut a = enroll_attempt;
        a.set(Some(MfaEnrollAttempt { seq, key }));
        let mut f = enroll_failed;
        f.set(None);
        let mut n = enroll_notice;
        n.set(None);
    });
    let verify_cb = Callback::new(move |_: ()| {
        if verify_attempt.read().is_some() {
            return;
        }
        let text = code.read().clone();
        if let Some(message) = code_issue(&text) {
            let mut f = verify_failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-mfa-verify", &[&text]) else {
            let mut f = verify_failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = verify_attempt;
        a.set(Some(MfaVerifyAttempt { code: text, key }));
        let mut f = verify_failed;
        f.set(None);
        let mut n = verify_notice;
        n.set(None);
    });
    let locked = !can || busy || held || !reason_ok;
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Account security")}
            section { class: "acc-card", aria_label: "Account security",
                match live_view(&*got, &port) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => {
                        if matches!(error, AccountError::Unauthorized) {
                            let href = security_login_href();
                            rsx! {
                                div { class: "acc-load-error",
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                    div { class: "acc-tools",
                                        a { class: "acc-btn", href: "{href}", "Sign in to continue" }
                                        if retryable(error) {
                                            button {
                                                class: "acc-btn acc-btn-ghost",
                                                onclick: move |_| retry.call(()),
                                                "Retry"
                                            }
                                        }
                                    }
                                }
                            }
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(security) => {
                        let mfa = if security.mfa_enabled { "Enabled" } else { "Disabled" };
                        let legacy = security.legacy_sessions.to_string();
                        let actions: Vec<(Row, String, Callback<()>)> = security
                            .families
                            .iter()
                            .zip(security_rows(security))
                            .map(|(family, row)| {
                                (
                                    row,
                                    family_audiences_line(family),
                                    revoke_cb(
                                        attempt,
                                        failed,
                                        notice,
                                        reason,
                                        security,
                                        Some(family.handle.clone()),
                                    ),
                                )
                            })
                            .collect();
                        let legacy_line = legacy_sessions_line(security.legacy_sessions);
                        let revoke_all =
                            revoke_cb(attempt, failed, notice, reason, security, None);
                        let em_view = live_view(&*em_got, &port);
                        let em_rows: Vec<(Row, Callback<()>)> = match &em_view {
                            View::Ready(status) => status
                                .access
                                .iter()
                                .map(|row| {
                                    (
                                        emergency_row(row),
                                        emergency_cb(
                                            em_attempt,
                                            em_failed,
                                            em_notice,
                                            row.holding_slug.clone(),
                                            row.company_id.clone(),
                                            emergency_deactivate_reason().to_owned(),
                                            false,
                                        ),
                                    )
                                })
                                .collect(),
                            View::Wait | View::Fail(_) => Vec::new(),
                        };
                        let activate_cb = emergency_cb(
                            em_attempt,
                            em_failed,
                            em_notice,
                            if em_holding_now.is_empty() {
                                None
                            } else {
                                Some(em_holding_now.clone())
                            },
                            em_company_now.clone(),
                            em_reason_now.clone(),
                            true,
                        );
                        rsx! {
                            p { class: "acc-muted", "{security_intro_line()}" }
                            div { class: "acc-tools",
                                a { class: "acc-btn acc-btn-ghost", href: "/my-access", "View all my access" }
                                a { class: "acc-btn acc-btn-ghost", href: "/my-profile", "Return to your account" }
                            }
                            dl { class: "acc-fields",
                                {field("Authenticator", mfa)}
                                {field("Legacy sessions", &legacy)}
                            }
                            if let Some(line) = &legacy_line {
                                p { class: "acc-muted", "{line}" }
                            }
                            if !can {
                                p { class: "acc-muted", "Verify an authenticator code before revoking sessions." }
                            }
                            h2 { class: "acc-h", "Authenticator" }
                            if let Some(enrolled) = &secret_now {
                                p { class: "acc-muted", "Setup key: "
                                    code { "{enrolled.secret}" }
                                }
                            }
                            label { class: "acc-label", r#for: "acc-mfa-code", "Six-digit code" }
                            input {
                                id: "acc-mfa-code",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "one-time-code",
                                inputmode: "numeric",
                                maxlength: "6",
                                required: true,
                                disabled: mfa_locked,
                                value: "{code_now}",
                                aria_label: "Six-digit code",
                                oninput: move |e| {
                                    let mut c = code;
                                    c.set(e.value());
                                    let mut f = verify_failed;
                                    f.set(None);
                                    let mut n = verify_notice;
                                    n.set(None);
                                },
                                onkeydown: move |e| {
                                    if e.key() == Key::Named(NamedKey::Enter) {
                                        e.prevent_default();
                                        verify_cb.call(());
                                    }
                                },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn acc-btn-ghost",
                                    disabled: mfa_locked,
                                    onclick: move |_| enroll_cb.call(()),
                                    "Set up authenticator"
                                }
                                button {
                                    class: "acc-btn",
                                    disabled: mfa_locked || code_issue(&code_now).is_some(),
                                    onclick: move |_| verify_cb.call(()),
                                    "Verify code"
                                }
                                if enroll_held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| enroll_retry.call(()),
                                        "Retry original authenticator setup"
                                    }
                                }
                                if verify_held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| verify_retry.call(()),
                                        "Retry original verification"
                                    }
                                }
                            }
                            if enroll_busy || verify_busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &enroll_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(error) = &verify_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &enroll_notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                            if let Some(message) = &verify_notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                            h2 { class: "acc-h", "Sign-ins & devices" }
                            p { class: "acc-muted", "Each sign-in includes its product sessions. Signing out a family also stops those products; signing out all devices ends all your account sessions." }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn acc-btn-ghost",
                                    disabled: busy || held,
                                    onclick: move |_| retry.call(()),
                                    "Reload sessions"
                                }
                            }
                            if security.families.is_empty() {
                                p { class: "acc-muted", "No sign-ins listed." }
                            }
                            div { class: "acc-rows",
                                for (row, audiences, on_sign_out) in actions {
                                    div { class: "acc-row", key: "{row.id}",
                                        span { class: "acc-row-title", "{row.title}" }
                                        span { class: "acc-row-sub", "{row.sub}" }
                                        span { class: "acc-row-sub", "{audiences}" }
                                        span { class: "acc-row-amount", "{row.amount}" }
                                        div { class: "acc-tools",
                                            button {
                                                class: "acc-btn acc-btn-ghost",
                                                disabled: locked,
                                                aria_label: "Sign out this sign-in",
                                                onclick: move |_| on_sign_out.call(()),
                                                "Sign out this sign-in"
                                            }
                                        }
                                    }
                                }
                            }
                            label { class: "acc-label", r#for: "acc-revoke-reason", "Security review reason" }
                            textarea {
                                id: "acc-revoke-reason",
                                class: "acc-input",
                                value: "{reason_now}",
                                rows: "2",
                                minlength: "3",
                                maxlength: "1000",
                                required: true,
                                disabled: busy || held,
                                aria_label: "Security review reason",
                                oninput: move |e| {
                                    let mut r = reason;
                                    r.set(e.value());
                                    let mut f = failed;
                                    f.set(None);
                                    let mut n = notice;
                                    n.set(None);
                                },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn acc-btn-danger",
                                    disabled: locked,
                                    onclick: move |_| revoke_all.call(()),
                                    "Sign out all devices"
                                }
                                if held {
                                    button {
                                        class: "acc-btn",
                                        onclick: move |_| retry_write.call(()),
                                        "Retry original security request"
                                    }
                                }
                            }
                            if busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                            h2 { class: "acc-h", "Temporary emergency access" }
                            p { class: "acc-muted", "Only independently designated local recovery administrators can activate access. Every activation and revocation is audited and expires within one hour." }
                            if !can_revoke(security) {
                                p { class: "acc-muted", "Verify an authenticator code before activating temporary access." }
                            }
                            match em_view {
                                View::Wait => rsx! { p { class: "acc-muted", role: "status", "Checking temporary access…" } },
                                View::Fail(error) => rsx! {
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                    if retryable(error) {
                                        div { class: "acc-tools",
                                            button {
                                                class: "acc-btn acc-btn-ghost",
                                                onclick: move |_| em_retry.call(()),
                                                "Retry temporary access"
                                            }
                                        }
                                    }
                                },
                                View::Ready(status) => rsx! {
                                    if status.access.is_empty() {
                                        p { class: "acc-muted", "No temporary emergency access is active in this session." }
                                    }
                                    div { class: "acc-rows",
                                        for (row, on_deactivate) in em_rows {
                                            div { class: "acc-row", key: "{row.id}",
                                                span { class: "acc-row-title", "{row.title}" }
                                                span { class: "acc-row-sub", "{row.sub}" }
                                                span { class: "acc-row-amount", "{row.amount}" }
                                                div { class: "acc-tools",
                                                    button {
                                                        class: "acc-btn acc-btn-ghost",
                                                        disabled: em_locked,
                                                        aria_label: "Deactivate for this session",
                                                        onclick: move |_| on_deactivate.call(()),
                                                        "Deactivate for this session"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some(message) = emergency_unavailable_line(status) {
                                        p { class: "acc-muted", role: "status", "{message}" }
                                    }
                                },
                            }
                            label { class: "acc-label", r#for: "acc-emergency-holding", "Holding slug (blank for platform)" }
                            input {
                                id: "acc-emergency-holding",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "off",
                                maxlength: "120",
                                disabled: em_locked,
                                value: "{em_holding_now}",
                                aria_label: "Holding slug (blank for platform)",
                                oninput: move |e| {
                                    let mut h = em_holding;
                                    h.set(e.value());
                                    let mut f = em_failed;
                                    f.set(None);
                                    let mut n = em_notice;
                                    n.set(None);
                                },
                                onkeydown: move |e| {
                                    if e.key() == Key::Named(NamedKey::Enter) && can && !em_locked {
                                        e.prevent_default();
                                        activate_cb.call(());
                                    }
                                },
                            }
                            label { class: "acc-label", r#for: "acc-emergency-company", "Company ID (or platform)" }
                            input {
                                id: "acc-emergency-company",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "off",
                                maxlength: "160",
                                required: true,
                                disabled: em_locked,
                                value: "{em_company_now}",
                                aria_label: "Company ID (or platform)",
                                oninput: move |e| {
                                    let mut c = em_company;
                                    c.set(e.value());
                                    let mut f = em_failed;
                                    f.set(None);
                                    let mut n = em_notice;
                                    n.set(None);
                                },
                                onkeydown: move |e| {
                                    if e.key() == Key::Named(NamedKey::Enter) && can && !em_locked {
                                        e.prevent_default();
                                        activate_cb.call(());
                                    }
                                },
                            }
                            label { class: "acc-label", r#for: "acc-emergency-reason", "Recovery reason" }
                            textarea {
                                id: "acc-emergency-reason",
                                class: "acc-input",
                                value: "{em_reason_now}",
                                rows: "2",
                                minlength: "10",
                                maxlength: "1000",
                                required: true,
                                disabled: em_locked,
                                aria_label: "Recovery reason",
                                oninput: move |e| {
                                    let mut r = em_reason;
                                    r.set(e.value());
                                    let mut f = em_failed;
                                    f.set(None);
                                    let mut n = em_notice;
                                    n.set(None);
                                },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: em_locked || em_issue.is_some() || !can_revoke(security),
                                    onclick: move |_| activate_cb.call(()),
                                    "Activate temporary access"
                                }
                                if em_held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| em_retry_write.call(()),
                                        "Retry original temporary access request"
                                    }
                                }
                            }
                            if em_busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &em_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &em_notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn MyAccess(port: Arc<dyn AccountPort>, has_workspace: bool) -> Element {
    let live = use_signal(|| port.clone());
    let access = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.list_assignments().await;
            (p, result)
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = access;
        r.restart();
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let got = access.read();
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("My access")}
            section { class: "acc-card", aria_label: "My access",
                match live_view(&*got, &port) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => {
                        if matches!(error, AccountError::Unauthorized) {
                            let href = my_access_login_href();
                            rsx! {
                                div { class: "acc-load-error",
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                    div { class: "acc-tools",
                                        a { class: "acc-btn", href: "{href}", "Sign in to continue" }
                                        if retryable(error) {
                                            button {
                                                class: "acc-btn acc-btn-ghost",
                                                onclick: move |_| retry.call(()),
                                                "Retry"
                                            }
                                        }
                                    }
                                }
                            }
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(assignments) => {
                        let rows = if assignments.is_empty() {
                            Vec::new()
                        } else {
                            assignment_rows(assignments)
                        };
                        rsx! {
                            p { class: "acc-muted", "{my_access_intro_line()}" }
                            div { class: "acc-tools",
                                if has_workspace {
                                    a { class: "acc-btn acc-btn-ghost", href: "/", "Open workspace" }
                                }
                                a { class: "acc-btn acc-btn-ghost", href: "/security", "Authenticator & sessions" }
                            }
                            div { id: "account-roles", class: "acc-rows",
                                p { class: "acc-empty-title", "Roles & permissions" }
                                if assignments.is_empty() {
                                    div { class: "acc-empty",
                                        p { class: "acc-empty-title", "No assignments yet" }
                                        p { class: "acc-muted",
                                            "Your account is signed in. Ask your company administrator to arrange reviewed access."
                                        }
                                    }
                                } else {
                                    for (index, row) in rows.iter().enumerate() {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            ul { class: "acc-decisions",
                                                for decision in visible_decisions(&assignments[index]) {
                                                    li { "{decision_line(decision)}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentDetailRecord(port: Arc<dyn AccountPort>, assignment_id: String) -> Element {
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| assignment_id.clone());
    let detail = use_resource(move || {
        let p = live.read().clone();
        let id = want.read().clone();
        async move {
            let result = if let Some(message) = assignment_id_issue(&id) {
                Err(AccountError::Invalid(message))
            } else {
                p.get_assignment(&id).await
            };
            (p, id, result)
        }
    });
    if want.read().clone() != assignment_id {
        let mut w = want;
        w.set(assignment_id.clone());
    }
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let got = detail.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == *want.read())
        .map(|pair| &pair.2);
    let retry = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Assignment details")}
            section { class: "acc-card", aria_label: "Assignment details",
                match view(shown) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => {
                        let href = my_access_login_href();
                        rsx! {
                            {fail_block(error, retry)}
                            div { class: "acc-tools",
                                a { class: "acc-btn acc-btn-ghost", href: "/my-access", "Open My access" }
                                if matches!(error, AccountError::Unauthorized) {
                                    a { class: "acc-btn", href: "{href}", "Sign in to continue" }
                                }
                            }
                        }
                    }
                    View::Ready(Some(assignment)) => {
                        let row = assignment_row(assignment);
                        let decisions = visible_decisions(assignment);
                        rsx! {
                            div { class: "acc-rows",
                                div { class: "acc-row", key: "{row.id}",
                                    span { class: "acc-row-title", "{row.title}" }
                                    span { class: "acc-row-sub", "{row.sub}" }
                                    span { class: "acc-row-amount", "{row.amount}" }
                                }
                            }
                            if decisions.is_empty() {
                                p { class: "acc-muted", "No permission decisions listed for this assignment." }
                            } else {
                                ul { class: "acc-decisions",
                                    for decision in decisions {
                                        li { "{decision_line(decision)}" }
                                    }
                                }
                            }
                            div { class: "acc-tools",
                                a { class: "acc-btn acc-btn-ghost", href: "/my-access", "All my access" }
                            }
                        }
                    }
                    View::Ready(None) => {
                        let line = format!(
                            "{} Open My access and choose a current assignment.",
                            assignment_absent_line()
                        );
                        rsx! {
                            div { class: "acc-empty",
                                p { class: "acc-empty-title", "Assignment not found" }
                                p { class: "acc-muted", "{line}" }
                                div { class: "acc-tools",
                                    a { class: "acc-btn acc-btn-ghost", href: "/my-access", "Open My access" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
#[derive(Clone)]
struct InvitationActionAttempt {
    port: Arc<dyn AccountPort>,
    input: InvitationActionInput,
}

fn attempt_current(origin: &Arc<dyn AccountPort>, live: &Arc<dyn AccountPort>) -> bool {
    Arc::ptr_eq(origin, live)
}

fn invitation_action_cb(
    live: Signal<Arc<dyn AccountPort>>,
    origin: Arc<dyn AccountPort>,
    attempt: Signal<Option<InvitationActionAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    person_id: String,
    invitation_id: String,
    retry: bool,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if !attempt_current(&origin, &live.read()) {
            return;
        }
        if attempt.read().is_some() {
            return;
        }
        let Some(key) = mint_key(
            "account-invitation-action",
            &[&person_id, &invitation_id, if retry { "retry" } else { "revoke" }],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(InvitationActionAttempt {
            port: origin.clone(),
            input: InvitationActionInput {
                person_id: person_id.clone(),
                invitation_id: invitation_id.clone(),
                retry,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn InvitationListRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let invitations = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = match p.list_assignments().await {
                Ok(assignments) => match invitation_list_scope(&assignments) {
                    Some(scope) => p.list_invitations(&scope).await,
                    None => Err(AccountError::Invalid(
                        invitation_list_unavailable_line(),
                    )),
                },
                Err(error) => Err(error),
            };
            (p, result)
        }
    });
    let attempt = use_signal(|| None::<InvitationActionAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) if attempt_current(&current.port, &p) => Some((
                    current.input.key.clone(),
                    p.invitation_action(&current.input).await,
                )),
                _ => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        if !attempt_current(&current.port, &live.read()) {
            return;
        }
        match result {
            Ok(receipt) => {
                let was_retry = current.input.retry;
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(invitation_action_line(&receipt, was_retry)));
                let mut f = failed;
                f.set(None);
                let mut r = invitations;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut r = invitations;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    }
    let got = invitations.read();
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = invitations;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Activation invitations")}
            section { class: "acc-card", aria_label: "Activation invitations",
                match live_view(&*got, &port) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(items) => {
                        if items.is_empty() {
                            rsx! {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No activation invitations yet." }
                                }
                            }
                        } else {
                            let actions: Vec<(Row, Option<Callback<()>>, Option<Callback<()>>)> = items
                                .iter()
                                .map(|item| {
                                    let retry_cb = if invitation_retryable(item) {
                                        Some(invitation_action_cb(
                                            live,
                                            port.clone(),
                                            attempt,
                                            failed,
                                            notice,
                                            item.person_id.clone(),
                                            item.id.clone(),
                                            true,
                                        ))
                                    } else {
                                        None
                                    };
                                    let revoke_cb = if invitation_revocable(item) {
                                        Some(invitation_action_cb(
                                            live,
                                            port.clone(),
                                            attempt,
                                            failed,
                                            notice,
                                            item.person_id.clone(),
                                            item.id.clone(),
                                            false,
                                        ))
                                    } else {
                                        None
                                    };
                                    (invitation_row(item), retry_cb, revoke_cb)
                                })
                                .collect();
                            rsx! {
                                div { class: "acc-rows",
                                    for (row, on_retry, on_revoke) in actions {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            div { class: "acc-tools",
                                                if let Some(retry_cb) = on_retry {
                                                    button {
                                                        class: "acc-btn acc-btn-ghost",
                                                        disabled: busy || held,
                                                        aria_label: "Retry delivery",
                                                        onclick: move |_| retry_cb.call(()),
                                                        "Retry delivery"
                                                    }
                                                }
                                                if let Some(revoke_cb) = on_revoke {
                                                    button {
                                                        class: "acc-btn acc-btn-ghost",
                                                        disabled: busy || held,
                                                        aria_label: "Revoke invitation",
                                                        onclick: move |_| revoke_cb.call(()),
                                                        "Revoke invitation"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                if busy {
                                    p { class: "acc-muted", role: "status", "Working…" }
                                }
                                if held {
                                    div { class: "acc-tools",
                                        button {
                                            class: "acc-btn",
                                            onclick: move |_| retry_write.call(()),
                                            "Retry original invitation request"
                                        }
                                    }
                                }
                                if let Some(error) = &failed_now {
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                }
                                if let Some(message) = &notice_now {
                                    p { class: "acc-muted", role: "status", "{message}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, PartialEq)]
enum AccessReviewAttemptInput {
    Start(AccessReviewStartInput),
    Decide(AccessReviewDecisionInput),
    Cancel(AccessReviewCancelInput),
}

impl AccessReviewAttemptInput {
    fn tag(&self) -> String {
        match self {
            Self::Start(input) => format!("start:{}", input.key),
            Self::Decide(input) => format!("decide:{}", input.key),
            Self::Cancel(input) => format!("cancel:{}", input.key),
        }
    }
    fn line(&self, receipt: &AccessReviewReceipt) -> String {
        match self {
            Self::Start(_) => access_review_started_line(receipt),
            Self::Decide(_) => access_review_decided_line(receipt),
            Self::Cancel(_) => access_review_cancelled_line(receipt),
        }
    }
}

#[derive(Clone)]
struct AccessReviewAttempt {
    port: Arc<dyn AccountPort>,
    input: AccessReviewAttemptInput,
}

impl PartialEq for AccessReviewAttempt {
    fn eq(&self, other: &Self) -> bool {
        attempt_current(&self.port, &other.port) && self.input == other.input
    }
}

fn review_identity(reviews: &AccessReviews) -> Option<(String, Vec<String>)> {
    if !holding_review(reviews) || reviews.current_user_id.trim().is_empty() {
        return None;
    }
    let mut identities = reviews.person_user_ids.clone();
    identities.sort_unstable();
    Some((reviews.current_user_id.clone(), identities))
}

fn authorized_reviews(reviews: AccessReviews) -> Option<AccessReviews> {
    review_identity(&reviews).map(|_| reviews)
}

#[allow(non_snake_case)]
pub fn AccessReviewsRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let mut reviews = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.list_access_reviews().await.map(authorized_reviews);
            (p, result)
        }
    });
    let mut identity = use_signal(|| None::<(String, Vec<String>)>);
    let mut denied = use_signal(|| None::<AccountError>);
    let attempt = use_signal(|| None::<AccessReviewAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let start_name = use_signal(String::new);
    let start_due = use_signal(String::new);
    let start_reason = use_signal(String::new);
    let mut decide_reasons = use_signal(Vec::<(String, String)>::new);
    let mut cancel_reasons = use_signal(Vec::<(String, String)>::new);
    let mut write = use_resource(move || {
        let p = live.read().clone();
        let pending = attempt.read().clone();
        async move {
            let outcome = match pending {
                Some(current) if attempt_current(&current.port, &p) => {
                    let result = match &current.input {
                        AccessReviewAttemptInput::Start(input) => {
                            p.start_access_review(input).await
                        }
                        AccessReviewAttemptInput::Decide(input) => {
                            p.decide_access_review_item(input).await
                        }
                        AccessReviewAttemptInput::Cancel(input) => {
                            p.cancel_access_review(input).await
                        }
                    };
                    Some((current.input.tag(), result))
                }
                _ => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_tag, result)))) = outcome else {
            return;
        };
        if came_tag != current.input.tag() {
            return;
        }
        if !attempt_current(&current.port, &live.read()) {
            return;
        }
        match result {
            Ok(receipt) => {
                match &current.input {
                    AccessReviewAttemptInput::Decide(input) => {
                        let mut rows = decide_reasons.write();
                        reason_clear(&mut rows, &input.item_id);
                    }
                    AccessReviewAttemptInput::Cancel(input) => {
                        let mut rows = cancel_reasons.write();
                        reason_clear(&mut rows, &input.campaign_id);
                    }
                    AccessReviewAttemptInput::Start(_) => {}
                }
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(current.input.line(&receipt)));
                let mut f = failed;
                f.set(None);
                let mut r = reviews;
                r.restart();
            }
            Err(error @ (AccountError::Unauthorized | AccountError::NotFound)) => {
                reviews.cancel();
                reviews.clear();
                denied.set(Some(error));
                let mut a = attempt;
                a.set(None);
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut r = reviews;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        reviews.cancel();
        reviews.clear();
        denied.set(None);
        let mut l = live;
        l.set(port.clone());
    }
    let got = reviews.read();
    let current_identity = match live_view(&*got, &port) {
        View::Ready(Some(current)) => review_identity(current),
        _ => None,
    };
    if *identity.peek() != current_identity {
        identity.set(current_identity);
        write.cancel();
        write.clear();
        let mut name = start_name;
        name.set(String::new());
        let mut due = start_due;
        due.set(String::new());
        let mut reason = start_reason;
        reason.set(String::new());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
        let mut d = decide_reasons;
        d.set(Vec::new());
        let mut c = cancel_reasons;
        c.set(Vec::new());
    }
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let retry = Callback::new(move |_: ()| {
        denied.set(None);
        let mut r = reviews;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let access_error = denied.read().clone();
    let state = match &access_error {
        Some(error) => View::Fail(error),
        None => live_view(&*got, &port),
    };
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Access reviews")}
            section { class: "acc-card", aria_label: "Access reviews",
                match state {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(None) => rsx! {
                        p { class: "acc-muted", "Access reviews need the review permission in this workspace." }
                    },
                    View::Ready(Some(current)) => {
                        let current = (*current).clone();
                        let evaluated_at = current.evaluated_at;
                        let start_port = port.clone();
                        rsx! {
                            p { class: "acc-muted", "Capture every active assignment, then a different administrator keeps or revokes each one." }
                            label { class: "acc-label", r#for: "acc-review-name", "Campaign name" }
                            input {
                                id: "acc-review-name",
                                class: "acc-input",
                                r#type: "text",
                                required: true,
                                disabled: busy || held,
                                value: "{start_name.read().clone()}",
                                aria_label: "Campaign name",
                                oninput: move |e| { let mut s = start_name; s.set(e.value()); },
                            }
                            label { class: "acc-label", r#for: "acc-review-due", "Due date" }
                            input {
                                id: "acc-review-due",
                                class: "acc-input",
                                r#type: "date",
                                required: true,
                                disabled: busy || held,
                                value: "{start_due.read().clone()}",
                                aria_label: "Due date",
                                oninput: move |e| { let mut s = start_due; s.set(e.value()); },
                            }
                            label { class: "acc-label", r#for: "acc-review-reason", "Reason" }
                            input {
                                id: "acc-review-reason",
                                class: "acc-input",
                                r#type: "text",
                                required: true,
                                disabled: busy || held,
                                value: "{start_reason.read().clone()}",
                                aria_label: "Reason",
                                oninput: move |e| { let mut s = start_reason; s.set(e.value()); },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: busy || held,
                                    aria_label: "Start access review",
                                    onclick: move |_| {
                                        if attempt.read().is_some() { return; }
                                        let name = start_name.read().clone();
                                        let due_at = day_end_ms(&start_due.read().clone());
                                        let reason = start_reason.read().clone();
                                        let issue = match due_at {
                                            Some(due) => access_review_start_issue(&name, due, &reason, evaluated_at),
                                            None => Some("Name the campaign and choose a due date within the next year.".to_owned()),
                                        };
                                        if let Some(message) = issue {
                                            let mut f = failed;
                                            f.set(Some(AccountError::Invalid(message)));
                                            return;
                                        }
                                        let due_at = due_at.unwrap_or_default();
                                        let Some(key) = mint_key("account-access-review-start", &[&name, &due_at.to_string(), &reason]) else {
                                            let mut f = failed;
                                            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
                                            return;
                                        };
                                        let mut a = attempt;
                                        a.set(Some(AccessReviewAttempt {
                                            port: start_port.clone(),
                                            input: AccessReviewAttemptInput::Start(AccessReviewStartInput { name, due_at, reason, key }),
                                        }));
                                        let mut f = failed;
                                        f.set(None);
                                        let mut n = notice;
                                        n.set(None);
                                    },
                                    "Start access review"
                                }
                            }
                            if current.campaigns.is_empty() {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No access certification campaigns yet." }
                                }
                            } else {
                                for campaign in current.campaigns.iter() {
                                    {
                                        let row = campaign_row(campaign, &current);
                                        let items: Vec<AccessReviewItem> = current.items.iter().filter(|item| item.campaign_id == campaign.id).cloned().collect();
                                        let cancel_ok = can_cancel_review(campaign, &current, &current.current_user_id);
                                        let campaign_id = campaign.id.clone();
                                        let version = campaign.version;
                                        let cancel_port = port.clone();
                                        let cancel_reason_value = reason_for(&cancel_reasons.read(), &campaign_id);
                                        let cancel_reason_key = campaign_id.clone();
                                        let cancel_reason_id = format!("acc-cancel-reason-{campaign_id}");
                                        rsx! {
                                            div { class: "acc-rows", key: "{row.id}",
                                                span { class: "acc-row-title", "{row.title}" }
                                                span { class: "acc-row-sub", "{row.sub}" }
                                                span { class: "acc-row-amount", "{row.amount}" }
                                                for item in items.iter() {
                                                    {
                                                        let item_row = review_item_row(item);
                                                        let decide_ok = can_decide_review_item(campaign, item, &current);
                                                        let item_id = item.id.clone();
                                                        let decide_port = port.clone();
                                                        let reason_value = reason_for(&decide_reasons.read(), &item_id);
                                                        let reason_key = item_id.clone();
                                                        let reason_input_id = format!("acc-decide-reason-{item_id}");
                                                        let keep_id = item_id.clone();
                                                        let revoke_id = item_id.clone();
                                                        let keep_port = decide_port.clone();
                                                        let revoke_port = decide_port.clone();
                                                        let keep_label = format!("Keep access for {}", item_row.title);
                                                        let revoke_label = format!("Revoke access for {}", item_row.title);
                                                        rsx! {
                                                            div { class: "acc-row", key: "{item_row.id}",
                                                                span { class: "acc-row-title", "{item_row.title}" }
                                                                span { class: "acc-row-sub", "{item_row.sub}" }
                                                                span { class: "acc-row-amount", "{item_row.amount}" }
                                                                if decide_ok {
                                                                    label { class: "acc-label", r#for: "{reason_input_id}", "Certification reason" }
                                                                    input {
                                                                        id: "{reason_input_id}",
                                                                        class: "acc-input",
                                                                        r#type: "text",
                                                                        disabled: busy || held,
                                                                        value: "{reason_value}",
                                                                        aria_label: "Certification reason",
                                                                        oninput: move |e| {
                                                                            let mut rows = decide_reasons.write();
                                                                            reason_set(&mut rows, &reason_key, &e.value());
                                                                        },
                                                                    }
                                                                    div { class: "acc-tools",
                                                                        button {
                                                                            class: "acc-btn acc-btn-ghost",
                                                                            disabled: busy || held,
                                                                            aria_label: "{keep_label}",
                                                                            onclick: move |_| {
                                                                                if attempt.read().is_some() { return; }
                                                                                let decision = "keep".to_owned();
                                                                                let reason = reason_for(&decide_reasons.read(), &keep_id);
                                                                                if let Some(message) = reason_issue(&reason) {
                                                                                    let mut f = failed;
                                                                                    f.set(Some(AccountError::Invalid(message)));
                                                                                    return;
                                                                                }
                                                                                let Some(key) = mint_key("account-access-review-decide", &[&keep_id, &version.to_string(), &decision, &reason]) else {
                                                                                    let mut f = failed;
                                                                                    f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
                                                                                    return;
                                                                                };
                                                                                let mut a = attempt;
                                                                                a.set(Some(AccessReviewAttempt {
                                                                                    port: keep_port.clone(),
                                                                                    input: AccessReviewAttemptInput::Decide(AccessReviewDecisionInput { item_id: keep_id.clone(), expected_campaign_version: version, decision, reason, key }),
                                                                                }));
                                                                                let mut f = failed;
                                                                                f.set(None);
                                                                                let mut n = notice;
                                                                                n.set(None);
                                                                            },
                                                                            "Keep access"
                                                                        }
                                                                        button {
                                                                            class: "acc-btn acc-btn-ghost",
                                                                            disabled: busy || held,
                                                                            aria_label: "{revoke_label}",
                                                                            onclick: move |_| {
                                                                                if attempt.read().is_some() { return; }
                                                                                let decision = "revoke".to_owned();
                                                                                let reason = reason_for(&decide_reasons.read(), &revoke_id);
                                                                                if let Some(message) = reason_issue(&reason) {
                                                                                    let mut f = failed;
                                                                                    f.set(Some(AccountError::Invalid(message)));
                                                                                    return;
                                                                                }
                                                                                let Some(key) = mint_key("account-access-review-decide", &[&revoke_id, &version.to_string(), &decision, &reason]) else {
                                                                                    let mut f = failed;
                                                                                    f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
                                                                                    return;
                                                                                };
                                                                                let mut a = attempt;
                                                                                a.set(Some(AccessReviewAttempt {
                                                                                    port: revoke_port.clone(),
                                                                                    input: AccessReviewAttemptInput::Decide(AccessReviewDecisionInput { item_id: revoke_id.clone(), expected_campaign_version: version, decision, reason, key }),
                                                                                }));
                                                                                let mut f = failed;
                                                                                f.set(None);
                                                                                let mut n = notice;
                                                                                n.set(None);
                                                                            },
                                                                            "Revoke immediately"
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                if cancel_ok {
                                                    label { class: "acc-label", r#for: "{cancel_reason_id}", "Cancellation reason" }
                                                    input {
                                                        id: "{cancel_reason_id}",
                                                        class: "acc-input",
                                                        r#type: "text",
                                                        disabled: busy || held,
                                                        value: "{cancel_reason_value}",
                                                        aria_label: "Cancellation reason",
                                                        oninput: move |e| {
                                                            let mut rows = cancel_reasons.write();
                                                            reason_set(&mut rows, &cancel_reason_key, &e.value());
                                                        },
                                                    }
                                                    div { class: "acc-tools",
                                                        button {
                                                            class: "acc-btn acc-btn-ghost",
                                                            disabled: busy || held,
                                                            aria_label: "Cancel untouched campaign",
                                                            onclick: move |_| {
                                                                if attempt.read().is_some() { return; }
                                                                let reason = reason_for(&cancel_reasons.read(), &campaign_id);
                                                                if let Some(message) = reason_issue(&reason) {
                                                                    let mut f = failed;
                                                                    f.set(Some(AccountError::Invalid(message)));
                                                                    return;
                                                                }
                                                                let Some(key) = mint_key("account-access-review-cancel", &[&campaign_id, &version.to_string(), &reason]) else {
                                                                    let mut f = failed;
                                                                    f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
                                                                    return;
                                                                };
                                                                let mut a = attempt;
                                                                a.set(Some(AccessReviewAttempt {
                                                                    port: cancel_port.clone(),
                                                                    input: AccessReviewAttemptInput::Cancel(AccessReviewCancelInput { campaign_id: campaign_id.clone(), expected_version: version, reason, key }),
                                                                }));
                                                                let mut f = failed;
                                                                f.set(None);
                                                                let mut n = notice;
                                                                n.set(None);
                                                            },
                                                            "Cancel untouched campaign"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if held {
                                div { class: "acc-tools",
                                    button {
                                        class: "acc-btn",
                                        onclick: move |_| retry_write.call(()),
                                        "Retry original access review request"
                                    }
                                }
                            }
                            if let Some(error) = &failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkContextRecord(
    port: Arc<dyn AccountPort>,
    from: String,
    company_id: Option<String>,
) -> Element {
    let issue = work_context_issue(&from, company_id.as_deref());
    let query = if issue.is_none() {
        Some(WorkContextQuery {
            from: from.clone(),
            company_id: company_id.clone(),
        })
    } else {
        None
    };
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| query.clone());
    let context = use_resource(move || {
        let p = live.read().clone();
        let query = want.read().clone();
        async move {
            let result = match &query {
                Some(query) => p.get_work_context(query).await,
                None => Err(AccountError::Invalid(
                    "Use the current workspace page.".to_owned(),
                )),
            };
            (p, query, result)
        }
    });
    if want.read().clone() != query {
        let mut w = want;
        w.set(query.clone());
    }
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let got = context.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == *want.read())
        .map(|pair| &pair.2);
    let retry = Callback::new(move |_: ()| {
        let mut r = context;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Current workspace")}
            section { class: "acc-card", aria_label: "Current workspace",
                if let Some(line) = &issue {
                    p { class: "acc-muted", "{line}" }
                } else {
                    match view(shown) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(data) => {
                            let status = work_status_line(data);
                            let current = work_current_line(data);
                            let selected = work_selected_line(data);
                            let choices = work_choice_rows(&data.choices);
                            let roles = work_assignment_rows(&data.assignments);
                            rsx! {
                                p { class: "acc-muted", "{data.user.name} · {data.user.email}" }
                                p { "{status}" }
                                if let Some(line) = &current {
                                    p { class: "acc-muted", "Current: {line}" }
                                }
                                if let Some(problem) = &data.problem {
                                    p { class: "acc-error", role: "alert", "{problem.message}" }
                                }
                                if let Some(href) = work_role_link(data) {
                                    div { class: "acc-tools",
                                        a { class: "acc-btn", href: "{href}", "Choose a role" }
                                    }
                                }
                                p { class: "acc-muted", "{selected}" }
                                if choices.is_empty() {
                                    div { class: "acc-empty",
                                        p { class: "acc-empty-title", "No workspace choices." }
                                    }
                                } else {
                                    div { class: "acc-rows",
                                        for row in choices.iter() {
                                            div { class: "acc-row", key: "{row.id}",
                                                span { class: "acc-row-title", "{row.title}" }
                                                span { class: "acc-row-sub", "{row.sub}" }
                                                span { class: "acc-row-amount", "{row.amount}" }
                                            }
                                        }
                                    }
                                }
                                if !roles.is_empty() {
                                    p { class: "acc-label", "Your roles" }
                                    div { class: "acc-rows",
                                        for row in roles.iter() {
                                            div { class: "acc-row", key: "{row.id}",
                                                span { class: "acc-row-title", "{row.title}" }
                                                span { class: "acc-row-sub", "{row.sub}" }
                                                span { class: "acc-row-amount", "{row.amount}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OnboardingAttempt {
    input: OnboardingInput,
}

#[allow(non_snake_case)]
pub fn OnboardingRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let session_res = use_resource(move || {
        async move {
            let p = live.read().clone();
            let result = p.get_current_session().await;
            (p, result)
        }
    });
    let view_res = use_resource(move || {
        async move {
            let p = live.read().clone();
            let result = p.get_onboarding().await;
            (p, result)
        }
    });
    let attempt = use_signal(|| None::<OnboardingAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let ready_href = use_signal(|| None::<String>);
    let company = use_signal(String::new);
    let branch = use_signal(String::new);
    let slug = use_signal(String::new);
    let dirty = use_signal(|| false);
    let write = use_resource(move || {
        async move {
            let p = live.read().clone();
            let outcome = match attempt.read().clone() {
                Some(current) => {
                    Some((current.input.clone(), p.submit_onboarding(&current.input).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        if attempt.read().is_some() || dirty.read().clone() {
            return;
        }
        let live_port = live.read().clone();
        let got = view_res.read();
        let shown = (*got)
            .as_ref()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live_port))
            .map(|pair| &pair.1);
        if let View::Ready(current) = view(shown) {
            if let Some(slot) = &current.slot {
                if company.read().clone() != slot.company_name {
                    let mut c = company;
                    c.set(slot.company_name.clone());
                }
                if branch.read().clone() != slot.branch_name {
                    let mut b = branch;
                    b.set(slot.branch_name.clone());
                }
                if slug.read().clone() != slot.slug {
                    let mut s = slug;
                    s.set(slot.slug.clone());
                }
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came, result)))) = outcome else {
            return;
        };
        if came != current.input {
            return;
        }
        match result {
            Ok(Some(href)) => match onboarding_submit_href(&href, &current.input.slug) {
                Some(safe) => {
                    let mut a = attempt;
                    a.set(None);
                    let mut h = ready_href;
                    h.set(Some(safe));
                    let mut f = failed;
                    f.set(None);
                    let mut n = notice;
                    n.set(None);
                }
                None => {
                    let mut a = attempt;
                    a.set(None);
                    let mut f = failed;
                    f.set(None);
                    let mut n = notice;
                    n.set(Some(onboarding_unknown_line()));
                    let mut v = view_res;
                    v.restart();
                }
            },
            Ok(None) => {
                let mut a = attempt;
                a.set(None);
                let mut f = failed;
                f.set(None);
                let mut n = notice;
                n.set(Some(onboarding_waitlist_line()));
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut v = view_res;
                    v.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
        let mut h = ready_href;
        h.set(None);
        let mut c = company;
        c.set(String::new());
        let mut b = branch;
        b.set(String::new());
        let mut s = slug;
        s.set(String::new());
        let mut d = dirty;
        d.set(false);
        let mut sr = session_res;
        sr.restart();
        let mut v = view_res;
        v.restart();
        let mut w = write;
        w.restart();
    }
    let session_now = (*session_res.read())
        .clone()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port))
        .map(|pair| pair.1);
    let got = view_res.read();
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let ready_now = ready_href.read().clone();
    let company_now = company.read().clone();
    let branch_now = branch.read().clone();
    let slug_now = slug.read().clone();
    let submit = Callback::new(move |_: ()| {
        if ready_href.read().clone().is_some() || attempt.read().is_some() {
            return;
        }
        let input = onboarding_input(
            &company.read().clone(),
            &branch.read().clone(),
            &slug.read().clone(),
        );
        if let Some(message) = onboarding_issue(
            &input.company_name,
            &input.branch_name,
            &input.slug,
        ) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let mut a = attempt;
        a.set(Some(OnboardingAttempt { input }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut sr = session_res;
        sr.restart();
        let mut v = view_res;
        v.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Bring your team together")}
            section { class: "acc-card", aria_label: "Company onboarding",
                if let Some(line) = home_denied_line(&session_now) {
                    p { class: "acc-error", role: "alert", "{line}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn", href: onboarding_login_href(), "Sign in to continue" }
                        if matches!(session_now, Some(Err(_))) {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_view.call(()),
                                "Retry"
                            }
                        }
                    }
                } else if matches!(&session_now, Some(Ok(Some(info))) if !info.email_verified) {
                    p { class: "acc-muted", "{onboarding_unverified_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/verify-email", "Resend verification email" }
                    }
                } else if !onboarding_verified(&session_now) {
                    p { class: "acc-muted", "Loading…" }
                } else {
                    match live_view(&*got, &port) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(_) => rsx! {
                            p { class: "acc-error", role: "alert", "{onboarding_unavailable_line()}" }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    onclick: move |_| retry_view.call(()),
                                    "Retry"
                                }
                            }
                        },
                        View::Ready(current) => {
                        let active_href = current.slot.as_ref().and_then(onboarding_active_href);
                        let locked = current.slot.is_some();
                        let submit_label = if busy {
                            "Preparing your workspace…"
                        } else if locked {
                            "Resume setup"
                        } else {
                            "Create my workspace"
                        };
                        rsx! {
                            if let Some(href) = active_href.clone().or_else(|| ready_now.clone()) {
                                p { class: "acc-muted", role: "status", "Your workspace is ready." }
                                div { class: "acc-tools",
                                    a { class: "acc-btn", href: "{href}", "Open your workspace" }
                                }
                            } else if !current.enabled {
                                p { class: "acc-muted", "{onboarding_closed_line()}" }
                            } else {
                                p { class: "acc-muted", "{onboarding_intro_line()}" }
                                label { class: "acc-label", r#for: "acc-onboarding-company", "Company name" }
                                input {
                                    id: "acc-onboarding-company",
                                    class: "acc-input",
                                    r#type: "text",
                                    autocomplete: "organization",
                                    maxlength: "4096",
                                    required: true,
                                    disabled: busy || held || locked,
                                    value: "{company_now}",
                                    aria_label: "Company name",
                                    oninput: move |e| {
                                        let mut c = company;
                                        c.set(e.value());
                                        let mut d = dirty;
                                        d.set(true);
                                        let mut f = failed;
                                        f.set(None);
                                    },
                                    onkeydown: move |e| {
                                        if e.key() == Key::Named(NamedKey::Enter) {
                                            e.prevent_default();
                                            submit.call(());
                                        }
                                    },
                                }
                                label { class: "acc-label", r#for: "acc-onboarding-slug", "Company URL" }
                                input {
                                    id: "acc-onboarding-slug",
                                    class: "acc-input",
                                    r#type: "text",
                                    maxlength: "40",
                                    required: true,
                                    disabled: busy || held || locked,
                                    value: "{slug_now}",
                                    aria_label: "Company URL",
                                    oninput: move |e| {
                                        let mut s = slug;
                                        s.set(e.value());
                                        let mut d = dirty;
                                        d.set(true);
                                        let mut f = failed;
                                        f.set(None);
                                    },
                                    onkeydown: move |e| {
                                        if e.key() == Key::Named(NamedKey::Enter) {
                                            e.prevent_default();
                                            submit.call(());
                                        }
                                    },
                                }
                                label { class: "acc-label", r#for: "acc-onboarding-branch", "First branch" }
                                input {
                                    id: "acc-onboarding-branch",
                                    class: "acc-input",
                                    r#type: "text",
                                    maxlength: "4096",
                                    required: true,
                                    disabled: busy || held || locked,
                                    value: "{branch_now}",
                                    aria_label: "First branch",
                                    oninput: move |e| {
                                        let mut b = branch;
                                        b.set(e.value());
                                        let mut d = dirty;
                                        d.set(true);
                                        let mut f = failed;
                                        f.set(None);
                                    },
                                    onkeydown: move |e| {
                                        if e.key() == Key::Named(NamedKey::Enter) {
                                            e.prevent_default();
                                            submit.call(());
                                        }
                                    },
                                }
                                div { class: "acc-tools",
                                    button {
                                        class: "acc-btn",
                                        disabled: busy || held,
                                        onclick: move |_| submit.call(()),
                                        "{submit_label}"
                                    }
                                    if held {
                                        button {
                                            class: "acc-btn acc-btn-ghost",
                                            onclick: move |_| retry_write.call(()),
                                            "Retry workspace setup"
                                        }
                                    }
                                }
                                if busy {
                                    p { class: "acc-muted", role: "status", "Working…" }
                                }
                                if let Some(note) = &notice_now {
                                    p { class: "acc-muted", role: "status", "{note}" }
                                }
                                if let Some(error) = &failed_now {
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                }
                            }
                        }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActivateAttempt {
    token: String,
    password: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn ActivateRecord(port: Arc<dyn AccountPort>, token: String) -> Element {
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| token.clone());
    let invitation = use_resource(move || {
        let p = live.read().clone();
        let token = want.read().clone();
        async move {
            let result = p.inspect_invitation(&token).await;
            (p, token, result)
        }
    });
    let attempt = use_signal(|| None::<ActivateAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let password = use_signal(String::new);
    let confirm = use_signal(String::new);
    let accept_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.key.clone(),
                    p.accept_invitation(&current.token, &current.password, &current.key).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*accept_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if !retryable(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if want.read().clone() != token || !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut w = want;
        w.set(token.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut pw = password;
        pw.set(String::new());
        let mut cf = confirm;
        cf.set(String::new());
    }
    let got = invitation.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == *want.read())
        .map(|pair| &pair.2);
    let existing_now = match view(shown) {
        View::Ready(data) => Some(data.existing_account),
        View::Wait | View::Fail(_) => None,
    };
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let password_now = password.read().clone();
    let confirm_now = confirm.read().clone();
    let submit = {
        let token = token.clone();
        Callback::new(move |_: ()| {
            if done.read().clone() || attempt.read().is_some() {
                return;
            }
            let Some(existing) = existing_now else {
                return;
            };
            let current_password = password.read().clone();
            let current_confirm = confirm.read().clone();
            if let Some(message) = password_issue(existing, &current_password, &current_confirm) {
                let mut f = failed;
                f.set(Some(AccountError::Invalid(message)));
                return;
            }
            let Some(key) = mint_key("account-invitation-accept", &[&token]) else {
                let mut f = failed;
                f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
                return;
            };
            let mut a = attempt;
            a.set(Some(ActivateAttempt {
                token: token.clone(),
                password: current_password,
                key,
            }));
            let mut f = failed;
            f.set(None);
        })
    };
    let retry_write = Callback::new(move |_: ()| {
        let mut w = accept_write;
        w.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = invitation;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Activate your ERPX account")}
            section { class: "acc-card", aria_label: "Invitation",
                match view(shown) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(invitation) => {
                        let existing = invitation.existing_account;
                        let password_label = if existing {
                            "Existing account password"
                        } else {
                            "Password"
                        };
                        let password_min = if existing { "1" } else { "12" };
                        let password_auto = if existing {
                            "current-password"
                        } else {
                            "new-password"
                        };
                        rsx! {
                            {invitation_block(invitation)}
                            if done_now {
                                p { class: "acc-muted", role: "status", "Account activated. Sign in to continue." }
                                div { class: "acc-tools",
                                    a { class: "acc-btn", href: "/login", "Sign in" }
                                }
                            } else {
                                label { class: "acc-label", r#for: "acc-password", "{password_label}" }
                                input {
                                    id: "acc-password",
                                    class: "acc-input",
                                    r#type: "password",
                                    autocomplete: "{password_auto}",
                                    minlength: "{password_min}",
                                    maxlength: "128",
                                    required: true,
                                    disabled: busy || held,
                                    value: "{password_now}",
                                    aria_label: "{password_label}",
                                    oninput: move |e| {
                                        let mut p = password;
                                        p.set(e.value());
                                        let mut f = failed;
                                        f.set(None);
                                    },
                                    onkeydown: move |e| {
                                        if e.key() == Key::Named(NamedKey::Enter) {
                                            e.prevent_default();
                                            submit.call(());
                                        }
                                    },
                                }
                                if !existing {
                                    label { class: "acc-label", r#for: "acc-confirm", "Confirm password" }
                                    input {
                                        id: "acc-confirm",
                                        class: "acc-input",
                                        r#type: "password",
                                        autocomplete: "new-password",
                                        minlength: "12",
                                        maxlength: "128",
                                        required: true,
                                        disabled: busy || held,
                                        value: "{confirm_now}",
                                        aria_label: "Confirm password",
                                        oninput: move |e| {
                                            let mut c = confirm;
                                            c.set(e.value());
                                            let mut f = failed;
                                            f.set(None);
                                        },
                                        onkeydown: move |e| {
                                            if e.key() == Key::Named(NamedKey::Enter) {
                                                e.prevent_default();
                                                submit.call(());
                                            }
                                        },
                                    }
                                }
                                div { class: "acc-tools",
                                    button {
                                        class: "acc-btn",
                                        disabled: busy || held,
                                        onclick: move |_| submit.call(()),
                                        "Activate account"
                                    }
                                    if held {
                                        button {
                                            class: "acc-btn acc-btn-ghost",
                                            onclick: move |_| retry_write.call(()),
                                            "Retry activation"
                                        }
                                    }
                                }
                                if busy {
                                    p { class: "acc-muted", role: "status", "Working…" }
                                }
                                if let Some(error) = &failed_now {
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RoleAttempt {
    input: RoleSelection,
}

fn select_cb(
    attempt: Signal<Option<RoleAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    input: RoleSelection,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(key) = mint_key(
            "account-role-selection",
            &[
                &input.workspace_key,
                &input.assignment_id,
                &input.account_key,
            ],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(RoleAttempt {
            input: RoleSelection {
                key,
                ..input.clone()
            },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn RoleContext(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let ctx = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_switcher_context(None).await;
            (p, result)
        }
    });
    let picked = use_signal(|| None::<String>);
    let roles = use_resource(move || {
        let p = live.read().clone();
        let key = picked.read().clone();
        async move {
            let result = match &key {
                Some(key) => Some(p.get_switcher_context(Some(key)).await),
                None => None,
            };
            (p, key, result)
        }
    });
    let attempt = use_signal(|| None::<RoleAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let select_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.select_role(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*select_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(selected) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(role_selected_line(&selected)));
                let mut f = failed;
                f.set(None);
                let mut c = ctx;
                c.restart();
                let mut r = roles;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut c = ctx;
                    c.restart();
                    let mut r = roles;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let retry_ctx = Callback::new(move |_: ()| {
        let mut r = ctx;
        r.restart();
    });
    let retry_roles = Callback::new(move |_: ()| {
        let mut r = roles;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = select_write;
        w.restart();
    });
    let locked = busy || held;
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut pk = picked;
        pk.set(None);
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    }
    let picked_now = picked.read().clone();
    let got = ctx.read();
    let got_roles = roles.read();
    let shown_roles = (*got_roles)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == picked_now)
        .map(|pair| &pair.2);
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Work role")}
            section { class: "acc-card", aria_label: "Work role",
                match live_view(&*got, &port) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_ctx),
                    View::Ready(ctx_data) => {
                        let provider_block = match &ctx_data.provider {
                            Some(provider) => {
                                let rev = provider.revision.to_string();
                                rsx! {
                                    {field("Platform role", &provider.selected_id)}
                                    {field("Platform revision", &rev)}
                                }
                            }
                            None => rsx! {},
                        };
                        let provider_picks: Vec<(Row, Callback<()>, bool)> =
                            match &ctx_data.provider {
                                Some(provider) => provider
                                    .choices
                                    .iter()
                                    .map(|choice| {
                                        (
                                            provider_row(provider, choice),
                                            select_cb(
                                                attempt,
                                                failed,
                                                notice,
                                                provider_selection(provider, choice),
                                            ),
                                            choice.id == provider.selected_id,
                                        )
                                    })
                                    .collect(),
                                None => Vec::new(),
                            };
                        let picks: Vec<(Row, Callback<()>)> = ctx_data
                            .workspaces
                            .iter()
                            .map(|workspace| {
                                let key = workspace.key.clone();
                                let cb = Callback::new(move |_: ()| {
                                    let mut pk = picked;
                                    pk.set(Some(key.clone()));
                                    let mut a = attempt;
                                    a.set(None);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut n = notice;
                                    n.set(None);
                                    let mut r = roles;
                                    r.restart();
                                });
                                (workspace_row(workspace), cb)
                            })
                            .collect();
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Name", &ctx_data.user.name)}
                                {field("Email", &ctx_data.user.email)}
                                {provider_block}
                            }
                            if !provider_picks.is_empty() {
                                div { class: "acc-rows",
                                    for (row, on_select, selected) in provider_picks {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            div { class: "acc-tools",
                                                button {
                                                    class: "acc-btn",
                                                    disabled: locked || selected,
                                                    aria_label: "Use this Platform role",
                                                    onclick: move |_| on_select.call(()),
                                                    "Use this role"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            p { class: "acc-muted",
                                "Each role is evaluated separately. Choose a workspace, then use one of its roles."
                            }
                            if ctx_data.workspaces.is_empty() {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No workspaces yet" }
                                    p { class: "acc-muted",
                                        "Your account is signed in. Ask your company administrator to arrange reviewed access."
                                    }
                                }
                            } else {
                                div { class: "acc-rows",
                                    for (row, on_pick) in picks {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            div { class: "acc-tools",
                                                button {
                                                    class: "acc-btn acc-btn-ghost",
                                                    disabled: locked,
                                                    aria_label: "Show roles for this workspace",
                                                    onclick: move |_| on_pick.call(()),
                                                    "Show roles"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if picked_now.is_some() {
                                match view(shown_roles.as_ref().and_then(|inner| inner.as_ref())) {
                                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                                    View::Fail(error) => fail_block(error, retry_roles),
                                    View::Ready(rc) => {
                                        match &rc.workspace {
                                            None => rsx! {
                                                p { class: "acc-muted", role: "status",
                                                    "This workspace is no longer available. Choose another workspace."
                                                }
                                            },
                                            Some(workspace) => {
                                                let selects: Vec<(Row, Callback<()>, bool)> = rc
                                                    .roles
                                                    .iter()
                                                    .map(|role| {
                                                        let input = RoleSelection {
                                                            workspace_key: workspace.key.clone(),
                                                            assignment_id: role.id.clone(),
                                                            revision: rc.revision,
                                                            version: role.version.clone(),
                                                            account_key: rc.user.id.clone(),
                                                            key: String::new(),
                                                        };
                                                        (
                                                            role_row(role),
                                                            select_cb(attempt, failed, notice, input),
                                                            role.selected,
                                                        )
                                                    })
                                                    .collect();
                                                rsx! {
                                                    div { class: "acc-rows",
                                                        for (row, on_select, selected) in selects {
                                                            div { class: "acc-row", key: "{row.id}",
                                                                span { class: "acc-row-title", "{row.title}" }
                                                                span { class: "acc-row-sub", "{row.sub}" }
                                                                span { class: "acc-row-amount", "{row.amount}" }
                                                                div { class: "acc-tools",
                                                                    button {
                                                                        class: "acc-btn",
                                                                        disabled: locked || selected,
                                                                        aria_label: "Use this role",
                                                                        onclick: move |_| on_select.call(()),
                                                                        "Use this role"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if busy {
                    p { class: "acc-muted", role: "status", "Working…" }
                }
                if let Some(error) = &failed_now {
                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(message) = &notice_now {
                    p { class: "acc-muted", role: "status", "{message}" }
                }
                if held {
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| retry_write.call(()),
                            "Retry role selection"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QuickAttempt {
    input: QuickSave,
}

#[allow(non_snake_case)]
pub fn QuickAccessShelf(
    port: Arc<dyn AccountPort>,
    area: QuickArea,
    from: Option<String>,
    has_workspace: bool,
    has_roles: bool,
) -> Element {
    let items = quick_items(area, has_workspace, has_roles);
    let gated = !quick_from_ok(area, from.as_deref());
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| (area, from.clone(), has_workspace, has_roles));
    let load = use_resource(move || {
        let p = live.read().clone();
        let id = want.read().clone();
        async move {
            let result = p.get_quick_access(id.0, id.1.as_deref()).await;
            (p, id, result)
        }
    });
    let attempt = use_signal(|| None::<QuickAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let selected = use_signal(|| None::<Vec<String>>);
    let save_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.save_quick_access(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*save_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(saved) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(quick_saved_line(&saved)));
                let mut f = failed;
                f.set(None);
                let mut s = selected;
                s.set(None);
                let mut r = load;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = selected;
                    s.set(None);
                    let mut r = load;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if want.read().clone() != (area, from.clone(), has_workspace, has_roles)
        || !Arc::ptr_eq(&live.read(), &port)
    {
        let mut l = live;
        l.set(port.clone());
        let mut w = want;
        w.set((area, from.clone(), has_workspace, has_roles));
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
        let mut s = selected;
        s.set(None);
    }
    let got = load.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == *want.read())
        .map(|pair| &pair.2);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let selected_now = selected.read().clone();
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = save_write;
        w.restart();
    });
    rsx! {
        section { class: "acc-card", aria_label: "Quick access",
            p { class: "acc-empty-title", "Quick access" }
            if gated {
                p { class: "acc-muted", "Select a current workspace to save your shortcuts." }
            }
            if !gated {
                match view(shown) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_load),
                    View::Ready(current) => {
                        let saved_pins: Vec<String> = quick_pins(current)
                            .into_iter()
                            .filter(|pin| items.iter().any(|item| item.id == pin.as_str()))
                            .collect();
                        let eff = selected_now.clone().unwrap_or_else(|| saved_pins.clone());
                        let dirty_now = quick_dirty(&saved_pins, &eff);
                        let issue_now = quick_issue(&eff, &items);
                        let toggles: Vec<(Row, bool, Callback<()>)> = items
                            .iter()
                            .map(|item| {
                                let on = eff.iter().any(|pin| pin == item.id);
                                let base = eff.clone();
                                let id = item.id.to_owned();
                                let cb = Callback::new(move |_: ()| {
                                    let mut s = selected;
                                    s.set(Some(toggle_pin(&base, &id)));
                                    let mut f = failed;
                                    f.set(None);
                                    let mut n = notice;
                                    n.set(None);
                                });
                                (quick_row(item), on, cb)
                            })
                            .collect();
                        let submit = {
                            let version = current.version;
                            let submit_from = from.clone();
                            Callback::new(move |_: ()| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                let pins = selected.read().clone().unwrap_or_default();
                                let catalogue = quick_items(area, has_workspace, has_roles);
                                if let Some(message) = quick_issue(&pins, &catalogue) {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Invalid(message)));
                                    return;
                                }
                                let Some(key) = mint_key(
                                    "account-quick-access",
                                    &[area.wire(), submit_from.as_deref().unwrap_or("")],
                                ) else {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Unavailable(
                                        SECURE_KEY_TEXT.to_owned(),
                                    )));
                                    return;
                                };
                                let mut a = attempt;
                                a.set(Some(QuickAttempt {
                                    input: QuickSave {
                                        area,
                                        from: submit_from.clone(),
                                        pinned_ids: Some(pins),
                                        expected_version: version,
                                        key,
                                    },
                                }));
                                let mut f = failed;
                                f.set(None);
                                let mut n = notice;
                                n.set(None);
                            })
                        };
                        rsx! {
                            div { class: "acc-rows",
                                for (row, on, on_toggle) in toggles {
                                    div { class: "acc-row", key: "{row.id}",
                                        input {
                                            class: "acc-check",
                                            r#type: "checkbox",
                                            checked: on,
                                            disabled: busy || held,
                                            aria_label: "{row.title}",
                                            onchange: move |_| on_toggle.call(()),
                                        }
                                        span { class: "acc-row-title", "{row.title}" }
                                        span { class: "acc-row-sub", "{row.sub}" }
                                        span { class: "acc-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: busy || held || !dirty_now || issue_now.is_some(),
                                    onclick: move |_| submit.call(()),
                                    "Save shortcuts"
                                }
                            }
                            if dirty_now {
                                if let Some(message) = &issue_now {
                                    p { class: "acc-error", role: "alert", "{message}" }
                                }
                            }
                        }
                    }
                }
            }
            if busy {
                p { class: "acc-muted", role: "status", "Working…" }
            }
            if let Some(error) = &failed_now {
                p { class: "acc-error", role: "alert", "{error_line(error)}" }
            }
            if let Some(message) = &notice_now {
                p { class: "acc-muted", role: "status", "{message}" }
            }
            if held {
                div { class: "acc-tools",
                    button {
                        class: "acc-btn acc-btn-ghost",
                        onclick: move |_| retry_write.call(()),
                        "Retry original shortcut save"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FirstAdministratorRecord(_port: Arc<dyn AccountPort>) -> Element {
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("First administrator")}
            section { class: "acc-card", aria_label: "First administrator",
                p { class: "acc-muted",
                    "Bootstrap runs from the operator host with "
                    code { "erpx-server first-admin" }
                    ". The browser never creates the first administrator."
                }
                p { class: "acc-muted",
                    "After bootstrap, sign in with the created administrator account."
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeviceSelectAttempt {
    input: DeviceSelection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeviceSignInAttempt {
    input: SignInInput,
}

fn device_select_cb(
    attempt: Signal<Option<DeviceSelectAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    handle: String,
    revision: i64,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(key) = mint_key(
            "account-device-active",
            &[&handle, &revision.to_string()],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(DeviceSelectAttempt {
            input: DeviceSelection {
                handle: handle.clone(),
                revision,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn DeviceAccountsRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let devices = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.list_device_accounts().await;
            (p, result)
        }
    });
    let snapshot = use_signal(|| None::<DeviceAccounts>);
    let init_tried = use_signal(|| None::<i64>);
    let init_stopped = use_signal(|| false);
    let init_attempt = use_signal(|| None::<DeviceInitializeInput>);
    let init_failed = use_signal(|| None::<AccountError>);
    let init_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match init_attempt.read().clone() {
                Some(current) => {
                    Some((current.clone(), p.initialize_device_accounts(&current).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        if init_attempt.read().is_some() || init_stopped.read().clone() {
            return;
        }
        let live_port = live.read().clone();
        let got = devices.read();
        let shown = (*got)
            .as_ref()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live_port))
            .map(|pair| &pair.1);
        if let View::Ready(current) = view(shown) {
            if !current.initialized && init_tried.read().clone() != Some(current.revision) {
                let revision = current.revision;
                let mut t = init_tried;
                t.set(Some(revision));
                let Some(key) = mint_key(
                    "account-device-initialize",
                    &[&revision.to_string()],
                ) else {
                    let mut f = init_failed;
                    f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
                    return;
                };
                let mut a = init_attempt;
                a.set(Some(DeviceInitializeInput {
                    revision: Some(revision),
                    key,
                }));
                let mut f = init_failed;
                f.set(None);
            }
        }
    });
    use_effect(move || {
        let Some(current) = init_attempt.read().clone() else {
            return;
        };
        let outcome = (*init_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came, result)))) = outcome else {
            return;
        };
        if came != current {
            return;
        }
        match result {
            Ok(done) => {
                let mut a = init_attempt;
                a.set(None);
                let mut s = snapshot;
                s.set(Some(done));
                let mut f = init_failed;
                f.set(None);
                let mut d = devices;
                d.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) {
                    let mut a = init_attempt;
                    a.set(None);
                    let mut g = init_stopped;
                    g.set(true);
                }
                if conflict {
                    let mut d = devices;
                    d.restart();
                }
                let mut f = init_failed;
                f.set(Some(error));
            }
        }
    });
    let attempt = use_signal(|| None::<DeviceSelectAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let select_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.clone(),
                    p.set_active_device(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*select_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came, result)))) = outcome else {
            return;
        };
        if came != current.input {
            return;
        }
        match result {
            Ok(done) => {
                let mut a = attempt;
                a.set(None);
                let mut s = snapshot;
                s.set(Some(done.clone()));
                let mut n = notice;
                n.set(Some(device_selected_line(&done)));
                let mut f = failed;
                f.set(None);
                let mut d = devices;
                d.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = snapshot;
                    s.set(None);
                    let mut d = devices;
                    d.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let sign_email = use_signal(String::new);
    let sign_password = use_signal(String::new);
    let sign_attempt = use_signal(|| None::<DeviceSignInAttempt>);
    let sign_failed = use_signal(|| None::<AccountError>);
    let sign_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match sign_attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.sign_in_device_account(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = sign_attempt.read().clone() else {
            return;
        };
        let outcome = (*sign_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(done) => {
                let mut a = sign_attempt;
                a.set(None);
                let mut s = snapshot;
                s.set(Some(done.clone()));
                let mut n = notice;
                n.set(Some(device_signed_in_line(&done)));
                let mut f = sign_failed;
                f.set(None);
                let mut pw = sign_password;
                pw.set(String::new());
                let mut d = devices;
                d.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if clears_attempt(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = sign_attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = snapshot;
                    s.set(None);
                    let mut d = devices;
                    d.restart();
                }
                let mut f = sign_failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut s = snapshot;
        s.set(None);
        let mut t = init_tried;
        t.set(None);
        let mut g = init_stopped;
        g.set(false);
        let mut ia = init_attempt;
        ia.set(None);
        let mut iff = init_failed;
        iff.set(None);
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
        let mut sa = sign_attempt;
        sa.set(None);
        let mut sf = sign_failed;
        sf.set(None);
        let mut se = sign_email;
        se.set(String::new());
        let mut sp = sign_password;
        sp.set(String::new());
    }
    let got = devices.read();
    let ready_list = match live_view(&*got, &port) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let effective = snapshot.read().clone().or(ready_list);
    let init_failed_now = init_failed.read().clone();
    let init_busy = init_attempt.read().is_some() && init_failed_now.is_none();
    let init_held =
        init_attempt.read().is_some() && init_failed_now.as_ref().is_some_and(retryable);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let sign_failed_now = sign_failed.read().clone();
    let sign_busy = sign_attempt.read().is_some() && sign_failed_now.is_none();
    let sign_held =
        sign_attempt.read().is_some() && sign_failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let locked = busy || held || sign_busy || sign_held;
    let sign_email_now = sign_email.read().clone();
    let sign_password_now = sign_password.read().clone();
    let sign_revision = effective.as_ref().map(|current| current.revision);
    let sign_submit = Callback::new(move |_: ()| {
        if sign_attempt.read().is_some() {
            return;
        }
        let current_email = sign_email.read().clone();
        let current_password = sign_password.read().clone();
        if let Some(message) = device_sign_in_issue(&current_email, &current_password) {
            let mut f = sign_failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-device-sign-in", &[&current_email]) else {
            let mut f = sign_failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = sign_attempt;
        a.set(Some(DeviceSignInAttempt {
            input: SignInInput {
                email: current_email,
                password: current_password,
                revision: sign_revision,
                callback_url: None,
                remember_me: Some(true),
                key,
            },
        }));
        let mut f = sign_failed;
        f.set(None);
    });
    let retry_sign = Callback::new(move |_: ()| {
        let mut w = sign_write;
        w.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut s = snapshot;
        s.set(None);
        let mut t = init_tried;
        t.set(None);
        let mut g = init_stopped;
        g.set(false);
        let mut a = init_attempt;
        a.set(None);
        let mut f = init_failed;
        f.set(None);
        let mut d = devices;
        d.restart();
    });
    let retry_init = Callback::new(move |_: ()| {
        let mut w = init_write;
        w.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = select_write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Saved accounts")}
            section { class: "acc-card", aria_label: "Saved accounts",
                match &effective {
                    Some(current) => {
                        let picks: Vec<(Row, Callback<()>, bool)> = current
                            .accounts
                            .iter()
                            .map(|account| {
                                (
                                    device_row(account),
                                    device_select_cb(
                                        attempt,
                                        failed,
                                        notice,
                                        account.handle.clone(),
                                        current.revision,
                                    ),
                                    account.current,
                                )
                            })
                            .collect();
                        rsx! {
                            p { class: "acc-muted",
                                "Choose a saved account to use on this device. Each account keeps its own roles and permissions."
                            }
                            if !current.initialized && init_busy {
                                p { class: "acc-muted", role: "status", "Preparing saved accounts…" }
                            }
                            if current.accounts.is_empty() {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No saved accounts yet" }
                                    p { class: "acc-muted",
                                        "Sign in with an account to save it on this device."
                                    }
                                }
                            } else {
                                div { class: "acc-rows",
                                    for (row, on_use, is_current) in picks {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            div { class: "acc-tools",
                                                button {
                                                    class: "acc-btn",
                                                    disabled: locked || is_current,
                                                    aria_label: "Use this saved account",
                                                    onclick: move |_| on_use.call(()),
                                                    "Use this account"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            p { class: "acc-h2", "Add an account on this device" }
                            p { class: "acc-muted",
                                "Sign in with another account to save it on this device."
                            }
                            label { class: "acc-label", r#for: "acc-device-signin-email", "Email" }
                            input {
                                id: "acc-device-signin-email",
                                class: "acc-input",
                                r#type: "email",
                                autocomplete: "email",
                                maxlength: "320",
                                required: true,
                                disabled: locked,
                                value: "{sign_email_now}",
                                aria_label: "Email",
                                oninput: move |e| {
                                    let mut m = sign_email;
                                    m.set(e.value());
                                    let mut f = sign_failed;
                                    f.set(None);
                                },
                                onkeydown: move |e| {
                                    if e.key() == Key::Named(NamedKey::Enter) {
                                        e.prevent_default();
                                        sign_submit.call(());
                                    }
                                },
                            }
                            label { class: "acc-label", r#for: "acc-device-signin-password", "Password" }
                            input {
                                id: "acc-device-signin-password",
                                class: "acc-input",
                                r#type: "password",
                                autocomplete: "current-password",
                                maxlength: "128",
                                required: true,
                                disabled: locked,
                                value: "{sign_password_now}",
                                aria_label: "Password",
                                oninput: move |e| {
                                    let mut p = sign_password;
                                    p.set(e.value());
                                    let mut f = sign_failed;
                                    f.set(None);
                                },
                                onkeydown: move |e| {
                                    if e.key() == Key::Named(NamedKey::Enter) {
                                        e.prevent_default();
                                        sign_submit.call(());
                                    }
                                },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: locked,
                                    onclick: move |_| sign_submit.call(()),
                                    "Sign in on this device"
                                }
                                if sign_held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| retry_sign.call(()),
                                        "Retry device sign-in"
                                    }
                                }
                            }
                            if sign_busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &sign_failed_now {
                                p { class: "acc-error", role: "alert", "{sign_in_error_line(error)}" }
                            }
                            if let Some(error) = &init_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                if init_held {
                                    div { class: "acc-tools",
                                        button {
                                            class: "acc-btn acc-btn-ghost",
                                            onclick: move |_| retry_init.call(()),
                                            "Retry original saved accounts setup"
                                        }
                                    }
                                } else {
                                    div { class: "acc-tools",
                                        button {
                                            class: "acc-btn acc-btn-ghost",
                                            onclick: move |_| retry.call(()),
                                            "Retry saved accounts"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    None => match live_view(&*got, &port) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(_) => rsx! {},
                    },
                }
                if busy {
                    p { class: "acc-muted", role: "status", "Working…" }
                }
                if let Some(error) = &failed_now {
                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(message) = &notice_now {
                    p { class: "acc-muted", role: "status", "{message}" }
                }
                if held {
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| retry_write.call(()),
                            "Retry account selection"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SessionAttempt {
    input: SessionRevoke,
    all: bool,
}

fn session_cb(
    attempt: Signal<Option<SessionAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    all: bool,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let namespace = if all {
            "account-sessions-all"
        } else {
            "account-sessions-others"
        };
        let Some(key) = mint_key(namespace, &[if all { "all" } else { "others" }]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(SessionAttempt {
            input: SessionRevoke { key },
            all,
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn SessionsRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let load = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.list_sessions().await;
            (p, result)
        }
    });
    let snapshot = use_signal(|| None::<Vec<ListedSession>>);
    let attempt = use_signal(|| None::<SessionAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let revoke_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => {
                    let result = if current.all {
                        p.revoke_all_sessions(&current.input).await
                    } else {
                        p.revoke_other_sessions(&current.input).await
                    };
                    Some((current.input.key.clone(), current.all, result))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*revoke_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, came_all, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(if came_all {
                    all_signed_out_line(&receipt)
                } else {
                    others_signed_out_line(&receipt)
                }));
                let mut f = failed;
                f.set(None);
                if came_all {
                    let mut s = snapshot;
                    s.set(Some(Vec::new()));
                } else {
                    let mut s = snapshot;
                    s.set(None);
                    let mut r = load;
                    r.restart();
                }
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = snapshot;
                    s.set(None);
                    let mut r = load;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut s = snapshot;
        s.set(None);
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    }
    let got = load.read();
    let ready_list = match live_view(&*got, &port) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let effective = snapshot.read().clone().or(ready_list);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let locked = busy || held;
    let retry = Callback::new(move |_: ()| {
        let mut s = snapshot;
        s.set(None);
        let mut r = load;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = revoke_write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Active sign-ins")}
            section { class: "acc-card", aria_label: "Active sign-ins",
                match &effective {
                    Some(current) => {
                        let rows: Vec<Row> = session_rows(current);
                        let on_others = session_cb(attempt, failed, notice, false);
                        let on_all = session_cb(attempt, failed, notice, true);
                        let others_ok = can_revoke_others(current);
                        let all_ok = can_revoke_all(current);
                        rsx! {
                            p { class: "acc-muted",
                                "Each sign-in is listed for this account. Signing out other sign-ins keeps this sign-in active; signing out all sign-ins ends every sign-in, including this one."
                            }
                            if rows.is_empty() {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No active sign-ins" }
                                    p { class: "acc-muted",
                                        "Sign in to see your active sign-ins."
                                    }
                                }
                            } else {
                                div { class: "acc-rows",
                                    for row in rows {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                        }
                                    }
                                }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn acc-btn-ghost",
                                    disabled: locked || !others_ok,
                                    aria_label: "Sign out other sign-ins",
                                    onclick: move |_| on_others.call(()),
                                    "Sign out other sign-ins"
                                }
                                button {
                                    class: "acc-btn acc-btn-danger",
                                    disabled: locked || !all_ok,
                                    aria_label: "Sign out all sign-ins",
                                    onclick: move |_| on_all.call(()),
                                    "Sign out all sign-ins"
                                }
                            }
                        }
                    }
                    None => match live_view(&*got, &port) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(_) => rsx! {},
                    },
                }
                if busy {
                    p { class: "acc-muted", role: "status", "Working…" }
                }
                if let Some(error) = &failed_now {
                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(message) = &notice_now {
                    p { class: "acc-muted", role: "status", "{message}" }
                }
                if held {
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| retry_write.call(()),
                            "Retry sign-in sign out"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CurrentSessionRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let load = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_current_session().await;
            (p, result)
        }
    });
    let snapshot = use_signal(|| None::<Option<SessionInfo>>);
    let attempt = use_signal(|| None::<SignOutAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let sign_out_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.sign_out(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*sign_out_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(_) => {
                let mut a = attempt;
                a.set(None);
                let mut s = snapshot;
                s.set(Some(None));
                let mut n = notice;
                n.set(Some(signed_out_line()));
                let mut f = failed;
                f.set(None);
            }
            Err(AccountError::Unauthorized) => {
                let mut a = attempt;
                a.set(None);
                let mut s = snapshot;
                s.set(Some(None));
                let mut n = notice;
                n.set(Some(signed_out_line()));
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if clears_attempt(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut s = snapshot;
        s.set(None);
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    }
    let got = load.read();
    let ready_now = match live_view(&*got, &port) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let effective = snapshot.read().clone().or(ready_now);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let locked = busy || held;
    let retry = Callback::new(move |_: ()| {
        let mut s = snapshot;
        s.set(None);
        let mut r = load;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = sign_out_write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Your sign-in")}
            section { class: "acc-card", aria_label: "Your sign-in",
                match &effective {
                    Some(current) => match current {
                        Some(info) => {
                            let row = current_session_row(info);
                            let on_sign_out = sign_out_cb(attempt, failed, notice, info.session_id.clone());
                            let sign_out_ok = can_sign_out(Some(info));
                            rsx! {
                                p { class: "acc-muted",
                                    "You are signed in on this device. Signing out ends only this sign-in; your other sign-ins stay signed in."
                                }
                                div { class: "acc-rows",
                                    div { class: "acc-row", key: "{row.id}",
                                        span { class: "acc-row-title", "{row.title}" }
                                        span { class: "acc-row-sub", "{row.sub}" }
                                        span { class: "acc-row-amount", "{row.amount}" }
                                    }
                                }
                                p { class: "acc-muted", "{session_verified_line(info)}" }
                                div { class: "acc-tools",
                                    button {
                                        class: "acc-btn acc-btn-danger",
                                        disabled: locked || !sign_out_ok,
                                        aria_label: "Sign out",
                                        onclick: move |_| on_sign_out.call(()),
                                        "Sign out"
                                    }
                                }
                            }
                        }
                        None => rsx! {
                            div { class: "acc-empty",
                                p { class: "acc-empty-title", "Not signed in" }
                                p { class: "acc-muted",
                                    "Sign in to see your current sign-in."
                                }
                            }
                        },
                    },
                    None => match live_view(&*got, &port) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(_) => rsx! {},
                    },
                }
                if busy {
                    p { class: "acc-muted", role: "status", "Working…" }
                }
                if let Some(error) = &failed_now {
                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(message) = &notice_now {
                    p { class: "acc-muted", role: "status", "{message}" }
                }
                if held {
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| retry_write.call(()),
                            "Retry sign-out"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SignOutAttempt {
    input: SessionRevoke,
}

fn sign_out_cb(
    attempt: Signal<Option<SignOutAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    session_id: String,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(key) = mint_key("account-sign-out", &[&session_id]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(SignOutAttempt {
            input: SessionRevoke { key },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileImageAttempt {
    input: ProfileImageUpdate,
}

fn profile_image_save_cb(
    attempt: Signal<Option<ProfileImageAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    draft: Signal<String>,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let text = draft.read().clone();
        if let Some(message) = profile_image_issue(&text) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let image = text.trim().to_owned();
        let Some(key) = mint_key("account-profile-image-save", &[&image]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(ProfileImageAttempt {
            input: ProfileImageUpdate {
                image: Some(image),
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

fn profile_image_remove_cb(
    attempt: Signal<Option<ProfileImageAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(key) = mint_key("account-profile-image-remove", &["remove"]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(ProfileImageAttempt {
            input: ProfileImageUpdate { image: None, key },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn ProfileImageRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let load = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_current_session().await;
            (p, result)
        }
    });
    let snapshot = use_signal(|| None::<Option<SessionInfo>>);
    let draft = use_signal(String::new);
    let attempt = use_signal(|| None::<ProfileImageAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let image_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.update_profile_image(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*image_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(_) => {
                let saved = current.input.image.clone();
                let mut a = attempt;
                a.set(None);
                let mut d = draft;
                d.set(String::new());
                let mut s = snapshot;
                s.set(None);
                let mut n = notice;
                n.set(Some(profile_image_saved_line(saved.as_deref())));
                let mut f = failed;
                f.set(None);
                let mut r = load;
                r.restart();
            }
            Err(error) => {
                if clears_attempt(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                if matches!(error, AccountError::Unauthorized) {
                    let mut s = snapshot;
                    s.set(None);
                    let mut r = load;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut s = snapshot;
        s.set(None);
        let mut d = draft;
        d.set(String::new());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    }
    let got = load.read();
    let ready_now = match live_view(&*got, &port) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let effective = snapshot.read().clone().or(ready_now);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let locked = busy || held;
    let draft_now = draft.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut s = snapshot;
        s.set(None);
        let mut r = load;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = image_write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Profile image")}
            section { class: "acc-card", aria_label: "Profile image",
                match &effective {
                    Some(current) => match current {
                        Some(info) => {
                            let on_save = profile_image_save_cb(attempt, failed, notice, draft);
                            let on_remove = profile_image_remove_cb(attempt, failed, notice);
                            let remove_ok = can_remove_image(Some(info));
                            rsx! {
                                p { class: "acc-muted",
                                    "Your profile image appears beside your name in this workspace."
                                }
                                {field("Current profile image", info.image.as_deref().unwrap_or("No profile image set."))}
                                label { class: "acc-label", r#for: "acc-profile-image", "Profile image address" }
                                input {
                                    id: "acc-profile-image",
                                    class: "acc-input",
                                    r#type: "text",
                                    inputmode: "url",
                                    maxlength: "4096",
                                    required: true,
                                    disabled: locked,
                                    value: "{draft_now}",
                                    aria_label: "Profile image address",
                                    oninput: move |e| {
                                        let mut m = draft;
                                        m.set(e.value());
                                        let mut f = failed;
                                        f.set(None);
                                    },
                                    onkeydown: move |e| {
                                        if e.key() == Key::Named(NamedKey::Enter) {
                                            e.prevent_default();
                                            on_save.call(());
                                        }
                                    },
                                }
                                div { class: "acc-tools",
                                    button {
                                        class: "acc-btn",
                                        disabled: locked,
                                        onclick: move |_| on_save.call(()),
                                        "Save profile image"
                                    }
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        disabled: locked || !remove_ok,
                                        aria_label: "Remove profile image",
                                        onclick: move |_| on_remove.call(()),
                                        "Remove profile image"
                                    }
                                }
                            }
                        }
                        None => rsx! {
                            div { class: "acc-empty",
                                p { class: "acc-empty-title", "Not signed in" }
                                p { class: "acc-muted",
                                    "Sign in to change your profile image."
                                }
                            }
                        },
                    },
                    None => match live_view(&*got, &port) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(_) => rsx! {},
                    },
                }
                if busy {
                    p { class: "acc-muted", role: "status", "Working…" }
                }
                if let Some(error) = &failed_now {
                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(message) = &notice_now {
                    p { class: "acc-muted", role: "status", "{message}" }
                }
                if held {
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| retry_write.call(()),
                            "Retry profile image update"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ForgotAttempt {
    input: PasswordResetRequest,
}

#[allow(non_snake_case)]
pub fn ForgotPasswordRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<ForgotAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let email = use_signal(String::new);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut m = email;
        m.set(String::new());
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.request_password_reset(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if forgot_clears_attempt(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let email_now = email.read().clone();
    let restart = Callback::new(move |_: ()| {
        let mut d = done;
        d.set(false);
        let mut f = failed;
        f.set(None);
    });
    let submit = Callback::new(move |_: ()| {
        if done.read().clone() || attempt.read().is_some() {
            return;
        }
        let current_email = email.read().clone();
        if let Some(message) = email_issue(&current_email) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-password-reset-request", &[&current_email]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(ForgotAttempt {
            input: PasswordResetRequest {
                email: current_email,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Reset your password")}
            section { class: "acc-card", aria_label: "Password reset",
                if done_now {
                    p { class: "acc-muted", role: "status", "{reset_link_sent_line()}" }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| restart.call(()),
                            "Use a different email"
                        }
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Enter your work email and we will send you a secure link to continue."
                    }
                    label { class: "acc-label", r#for: "acc-forgot-email", "Email" }
                    input {
                        id: "acc-forgot-email",
                        class: "acc-input",
                        r#type: "email",
                        autocomplete: "email",
                        maxlength: "320",
                        required: true,
                        disabled: busy || held,
                        value: "{email_now}",
                        aria_label: "Email",
                        oninput: move |e| {
                            let mut m = email;
                            m.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Send reset link"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry reset request"
                            }
                        }
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{forgot_error_line(error)}" }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ResetAttempt {
    input: PasswordResetInput,
}

#[allow(non_snake_case)]
pub fn ResetPasswordRecord(port: Arc<dyn AccountPort>, token: String) -> Element {
    let token_ok = reset_token_ok(&token);
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<ResetAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let password = use_signal(String::new);
    let confirm = use_signal(String::new);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut pw = password;
        pw.set(String::new());
        let mut cf = confirm;
        cf.set(String::new());
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.reset_password(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if !retryable(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let password_now = password.read().clone();
    let confirm_now = confirm.read().clone();
    let submit_token = token.clone();
    let submit = Callback::new(move |_: ()| {
        if done.read().clone() || attempt.read().is_some() || !reset_token_ok(&submit_token) {
            return;
        }
        let current_password = password.read().clone();
        let current_confirm = confirm.read().clone();
        if let Some(message) = password_issue(false, &current_password, &current_confirm) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-password-reset", &[&submit_token]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(ResetAttempt {
            input: PasswordResetInput {
                token: submit_token.clone(),
                new_password: current_password,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let dead_link = matches!(failed_now, Some(AccountError::Unauthorized));
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Choose a new password")}
            section { class: "acc-card", aria_label: "Password reset",
                if !token_ok {
                    p { class: "acc-error", role: "alert",
                        "Reset link unavailable. This link is invalid, expired, or has been replaced by a newer request."
                    }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/forgot-password",
                            "Request a new reset link"
                        }
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else if done_now {
                    p { class: "acc-muted", role: "status", "{password_changed_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else {
                    label { class: "acc-label", r#for: "acc-reset-password", "New password" }
                    input {
                        id: "acc-reset-password",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        minlength: "12",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{password_now}",
                        aria_label: "New password",
                        oninput: move |e| {
                            let mut p = password;
                            p.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-reset-confirm", "Confirm password" }
                    input {
                        id: "acc-reset-confirm",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        minlength: "12",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{confirm_now}",
                        aria_label: "Confirm password",
                        oninput: move |e| {
                            let mut c = confirm;
                            c.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Change password"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry password change"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{reset_error_line(error)}" }
                    }
                    if dead_link {
                        div { class: "acc-tools",
                            a { class: "acc-btn acc-btn-ghost", href: "/forgot-password",
                                "Request a new reset link"
                            }
                        }
                    }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct VerifyAttempt {
    input: VerificationRequestInput,
}

#[allow(non_snake_case)]
pub fn VerifyEmailRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<VerifyAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let email = use_signal(String::new);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut m = email;
        m.set(String::new());
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.request_verification(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if clears_attempt(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let email_now = email.read().clone();
    let submit = Callback::new(move |_: ()| {
        if done.read().clone() || attempt.read().is_some() {
            return;
        }
        let current_email = email.read().clone();
        if let Some(message) = email_issue(&current_email) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-verification-request", &[&current_email]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(VerifyAttempt {
            input: VerificationRequestInput {
                email: current_email,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Verify your email")}
            section { class: "acc-card", aria_label: "Email verification",
                if done_now {
                    p { class: "acc-muted", role: "status", "{verification_sent_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Request a fresh verification link for your account."
                    }
                    label { class: "acc-label", r#for: "acc-verify-email", "Email" }
                    input {
                        id: "acc-verify-email",
                        class: "acc-input",
                        r#type: "email",
                        autocomplete: "email",
                        maxlength: "320",
                        required: true,
                        disabled: busy || held,
                        value: "{email_now}",
                        aria_label: "Email",
                        oninput: move |e| {
                            let mut m = email;
                            m.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Resend verification link"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry verification request"
                            }
                        }
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{error_line(error)}" }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct JoinAttempt {
    input: JoinInput,
}

#[allow(non_snake_case)]
pub fn JoinRecord(port: Arc<dyn AccountPort>, holding: String, token: String) -> Element {
    let link_ok = join_issue(&holding, &token).is_none();
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<JoinAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.join_company(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if !retryable(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let submit_holding = holding.clone();
    let submit_token = token.clone();
    let submit = Callback::new(move |_: ()| {
        if done.read().clone() || attempt.read().is_some() {
            return;
        }
        if let Some(message) = join_issue(&submit_holding, &submit_token) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-company-join", &[&submit_holding, &submit_token]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(JoinAttempt {
            input: JoinInput {
                holding: submit_holding.clone(),
                token: submit_token.clone(),
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let sign_in_link = matches!(failed_now, Some(AccountError::Unauthorized));
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("You are invited to work together")}
            section { class: "acc-card", aria_label: "Join company",
                if !link_ok {
                    p { class: "acc-error", role: "alert",
                        "Invitation unavailable. This link has expired or was already used. Ask your administrator for a new invitation."
                    }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else if done_now {
                    p { class: "acc-muted", role: "status", "{joined_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn", href: "/", "Continue to your account" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Use the verified email that received this invitation to join this company."
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Join this company"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry join"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{error_line(error)}" }
                    }
                    if sign_in_link {
                        div { class: "acc-tools",
                            a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SignUpAttempt {
    input: SignUpInput,
}

#[allow(non_snake_case)]
pub fn SignUpRecord(port: Arc<dyn AccountPort>, invitation_token: String) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<SignUpAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let name = use_signal(String::new);
    let email = use_signal(String::new);
    let password = use_signal(String::new);
    let confirm = use_signal(String::new);
    let invitation = use_signal(|| invitation_token.clone());
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut n = name;
        n.set(String::new());
        let mut m = email;
        m.set(String::new());
        let mut pw = password;
        pw.set(String::new());
        let mut cf = confirm;
        cf.set(String::new());
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => {
                    Some((current.input.key.clone(), p.sign_up(&current.input).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if !retryable(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let name_now = name.read().clone();
    let email_now = email.read().clone();
    let password_now = password.read().clone();
    let confirm_now = confirm.read().clone();
    let invitation_now = invitation.read().clone();
    let submit = Callback::new(move |_: ()| {
        if done.read().clone() || attempt.read().is_some() {
            return;
        }
        let current_name = name.read().clone();
        let current_email = email.read().clone();
        let current_password = password.read().clone();
        let current_confirm = confirm.read().clone();
        let current_token = invitation.read().clone();
        if let Some(message) = signup_issue(
            &current_name,
            &current_email,
            &current_password,
            &current_confirm,
            &current_token,
        ) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-sign-up", &[&current_email, &current_token]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(SignUpAttempt {
            input: SignUpInput {
                name: current_name,
                email: current_email,
                password: current_password,
                invitation_token: current_token,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Create your account")}
            section { class: "acc-card", aria_label: "Sign up",
                if done_now {
                    p { class: "acc-muted", role: "status", "{signup_sent_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Join the early-access workspace. No card required."
                    }
                    label { class: "acc-label", r#for: "acc-signup-name", "Your name" }
                    input {
                        id: "acc-signup-name",
                        class: "acc-input",
                        r#type: "text",
                        autocomplete: "name",
                        maxlength: "100",
                        required: true,
                        disabled: busy || held,
                        value: "{name_now}",
                        aria_label: "Your name",
                        oninput: move |e| {
                            let mut n = name;
                            n.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signup-email", "Email" }
                    input {
                        id: "acc-signup-email",
                        class: "acc-input",
                        r#type: "email",
                        autocomplete: "email",
                        maxlength: "320",
                        required: true,
                        disabled: busy || held,
                        value: "{email_now}",
                        aria_label: "Email",
                        oninput: move |e| {
                            let mut m = email;
                            m.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signup-password", "Password" }
                    input {
                        id: "acc-signup-password",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        minlength: "12",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{password_now}",
                        aria_label: "Password",
                        oninput: move |e| {
                            let mut p = password;
                            p.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signup-confirm", "Confirm password" }
                    input {
                        id: "acc-signup-confirm",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        minlength: "12",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{confirm_now}",
                        aria_label: "Confirm password",
                        oninput: move |e| {
                            let mut c = confirm;
                            c.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signup-invitation", "Invitation code" }
                    input {
                        id: "acc-signup-invitation",
                        class: "acc-input",
                        r#type: "text",
                        autocomplete: "off",
                        maxlength: "64",
                        required: true,
                        disabled: busy || held,
                        value: "{invitation_now}",
                        aria_label: "Invitation code",
                        oninput: move |e| {
                            let mut i = invitation;
                            i.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Create account"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry sign-up"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{signup_error_line(error)}" }
                    }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                        a { class: "acc-btn acc-btn-ghost", href: "/verify-email", "Resend verification email" }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PasswordChangeAttempt {
    input: PasswordChangeInput,
}

#[allow(non_snake_case)]
pub fn ChangePasswordRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<PasswordChangeAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let current = use_signal(String::new);
    let new_password = use_signal(String::new);
    let confirm = use_signal(String::new);
    let load = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_current_session().await;
            (p, result)
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut c = current;
        c.set(String::new());
        let mut n = new_password;
        n.set(String::new());
        let mut cf = confirm;
        cf.set(String::new());
        let mut ld = load;
        ld.restart();
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(cur) => {
                    Some((cur.input.key.clone(), p.change_password(&cur.input).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(cur) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != cur.input.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if !retryable(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let current_now = current.read().clone();
    let new_now = new_password.read().clone();
    let confirm_now = confirm.read().clone();
    let submit = Callback::new(move |_: ()| {
        if done.read().clone() || attempt.read().is_some() {
            return;
        }
        let cur_current = current.read().clone();
        let cur_new = new_password.read().clone();
        let cur_confirm = confirm.read().clone();
        if let Some(message) = change_password_issue(&cur_current, &cur_new, &cur_confirm) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-password-change", &["credentials"]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(PasswordChangeAttempt {
            input: PasswordChangeInput {
                current_password: cur_current,
                new_password: cur_new,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let got = load.read();
    let retry_load = Callback::new(move |_: ()| {
        let mut l = load;
        l.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Change password")}
            section { class: "acc-card", aria_label: "Change password",
                match live_view(&*got, &port) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_load),
                    View::Ready(info)
                        if info.is_none()
                            || info.as_ref().is_some_and(|value| value.user_id.is_empty()) =>
                    {
                        rsx! {
                            div { class: "acc-empty",
                                p { class: "acc-empty-title", "Not signed in" }
                                p { class: "acc-muted", "Sign in to change your password." }
                            }
                        }
                    }
                    View::Ready(_) => rsx! {
                if done_now {
                    p { class: "acc-muted", role: "status", "{password_changed_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Use at least 12 characters. Changing your password signs you out everywhere."
                    }
                    label { class: "acc-label", r#for: "acc-change-current", "Current password" }
                    input {
                        id: "acc-change-current",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "current-password",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{current_now}",
                        aria_label: "Current password",
                        oninput: move |e| {
                            let mut c = current;
                            c.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-change-new", "New password" }
                    input {
                        id: "acc-change-new",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        minlength: "12",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{new_now}",
                        aria_label: "New password",
                        oninput: move |e| {
                            let mut n = new_password;
                            n.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-change-confirm", "Confirm new password" }
                    input {
                        id: "acc-change-confirm",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        minlength: "12",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{confirm_now}",
                        aria_label: "Confirm new password",
                        oninput: move |e| {
                            let mut c = confirm;
                            c.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Change password"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry password change"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{password_change_error_line(error)}" }
                    }
                }
                    },
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct VerifyPasswordAttempt {
    input: VerifyPasswordInput,
}

#[allow(non_snake_case)]
pub fn VerifyPasswordRecord(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<VerifyPasswordAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| None::<SessionReceipt>);
    let password = use_signal(String::new);
    let load = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_current_session().await;
            (p, result)
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(None);
        let mut pw = password;
        pw.set(String::new());
        let mut ld = load;
        ld.restart();
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(cur) => {
                    Some((cur.input.key.clone(), p.verify_password(&cur.input).await))
                }
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(cur) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != cur.input.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(Some(receipt));
                let mut f = failed;
                f.set(None);
                let mut pw = password;
                pw.set(String::new());
            }
            Err(error) => {
                if !retryable(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let password_now = password.read().clone();
    let submit = Callback::new(move |_: ()| {
        if done.read().is_some() || attempt.read().is_some() {
            return;
        }
        let cur_password = password.read().clone();
        if let Some(message) = verify_password_issue(&cur_password) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let Some(key) = mint_key("account-password-confirm", &["credentials"]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(VerifyPasswordAttempt {
            input: VerifyPasswordInput {
                password: cur_password,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let got = load.read();
    let retry_load = Callback::new(move |_: ()| {
        let mut l = load;
        l.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Confirm password")}
            section { class: "acc-card", aria_label: "Confirm password",
                match live_view(&*got, &port) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_load),
                    View::Ready(info)
                        if info.is_none()
                            || info.as_ref().is_some_and(|value| value.user_id.is_empty()) =>
                    {
                        rsx! {
                            div { class: "acc-empty",
                                p { class: "acc-empty-title", "Not signed in" }
                                p { class: "acc-muted", "Sign in to confirm your password." }
                            }
                        }
                    }
                    View::Ready(_) => rsx! {
                if let Some(receipt) = &done_now {
                    p { class: "acc-muted", role: "status", "{password_verified_line(receipt)}" }
                } else {
                    p { class: "acc-muted",
                        "Enter your current Account password to continue."
                    }
                    label { class: "acc-label", r#for: "acc-verify-password", "Current password" }
                    input {
                        id: "acc-verify-password",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "current-password",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{password_now}",
                        aria_label: "Current password",
                        oninput: move |e| {
                            let mut pw = password;
                            pw.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Confirm password"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry confirmation"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{verify_password_error_line(error)}" }
                    }
                }
                    },
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SignInAttempt {
    input: SignInInput,
}

#[allow(non_snake_case)]
pub fn SignInRecord(
    port: Arc<dyn AccountPort>,
    callback_url: Option<String>,
    revision: Option<i64>,
) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<SignInAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let user = use_signal(|| None::<SignedUser>);
    let email = use_signal(String::new);
    let password = use_signal(String::new);
    let remember = use_signal(|| true);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut u = user;
        u.set(None);
        let mut m = email;
        m.set(String::new());
        let mut pw = password;
        pw.set(String::new());
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.sign_in_email(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(signed) => {
                let mut a = attempt;
                a.set(None);
                let mut u = user;
                u.set(Some(signed));
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if clears_attempt(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let user_now = user.read().clone();
    let email_now = email.read().clone();
    let password_now = password.read().clone();
    let remember_now = remember.read().clone();
    let submit_callback = callback_url.clone();
    let submit = Callback::new(move |_: ()| {
        if user.read().clone().is_some() || attempt.read().is_some() {
            return;
        }
        let current_email = email.read().clone();
        let current_password = password.read().clone();
        if let Some(message) = sign_in_issue(&current_email, &current_password) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        if revision.is_some_and(|value| !(0..=9_007_199_254_740_991).contains(&value)) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(
                "Review your current saved accounts.".to_owned(),
            )));
            return;
        }
        let Some(key) = mint_key("account-sign-in", &[&current_email]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(SignInAttempt {
            input: SignInInput {
                email: current_email,
                password: current_password,
                revision,
                callback_url: submit_callback.clone(),
                remember_me: Some(remember.read().clone()),
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let continue_target = continue_href(callback_url.as_deref());
    let continue_text = continue_label(&continue_target);
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Sign in")}
            section { class: "acc-card", aria_label: "Sign in",
                if let Some(signed) = &user_now {
                    p { class: "acc-muted", role: "status", "{signed_in_line(signed)}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "{continue_target}", "{continue_text}" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Enter your email and password to continue."
                    }
                    label { class: "acc-label", r#for: "acc-signin-email", "Email" }
                    input {
                        id: "acc-signin-email",
                        class: "acc-input",
                        r#type: "email",
                        autocomplete: "email",
                        maxlength: "320",
                        required: true,
                        disabled: busy || held,
                        value: "{email_now}",
                        aria_label: "Email",
                        oninput: move |e| {
                            let mut m = email;
                            m.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signin-password", "Password" }
                    input {
                        id: "acc-signin-password",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "current-password",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{password_now}",
                        aria_label: "Password",
                        oninput: move |e| {
                            let mut p = password;
                            p.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signin-remember", "Remember me" }
                    input {
                        id: "acc-signin-remember",
                        class: "acc-check",
                        r#type: "checkbox",
                        checked: remember_now,
                        disabled: busy || held,
                        aria_label: "Remember me",
                        onchange: move |_| {
                            let next = !remember.read().clone();
                            let mut r = remember;
                            r.set(next);
                            let mut f = failed;
                            f.set(None);
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Sign in"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry sign-in"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{sign_in_error_line(error)}" }
                    }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/forgot-password", "Forgot password" }
                        a { class: "acc-btn acc-btn-ghost", href: "/verify-email", "Verify email" }
                        a { class: "acc-btn acc-btn-ghost", href: "/signup", "Create account" }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DirectoryAttempt {
    input: DirectorySignInInput,
}

#[allow(non_snake_case)]
pub fn DirectorySignInRecord(
    port: Arc<dyn AccountPort>,
    connection_id: String,
    name: String,
    mode: String,
    revision: Option<i64>,
    next: Option<String>,
) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<DirectoryAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let username = use_signal(String::new);
    let password = use_signal(String::new);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut u = username;
        u.set(String::new());
        let mut pw = password;
        pw.set(String::new());
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.sign_in_directory(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(_) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if clears_attempt(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read();
    let username_now = username.read().clone();
    let password_now = password.read().clone();
    let available = directory_mode_available(&mode);
    let submit_connection = connection_id.clone();
    let submit = Callback::new(move |_: ()| {
        if done.read().clone() || attempt.read().is_some() {
            return;
        }
        let current_username = username.read().clone();
        let current_password = password.read().clone();
        if let Some(message) =
            directory_issue(&submit_connection, &current_username, &current_password)
        {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        if revision.is_some_and(|value| !(0..=9_007_199_254_740_991).contains(&value)) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(
                "Review your current saved accounts.".to_owned(),
            )));
            return;
        }
        let Some(key) = mint_key("account-directory-sign-in", &[&submit_connection]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(DirectoryAttempt {
            input: DirectorySignInInput {
                connection_id: submit_connection.clone(),
                username: current_username,
                password: current_password,
                revision,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let continue_target = continue_href(next.as_deref());
    let continue_text = continue_label(&continue_target);
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head(&name)}
            section { class: "acc-card", aria_label: "Directory sign-in",
                if *done_now {
                    p { class: "acc-muted", role: "status", "{directory_signed_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "{continue_target}", "{continue_text}" }
                    }
                } else if !available {
                    p { class: "acc-muted", role: "alert", "{directory_unavailable_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in with email" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Use your approved corporate identity."
                    }
                    label { class: "acc-label", r#for: "acc-directory-username", "Directory username" }
                    input {
                        id: "acc-directory-username",
                        class: "acc-input",
                        r#type: "text",
                        autocomplete: "username",
                        required: true,
                        disabled: busy || held,
                        value: "{username_now}",
                        aria_label: "Directory username",
                        oninput: move |e| {
                            let mut u = username;
                            u.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-directory-password", "Directory password" }
                    input {
                        id: "acc-directory-password",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "current-password",
                        required: true,
                        disabled: busy || held,
                        value: "{password_now}",
                        aria_label: "Directory password",
                        oninput: move |e| {
                            let mut p = password;
                            p.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Sign in with directory"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry directory sign-in"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{directory_error_line(error)}" }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct VerifyTokenAttempt {
    input: VerifyEmailTokenInput,
}

#[allow(non_snake_case)]
pub fn VerifyEmailTokenRecord(
    port: Arc<dyn AccountPort>,
    token: String,
    callback_url: Option<String>,
    revision: Option<i64>,
) -> Element {
    let token_ok = reset_token_ok(&token);
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<VerifyTokenAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let user = use_signal(|| None::<SignedUser>);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut u = user;
        u.set(None);
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.verify_email_token(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(signed) => {
                let mut a = attempt;
                a.set(None);
                let mut u = user;
                u.set(Some(signed));
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if clears_attempt(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let user_now = user.read().clone();
    let submit_token = token.clone();
    let submit_callback = callback_url.clone();
    let submit = Callback::new(move |_: ()| {
        if user.read().clone().is_some() || attempt.read().is_some() || !reset_token_ok(&submit_token)
        {
            return;
        }
        if revision.is_some_and(|value| !(0..=9_007_199_254_740_991).contains(&value)) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(
                "Review your current saved accounts.".to_owned(),
            )));
            return;
        }
        let Some(key) = mint_key("account-verify-email", &[&submit_token]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(VerifyTokenAttempt {
            input: VerifyEmailTokenInput {
                token: submit_token.clone(),
                callback_url: submit_callback.clone(),
                revision,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let dead_link = matches!(failed_now, Some(AccountError::Unauthorized));
    let continue_target = continue_href(callback_url.as_deref());
    let continue_text = continue_label(&continue_target);
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Verify your email")}
            section { class: "acc-card", aria_label: "Email verification",
                if !token_ok {
                    p { class: "acc-error", role: "alert",
                        "Verification link unavailable. This link is invalid, expired, or has been replaced by a newer request."
                    }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/verify-email",
                            "Request a new verification link"
                        }
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else if let Some(signed) = &user_now {
                    p { class: "acc-muted", role: "status", "{signed_in_line(signed)}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "{continue_target}", "{continue_text}" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Confirm this email address to finish verifying your account."
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Verify email"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry verification"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{verify_link_error_line(error)}" }
                    }
                    if dead_link {
                        div { class: "acc-tools",
                            a { class: "acc-btn acc-btn-ghost", href: "/verify-email",
                                "Request a new verification link"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SsoAuthorizeRecord(
    port: Arc<dyn AccountPort>,
    transaction: String,
    state: String,
    challenge: String,
) -> Element {
    let authorize_href = sso_authorize_href(&transaction, &state, &challenge);
    let login_href = sso_login_href(&transaction, &state, &challenge);
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| authorize_href.clone());
    let load = use_resource(move || {
        let p = live.read().clone();
        let seen = want.read().clone();
        async move {
            let result = if seen.is_some() {
                p.get_current_session().await
            } else {
                Ok(None)
            };
            (p, seen, result)
        }
    });
    if want.read().clone() != authorize_href {
        let mut w = want;
        w.set(authorize_href.clone());
    }
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let got = load.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == authorize_href)
        .map(|pair| &pair.2);
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Continue to your workspace")}
            section { class: "acc-card", aria_label: "Continue to your workspace",
                if authorize_href.is_none() {
                    p { class: "acc-muted", "{sso_expired_line()}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/login", "Sign in" }
                    }
                } else {
                    match view(shown) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => {
                            if matches!(error, AccountError::Unauthorized) {
                                rsx! {
                                    p { class: "acc-muted", "{sso_sign_in_line()}" }
                                    if let Some(href) = &login_href {
                                        div { class: "acc-tools",
                                            a { class: "acc-btn", href: "{href}", "Sign in to continue" }
                                        }
                                    }
                                }
                            } else {
                                fail_block(error, retry)
                            }
                        }
                        View::Ready(info) => {
                            match info {
                                Some(info) => {
                                    let line = sso_continue_line(info);
                                    rsx! {
                                        p { class: "acc-muted", role: "status", "{line}" }
                                        if let Some(href) = &authorize_href {
                                            div { class: "acc-tools",
                                                a { class: "acc-btn", href: "{href}", "Continue to your workspace" }
                                            }
                                        }
                                    }
                                }
                                None => {
                                    rsx! {
                                        p { class: "acc-muted", "{sso_sign_in_line()}" }
                                        if let Some(href) = &login_href {
                                            div { class: "acc-tools",
                                                a { class: "acc-btn", href: "{href}", "Sign in to continue" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn family_audiences_line(family: &Family) -> String {
    if family.audiences.is_empty() {
        "Products: Account only".to_owned()
    } else {
        format!("Products: {}", family.audiences.join(", "))
    }
}

pub fn legacy_sessions_line(count: i64) -> Option<String> {
    if count > 0 {
        Some(format!(
            "{count} other account session{} can also be ended by signing out all devices.",
            if count == 1 { "" } else { "s" }
        ))
    } else {
        None
    }
}

pub fn business_role_label(role: &str) -> String {
    if role == "it_admin" {
        "IT administrator".to_owned()
    } else {
        role.replace('_', " ")
    }
}

pub fn access_grant_issue(role: &str, scope: &str, expires_at: &str) -> Option<String> {
    let date_ok = expires_at.len() == 10
        && expires_at.as_bytes().get(4) == Some(&b'-')
        && expires_at.as_bytes().get(7) == Some(&b'-')
        && expires_at
            .bytes()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit());
    if !BUSINESS_ROLES.contains(&role)
        || !matches!(scope, "holding" | "branch" | "department")
        || !date_ok
        || (role == "it_admin" && scope != "holding")
    {
        return Some("Review the role, scope and expiry date.".to_owned());
    }
    None
}

pub fn access_receipt_line(receipt: &AccessReceipt, fallback: &str) -> String {
    receipt.message.clone().unwrap_or_else(|| fallback.to_owned())
}

pub fn company_revoke_line() -> String {
    "Company access revoked. The employee record and history remain; reactivation does not restore revoked roles.".to_owned()
}

pub fn invitation_retryable(item: &InvitationListItem) -> bool {
    item.status == "pending" && item.delivery_state.as_deref() == Some("failed")
}

pub fn invitation_revocable(item: &InvitationListItem) -> bool {
    item.status == "pending"
}

pub fn invitation_action_line(receipt: &AccessReceipt, retry: bool) -> String {
    access_receipt_line(
        receipt,
        if retry {
            "Invitation delivery retry queued."
        } else {
            "Invitation revoked."
        },
    )
}

pub fn legal_enroll_href(base: &str, token: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    if base.is_empty() || token.is_empty() || token.encode_utf16().count() > 8000 {
        return None;
    }
    Some(format!(
        "{base}#token={}",
        erpx_client::wire::escape(token)
    ))
}

pub fn legal_enroll_issue(token: &str, name: &str, password: &str) -> Option<String> {
    if token.is_empty() || token.encode_utf16().count() > 8000 {
        return Some("Open the complete invitation link from your email.".to_owned());
    }
    let name = name.trim();
    if name.is_empty() || name.encode_utf16().count() > 100 {
        return Some("Enter your name.".to_owned());
    }
    if !(12..=200).contains(&password.encode_utf16().count()) {
        return Some("Use a password of 12 to 200 characters.".to_owned());
    }
    None
}

pub fn legal_enrolled_line() -> String {
    "Check your invited email address to verify the account and return to the portal.".to_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellCurrent {
    Profile,
    Access,
    Security,
}

pub fn shell_labels(language: &str) -> (&'static str, &'static str, &'static str, &'static str, &'static str) {
    if language == "th" {
        (
            "บัญชีส่วนตัว",
            "โปรไฟล์ของฉัน",
            "สิทธิ์ของฉัน",
            "ความปลอดภัย",
            "เปลี่ยนบัญชี",
        )
    } else {
        (
            "Personal account",
            "My profile",
            "My access",
            "Security",
            "Switch account",
        )
    }
}

#[allow(non_snake_case)]
pub fn AccountShell(current: ShellCurrent, language: String, apps_href: String) -> Element {
    let (nav_label, profile_label, access_label, security_label, switch_label) =
        shell_labels(&language);
    let profile_mark = if current == ShellCurrent::Profile {
        "page"
    } else {
        "false"
    };
    let access_mark = if current == ShellCurrent::Access {
        "page"
    } else {
        "false"
    };
    let security_mark = if current == ShellCurrent::Security {
        "page"
    } else {
        "false"
    };
    rsx! {
        header { class: "acc-shell-head",
            a { class: "acc-shell-brand", href: "/",
                strong { "ERPX Account" }
            }
            nav { class: "acc-shell-nav", aria_label: "{nav_label}",
                a { href: "/my-profile", aria_current: "{profile_mark}", "{profile_label}" }
                a { href: "/my-access", aria_current: "{access_mark}", "{access_label}" }
                a { href: "/security", aria_current: "{security_mark}", "{security_label}" }
                a { href: "{apps_href}", "Apps" }
                a { href: "/login?next=%2F", "{switch_label}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NotFoundRecord(_port: Arc<dyn AccountPort>) -> Element {
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Page not found")}
            section { class: "acc-card", aria_label: "Page not found",
                p { class: "acc-muted", role: "alert",
                    "That page was not found. Open your account pages from the navigation instead."
                }
                div { class: "acc-tools",
                    a { class: "acc-btn acc-btn-ghost", href: "/my-profile", "My profile" }
                    a { class: "acc-btn acc-btn-ghost", href: "/my-access", "My access" }
                    a { class: "acc-btn acc-btn-ghost", href: "/security", "Security" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LaunchRecord(port: Arc<dyn AccountPort>, next: Option<String>) -> Element {
    let target = crate::routes::account_workspace_target(next.as_deref());
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| target.clone());
    let load = use_resource(move || {
        let p = live.read().clone();
        let seen = want.read().clone();
        async move {
            let result = if seen.is_some() {
                p.get_current_session().await
            } else {
                Ok(None)
            };
            (p, seen, result)
        }
    });
    if want.read().clone() != target {
        let mut w = want;
        w.set(target.clone());
    }
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let got = load.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == target)
        .map(|pair| &pair.2);
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Open your account page")}
            section { class: "acc-card", aria_label: "Account launch",
                match view(shown) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(info) => {
                        match crate::routes::launch_outcome(target.as_deref(), info.is_some()) {
                            crate::routes::LaunchOutcome::Go(href) => rsx! {
                                p { class: "acc-muted", role: "status", "Your sign-in is ready. Continue to your page." }
                                div { class: "acc-tools",
                                    a { class: "acc-btn", href: "{href}", "Continue" }
                                }
                            },
                            crate::routes::LaunchOutcome::Login(href) => rsx! {
                                p { class: "acc-muted", role: "status", "Sign in to continue to your page." }
                                div { class: "acc-tools",
                                    a { class: "acc-btn", href: "{href}", "Sign in to continue" }
                                }
                            },
                            crate::routes::LaunchOutcome::Invalid => rsx! {
                                p { class: "acc-error", role: "alert", "Invalid account destination." }
                            },
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LegalEnrollAttempt {
    token: String,
    name: String,
    password: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn LegalEnrollRecord(
    port: Arc<dyn AccountPort>,
    legal_base: String,
    token: String,
) -> Element {
    let link_ok = !token.is_empty() && token.encode_utf16().count() <= 8000;
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| token.clone());
    let mut want_base = use_signal(|| legal_base.clone());
    let attempt = use_signal(|| None::<LegalEnrollAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let name = use_signal(String::new);
    let password = use_signal(String::new);
    let enroll_write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.key.clone(),
                    p.enroll_legal_invitation(
                        &current.token,
                        &current.name,
                        &current.password,
                        &current.key,
                    )
                    .await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*enroll_write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if clears_attempt(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    if want.read().clone() != token
        || want_base.read().clone() != legal_base
        || !Arc::ptr_eq(&live.read(), &port)
    {
        let mut l = live;
        l.set(port.clone());
        let mut w = want;
        w.set(token.clone());
        let mut wb = want_base;
        wb.set(legal_base.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut d = done;
        d.set(false);
        let mut n = name;
        n.set(String::new());
        let mut pw = password;
        pw.set(String::new());
    }
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let name_now = name.read().clone();
    let password_now = password.read().clone();
    let submit = {
        let token = token.clone();
        Callback::new(move |_: ()| {
            if done.read().clone() || attempt.read().is_some() {
                return;
            }
            if !link_ok {
                return;
            }
            let current_name = name.read().clone();
            let current_password = password.read().clone();
            if let Some(message) =
                legal_enroll_issue(&token, &current_name, &current_password)
            {
                let mut f = failed;
                f.set(Some(AccountError::Invalid(message)));
                return;
            }
            let Some(key) = mint_key("account-legal-enroll", &[&token]) else {
                let mut f = failed;
                f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
                return;
            };
            let mut a = attempt;
            a.set(Some(LegalEnrollAttempt {
                token: token.clone(),
                name: current_name.trim().to_owned(),
                password: current_password,
                key,
            }));
            let mut f = failed;
            f.set(None);
        })
    };
    let retry_write = Callback::new(move |_: ()| {
        let mut w = enroll_write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Legal Portal enrollment")}
            section { class: "acc-card", aria_label: "Legal Portal enrollment",
                if !link_ok {
                    p { class: "acc-error", role: "alert",
                        "This enrollment link is unavailable. Ask the sender for a new invitation."
                    }
                } else if done_now {
                    p { class: "acc-muted", role: "status", "{legal_enrolled_line()}" }
                } else {
                    p { class: "acc-muted",
                        "Create an account for the email address that received this invitation. Verify that email before opening shared documents."
                    }
                    label { class: "acc-label", r#for: "acc-legal-enroll-name", "Your name" }
                    input {
                        id: "acc-legal-enroll-name",
                        class: "acc-input",
                        autocomplete: "name",
                        maxlength: "100",
                        required: true,
                        disabled: busy || held,
                        value: "{name_now}",
                        aria_label: "Your name",
                        oninput: move |e| {
                            let mut n = name;
                            n.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-legal-enroll-password", "Choose a password" }
                    input {
                        id: "acc-legal-enroll-password",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        minlength: "12",
                        maxlength: "200",
                        required: true,
                        disabled: busy || held,
                        value: "{password_now}",
                        aria_label: "Choose a password",
                        oninput: move |e| {
                            let mut p = password;
                            p.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Create invited account and send verification"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry enrollment"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{error_line(error)}" }
                    }
                }
                div { class: "acc-tools",
                    a { class: "acc-btn acc-btn-ghost", href: "/login",
                        "Already have an ERPX account? Sign in and open the portal link in your invitation."
                    }
                }
            }
        }
    }
}

pub fn legal_continue_href(holding: &str, share: &str) -> Option<String> {
    let valid = |value: &str, max: usize| {
        !value.is_empty()
            && value.chars().count() <= max
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };
    if valid(holding, 100) && valid(share, 200) {
        Some(format!(
            "/legal-portal/continue?holding={}&share={}",
            erpx_client::wire::escape(holding),
            erpx_client::wire::escape(share)
        ))
    } else {
        None
    }
}

pub fn legal_login_href(holding: &str, share: &str) -> Option<String> {
    let href = legal_continue_href(holding, share)?;
    Some(format!(
        "/login?next={}",
        erpx_client::wire::escape(&href)
    ))
}

pub fn legal_sign_in_line() -> String {
    "Sign in with your Account, then continue to the Legal Portal share.".to_owned()
}

pub fn legal_open_line(info: &SessionInfo) -> String {
    format!(
        "Signed in as {} ({}). Continue to verify this invitation against your account and open the Legal Portal share.",
        info.name, info.email
    )
}

#[allow(non_snake_case)]
pub fn LegalContinueRecord(
    port: Arc<dyn AccountPort>,
    holding: String,
    share: String,
) -> Element {
    let href = legal_continue_href(&holding, &share);
    let login_href = legal_login_href(&holding, &share);
    let live = use_signal(|| port.clone());
    let mut want = use_signal(|| href.clone());
    let load = use_resource(move || {
        let p = live.read().clone();
        let seen = want.read().clone();
        async move {
            let result = if seen.is_some() {
                p.get_current_session().await
            } else {
                Ok(None)
            };
            (p, seen, result)
        }
    });
    if want.read().clone() != href {
        let mut w = want;
        w.set(href.clone());
    }
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let got = load.read();
    let shown = (*got)
        .as_ref()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port) && pair.1 == href)
        .map(|pair| &pair.2);
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Continue to Legal Portal")}
            section { class: "acc-card", aria_label: "Legal Portal continuation",
                match &href {
                    None => rsx! {
                        p { class: "acc-error", role: "alert",
                            "Invalid invitation return. Ask the sender for a new invitation."
                        }
                    },
                    Some(href) => rsx! {
                        match view(shown) {
                            View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                            View::Fail(error) => {
                                if matches!(error, AccountError::Unauthorized) {
                                    rsx! {
                                        p { class: "acc-muted", "{legal_sign_in_line()}" }
                                        if let Some(login) = &login_href {
                                            div { class: "acc-tools",
                                                a { class: "acc-btn", href: "{login}", "Sign in to continue" }
                                            }
                                        }
                                    }
                                } else {
                                    fail_block(error, retry)
                                }
                            },
                            View::Ready(info) => {
                                match info {
                                    Some(info) => {
                                        let line = legal_open_line(info);
                                        rsx! {
                                            p { class: "acc-muted", role: "status", "{line}" }
                                            div { class: "acc-tools",
                                                a { class: "acc-btn", href: "{href}", "Continue" }
                                            }
                                        }
                                    },
                                    None => rsx! {
                                        p { class: "acc-muted", "{legal_sign_in_line()}" }
                                        if let Some(login) = &login_href {
                                            div { class: "acc-tools",
                                                a { class: "acc-btn", href: "{login}", "Sign in to continue" }
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{
        Fut, OnboardingView, SwitcherContext, SwitcherUser, WorkChoiceBranch, WorkChoiceCompany,
        WorkChoiceDepartment, WorkContextRef, WorkContextUser, WorkProblem,
    };
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::VirtualDom;
    use std::sync::{Arc, Mutex};

    struct Stub;

    impl AccountPort for Stub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }
    }

    struct ProfilePageStub;

    impl AccountPort for ProfilePageStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            Box::pin(async move { Ok(Some(sample_session_info(None))) })
        }

        fn get_time_preference<'a>(&'a self, _user_id: &'a str) -> Fut<'a, TimePreference> {
            Box::pin(async move {
                Ok(TimePreference {
                    mode: "manual".to_owned(),
                    time_zone: Some("Asia/Bangkok".to_owned()),
                    hour_cycle: "h12".to_owned(),
                    version: 4,
                })
            })
        }
    }

    fn profile_page_port() -> Arc<dyn AccountPort> {
        Arc::new(ProfilePageStub)
    }

    struct DeviceStub {
        devices: DeviceAccounts,
    }

    impl AccountPort for DeviceStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn list_device_accounts<'a>(&'a self) -> Fut<'a, DeviceAccounts> {
            let devices = self.devices.clone();
            Box::pin(async move { Ok(devices) })
        }

        fn sign_in_device_account<'a>(
            &'a self,
            _input: &'a SignInInput,
        ) -> Fut<'a, DeviceAccounts> {
            let devices = self.devices.clone();
            Box::pin(async move { Ok(devices) })
        }
    }

    fn device_port(devices: DeviceAccounts) -> Arc<dyn AccountPort> {
        Arc::new(DeviceStub { devices })
    }

    struct AssignmentStub {
        assignment: Option<Assignment>,
        error: Option<AccountError>,
    }

    impl AccountPort for AssignmentStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
            let assignment = self.assignment.clone();
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(assignment),
                }
            })
        }
    }

    fn assignment_port(assignment: Option<Assignment>) -> Arc<dyn AccountPort> {
        Arc::new(AssignmentStub {
            assignment,
            error: None,
        })
    }

    fn assignment_denied_port() -> Arc<dyn AccountPort> {
        Arc::new(AssignmentStub {
            assignment: None,
            error: Some(AccountError::Unauthorized),
        })
    }

    struct MyAccessStub {
        assignments: Vec<Assignment>,
        error: Option<AccountError>,
    }

    impl AccountPort for MyAccessStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn list_assignments<'a>(&'a self) -> Fut<'a, Vec<Assignment>> {
            let assignments = self.assignments.clone();
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(assignments),
                }
            })
        }
    }

    fn my_access_port(assignments: Vec<Assignment>) -> Arc<dyn AccountPort> {
        Arc::new(MyAccessStub {
            assignments,
            error: None,
        })
    }

    fn my_access_denied_port() -> Arc<dyn AccountPort> {
        Arc::new(MyAccessStub {
            assignments: Vec::new(),
            error: Some(AccountError::Unauthorized),
        })
    }

    struct SecurityStub {
        security: Option<Security>,
        error: Option<AccountError>,
        emergency: EmergencyStatus,
    }

    impl AccountPort for SecurityStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            let security = self.security.clone();
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(security.unwrap()),
                }
            })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_emergency<'a>(&'a self) -> Fut<'a, EmergencyStatus> {
            let emergency = self.emergency.clone();
            Box::pin(async move { Ok(emergency) })
        }
    }

    fn security_port(security: Security, emergency: EmergencyStatus) -> Arc<dyn AccountPort> {
        Arc::new(SecurityStub {
            security: Some(security),
            error: None,
            emergency,
        })
    }

    fn security_denied_port() -> Arc<dyn AccountPort> {
        Arc::new(SecurityStub {
            security: None,
            error: Some(AccountError::Unauthorized),
            emergency: EmergencyStatus {
                access: Vec::new(),
                unavailable_scopes: Vec::new(),
            },
        })
    }

    struct InvitationListStub {
        items: Vec<InvitationListItem>,
        assignments: Vec<Assignment>,
        error: Option<AccountError>,
        calls: Arc<Mutex<Vec<InvitationListScope>>>,
    }

    impl AccountPort for InvitationListStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn list_assignments<'a>(&'a self) -> Fut<'a, Vec<Assignment>> {
            let assignments = self.assignments.clone();
            Box::pin(async move { Ok(assignments) })
        }

        fn list_invitations<'a>(
            &'a self,
            scope: &'a InvitationListScope,
        ) -> Fut<'a, Vec<InvitationListItem>> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(scope.clone());
            let items = self.items.clone();
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(items),
                }
            })
        }
    }

    fn owner_assignment() -> Assignment {
        Assignment {
            role: "holding_owner".to_owned(),
            ..sample_assignment()
        }
    }

    fn invitation_list_port(
        items: Vec<InvitationListItem>,
    ) -> (Arc<dyn AccountPort>, Arc<Mutex<Vec<InvitationListScope>>>) {
        invitation_list_port_with_assignments(items, vec![owner_assignment()])
    }

    fn invitation_list_port_with_assignments(
        items: Vec<InvitationListItem>,
        assignments: Vec<Assignment>,
    ) -> (Arc<dyn AccountPort>, Arc<Mutex<Vec<InvitationListScope>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let port = Arc::new(InvitationListStub {
            items,
            assignments,
            error: None,
            calls: calls.clone(),
        });
        (port, calls)
    }

    fn invitation_list_denied_port() -> (
        Arc<dyn AccountPort>,
        Arc<Mutex<Vec<InvitationListScope>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let port = Arc::new(InvitationListStub {
            items: Vec::new(),
            assignments: vec![owner_assignment()],
            error: Some(AccountError::Unauthorized),
            calls: calls.clone(),
        });
        (port, calls)
    }

    fn sample_invitation_items() -> Vec<InvitationListItem> {
        vec![
            InvitationListItem {
                id: "inv-1".to_owned(),
                person_id: "person-1".to_owned(),
                email: "ada@example.test".to_owned(),
                status: "pending".to_owned(),
                expires_at: 1_800_000_000_000,
                delivery_state: Some("sent".to_owned()),
                attempts: Some(2),
                error: None,
                sent_at: Some(1_790_000_000_000),
            },
            InvitationListItem {
                id: "inv-2".to_owned(),
                person_id: "person-2".to_owned(),
                email: "grace@example.test".to_owned(),
                status: "expired".to_owned(),
                expires_at: 1_800_000_000_000,
                delivery_state: None,
                attempts: None,
                error: Some("delivery_failed".to_owned()),
                sent_at: None,
            },
        ]
    }

    struct ProfileImageStub {
        info: Option<SessionInfo>,
    }

    impl AccountPort for ProfileImageStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            let info = self.info.clone();
            Box::pin(async move { Ok(info) })
        }

        fn update_profile_image<'a>(
            &'a self,
            _input: &'a ProfileImageUpdate,
        ) -> Fut<'a, SessionReceipt> {
            Box::pin(async move { Ok(SessionReceipt { status: true }) })
        }
    }

    fn profile_image_port(info: Option<SessionInfo>) -> Arc<dyn AccountPort> {
        Arc::new(ProfileImageStub { info })
    }

    fn sample_session_info(image: Option<String>) -> SessionInfo {
        SessionInfo {
            user_id: "user-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            email_verified: true,
            image,
            session_id: "session-1".to_owned(),
            expires_at: "2026-12-19T08:00:00Z".to_owned(),
            created_at: "2026-12-18T08:00:00Z".to_owned(),
            updated_at: "2026-12-18T08:00:00Z".to_owned(),
        }
    }

    fn sample_assignment() -> Assignment {
        Assignment {
            id: "assignment-1".to_owned(),
            company: "Acme Ltd".to_owned(),
            role: "Finance approver".to_owned(),
            scope: "Company".to_owned(),
            expires_at: 1800000000000,
            active: true,
            identity: "local".to_owned(),
            holding_id: Some("holding-1".to_owned()),
            company_id: Some("company-1".to_owned()),
            decisions: vec![
                Decision {
                    permission: "finance.read".to_owned(),
                    result: "allowed".to_owned(),
                    reasons: vec!["Role Finance approver grants this permission.".to_owned()],
                    conditions: Vec::new(),
                },
                Decision {
                    permission: "finance.pay".to_owned(),
                    result: "unavailable".to_owned(),
                    reasons: Vec::new(),
                    conditions: Vec::new(),
                },
            ],
        }
    }

    fn sample_devices() -> DeviceAccounts {
        DeviceAccounts {
            initialized: true,
            revision: 7,
            maximum: 5,
            accounts: vec![
                DeviceAccount {
                    handle: "11111111-1111-4111-8111-111111111111".to_owned(),
                    name: "Ada Lovelace".to_owned(),
                    email: "ada@example.test".to_owned(),
                    image: None,
                    current: true,
                },
                DeviceAccount {
                    handle: "22222222-2222-4222-a222-222222222222".to_owned(),
                    name: "Grace Hopper".to_owned(),
                    email: "grace@example.test".to_owned(),
                    image: None,
                    current: false,
                },
            ],
        }
    }

    #[derive(Clone)]
    struct P {
        port: Arc<dyn AccountPort>,
    }

    #[derive(Clone)]
    struct ResetP {
        port: Arc<dyn AccountPort>,
        token: String,
    }

    #[derive(Clone)]
    struct JoinP {
        port: Arc<dyn AccountPort>,
        holding: String,
        token: String,
    }

    fn forgot(p: P) -> Element {
        ForgotPasswordRecord(p.port)
    }

    fn reset(p: ResetP) -> Element {
        ResetPasswordRecord(p.port, p.token)
    }

    fn verify(p: P) -> Element {
        VerifyEmailRecord(p.port)
    }

    fn join(p: JoinP) -> Element {
        JoinRecord(p.port, p.holding, p.token)
    }

    #[derive(Clone)]
    struct SignUpP {
        port: Arc<dyn AccountPort>,
        invitation_token: String,
    }

    fn signup(p: SignUpP) -> Element {
        SignUpRecord(p.port, p.invitation_token)
    }

    fn change_password(p: P) -> Element {
        ChangePasswordRecord(p.port)
    }

    fn verify_password(p: P) -> Element {
        VerifyPasswordRecord(p.port)
    }

    fn current_session(p: P) -> Element {
        CurrentSessionRecord(p.port)
    }

    fn profile_image(p: P) -> Element {
        ProfileImageRecord(p.port)
    }

    fn devices(p: P) -> Element {
        DeviceAccountsRecord(p.port)
    }

    #[derive(Clone)]
    struct AssignmentP {
        port: Arc<dyn AccountPort>,
        assignment_id: String,
    }

    fn assignment_detail(p: AssignmentP) -> Element {
        AssignmentDetailRecord(p.port, p.assignment_id)
    }

    fn my_access(p: P) -> Element {
        MyAccess(p.port, true)
    }

    fn security_record(p: P) -> Element {
        SecurityRecord(p.port)
    }

    #[derive(Clone)]
    struct InvitationListP {
        port: Arc<dyn AccountPort>,
    }

    fn invitation_list(p: InvitationListP) -> Element {
        InvitationListRecord(p.port)
    }

    fn owner_invitation_props(port: Arc<dyn AccountPort>) -> InvitationListP {
        InvitationListP { port }
    }

    fn stub_port() -> Arc<dyn AccountPort> {
        Arc::new(Stub)
    }

    #[derive(Clone)]
    struct DirectoryP {
        port: Arc<dyn AccountPort>,
        connection_id: String,
        name: String,
        mode: String,
        revision: Option<i64>,
        next: Option<String>,
    }

    fn directory_sign_in(p: DirectoryP) -> Element {
        DirectorySignInRecord(p.port, p.connection_id, p.name, p.mode, p.revision, p.next)
    }

    #[derive(Default)]
    struct Rendered {
        texts: Vec<String>,
    }

    impl Rendered {
        fn has(&self, needle: &str) -> bool {
            self.texts.iter().any(|text| text.contains(needle))
        }
    }

    fn collect(out: &mut Rendered, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => out.texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn render<Props: Clone + 'static>(root: fn(Props) -> Element, props: Props) -> Rendered {
        let mut dom = VirtualDom::new_with_props(root, props);
        let mut out = Rendered::default();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    fn assert_has(rendered: &Rendered, needle: &str) {
        assert!(
            rendered.has(needle),
            "missing {needle:?} in {:?}",
            rendered.texts
        );
    }

    fn assert_lacks(rendered: &Rendered, needle: &str) {
        assert!(
            !rendered.has(needle),
            "unexpected {needle:?} in {:?}",
            rendered.texts
        );
    }

    #[test]
    fn credential_helpers_mirror_server_rules() {
        assert_eq!(email_issue("ada@example.test"), None);
        assert_eq!(email_issue(" Ada@Example.test "), None);
        assert_eq!(
            email_issue("not-an-email"),
            Some("Enter a valid email address.".to_owned())
        );
        assert!(email_issue("a@b").is_some());
        assert!(email_issue("a..b@example.test").is_some());
        assert!(email_issue("\u{00e1}da@example.test").is_some());
        assert!(reset_token_ok(&"a".repeat(64)));
        assert!(reset_token_ok(&"0123456789abcdef".repeat(4)));
        assert!(!reset_token_ok(&"A".repeat(64)));
        assert!(!reset_token_ok(&"a".repeat(63)));
        assert!(!reset_token_ok(&"g".repeat(64)));
        assert!(!reset_token_ok("bad"));
        assert_eq!(join_issue("acme", &"b".repeat(64)), None);
        assert_eq!(join_issue(&"h".repeat(50), &"b".repeat(64)), None);
        assert_eq!(
            join_issue("acme", &"b".repeat(63)),
            Some("Open the current invitation link.".to_owned())
        );
        assert!(join_issue("", &"b".repeat(64)).is_some());
        assert!(join_issue(&"h".repeat(51), &"b".repeat(64)).is_some());
        assert_eq!(join_issue("acme", &"\u{1f511}".repeat(32)), None);
        assert_eq!(
            reset_link_sent_line(),
            "Check your email for the next step."
        );
        assert_eq!(
            verification_sent_line(),
            "Check your email for the next step."
        );
        assert_eq!(
            password_changed_line(),
            "Password changed. You can sign in."
        );
        assert_eq!(
            joined_line(),
            "Joined this company. Open your workspace to continue."
        );
        assert_eq!(
            reset_error_line(&AccountError::Unauthorized),
            "This link expired, was replaced or was already used. Request a new link."
        );
        assert_eq!(
            reset_error_line(&AccountError::NotFound),
            error_line(&AccountError::NotFound)
        );
    }

    #[test]
    fn emergency_issue_names_company_and_reason_alerts() {
        assert_eq!(
            emergency_issue("", "Reviewed outage response drill"),
            Some("Choose the Company and Holding for emergency access.".to_owned())
        );
        assert_eq!(
            emergency_issue("co-1", "short"),
            Some("Describe the reviewed emergency reason.".to_owned())
        );
        assert_eq!(
            emergency_issue("co-1", "Reviewed outage response drill"),
            None
        );
    }

    #[test]
    fn forgot_shows_email_field_and_submit() {
        let rendered = render(forgot, P { port: stub_port() });
        assert_has(&rendered, "Reset your password");
        assert_has(&rendered, "Email");
        assert_has(&rendered, "Send reset link");
        assert_has(&rendered, "Sign in");
        assert_has(&rendered, "/login");
    }

    struct ForgotDeniedStub;

    impl AccountPort for ForgotDeniedStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn request_password_reset<'a>(
            &'a self,
            _input: &'a PasswordResetRequest,
        ) -> Fut<'a, ()> {
            Box::pin(async move { Err(AccountError::Unauthorized) })
        }
    }

    #[test]
    fn forgot_denied_port_shows_form_with_sign_in_without_success() {
        let rendered = render(
            forgot,
            P {
                port: Arc::new(ForgotDeniedStub),
            },
        );
        assert_has(&rendered, "Send reset link");
        assert_has(&rendered, "Sign in");
        assert_has(&rendered, "/login");
        assert_lacks(&rendered, "Check your email for the next step.");
        assert_lacks(&rendered, SIGN_IN_TEXT);
    }

    #[test]
    fn forgot_denied_error_names_no_expired_session() {
        assert_eq!(
            forgot_error_line(&AccountError::Unauthorized),
            "This request was declined. Check your details and try again."
        );
        assert_eq!(
            forgot_error_line(&AccountError::Unavailable("down".to_owned())),
            "down"
        );
        assert_eq!(
            forgot_error_line(&AccountError::Invalid("bad email".to_owned())),
            "bad email"
        );
    }

    #[test]
    fn forgot_denied_clears_attempt_so_email_can_be_corrected() {
        assert!(forgot_clears_attempt(&AccountError::Unauthorized));
        assert!(forgot_clears_attempt(&AccountError::Invalid(
            "bad email".to_owned()
        )));
        assert!(forgot_clears_attempt(&AccountError::NotFound));
        assert!(!forgot_clears_attempt(&AccountError::Unavailable(
            "down".to_owned()
        )));
        assert!(!forgot_clears_attempt(&AccountError::Conflict(
            "changed".to_owned()
        )));
        assert_ne!(
            forgot_error_line(&AccountError::Unauthorized),
            reset_link_sent_line()
        );
    }

    #[test]
    fn reset_with_unusable_token_shows_unavailable_without_form() {
        let rendered = render(
            reset,
            ResetP {
                port: stub_port(),
                token: "bad".to_owned(),
            },
        );
        assert_has(&rendered, "Reset link unavailable");
        assert_has(&rendered, "Request a new reset link");
        assert_lacks(&rendered, "Change password");
    }

    #[test]
    fn reset_with_token_shows_password_fields() {
        let rendered = render(
            reset,
            ResetP {
                port: stub_port(),
                token: "a".repeat(64),
            },
        );
        assert_has(&rendered, "New password");
        assert_has(&rendered, "Confirm password");
        assert_has(&rendered, "Change password");
        assert_has(&rendered, "/login");
        assert_lacks(&rendered, "Reset link unavailable");
    }

    #[test]
    fn verify_shows_email_field_and_submit() {
        let rendered = render(verify, P { port: stub_port() });
        assert_has(&rendered, "Verify your email");
        assert_has(&rendered, "Resend verification link");
        assert_has(&rendered, "Sign in");
        assert_has(&rendered, "/login");
    }

    #[test]
    fn join_with_unusable_link_shows_unavailable_without_button() {
        let rendered = render(
            join,
            JoinP {
                port: stub_port(),
                holding: "acme".to_owned(),
                token: "short".to_owned(),
            },
        );
        assert_has(&rendered, "Invitation unavailable");
        assert_lacks(&rendered, "Join this company");
    }

    #[test]
    fn join_with_link_shows_join_button() {
        let rendered = render(
            join,
            JoinP {
                port: stub_port(),
                holding: "acme".to_owned(),
                token: "b".repeat(64),
            },
        );
        assert_has(&rendered, "Join this company");
        assert_lacks(&rendered, "Invitation unavailable");
    }

    #[test]
    fn signup_and_change_helpers_mirror_server_rules() {
        let token = "a".repeat(64);
        assert_eq!(
            signup_issue(
                "Ada Example",
                "ada@example.test",
                "correct horse battery",
                "correct horse battery",
                &token
            ),
            None
        );
        assert_eq!(
            signup_issue(
                "",
                "ada@example.test",
                "correct horse battery",
                "correct horse battery",
                &token
            ),
            Some("Enter a name of at most 100 characters.".to_owned())
        );
        assert_eq!(
            signup_issue(
                "Ada",
                "bad",
                "correct horse battery",
                "correct horse battery",
                &token
            ),
            Some("Enter a valid email address.".to_owned())
        );
        assert_eq!(
            signup_issue("Ada", "ada@example.test", "short", "short", &token),
            Some("Use a password of 12 to 128 characters.".to_owned())
        );
        assert_eq!(
            password_issue(false, &"\u{1f600}".repeat(6), &"\u{1f600}".repeat(6)),
            None
        );
        assert_eq!(
            password_issue(false, &"\u{1f600}".repeat(5), &"\u{1f600}".repeat(5)),
            Some("Use a password of 12 to 128 characters.".to_owned())
        );
        assert_eq!(
            password_issue(false, &"\u{1f600}".repeat(64), &"\u{1f600}".repeat(64)),
            None
        );
        assert_eq!(
            password_issue(false, &"\u{1f600}".repeat(65), &"\u{1f600}".repeat(65)),
            Some("Use a password of 12 to 128 characters.".to_owned())
        );
        assert_eq!(
            password_issue(true, &"\u{1f600}".repeat(65), ""),
            Some("Use a password of 1 to 128 characters.".to_owned())
        );
        let mixed_min = format!("{}\u{1f600}", "\u{0e01}".repeat(10));
        assert_eq!(password_issue(false, &mixed_min, &mixed_min), None);
        let mixed_below = format!("{}\u{1f600}", "\u{0e01}".repeat(9));
        assert_eq!(
            password_issue(false, &mixed_below, &mixed_below),
            Some("Use a password of 12 to 128 characters.".to_owned())
        );
        let mixed_max = format!("{}\u{1f600}", "\u{0e01}".repeat(126));
        assert_eq!(password_issue(false, &mixed_max, &mixed_max), None);
        let mixed_above = format!("{}\u{1f600}", "\u{0e01}".repeat(127));
        assert_eq!(
            password_issue(false, &mixed_above, &mixed_above),
            Some("Use a password of 12 to 128 characters.".to_owned())
        );
        assert_eq!(
            signup_issue(
                "Ada",
                "ada@example.test",
                &"\u{1f600}".repeat(6),
                &"\u{1f600}".repeat(6),
                &token
            ),
            None
        );
        assert_eq!(
            change_password_issue(
                "old-password-1",
                &"\u{1f600}".repeat(6),
                &"\u{1f600}".repeat(6)
            ),
            None
        );
        assert_eq!(
            signup_issue(
                "Ada",
                "ada@example.test",
                "correct horse battery",
                "correct horse battery",
                "bad"
            ),
            Some("Enter the invitation code from your invitation email.".to_owned())
        );
        assert_eq!(signup_sent_line(), "Check your email for the next step.");
        assert_eq!(
            signup_error_line(&AccountError::Unauthorized),
            "Use a current approved invitation to create an Account."
        );
        assert_eq!(
            signup_error_line(&AccountError::NotFound),
            error_line(&AccountError::NotFound)
        );
        assert_eq!(
            change_password_issue("old-password-1", "new-password-2", "new-password-2"),
            None
        );
        assert_eq!(
            change_password_issue("", "new-password-2", "new-password-2"),
            Some("Enter your current password.".to_owned())
        );
        assert_eq!(
            change_password_issue("old-password-1", "new-password-2", "different-password"),
            Some("Passwords must match.".to_owned())
        );
        assert_eq!(
            password_change_error_line(&AccountError::Unauthorized),
            "Check your current password, or sign in again."
        );
        assert_eq!(
            password_change_error_line(&AccountError::Conflict("x".to_owned())),
            "x"
        );
    }

    #[test]
    fn signup_shows_fields_and_invitation() {
        let rendered = render(
            signup,
            SignUpP {
                port: stub_port(),
                invitation_token: "a".repeat(64),
            },
        );
        assert_has(&rendered, "Create your account");
        assert_has(&rendered, "Your name");
        assert_has(&rendered, "Invitation code");
        assert_has(&rendered, "Create account");
        assert_has(&rendered, "Resend verification email");
    }

    #[test]
    fn change_password_shows_current_and_new_fields() {
        let rendered = render(
            change_password,
            P {
                port: session_gate_port(Ok(Some(sample_session_info(None)))),
            },
        );
        assert_has(&rendered, "Change password");
        assert_has(&rendered, "Current password");
        assert_has(&rendered, "Confirm new password");
    }

    #[test]
    fn current_session_helpers_follow_server_rules() {
        let info = SessionInfo {
            user_id: "user-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            email_verified: true,
            image: None,
            session_id: "session-1".to_owned(),
            expires_at: "2026-12-19T08:00:00Z".to_owned(),
            created_at: "2026-12-18T08:00:00Z".to_owned(),
            updated_at: "2026-12-18T08:00:00Z".to_owned(),
        };
        let row = current_session_row(&info);
        assert_eq!(row.id, "session-1");
        assert_eq!(row.title, "Ada Lovelace");
        assert_eq!(row.sub, "ada@example.test");
        assert_eq!(row.amount, "2026-12-19T08:00:00Z");
        assert!(can_sign_out(Some(&info)));
        assert!(!can_sign_out(None));
        assert_eq!(
            signed_out_line(),
            "Signed out on this device. Sign in again to continue."
        );
        assert_eq!(session_verified_line(&info), "Email verified.");
        let unverified = SessionInfo {
            email_verified: false,
            ..info
        };
        assert_eq!(
            session_verified_line(&unverified),
            "Email not verified yet."
        );
    }

    #[test]
    fn current_session_shows_unavailable_without_sign_out_control() {
        let rendered = render(current_session, P { port: stub_port() });
        assert_has(&rendered, "Your sign-in");
        assert_has(
            &rendered,
            "Account current sign-in read is unavailable in this port.",
        );
        assert_lacks(&rendered, "Signed out on this device");
    }

    #[test]
    fn profile_image_helpers_follow_server_rules() {
        assert_eq!(profile_image_issue("https://example.test/ada.png"), None);
        assert_eq!(
            profile_image_issue(""),
            Some("Enter a profile image address of 1 to 4096 characters.".to_owned())
        );
        assert!(profile_image_issue("   ").is_some());
        assert!(profile_image_issue("https://example.test/a b.png").is_some());
        assert!(profile_image_issue("bad\0image").is_some());
        assert!(profile_image_issue(&"a".repeat(4096)).is_none());
        assert!(profile_image_issue(&"a".repeat(4097)).is_some());
        assert!(profile_image_issue(&"\u{1f600}".repeat(2048)).is_none());
        assert!(profile_image_issue(&"\u{1f600}".repeat(2049)).is_some());
        assert_eq!(
            profile_image_saved_line(Some("https://example.test/ada.png")),
            "Profile image updated."
        );
        assert_eq!(profile_image_saved_line(None), "Profile image removed.");
        let with_image = sample_session_info(Some("https://example.test/ada.png".to_owned()));
        let without_image = sample_session_info(None);
        assert!(can_remove_image(Some(&with_image)));
        assert!(!can_remove_image(Some(&without_image)));
        assert!(!can_remove_image(None));
    }

    #[test]
    fn profile_image_shows_form_for_signed_in_user() {
        let info = sample_session_info(Some("https://example.test/ada.png".to_owned()));
        let rendered = render(profile_image, P { port: profile_image_port(Some(info)) });
        assert_has(&rendered, "Profile image");
        assert_has(&rendered, "Current profile image");
        assert_has(&rendered, "https://example.test/ada.png");
        assert_has(&rendered, "Save profile image");
        assert_has(&rendered, "Remove profile image");
    }

    #[test]
    fn profile_image_shows_no_image_without_remove_control() {
        let info = sample_session_info(None);
        let rendered = render(profile_image, P { port: profile_image_port(Some(info)) });
        assert_has(&rendered, "Profile image");
        assert_has(&rendered, "No profile image set.");
        assert_has(&rendered, "Save profile image");
    }

    #[test]
    fn profile_image_shows_empty_without_form_when_signed_out() {
        let rendered = render(profile_image, P { port: profile_image_port(None) });
        assert_has(&rendered, "Profile image");
        assert_has(&rendered, "Not signed in");
        assert_has(&rendered, "Sign in to change your profile image.");
        assert_lacks(&rendered, "Save profile image");
    }

    #[test]
    fn profile_image_shows_unavailable_without_form() {
        let rendered = render(profile_image, P { port: stub_port() });
        assert_has(&rendered, "Profile image");
        assert_has(
            &rendered,
            "Account current sign-in read is unavailable in this port.",
        );
        assert_lacks(&rendered, "Save profile image");
    }

    #[test]
    fn conflict_clears_attempt_instead_of_holding_retry() {
        let conflict = AccountError::Conflict("changed".to_owned());
        assert!(retryable(&conflict));
        assert!(clears_attempt(&conflict));
        assert!(!clears_attempt(&AccountError::Unauthorized));
        assert!(!clears_attempt(&AccountError::Unavailable(
            "down".to_owned()
        )));
        assert!(clears_attempt(&AccountError::NotFound));
        assert!(clears_attempt(&AccountError::Invalid("bad".to_owned())));
        let mut held_attempt = true;
        if clears_attempt(&conflict) {
            held_attempt = false;
        }
        assert!(!held_attempt);
        let outcomes = [
            (AccountError::Invalid("bad".to_owned()), false),
            (AccountError::NotFound, false),
            (AccountError::Conflict("changed".to_owned()), false),
            (AccountError::Unauthorized, true),
            (AccountError::Unavailable("down".to_owned()), true),
        ];
        for (error, held) in &outcomes {
            let mut attempt_held = true;
            if clears_attempt(error) {
                attempt_held = false;
            }
            assert_eq!(attempt_held && retryable(error), *held);
        }
    }

    #[derive(Clone)]
    struct SignInP {
        port: Arc<dyn AccountPort>,
        callback_url: Option<String>,
        revision: Option<i64>,
    }

    fn signin(p: SignInP) -> Element {
        SignInRecord(p.port, p.callback_url, p.revision)
    }

    #[derive(Clone)]
    struct VerifyTokenP {
        port: Arc<dyn AccountPort>,
        token: String,
        callback_url: Option<String>,
        revision: Option<i64>,
    }

    fn verify_token(p: VerifyTokenP) -> Element {
        VerifyEmailTokenRecord(p.port, p.token, p.callback_url, p.revision)
    }

    #[test]
    fn sign_in_helpers_mirror_server_rules() {
        assert_eq!(sign_in_issue("ada@example.test", "legacy"), None);
        assert_eq!(
            sign_in_issue("ada@example.test", "correct horse battery"),
            None
        );
        assert_eq!(
            sign_in_issue("not-an-email", "correct horse"),
            Some("Enter a valid email address.".to_owned())
        );
        assert_eq!(
            sign_in_issue("ada@example.test", ""),
            Some("Enter your password.".to_owned())
        );
        assert_eq!(
            sign_in_issue("ada@example.test", &"x".repeat(129)),
            Some("Use a password of at most 128 characters.".to_owned())
        );
        assert_eq!(
            sign_in_issue("ada@example.test", &"\u{1f511}".repeat(65)),
            Some("Use a password of at most 128 characters.".to_owned())
        );
        assert_eq!(
            sign_in_error_line(&AccountError::Unauthorized),
            "Check your email, password or approved Directory sign-in."
        );
        assert_eq!(
            sign_in_error_line(&AccountError::Conflict("changed".to_owned())),
            "changed"
        );
        assert_eq!(
            verify_link_error_line(&AccountError::Unauthorized),
            "This link expired, was replaced or was already used. Request a new link."
        );
        assert_eq!(
            verify_link_error_line(&AccountError::NotFound),
            error_line(&AccountError::NotFound)
        );
        let user = SignedUser {
            id: "user-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            email_verified: true,
            image: None,
        };
        assert_eq!(signed_in_line(&user), "Signed in as Ada Lovelace.");
    }

    #[test]
    fn signin_shows_fields_remember_and_links() {
        let rendered = render(
            signin,
            SignInP {
                port: stub_port(),
                callback_url: Some("/my-profile".to_owned()),
                revision: Some(3),
            },
        );
        assert_has(&rendered, "Sign in");
        assert_has(&rendered, "Email");
        assert_has(&rendered, "Password");
        assert_has(&rendered, "Remember me");
        assert_has(&rendered, "Forgot password");
        assert_has(&rendered, "Verify email");
        assert_has(&rendered, "/verify-email");
        assert_has(&rendered, "Create account");
    }

    #[test]
    fn verify_token_with_unusable_token_shows_unavailable_without_button() {
        let rendered = render(
            verify_token,
            VerifyTokenP {
                port: stub_port(),
                token: "bad".to_owned(),
                callback_url: None,
                revision: None,
            },
        );
        assert_has(&rendered, "Verification link unavailable");
        assert_has(&rendered, "Request a new verification link");
        assert_lacks(&rendered, "Verify email");
    }

    #[test]
    fn verify_token_with_token_shows_verify_button() {
        let rendered = render(
            verify_token,
            VerifyTokenP {
                port: stub_port(),
                token: "c".repeat(64),
                callback_url: Some("/onboarding".to_owned()),
                revision: Some(0),
            },
        );
        assert_has(&rendered, "Verify your email");
        assert_has(&rendered, "Verify email");
        assert_lacks(&rendered, "Verification link unavailable");
    }

    #[test]
    fn device_sign_in_helpers_follow_server_rules() {
        assert_eq!(device_sign_in_issue("ada@example.test", "legacy"), None);
        assert_eq!(
            device_sign_in_issue("ada@example.test", "correct horse battery"),
            None
        );
        assert_eq!(
            device_sign_in_issue("not-an-email", "legacy"),
            Some("Enter a valid email address.".to_owned())
        );
        assert_eq!(
            device_sign_in_issue("ada@example.test", ""),
            Some("Enter your password.".to_owned())
        );
        assert_eq!(
            device_sign_in_issue("ada@example.test", &"x".repeat(129)),
            Some("Use a password of at most 128 characters.".to_owned())
        );
        let devices = sample_devices();
        assert_eq!(
            device_signed_in_line(&devices),
            "This device now uses Ada Lovelace (ada@example.test)."
        );
        let empty = DeviceAccounts {
            initialized: true,
            revision: 0,
            maximum: 5,
            accounts: Vec::new(),
        };
        assert_eq!(device_signed_in_line(&empty), "Signed in on this device.");
        assert_eq!(
            sign_in_error_line(&AccountError::Unauthorized),
            "Check your email, password or approved Directory sign-in."
        );
        assert_eq!(
            sign_in_error_line(&AccountError::Conflict(
                "Remove a saved account before adding another.".to_owned()
            )),
            "Remove a saved account before adding another."
        );
    }

    #[test]
    fn devices_empty_shows_add_account_sign_in_form() {
        let rendered = render(
            devices,
            P {
                port: device_port(DeviceAccounts {
                    initialized: true,
                    revision: 0,
                    maximum: 5,
                    accounts: Vec::new(),
                }),
            },
        );
        assert_has(&rendered, "No saved accounts yet");
        assert_has(
            &rendered,
            "Sign in with an account to save it on this device.",
        );
        assert_has(&rendered, "Add an account on this device");
        assert_has(&rendered, "Email");
        assert_has(&rendered, "Password");
        assert_has(&rendered, "Sign in on this device");
        assert_lacks(&rendered, "Use this account");
    }

    #[test]
    fn devices_populated_shows_saved_accounts_and_sign_in_form() {
        let rendered = render(
            devices,
            P {
                port: device_port(sample_devices()),
            },
        );
        assert_has(&rendered, "Ada Lovelace");
        assert_has(&rendered, "Current account");
        assert_has(&rendered, "Use this account");
        assert_has(&rendered, "Add an account on this device");
        assert_has(&rendered, "Sign in on this device");
        assert_lacks(&rendered, "No saved accounts yet");
    }

    #[test]
    fn devices_read_error_hides_sign_in_form() {
        let rendered = render(devices, P { port: stub_port() });
        assert_has(
            &rendered,
            "Account saved accounts read is unavailable in this port.",
        );
        assert_lacks(&rendered, "Sign in on this device");
        assert_lacks(&rendered, "Use this account");
    }

    struct DeviceInitStub {
        inits: Arc<Mutex<Vec<i64>>>,
    }

    impl AccountPort for DeviceInitStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn list_device_accounts<'a>(&'a self) -> Fut<'a, DeviceAccounts> {
            let revision = self.inits.lock().expect("inits lock").len() as i64 + 1;
            Box::pin(async move {
                Ok(DeviceAccounts {
                    initialized: false,
                    revision,
                    maximum: 5,
                    accounts: Vec::new(),
                })
            })
        }

        fn initialize_device_accounts<'a>(
            &'a self,
            input: &'a DeviceInitializeInput,
        ) -> Fut<'a, DeviceAccounts> {
            let inits = self.inits.clone();
            let revision = input.revision.unwrap_or(0);
            Box::pin(async move {
                inits.lock().expect("inits lock").push(revision);
                Err(AccountError::Conflict(
                    "Saved accounts changed. Review and retry.".to_owned(),
                ))
            })
        }
    }

    #[test]
    fn device_initialize_conflict_does_not_auto_retry() {
        let inits = Arc::new(Mutex::new(Vec::new()));
        let port = Arc::new(DeviceInitStub { inits: inits.clone() });
        let rendered = render(devices, P { port });
        assert_eq!(inits.lock().expect("inits lock").len(), 1);
        assert_has(&rendered, "Saved accounts changed. Review and retry.");
        assert_has(&rendered, "Retry saved accounts");
    }

    #[test]
    fn verify_password_helpers_mirror_server_rules() {
        assert_eq!(
            verify_password_issue(""),
            Some("Enter your password.".to_owned())
        );
        assert_eq!(
            verify_password_issue(&"a".repeat(129)),
            Some("Use a password of at most 128 characters.".to_owned())
        );
        assert_eq!(verify_password_issue("\u{1f511}".repeat(64).as_str()), None);
        assert_eq!(verify_password_issue("old-password-1"), None);
        assert_eq!(
            password_verified_line(&SessionReceipt { status: true }),
            "Password confirmed."
        );
        assert_eq!(
            verify_password_error_line(&AccountError::Unauthorized),
            "Check your password, or sign in again."
        );
        assert_eq!(
            verify_password_error_line(&AccountError::Invalid(
                "Invalid password".to_owned()
            )),
            "Invalid password"
        );
        assert_eq!(
            verify_password_error_line(&AccountError::Unavailable(
                "connection refused".to_owned()
            )),
            "connection refused"
        );
    }

    #[test]
    fn verify_password_shows_password_field_and_submit() {
        let rendered = render(
            verify_password,
            P {
                port: session_gate_port(Ok(Some(sample_session_info(None)))),
            },
        );
        assert_has(&rendered, "Confirm password");
        assert_has(&rendered, "Current password");
        assert_has(
            &rendered,
            "Enter your current Account password to continue.",
        );
        assert_lacks(&rendered, "Password confirmed.");
    }

    #[test]
    fn assignment_id_helpers_mirror_server_rules() {
        let long = "a".repeat(201);
        for id in ["", "a/b", "a b", "a\nb", long.as_str(), "café-1"] {
            assert_eq!(
                assignment_id_issue(id),
                Some("Select a current assignment.".to_owned()),
                "{id:?}"
            );
        }
        assert_eq!(assignment_id_issue("assignment-1"), None);
        assert_eq!(assignment_id_issue("a:b.c_d-e9"), None);
        assert_eq!(assignment_id_issue(&"a".repeat(200)), None);
        assert_eq!(assignment_absent_line(), "That assignment was not found.");
    }

    #[test]
    fn assignment_detail_shows_assignment_and_visible_decisions_only() {
        let rendered = render(
            assignment_detail,
            AssignmentP {
                port: assignment_port(Some(sample_assignment())),
                assignment_id: "assignment-1".to_owned(),
            },
        );
        assert_has(&rendered, "Assignment details");
        assert_has(&rendered, "Finance approver");
        assert_has(&rendered, "Acme Ltd");
        assert_has(&rendered, "finance.read: allowed.");
        assert_lacks(&rendered, "finance.pay");
        assert_lacks(&rendered, "Assignment not found");
    }

    #[test]
    fn assignment_detail_without_decisions_shows_empty_decisions_line() {
        let mut assignment = sample_assignment();
        assignment.decisions = Vec::new();
        let rendered = render(
            assignment_detail,
            AssignmentP {
                port: assignment_port(Some(assignment)),
                assignment_id: "assignment-1".to_owned(),
            },
        );
        assert_has(&rendered, "Finance approver");
        assert_has(
            &rendered,
            "No permission decisions listed for this assignment.",
        );
    }

    #[test]
    fn assignment_detail_absent_shows_not_found_without_row() {
        let rendered = render(
            assignment_detail,
            AssignmentP {
                port: assignment_port(None),
                assignment_id: "assignment-9".to_owned(),
            },
        );
        assert_has(&rendered, "Assignment not found");
        assert_has(&rendered, "That assignment was not found.");
        assert_lacks(&rendered, "Finance approver");
    }

    #[test]
    fn assignment_detail_unusable_id_shows_select_without_data() {
        let rendered = render(
            assignment_detail,
            AssignmentP {
                port: assignment_port(Some(sample_assignment())),
                assignment_id: "a/b".to_owned(),
            },
        );
        assert_has(&rendered, "Select a current assignment.");
        assert_lacks(&rendered, "Finance approver");
        assert_lacks(&rendered, "Assignment not found");
    }

    #[test]
    fn assignment_detail_denied_shows_sign_in_required_without_data() {
        let rendered = render(
            assignment_detail,
            AssignmentP {
                port: assignment_denied_port(),
                assignment_id: "assignment-1".to_owned(),
            },
        );
        assert_has(
            &rendered,
            "Sign-in required — your session has expired. Sign in again, then try again.",
        );
        assert_lacks(&rendered, "Finance approver");
    }

    #[test]
    fn my_access_shows_intro_links_roles_and_visible_decisions() {
        let rendered = render(
            my_access,
            P {
                port: my_access_port(vec![sample_assignment()]),
            },
        );
        assert_has(&rendered, "My access");
        assert_has(
            &rendered,
            "Each role is evaluated separately. Select a work role in your workspace to use its permissions.",
        );
        assert_has(&rendered, "Open workspace");
        assert_has(&rendered, "Authenticator & sessions");
        assert_has(&rendered, "Roles & permissions");
        assert_has(&rendered, "Finance approver");
        assert_has(&rendered, "finance.read: allowed.");
        assert_lacks(&rendered, "finance.pay");
        assert_lacks(&rendered, "No assignments yet");
    }

    #[test]
    fn my_access_empty_shows_intro_links_and_no_assignments() {
        let rendered = render(
            my_access,
            P {
                port: my_access_port(Vec::new()),
            },
        );
        assert_has(
            &rendered,
            "Each role is evaluated separately. Select a work role in your workspace to use its permissions.",
        );
        assert_has(&rendered, "account-roles");
        assert_has(&rendered, "Roles & permissions");
        assert_has(&rendered, "No assignments yet");
        assert_has(&rendered, "Open workspace");
        assert_has(&rendered, "Authenticator & sessions");
        assert_lacks(&rendered, "Finance approver");
    }

    #[test]
    fn my_access_denied_shows_sign_in_link_without_data() {
        let rendered = render(
            my_access,
            P {
                port: my_access_denied_port(),
            },
        );
        assert_eq!(my_access_login_href(), "/login?next=%2Fmy-access");
        assert_has(
            &rendered,
            "Sign-in required — your session has expired. Sign in again, then try again.",
        );
        assert_has(&rendered, "/login?next=%2Fmy-access");
        assert_has(&rendered, "Sign in to continue");
        assert_lacks(&rendered, "Finance approver");
        assert_lacks(
            &rendered,
            "Each role is evaluated separately. Select a work role in your workspace to use its permissions.",
        );
    }

    #[test]
    fn security_denied_shows_sign_in_link_without_controls() {
        let rendered = render(
            security_record,
            P {
                port: security_denied_port(),
            },
        );
        assert_eq!(security_login_href(), "/login?next=%2Fsecurity");
        assert_has(
            &rendered,
            "Sign-in required — your session has expired. Sign in again, then try again.",
        );
        assert_has(&rendered, "/login?next=%2Fsecurity");
        assert_has(&rendered, "Sign in to continue");
        assert_lacks(&rendered, "Manage your authenticator and activate protected emergency access.");
        assert_lacks(&rendered, "Reload sessions");
        assert_lacks(&rendered, "Sign out all devices");
    }

    #[test]
    fn security_load_failure_shows_error_without_controls() {
        let rendered = render(
            security_record,
            P {
                port: Arc::new(SecurityStub {
                    security: None,
                    error: Some(AccountError::Unavailable(
                        "Account security is unavailable.".to_owned(),
                    )),
                    emergency: EmergencyStatus {
                        access: Vec::new(),
                        unavailable_scopes: Vec::new(),
                    },
                }),
            },
        );
        assert_has(&rendered, "Account security is unavailable.");
        assert_has(&rendered, "Retry");
        assert_lacks(&rendered, "/login?next=%2Fsecurity");
        assert_lacks(&rendered, "Manage your authenticator and activate protected emergency access.");
        assert_lacks(&rendered, "View all my access");
        assert_lacks(&rendered, "Set up authenticator");
        assert_lacks(&rendered, "Reload sessions");
        assert_lacks(&rendered, "Sign out all devices");
        assert_lacks(&rendered, "Activate temporary access");
    }

    #[test]
    fn security_ready_shows_intro_links_reload_empty_and_deactivate_reason() {
        assert_eq!(
            emergency_deactivate_reason(),
            "Temporary access is no longer required."
        );
        assert_eq!(
            emergency_issue("co-1", emergency_deactivate_reason()),
            None
        );
        let rendered = render(
            security_record,
            P {
                port: security_port(
                    Security {
                        account_key: "account-1".to_owned(),
                        revision: "rev-1".to_owned(),
                        mfa_enabled: true,
                        mfa_fresh_until: Some(999),
                        families: Vec::new(),
                        legacy_sessions: 0,
                    },
                    EmergencyStatus {
                        access: vec![EmergencyAccessRow {
                            company_id: "co-1".to_owned(),
                            holding_slug: None,
                            scope_label: "Platform".to_owned(),
                            reason: "Reviewed recovery".to_owned(),
                            expires_at: 999,
                        }],
                        unavailable_scopes: Vec::new(),
                    },
                ),
            },
        );
        assert_has(
            &rendered,
            "Manage your authenticator and activate protected emergency access.",
        );
        assert_has(&rendered, "View all my access");
        assert_has(&rendered, "/my-access");
        assert_has(&rendered, "Return to your account");
        assert_has(&rendered, "/my-profile");
        assert_has(&rendered, "Sign-ins & devices");
        assert_has(&rendered, "Reload sessions");
        assert_has(&rendered, "No sign-ins listed.");
        assert_has(&rendered, "Deactivate for this session");
        assert_lacks(&rendered, "No temporary emergency access is active in this session.");
    }

    #[test]
    fn directory_helpers_follow_server_rules() {
        let good = "123e4567-e89b-42d3-a456-426614174000";
        assert_eq!(directory_issue(good, "ada", "secret"), None);
        assert_eq!(
            directory_issue("00000000-0000-0000-0000-000000000000", "ada", "secret"),
            None
        );
        assert_eq!(
            directory_issue("123e4567-e89b-92d3-a456-426614174000", "ada", "secret"),
            Some("Choose an approved directory connection.".to_owned())
        );
        assert_eq!(
            directory_issue(good, "", "secret"),
            Some("Enter your directory credentials.".to_owned())
        );
        assert_eq!(directory_issue(good, &"\u{1f600}".repeat(100), "secret"), None);
        assert_eq!(
            directory_issue(good, &"\u{1f600}".repeat(101), "secret"),
            Some("Enter your directory credentials.".to_owned())
        );
        assert_eq!(
            directory_issue(good, "ada", ""),
            Some("Enter your directory credentials.".to_owned())
        );
        assert_eq!(directory_issue(good, "ada", &"\u{1f600}".repeat(512)), None);
        assert_eq!(
            directory_issue(good, "ada", &"\u{1f600}".repeat(513)),
            Some("Enter your directory credentials.".to_owned())
        );
        assert!(directory_mode_available("ldaps"));
        assert!(!directory_mode_available("oidc"));
        assert!(!directory_mode_available(""));
        assert_eq!(
            directory_error_line(&AccountError::Unauthorized),
            "Directory sign-in failed. Check your credentials and approved access."
        );
        assert_eq!(
            directory_error_line(&AccountError::NotFound),
            "That record was not found."
        );
        assert_eq!(
            directory_signed_line(),
            "Signed in with your directory account."
        );
    }

    #[test]
    fn directory_ldaps_shows_credentials_form() {
        let rendered = render(
            directory_sign_in,
            DirectoryP {
                port: stub_port(),
                connection_id: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
                name: "Acme Directory".to_owned(),
                mode: "ldaps".to_owned(),
                revision: None,
                next: None,
            },
        );
        assert_has(&rendered, "Acme Directory");
        assert_has(&rendered, "Use your approved corporate identity.");
        assert_has(&rendered, "Sign in with directory");
        assert_lacks(&rendered, "unavailable here");
    }

    #[test]
    fn directory_oidc_shows_unavailable_without_form() {
        let rendered = render(
            directory_sign_in,
            DirectoryP {
                port: stub_port(),
                connection_id: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
                name: "Acme Directory".to_owned(),
                mode: "oidc".to_owned(),
                revision: None,
                next: None,
            },
        );
        assert_has(&rendered, "Acme Directory");
        assert_has(
            &rendered,
            "Corporate single sign-on is unavailable here. Sign in with your email instead.",
        );
        assert_lacks(&rendered, "Sign in with directory");
    }

    #[test]
    fn continue_href_keeps_validated_returns_and_falls_back_home() {
        assert_eq!(continue_href(None), "/");
        assert_eq!(continue_label("/"), "Open workspace");
        assert_eq!(continue_href(Some("/my-access")), "/my-access");
        assert_eq!(continue_label("/my-access"), "Continue");
        let authorize =
            "/sso/authorize?transaction=t&state=s&challenge=c";
        assert_eq!(continue_href(Some(authorize)), authorize);
        assert_eq!(continue_href(Some("//evil.example.test")), "/");
        assert_eq!(continue_href(Some("https://evil.example.test")), "/");
        assert_eq!(continue_href(Some("/%2f%2fevil.example.test")), "/");
        assert_eq!(continue_href(Some("/x y")), "/");
        assert_eq!(continue_href(Some("")), "/");
    }

    #[test]
    fn sso_authorize_href_mirrors_login_transaction_shapes() {
        let transaction = "123e4567-e89b-42d3-a456-426614174000";
        let state = "s".repeat(43);
        let challenge = "c".repeat(43);
        assert_eq!(
            sso_authorize_href(transaction, &state, &challenge),
            Some(format!(
                "/sso/authorize?transaction={transaction}&state={state}&challenge={challenge}"
            ))
        );
        assert_eq!(
            sso_authorize_href(
                "123E4567-E89B-42D3-A456-426614174000",
                &state,
                &challenge
            ),
            None
        );
        assert_eq!(
            sso_authorize_href(transaction, &"s".repeat(42), &challenge),
            None
        );
        assert_eq!(
            sso_authorize_href(transaction, &state, &format!("{}+", "c".repeat(42))),
            None
        );
        assert_eq!(sso_authorize_href("short", &state, &challenge), None);
    }

    #[test]
    fn invitation_helpers_follow_server_scope_and_delivery_rules() {
        assert_eq!(
            invitation_list_scope(&[owner_assignment()]),
            Some(InvitationListScope {
                holding_id: "holding-1".to_owned(),
                company_id: "company-1".to_owned(),
                branch_id: None,
            })
        );
        assert_eq!(invitation_list_scope(&[]), None);
        let mut finance = owner_assignment();
        finance.role = "finance".to_owned();
        assert_eq!(invitation_list_scope(&[finance]), None);
        let mut cased = owner_assignment();
        cased.role = "Holding_owner".to_owned();
        assert_eq!(invitation_list_scope(&[cased]), None);
        let mut inactive = owner_assignment();
        inactive.active = false;
        assert_eq!(invitation_list_scope(&[inactive]), None);
        let mut no_holding = owner_assignment();
        no_holding.holding_id = None;
        assert_eq!(invitation_list_scope(&[no_holding]), None);
        let mut bad_holding = owner_assignment();
        bad_holding.holding_id = Some("bad holding".to_owned());
        assert_eq!(invitation_list_scope(&[bad_holding]), None);
        let mut bad_company = owner_assignment();
        bad_company.company_id = Some("co/1".to_owned());
        assert_eq!(invitation_list_scope(&[bad_company]), None);
        let mut no_company = owner_assignment();
        no_company.company_id = None;
        assert_eq!(invitation_list_scope(&[no_company]), None);
        assert_eq!(
            invitation_list_unavailable_line(),
            "Activation invitations are available to the holding owner."
        );
        for (state, label) in [
            ("awaiting_approval", "Waiting for independent approval"),
            ("queued", "Queued for email delivery"),
            ("running", "Sending email"),
            ("sent", "Email sent"),
            ("failed", "Email delivery failed"),
            ("cancelled", "Delivery cancelled"),
            ("custom_state", "custom_state"),
        ] {
            assert_eq!(invitation_delivery_label(Some(state)), label, "{state}");
        }
        assert_eq!(
            invitation_delivery_label(None),
            "Legacy invitation — no delivery job"
        );
        let items = sample_invitation_items();
        let first = invitation_row(&items[0]);
        assert_eq!(first.id, "inv-1");
        assert_eq!(first.title, "ada@example.test");
        assert_eq!(first.sub, "Email sent · 2 attempts · 1790000000000");
        assert_eq!(first.amount, "pending");
        let second = invitation_row(&items[1]);
        assert_eq!(
            second.sub,
            "Legacy invitation — no delivery job · delivery failed"
        );
        assert_eq!(second.amount, "expired");
    }

    #[test]
    fn invitation_list_shows_rows_for_holding_owner() {
        let (port, calls) = invitation_list_port(sample_invitation_items());
        let rendered = render(invitation_list, owner_invitation_props(port));
        assert_has(&rendered, "Activation invitations");
        assert_has(&rendered, "ada@example.test");
        assert_has(&rendered, "Email sent");
        assert_has(&rendered, "2 attempts");
        assert_has(&rendered, "pending");
        assert_has(&rendered, "grace@example.test");
        assert_has(&rendered, "Legacy invitation — no delivery job");
        assert_has(&rendered, "delivery failed");
        assert_has(&rendered, "expired");
        assert_lacks(&rendered, "No activation invitations yet.");
        assert_eq!(
            calls.lock().expect("calls lock").clone(),
            vec![InvitationListScope {
                holding_id: "holding-1".to_owned(),
                company_id: "company-1".to_owned(),
                branch_id: None,
            }]
        );
    }

    #[test]
    fn invitation_list_empty_shows_empty_line() {
        let (port, calls) = invitation_list_port(Vec::new());
        let rendered = render(invitation_list, owner_invitation_props(port));
        assert_has(&rendered, "Activation invitations");
        assert_has(&rendered, "No activation invitations yet.");
        assert_lacks(&rendered, "ada@example.test");
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
    }

    #[test]
    fn invitation_list_without_owner_role_shows_unavailable_without_call() {
        let mut finance = owner_assignment();
        finance.role = "finance".to_owned();
        let (port, calls) =
            invitation_list_port_with_assignments(sample_invitation_items(), vec![finance]);
        let rendered = render(invitation_list, owner_invitation_props(port));
        assert_has(&rendered, "Activation invitations");
        assert_has(
            &rendered,
            "Activation invitations are available to the holding owner.",
        );
        assert_lacks(&rendered, "ada@example.test");
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn invitation_list_bad_scope_shows_unavailable_without_call() {
        let mut unscoped = owner_assignment();
        unscoped.holding_id = None;
        let (port, calls) =
            invitation_list_port_with_assignments(sample_invitation_items(), vec![unscoped]);
        let rendered = render(invitation_list, owner_invitation_props(port));
        assert_has(
            &rendered,
            "Activation invitations are available to the holding owner.",
        );
        assert_lacks(&rendered, "ada@example.test");
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn invitation_list_denied_shows_sign_in_required_without_data() {
        let (port, calls) = invitation_list_denied_port();
        let rendered = render(invitation_list, owner_invitation_props(port));
        assert_has(
            &rendered,
            "Sign-in required — your session has expired. Sign in again, then try again.",
        );
        assert_lacks(&rendered, "ada@example.test");
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
    }

    struct WorkContextStub {
        data: Option<WorkContext>,
        error: Option<AccountError>,
        calls: Arc<Mutex<Vec<WorkContextQuery>>>,
        pending_for: Option<String>,
    }

    impl AccountPort for WorkContextStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_work_context<'a>(&'a self, query: &'a WorkContextQuery) -> Fut<'a, WorkContext> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(query.clone());
            if self.pending_for.is_some()
                && self.pending_for.as_deref() == query.company_id.as_deref()
            {
                return Box::pin(std::future::pending::<Result<WorkContext, AccountError>>());
            }
            let data = self.data.clone();
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => match data {
                        Some(data) => Ok(data),
                        None => Err(AccountError::Unavailable("stub".to_owned())),
                    },
                }
            })
        }
    }

    fn work_context_port(
        data: WorkContext,
    ) -> (Arc<dyn AccountPort>, Arc<Mutex<Vec<WorkContextQuery>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let port = Arc::new(WorkContextStub {
            data: Some(data),
            error: None,
            calls: calls.clone(),
            pending_for: None,
        });
        (port, calls)
    }

    fn work_context_denied_port() -> (
        Arc<dyn AccountPort>,
        Arc<Mutex<Vec<WorkContextQuery>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let port = Arc::new(WorkContextStub {
            data: None,
            error: Some(AccountError::Unauthorized),
            calls: calls.clone(),
            pending_for: None,
        });
        (port, calls)
    }

    fn sample_work_ready() -> WorkContext {
        WorkContext {
            user: WorkContextUser {
                id: "user-1".to_owned(),
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
            },
            from: "/holdings/acme/front".to_owned(),
            status: "ready".to_owned(),
            same_workspace: true,
            can_use_workspace: true,
            requires_workspace_selection: false,
            current: Some(WorkCurrent::Branch {
                holding_slug: "acme".to_owned(),
                company_id: "co-1".to_owned(),
                branch_id: "br-1".to_owned(),
            }),
            can_manage_erpx: false,
            assignments: vec![WorkAssignment {
                id: "asg-1".to_owned(),
                role: "finance".to_owned(),
                scope_kind: "branch".to_owned(),
                company_id: Some("co-1".to_owned()),
                scope_node_id: Some("br-1".to_owned()),
            }],
            assignment_id: Some("asg-1".to_owned()),
            revision: 7,
            context: Some(WorkContextRef {
                user_id: "user-1".to_owned(),
                company_id: "co-1".to_owned(),
                assignment_id: "asg-1".to_owned(),
                revision: 7,
            }),
            problem: None,
            choices: vec![WorkChoice::Holding {
                holding_slug: "acme".to_owned(),
                label: "Acme Group".to_owned(),
                companies: vec![WorkChoiceCompany {
                    id: "co-1".to_owned(),
                    label: "Acme Ltd".to_owned(),
                    destination: Some("/holdings/acme".to_owned()),
                    branches: vec![WorkChoiceBranch {
                        id: "br-1".to_owned(),
                        label: "Bangkok".to_owned(),
                        destination: Some("/holdings/acme/branches/bangkok".to_owned()),
                        departments: vec![WorkChoiceDepartment {
                            id: "dept-1".to_owned(),
                            label: "Sales".to_owned(),
                            destination:
                                "/holdings/acme/branches/bangkok/departments/sales".to_owned(),
                        }],
                    }],
                    departments: Vec::new(),
                }],
            }],
        }
    }

    fn sample_work_role_required() -> WorkContext {
        let mut data = sample_work_ready();
        data.status = "role-required".to_owned();
        data.same_workspace = false;
        data.can_use_workspace = false;
        data.current = Some(WorkCurrent::Holding {
            holding_slug: "acme".to_owned(),
            company_id: "co-1".to_owned(),
        });
        data.assignment_id = None;
        data.revision = 0;
        data.context = None;
        data.problem = Some(WorkProblem {
            code: "WORK_ROLE_REQUIRED".to_owned(),
            message: "Choose an available role for this workspace.".to_owned(),
        });
        data
    }

    #[derive(Clone)]
    struct WorkContextP {
        port: Arc<dyn AccountPort>,
        from: String,
        company_id: Option<String>,
    }

    fn work_context(p: WorkContextP) -> Element {
        WorkContextRecord(p.port, p.from, p.company_id)
    }

    fn work_props(port: Arc<dyn AccountPort>) -> WorkContextP {
        WorkContextP {
            port,
            from: "/holdings/acme/front".to_owned(),
            company_id: Some("co-1".to_owned()),
        }
    }

    #[test]
    fn work_helpers_follow_server_query_status_and_scope_rules() {
        assert_eq!(work_context_issue("/holdings/acme/front", Some("co-1")), None);
        assert_eq!(work_context_issue("/platform/manage", None), None);
        for (from, company) in [
            ("", "co-1"),
            ("/settings", "co-1"),
            ("/holdings/", "co-1"),
            ("/holdings//front", "co-1"),
            ("/holdings/acme/front", ""),
        ] {
            assert_eq!(
                work_context_issue(from, Some(company)),
                Some("Use the current workspace page.".to_owned()),
                "{from} {company}"
            );
        }
        let mut data = sample_work_ready();
        assert_eq!(work_status_line(&data), "This workspace is ready to use.");
        data.status = "role-required".to_owned();
        assert_eq!(
            work_status_line(&data),
            "Choose a role for this workspace."
        );
        data.status = "workspace-required".to_owned();
        assert_eq!(work_status_line(&data), "Choose a workspace to continue.");
        data.status = "forbidden".to_owned();
        assert_eq!(
            work_status_line(&data),
            "This workspace is not available to your account."
        );
        data.status = "custom".to_owned();
        assert_eq!(work_status_line(&data), "custom");
        let ready = sample_work_ready();
        assert_eq!(
            work_current_line(&ready),
            Some("acme · company co-1 · branch br-1".to_owned())
        );
        assert_eq!(
            work_selected_line(&ready),
            "Selected role asg-1 · revision 7."
        );
        let role_required = sample_work_role_required();
        assert_eq!(
            work_current_line(&role_required),
            Some("acme · company co-1".to_owned())
        );
        assert_eq!(
            work_selected_line(&role_required),
            "No role is selected for this workspace yet."
        );
        let mut bare = ready.clone();
        bare.current = None;
        assert_eq!(work_current_line(&bare), None);
        bare.current = Some(WorkCurrent::Platform);
        assert_eq!(work_current_line(&bare), Some("Platform workspace".to_owned()));
        bare.current = Some(WorkCurrent::Department {
            holding_slug: "acme".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: Some("br-1".to_owned()),
            department_id: "dept-1".to_owned(),
        });
        assert_eq!(
            work_current_line(&bare),
            Some("acme · company co-1 · branch br-1 · department dept-1".to_owned())
        );
        bare.current = Some(WorkCurrent::Department {
            holding_slug: "acme".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: None,
            department_id: "dept-1".to_owned(),
        });
        assert_eq!(
            work_current_line(&bare),
            Some("acme · company co-1 · department dept-1".to_owned())
        );
        let role_rows = work_assignment_rows(&ready.assignments);
        assert_eq!(role_rows.len(), 1);
        assert_eq!(role_rows[0].title, "finance");
        assert_eq!(role_rows[0].sub, "co-1 · branch · br-1");
        assert_eq!(role_rows[0].amount, "asg-1");
        let platform_role = WorkAssignment {
            id: "pa-1".to_owned(),
            role: "platform_admin".to_owned(),
            scope_kind: "platform".to_owned(),
            company_id: None,
            scope_node_id: None,
        };
        assert_eq!(
            work_assignment_row(&platform_role).sub,
            "Platform · platform"
        );
        let choice_rows = work_choice_rows(&ready.choices);
        assert_eq!(choice_rows.len(), 1);
        assert_eq!(choice_rows[0].id, "acme:co-1");
        assert_eq!(choice_rows[0].title, "Acme Group — Acme Ltd");
        assert_eq!(choice_rows[0].sub, "acme · Bangkok");
        assert_eq!(choice_rows[0].amount, "/holdings/acme");
        let platform_rows = work_choice_rows(&[WorkChoice::Platform {
            label: "Manage ERPX".to_owned(),
            destination: "/platform/manage".to_owned(),
        }]);
        assert_eq!(platform_rows[0].title, "Manage ERPX");
        assert_eq!(platform_rows[0].sub, "Platform");
        let empty_rows = work_choice_rows(&[WorkChoice::Holding {
            holding_slug: "acme".to_owned(),
            label: "Acme Group".to_owned(),
            companies: Vec::new(),
        }]);
        assert_eq!(empty_rows[0].amount, "0 companies");
    }

    #[test]
    fn work_role_href_requires_holding_workspace() {
        assert_eq!(
            work_role_href("/holdings/acme/front"),
            Some("/work-role?from=%2Fholdings%2Facme%2Ffront".to_owned())
        );
        assert_eq!(work_role_href("/platform/manage"), None);
        assert_eq!(work_role_href("/settings"), None);
        assert_eq!(work_role_href("/holdings/acme%2ffront"), None);
        assert_eq!(work_role_href("/holdings/"), None);
        let mut data = sample_work_role_required();
        assert_eq!(
            work_role_link(&data),
            Some("/work-role?from=%2Fholdings%2Facme%2Ffront".to_owned())
        );
        data.status = "ready".to_owned();
        data.problem = None;
        assert_eq!(work_role_link(&data), None);
        data.problem = Some(WorkProblem {
            code: "WORK_ROLE_REQUIRED".to_owned(),
            message: "Choose an available role for this workspace.".to_owned(),
        });
        assert_eq!(
            work_role_link(&data),
            Some("/work-role?from=%2Fholdings%2Facme%2Ffront".to_owned())
        );
        data.status = "forbidden".to_owned();
        assert_eq!(work_role_link(&data), None);
    }

    #[test]
    fn work_context_ready_shows_current_role_and_choices() {
        let (port, calls) = work_context_port(sample_work_ready());
        let rendered = render(work_context, work_props(port));
        assert_has(&rendered, "Current workspace");
        assert_has(&rendered, "ada@example.test");
        assert_has(&rendered, "This workspace is ready to use.");
        assert_has(&rendered, "acme · company co-1 · branch br-1");
        assert_has(&rendered, "Selected role asg-1 · revision 7.");
        assert_has(&rendered, "Acme Group — Acme Ltd");
        assert_has(&rendered, "Your roles");
        assert_has(&rendered, "finance");
        assert_lacks(&rendered, "WORK_ROLE_REQUIRED");
        assert_lacks(&rendered, "No workspace choices.");
        assert_eq!(
            calls.lock().expect("calls lock").clone(),
            vec![WorkContextQuery {
                from: "/holdings/acme/front".to_owned(),
                company_id: Some("co-1".to_owned()),
            }]
        );
    }

    #[test]
    fn work_context_role_required_shows_problem_without_selection() {
        let (port, calls) = work_context_port(sample_work_role_required());
        let rendered = render(work_context, work_props(port));
        assert_has(&rendered, "Current workspace");
        assert_has(&rendered, "Choose an available role for this workspace.");
        assert_has(&rendered, "Choose a role for this workspace.");
        assert_has(&rendered, "No role is selected for this workspace yet.");
        assert_lacks(&rendered, "This workspace is ready to use.");
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
    }

    #[test]
    fn work_context_bad_page_shows_issue_without_call() {
        let (port, calls) = work_context_port(sample_work_ready());
        let mut props = work_props(port);
        props.from = "/settings".to_owned();
        let rendered = render(work_context, props);
        assert_has(&rendered, "Current workspace");
        assert_has(&rendered, "Use the current workspace page.");
        assert_lacks(&rendered, "ada@example.test");
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn work_context_denied_shows_sign_in_required_without_data() {
        let (port, calls) = work_context_denied_port();
        let rendered = render(work_context, work_props(port));
        assert_has(
            &rendered,
            "Sign-in required — your session has expired. Sign in again, then try again.",
        );
        assert_lacks(&rendered, "ada@example.test");
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
    }

    #[derive(Clone)]
    struct WorkSwitchP {
        port: Arc<dyn AccountPort>,
        from: String,
        company_id: String,
        other_company_id: String,
    }

    fn work_switch(p: WorkSwitchP) -> Element {
        let mut company = use_signal(|| p.company_id.clone());
        let mut flipped = use_signal(|| false);
        let other = p.other_company_id.clone();
        use_effect(move || {
            if flipped.read().clone() {
                return;
            }
            let mut f = flipped;
            f.set(true);
            let mut c = company;
            c.set(other.clone());
        });
        WorkContextRecord(p.port, p.from.clone(), Some(company.read().clone()))
    }

    #[test]
    fn work_context_company_switch_while_pending_refetches_new_company() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut data = sample_work_ready();
        data.user.name = "Grace Hopper".to_owned();
        let port = Arc::new(WorkContextStub {
            data: Some(data),
            error: None,
            calls: calls.clone(),
            pending_for: Some("co-1".to_owned()),
        });
        let rendered = render(
            work_switch,
            WorkSwitchP {
                port,
                from: "/holdings/acme/front".to_owned(),
                company_id: "co-1".to_owned(),
                other_company_id: "co-2".to_owned(),
            },
        );
        assert_has(&rendered, "Grace Hopper");
        assert_eq!(
            calls.lock().expect("calls lock").clone(),
            vec![
                WorkContextQuery {
                    from: "/holdings/acme/front".to_owned(),
                    company_id: Some("co-1".to_owned()),
                },
                WorkContextQuery {
                    from: "/holdings/acme/front".to_owned(),
                    company_id: Some("co-2".to_owned()),
                },
            ]
        );
    }

    struct SsoStub {
        info: Option<SessionInfo>,
        error: Option<AccountError>,
        calls: Arc<Mutex<usize>>,
    }

    impl AccountPort for SsoStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            *self.calls.lock().expect("calls lock") += 1;
            let info = self.info.clone();
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(info),
                }
            })
        }
    }

    fn sso_port(
        info: Option<SessionInfo>,
        error: Option<AccountError>,
    ) -> (Arc<dyn AccountPort>, Arc<Mutex<usize>>) {
        let calls = Arc::new(Mutex::new(0));
        let port = Arc::new(SsoStub {
            info,
            error,
            calls: calls.clone(),
        });
        (port, calls)
    }

    #[derive(Clone)]
    struct SsoP {
        port: Arc<dyn AccountPort>,
        transaction: String,
        state: String,
        challenge: String,
    }

    fn sso_authorize(p: SsoP) -> Element {
        SsoAuthorizeRecord(p.port, p.transaction, p.state, p.challenge)
    }

    fn sso_props(port: Arc<dyn AccountPort>) -> SsoP {
        SsoP {
            port,
            transaction: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
            state: "s".repeat(43),
            challenge: "c".repeat(43),
        }
    }

    #[test]
    fn sso_helpers_mirror_server_transaction_shapes() {
        let transaction = "123e4567-e89b-42d3-a456-426614174000";
        let state = "s".repeat(43);
        let challenge = "c".repeat(43);
        assert_eq!(
            sso_login_href(transaction, &state, &challenge),
            Some(format!(
                "/login?sso={transaction}&state={state}&challenge={challenge}"
            ))
        );
        assert_eq!(sso_login_href("short", &state, &challenge), None);
        assert_eq!(sso_login_href(transaction, &"s".repeat(42), &challenge), None);
        assert_eq!(
            sso_login_href(transaction, &state, &format!("{}+", "c".repeat(42))),
            None
        );
        assert_eq!(
            sso_expired_line(),
            "This sign-in link expired or could not be verified. Start again from your Holding."
        );
        assert_eq!(
            sso_sign_in_line(),
            "Sign in with your Account, then continue to your workspace."
        );
        assert_eq!(
            sso_continue_line(&sample_session_info(None)),
            "Signed in as Ada Lovelace (ada@example.test). Continue to open your workspace."
        );
    }

    #[test]
    fn sso_authorize_signed_in_shows_continue_link() {
        let (port, calls) = sso_port(Some(sample_session_info(None)), None);
        let rendered = render(sso_authorize, sso_props(port));
        let state = "s".repeat(43);
        let challenge = "c".repeat(43);
        assert_has(&rendered, "Continue to your workspace");
        assert_has(
            &rendered,
            "Signed in as Ada Lovelace (ada@example.test). Continue to open your workspace.",
        );
        assert_has(
            &rendered,
            &format!(
                "/sso/authorize?transaction=123e4567-e89b-42d3-a456-426614174000&state={state}&challenge={challenge}"
            ),
        );
        assert_lacks(&rendered, "Sign in with your Account, then continue");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    #[test]
    fn sso_authorize_signed_out_shows_sign_in_link() {
        let (port, calls) = sso_port(None, None);
        let rendered = render(sso_authorize, sso_props(port));
        let state = "s".repeat(43);
        let challenge = "c".repeat(43);
        assert_has(
            &rendered,
            "Sign in with your Account, then continue to your workspace.",
        );
        assert_has(
            &rendered,
            &format!(
                "/login?sso=123e4567-e89b-42d3-a456-426614174000&state={state}&challenge={challenge}"
            ),
        );
        assert_lacks(&rendered, "/sso/authorize?transaction=");
        assert_lacks(&rendered, "Signed in as Ada Lovelace");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    #[test]
    fn sso_authorize_denied_shows_sign_in_without_continue() {
        let (port, calls) = sso_port(None, Some(AccountError::Unauthorized));
        let rendered = render(sso_authorize, sso_props(port));
        assert_has(
            &rendered,
            "Sign in with your Account, then continue to your workspace.",
        );
        assert_has(&rendered, "/login?sso=123e4567-e89b-42d3-a456-426614174000");
        assert_lacks(&rendered, "/sso/authorize?transaction=");
        assert_lacks(&rendered, "Continue to open your workspace.");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    #[test]
    fn sso_authorize_invalid_params_show_expired_without_call() {
        let (port, calls) = sso_port(Some(sample_session_info(None)), None);
        let mut props = sso_props(port);
        props.transaction = "short".to_owned();
        let rendered = render(sso_authorize, props);
        assert_has(
            &rendered,
            "This sign-in link expired or could not be verified. Start again from your Holding.",
        );
        assert_lacks(&rendered, "/sso/authorize?transaction=");
        assert_lacks(&rendered, "Signed in as Ada Lovelace");
        assert_eq!(*calls.lock().expect("calls lock"), 0);
    }

    #[test]
    fn sso_authorize_unavailable_shows_error_without_links() {
        let (port, calls) = sso_port(
            None,
            Some(AccountError::Unavailable("connection refused".to_owned())),
        );
        let rendered = render(sso_authorize, sso_props(port));
        assert_has(&rendered, "connection refused");
        assert_lacks(&rendered, "/sso/authorize?transaction=");
        assert_lacks(&rendered, "/login?sso=");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    #[derive(Clone)]
    struct LegalP {
        port: Arc<dyn AccountPort>,
        holding: String,
        share: String,
    }

    fn legal_continue(p: LegalP) -> Element {
        LegalContinueRecord(p.port, p.holding, p.share)
    }

    fn legal_props(port: Arc<dyn AccountPort>) -> LegalP {
        LegalP {
            port,
            holding: "acme".to_owned(),
            share: "share-1".to_owned(),
        }
    }

    #[test]
    fn legal_continue_helpers_mirror_server_return_shapes() {
        assert_eq!(
            legal_continue_href("acme", "share-1"),
            Some("/legal-portal/continue?holding=acme&share=share-1".to_owned())
        );
        assert_eq!(
            legal_login_href("acme", "share-1"),
            Some(
                "/login?next=%2Flegal-portal%2Fcontinue%3Fholding%3Dacme%26share%3Dshare-1"
                    .to_owned()
            )
        );
        assert_eq!(legal_login_href("bad holding", "share-1"), None);
        assert_eq!(legal_login_href("acme", ""), None);
        assert_eq!(
            legal_sign_in_line(),
            "Sign in with your Account, then continue to the Legal Portal share."
        );
        assert_eq!(
            legal_open_line(&sample_session_info(None)),
            "Signed in as Ada Lovelace (ada@example.test). Continue to verify this invitation against your account and open the Legal Portal share."
        );
    }

    #[test]
    fn legal_continue_signed_in_shows_continue_link() {
        let (port, calls) = sso_port(Some(sample_session_info(None)), None);
        let rendered = render(legal_continue, legal_props(port));
        assert_has(
            &rendered,
            "Signed in as Ada Lovelace (ada@example.test). Continue to verify this invitation",
        );
        assert_has(
            &rendered,
            "/legal-portal/continue?holding=acme&share=share-1",
        );
        assert_lacks(&rendered, "Sign in with your Account, then continue");
        assert_lacks(&rendered, "/login?next=");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    #[test]
    fn legal_continue_signed_out_shows_sign_in_link() {
        let (port, calls) = sso_port(None, None);
        let rendered = render(legal_continue, legal_props(port));
        assert_has(
            &rendered,
            "Sign in with your Account, then continue to the Legal Portal share.",
        );
        assert_has(
            &rendered,
            "/login?next=%2Flegal-portal%2Fcontinue%3Fholding%3Dacme%26share%3Dshare-1",
        );
        assert_lacks(&rendered, "Signed in as Ada Lovelace");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    #[test]
    fn legal_continue_denied_shows_sign_in_without_continue() {
        let (port, calls) = sso_port(None, Some(AccountError::Unauthorized));
        let rendered = render(legal_continue, legal_props(port));
        assert_has(
            &rendered,
            "Sign in with your Account, then continue to the Legal Portal share.",
        );
        assert_has(&rendered, "/login?next=%2Flegal-portal%2Fcontinue%3Fholding");
        assert_lacks(&rendered, "Signed in as Ada Lovelace");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    #[test]
    fn legal_continue_invalid_params_show_unavailable_without_call() {
        let (port, calls) = sso_port(Some(sample_session_info(None)), None);
        let mut props = legal_props(port);
        props.holding = "bad/holding".to_owned();
        let rendered = render(legal_continue, props);
        assert_has(
            &rendered,
            "Invalid invitation return. Ask the sender for a new invitation.",
        );
        assert_lacks(&rendered, "Signed in as Ada Lovelace");
        assert_lacks(&rendered, "/legal-portal/continue?");
        assert_eq!(*calls.lock().expect("calls lock"), 0);
    }

    #[test]
    fn legal_continue_unavailable_shows_error_without_links() {
        let (port, calls) = sso_port(
            None,
            Some(AccountError::Unavailable("connection refused".to_owned())),
        );
        let rendered = render(legal_continue, legal_props(port));
        assert_has(&rendered, "connection refused");
        assert_lacks(&rendered, "/legal-portal/continue?");
        assert_lacks(&rendered, "/login?next=");
        assert_eq!(*calls.lock().expect("calls lock"), 1);
    }

    struct LegalEnrollStub {
        calls: Arc<Mutex<Vec<(String, String, String, String)>>>,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl AccountPort for LegalEnrollStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, token: &'a str) -> Fut<'a, Invitation> {
            self.seen.lock().expect("calls lock").push(token.to_owned());
            let known = token != "garbage-token";
            Box::pin(async move {
                if known {
                    Ok(Invitation {
                        name: "Ada Lovelace".to_owned(),
                        email: "ada@example.test".to_owned(),
                        existing_account: false,
                    })
                } else {
                    Err(AccountError::NotFound)
                }
            })
        }

        fn enroll_legal_invitation<'a>(
            &'a self,
            token: &'a str,
            name: &'a str,
            password: &'a str,
            key: &'a str,
        ) -> Fut<'a, ()> {
            self.calls.lock().expect("calls lock").push((
                token.to_owned(),
                name.to_owned(),
                password.to_owned(),
                key.to_owned(),
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    #[derive(Clone)]
    struct LegalEnrollP {
        port: Arc<dyn AccountPort>,
        legal_base: String,
        token: String,
    }

    fn legal_enroll(p: LegalEnrollP) -> Element {
        LegalEnrollRecord(p.port, p.legal_base, p.token)
    }

    fn legal_enroll_port() -> (
        Arc<dyn AccountPort>,
        Arc<Mutex<Vec<(String, String, String, String)>>>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            Arc::new(LegalEnrollStub {
                calls: calls.clone(),
                seen: seen.clone(),
            }),
            calls,
            seen,
        )
    }

    fn legal_enroll_props(port: Arc<dyn AccountPort>, token: String) -> LegalEnrollP {
        LegalEnrollP {
            port,
            legal_base: "https://legal.example.test".to_owned(),
            token,
        }
    }

    #[test]
    fn legal_enroll_valid_link_shows_form_without_inspect_or_enroll() {
        let (port, calls, seen) = legal_enroll_port();
        let rendered = render(
            legal_enroll,
            legal_enroll_props(port, "token-1".to_owned()),
        );
        assert_has(&rendered, "Your name");
        assert_has(&rendered, "Choose a password");
        assert_has(
            &rendered,
            "Create invited account and send verification",
        );
        assert_lacks(&rendered, "Ada Lovelace");
        assert_lacks(&rendered, "ada@example.test");
        assert_lacks(&rendered, "Continue to Legal Portal");
        assert_lacks(&rendered, "#token=");
        assert_lacks(
            &rendered,
            "This enrollment link is unavailable. Ask the sender for a new invitation.",
        );
        assert!(calls.lock().expect("calls lock").is_empty());
        assert!(seen.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn legal_enroll_long_token_shows_form_without_inspect() {
        let (port, calls, seen) = legal_enroll_port();
        let token = "t".repeat(600);
        let rendered = render(legal_enroll, legal_enroll_props(port, token));
        assert_has(&rendered, "Your name");
        assert_has(&rendered, "Choose a password");
        assert!(calls.lock().expect("calls lock").is_empty());
        assert!(seen.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn legal_enroll_empty_token_shows_unavailable_without_call() {
        let (port, calls, seen) = legal_enroll_port();
        let rendered = render(legal_enroll, legal_enroll_props(port, String::new()));
        assert_has(
            &rendered,
            "This enrollment link is unavailable. Ask the sender for a new invitation.",
        );
        assert_has(
            &rendered,
            "Already have an ERPX account? Sign in and open the portal link in your invitation.",
        );
        assert_lacks(&rendered, "Your name");
        assert_lacks(&rendered, "Choose a password");
        assert!(calls.lock().expect("calls lock").is_empty());
        assert!(seen.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn legal_enroll_garbage_token_shows_form_without_inspect_or_enroll() {
        let (port, calls, seen) = legal_enroll_port();
        let rendered = render(
            legal_enroll,
            legal_enroll_props(port, "garbage-token".to_owned()),
        );
        assert_has(&rendered, "Your name");
        assert_has(&rendered, "Choose a password");
        assert_lacks(&rendered, "ada@example.test");
        assert_lacks(&rendered, "That record was not found.");
        assert_lacks(
            &rendered,
            "This enrollment link is unavailable. Ask the sender for a new invitation.",
        );
        assert!(calls.lock().expect("calls lock").is_empty());
        assert!(seen.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn legal_enroll_missing_base_shows_form_without_call() {
        let (port, calls, seen) = legal_enroll_port();
        let mut props = legal_enroll_props(port, "token-1".to_owned());
        props.legal_base = String::new();
        let rendered = render(legal_enroll, props);
        assert_has(&rendered, "Your name");
        assert_has(&rendered, "Choose a password");
        assert_has(
            &rendered,
            "Already have an ERPX account? Sign in and open the portal link in your invitation.",
        );
        assert_lacks(
            &rendered,
            "This enrollment link is unavailable. Ask the sender for a new invitation.",
        );
        assert!(calls.lock().expect("calls lock").is_empty());
        assert!(seen.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn legal_enroll_issue_mirrors_port_limits() {
        let password = "p".repeat(12);
        assert_eq!(legal_enroll_issue("token-1", " Ada ", &password), None);
        assert_eq!(
            legal_enroll_issue("", "Ada", &password),
            Some("Open the complete invitation link from your email.".to_owned())
        );
        assert!(legal_enroll_issue(&"t".repeat(8001), "Ada", &password).is_some());
        assert_eq!(legal_enroll_issue(&"t".repeat(8000), "Ada", &password), None);
        assert_eq!(
            legal_enroll_issue("token-1", "  ", &password),
            Some("Enter your name.".to_owned())
        );
        assert!(legal_enroll_issue("token-1", &"n".repeat(101), &password).is_some());
        assert_eq!(
            legal_enroll_issue("token-1", "Ada", &"p".repeat(11)),
            Some("Use a password of 12 to 200 characters.".to_owned())
        );
        assert!(legal_enroll_issue("token-1", "Ada", &"p".repeat(201)).is_some());
        assert_eq!(
            legal_enroll_issue("token-1", "Ada", &"\u{1f511}".repeat(6)),
            None
        );
        assert_eq!(
            legal_enrolled_line(),
            "Check your invited email address to verify the account and return to the portal."
        );
    }

    #[test]
    fn legal_enroll_href_allows_tokens_up_to_route_cap() {
        assert_eq!(
            legal_enroll_href("https://legal.example.test/", "token-1"),
            Some("https://legal.example.test#token=token-1".to_owned())
        );
        assert!(legal_enroll_href("https://legal.example.test", &"t".repeat(600)).is_some());
        assert!(legal_enroll_href("https://legal.example.test", &"t".repeat(8000)).is_some());
        assert_eq!(legal_enroll_href("https://legal.example.test", &"t".repeat(8001)), None);
        assert!(legal_enroll_href("https://legal.example.test", &"\u{1f511}".repeat(4000)).is_some());
        assert_eq!(
            legal_enroll_href("https://legal.example.test", &"\u{1f511}".repeat(4001)),
            None
        );
        assert_eq!(legal_enroll_href("https://legal.example.test", ""), None);
        assert_eq!(legal_enroll_href("", "token-1"), None);
        assert_eq!(legal_enroll_href("/", "token-1"), None);
    }

    #[derive(Clone)]
    struct AppP {
        port: Arc<dyn AccountPort>,
        route: crate::routes::AccountRoute,
    }

    fn account_app(p: AppP) -> Element {
        crate::routes::AccountApp(
            p.port,
            p.route,
            "en".to_owned(),
            "/apps".to_owned(),
            String::new(),
        )
    }

    #[test]
    fn profile_page_shows_image_and_time_settings() {
        let rendered = render(
            account_app,
            AppP {
                port: profile_page_port(),
                route: crate::routes::AccountRoute::MyProfile,
            },
        );
        assert_has(&rendered, "My profile");
        assert_has(&rendered, "Profile image");
        assert_has(&rendered, "Time settings");
    }

    struct SessionGateStub {
        session: Result<Option<SessionInfo>, AccountError>,
    }

    impl AccountPort for SessionGateStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            let session = self.session.clone();
            Box::pin(async move { session })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move {
                Ok(Security {
                    account_key: "a".repeat(64),
                    revision: "rev-1".to_owned(),
                    mfa_enabled: true,
                    mfa_fresh_until: Some(999),
                    families: Vec::new(),
                    legacy_sessions: 0,
                })
            })
        }

        fn list_sessions<'a>(&'a self) -> Fut<'a, Vec<ListedSession>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }
    }

    fn session_gate_port(session: Result<Option<SessionInfo>, AccountError>) -> Arc<dyn AccountPort> {
        Arc::new(SessionGateStub { session })
    }

    #[test]
    fn password_forms_hide_without_session() {
        let denied = session_gate_port(Ok(None));
        let changed = render(change_password, P { port: denied.clone() });
        assert_has(&changed, "Not signed in");
        assert_lacks(
            &changed,
            "Use at least 12 characters. Changing your password signs you out everywhere.",
        );
        assert_lacks(&changed, "Confirm new password");
        let verified = render(verify_password, P { port: denied });
        assert_has(&verified, "Not signed in");
        assert_lacks(
            &verified,
            "Enter your current Account password to continue.",
        );
    }

    #[test]
    fn password_forms_hide_on_session_failure() {
        let failed = session_gate_port(Err(AccountError::Unavailable(
            "session read failed".to_owned(),
        )));
        let changed = render(change_password, P { port: failed.clone() });
        assert_has(&changed, "session read failed");
        assert_lacks(&changed, "Confirm new password");
        let verified = render(verify_password, P { port: failed });
        assert_has(&verified, "session read failed");
        assert_lacks(
            &verified,
            "Enter your current Account password to continue.",
        );
    }

    #[test]
    fn security_page_shows_password_and_session_controls() {
        let rendered = render(
            account_app,
            AppP {
                port: session_gate_port(Ok(Some(sample_session_info(None)))),
                route: crate::routes::AccountRoute::Security,
            },
        );
        assert_has(&rendered, "Account security");
        assert_has(&rendered, "Change password");
        assert_has(&rendered, "Confirm password");
        assert_has(&rendered, "Active sign-ins");
        assert_has(&rendered, "Your sign-in");
    }

    fn org_workspace(holding: &str, target: &str) -> SwitcherWorkspace {
        SwitcherWorkspace {
            key: target.to_owned(),
            label: format!("{holding} · Operations"),
            kind: "work".to_owned(),
            holding: holding.to_owned(),
            company: "Operations Co".to_owned(),
            workspace: "Operations".to_owned(),
            branch: None,
            product_id: "operations".to_owned(),
            company_id: "co-1".to_owned(),
            target: target.to_owned(),
        }
    }

    #[test]
    fn organization_links_keep_valid_holding_targets_once_per_holding() {
        let links = organization_links(&[
            org_workspace("Acme", "/holdings/acme/operations"),
            org_workspace("Acme", "/holdings/acme/sales"),
            org_workspace("Northstar", "/holdings/northstar/home"),
            org_workspace("Evil", "https://evil.test/holdings/evil"),
            org_workspace("Slash", "//evil.test/holdings/evil"),
            org_workspace("Platform", "/platform/home"),
            org_workspace("Dot", "/holdings/dot/../secret"),
            org_workspace("DotEnc", "/holdings/acme/%2e%2e/secret"),
            org_workspace("DotSep", "/holdings/acme/..%2fsecret"),
            org_workspace("Root", "/"),
            org_workspace("Empty", "/holdings/"),
        ]);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].id, "acme");
        assert_eq!(links[0].title, "Acme");
        assert_eq!(links[0].amount, "/holdings/acme/operations");
        assert_eq!(links[1].id, "northstar");
        assert_eq!(links[1].amount, "/holdings/northstar/home");
    }

    #[test]
    fn organization_links_reject_encoded_traversal_and_separators() {
        let links = organization_links(&[
            org_workspace("Enc", "/holdings/enc/%2e%2e/secret"),
            org_workspace("Enc", "/holdings/enc/%2E%2E/secret"),
            org_workspace("Enc", "/holdings/enc/.%2e/secret"),
            org_workspace("Enc", "/holdings/enc/%2e./secret"),
            org_workspace("Enc", "/holdings/enc/%2e"),
            org_workspace("Enc", "/holdings/enc/%2e%2e"),
            org_workspace("Enc", "/holdings/enc/..%2fsecret"),
            org_workspace("Enc", "/holdings/enc/%2e%2e%2fsecret"),
            org_workspace("Enc", "/holdings/enc/..%5csecret"),
            org_workspace("Enc", "/holdings/enc/foo%2f..%2fbar"),
            org_workspace("Enc", "/holdings/enc/foo%5c..%5cbar"),
            org_workspace("Enc", "/holdings/enc/%252e%252e/secret"),
            org_workspace("Enc", "/holdings/enc/foo%252fbar"),
            org_workspace("Enc", "/holdings/%2e%2e/secret"),
        ]);
        assert!(links.is_empty());
    }

    #[test]
    fn organization_links_allow_query_fragment_and_plain_segments() {
        let links = organization_links(&[
            org_workspace("Acme", "/holdings/acme/home?tab=%2e%2e#top"),
            org_workspace("North", "/holdings/northstar/reports/a%20b"),
            org_workspace("Dots", "/holdings/dots/.../home"),
        ]);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].amount, "/holdings/acme/home?tab=%2e%2e#top");
        assert_eq!(links[1].amount, "/holdings/northstar/reports/a%20b");
        assert_eq!(links[2].amount, "/holdings/dots/.../home");
    }

    struct OrganizationsStub {
        workspaces: Vec<SwitcherWorkspace>,
        signed_in: bool,
        can_manage: bool,
    }

    impl AccountPort for OrganizationsStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            let signed_in = self.signed_in;
            Box::pin(async move {
                Ok(if signed_in {
                    Some(sample_session_info(None))
                } else {
                    None
                })
            })
        }

        fn get_switcher_context<'a>(
            &'a self,
            _workspace: Option<&'a str>,
        ) -> Fut<'a, SwitcherContext> {
            let workspaces = self.workspaces.clone();
            Box::pin(async move {
                Ok(SwitcherContext {
                    user: SwitcherUser {
                        id: "user-1".to_owned(),
                        name: "Ada Lovelace".to_owned(),
                        email: "ada@example.test".to_owned(),
                    },
                    workspaces,
                    workspace: None,
                    roles: Vec::new(),
                    revision: 0,
                    provider: None,
                })
            })
        }

        fn get_work_context<'a>(
            &'a self,
            _query: &'a WorkContextQuery,
        ) -> Fut<'a, WorkContext> {
            let can_manage = self.can_manage;
            Box::pin(async move {
                let mut data = sample_work_ready();
                data.can_manage_erpx = can_manage;
                Ok(data)
            })
        }
    }

    #[derive(Clone)]
    struct OrganizationsP {
        port: Arc<dyn AccountPort>,
    }

    fn organizations(p: OrganizationsP) -> Element {
        OrganizationsRecord(p.port)
    }

    #[test]
    fn organizations_record_links_valid_holdings_and_hides_panel_when_empty() {
        let rendered = render(
            organizations,
            OrganizationsP {
                port: Arc::new(OrganizationsStub {
                    workspaces: vec![
                        org_workspace("Acme", "/holdings/acme/operations"),
                        org_workspace("Evil", "https://evil.test/holdings/evil"),
                    ],
                    signed_in: true,
                    can_manage: false,
                }),
            },
        );
        assert_has(&rendered, "Your organizations");
        assert_has(&rendered, "Acme");
        assert_has(&rendered, "/holdings/acme/operations");
        assert_lacks(&rendered, "evil.test");
        let rendered = render(
            organizations,
            OrganizationsP {
                port: Arc::new(OrganizationsStub {
                    workspaces: Vec::new(),
                    signed_in: true,
                    can_manage: false,
                }),
            },
        );
        assert_lacks(&rendered, "Your organizations");
        assert_has(&rendered, "No workspace yet");
        assert_has(&rendered, home_no_workspace_line().as_str());
        assert_has(&rendered, "/onboarding");
        assert_lacks(&rendered, "/holdings/erpx/erpx-management");
        assert_lacks(&rendered, "Manage ERPX");
        let denied = render(
            organizations,
            OrganizationsP {
                port: Arc::new(OrganizationsStub {
                    workspaces: Vec::new(),
                    signed_in: false,
                    can_manage: false,
                }),
            },
        );
        assert_lacks(&denied, "Your organizations");
        assert_lacks(&denied, "No workspace yet");
        assert_lacks(&denied, "/onboarding");
        assert_eq!(
            home_onboarding_href(&Some(Ok(None::<SessionInfo>)), true),
            None
        );
        assert_eq!(
            home_onboarding_href(&Some(Ok(Some(sample_session_info(None)))), true),
            Some("/onboarding")
        );
        assert_eq!(
            home_onboarding_href(&Some(Ok(Some(sample_session_info(None)))), false),
            None
        );
        let managed = render(
            organizations,
            OrganizationsP {
                port: Arc::new(OrganizationsStub {
                    workspaces: Vec::new(),
                    signed_in: true,
                    can_manage: true,
                }),
            },
        );
        assert_has(&managed, "Manage ERPX");
        assert_has(&managed, "/holdings/erpx/erpx-management");
        assert_lacks(&managed, "/onboarding");
        assert_lacks(&managed, "Your organizations");
        let managed_denied = render(
            organizations,
            OrganizationsP {
                port: Arc::new(OrganizationsStub {
                    workspaces: Vec::new(),
                    signed_in: false,
                    can_manage: true,
                }),
            },
        );
        assert_lacks(&managed_denied, "Manage ERPX");
        assert_lacks(&managed_denied, "/holdings/erpx/erpx-management");
        assert_lacks(&managed_denied, "/onboarding");
        let mut manage_ctx = sample_work_ready();
        manage_ctx.can_manage_erpx = true;
        let signed_in = Some(Ok(Some(sample_session_info(None))));
        assert_eq!(
            home_manage_href(&signed_in, true, &Some(Ok(manage_ctx.clone()))),
            Some("/holdings/erpx/erpx-management")
        );
        assert_eq!(
            home_manage_href(&Some(Ok(None::<SessionInfo>)), true, &Some(Ok(manage_ctx.clone()))),
            None
        );
        assert_eq!(
            home_manage_href(&signed_in, false, &Some(Ok(manage_ctx))),
            None
        );
        assert_eq!(
            home_manage_href(&signed_in, true, &Some(Ok(sample_work_ready()))),
            None
        );
        assert_eq!(
            home_manage_href(
                &signed_in,
                true,
                &Some(Err(AccountError::Unauthorized))
            ),
            None
        );
        assert_eq!(home_manage_href(&signed_in, true, &None), None);
        assert_eq!(home_manage_query(&Some(Ok(None::<SessionInfo>)), true), None);
        assert_eq!(home_manage_query(&signed_in, false), None);
        assert_eq!(
            home_manage_query(&signed_in, true).map(|query| query.from),
            Some("/holdings/erpx/erpx-management".to_owned())
        );
    }

    fn stub_profile() -> Profile {
        Profile {
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            language: "en".to_owned(),
            appearance: "system".to_owned(),
            version: 3,
        }
    }

    struct HomeGateStub {
        session: Result<Option<SessionInfo>, AccountError>,
        profile: Result<Profile, AccountError>,
        pending_profile: bool,
    }

    impl AccountPort for HomeGateStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            if self.pending_profile {
                return Box::pin(
                    async move { std::future::pending::<Result<Profile, AccountError>>().await },
                );
            }
            let profile = self.profile.clone();
            Box::pin(async move { profile })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            let session = self.session.clone();
            Box::pin(async move { session })
        }

        fn get_switcher_context<'a>(
            &'a self,
            _workspace: Option<&'a str>,
        ) -> Fut<'a, SwitcherContext> {
            Box::pin(async move {
                Ok(SwitcherContext {
                    user: SwitcherUser {
                        id: "user-1".to_owned(),
                        name: "Ada Lovelace".to_owned(),
                        email: "ada@example.test".to_owned(),
                    },
                    workspaces: vec![org_workspace("Acme", "/holdings/acme/operations")],
                    workspace: None,
                    roles: Vec::new(),
                    revision: 0,
                    provider: None,
                })
            })
        }
    }

    fn profile_record(p: P) -> Element {
        ProfileRecord(p.port)
    }

    #[test]
    fn home_gate_allows_only_signed_in_session() {
        let pending: Option<Result<Option<SessionInfo>, AccountError>> = None;
        assert!(!home_allows(&pending));
        assert_eq!(home_denied_line(&pending), None);
        let anonymous = Some(Ok(None));
        assert!(!home_allows(&anonymous));
        assert_eq!(
            home_denied_line(&anonymous),
            Some(SIGN_IN_TEXT.to_owned())
        );
        let signed_in = Some(Ok(Some(sample_session_info(None))));
        assert!(home_allows(&signed_in));
        assert_eq!(home_denied_line(&signed_in), None);
        let denied = Some(Err(AccountError::Unauthorized));
        assert!(!home_allows(&denied));
        assert_eq!(home_denied_line(&denied), Some(SIGN_IN_TEXT.to_owned()));
        let failed = Some(Err(AccountError::Unavailable("session down".to_owned())));
        assert!(!home_allows(&failed));
        assert_eq!(
            home_denied_line(&failed),
            Some("session down".to_owned())
        );
        let mut blank = sample_session_info(None);
        blank.user_id = String::new();
        let blank_identity = Some(Ok(Some(blank)));
        assert!(!home_allows(&blank_identity));
        assert_eq!(
            home_denied_line(&blank_identity),
            Some(SIGN_IN_TEXT.to_owned())
        );
    }

    #[test]
    fn home_gate_signed_in_shows_profile_and_organizations() {
        let rendered = render(
            profile_record,
            P {
                port: Arc::new(HomeGateStub {
                    session: Ok(Some(sample_session_info(None))),
                    profile: Ok(stub_profile()),
                    pending_profile: false,
                }),
            },
        );
        assert_has(&rendered, "ada@example.test");
        assert_has(&rendered, "Save profile");
        assert_has(&rendered, "Your organizations");
        assert_has(&rendered, "/holdings/acme/operations");
        assert_lacks(&rendered, "Sign-in required");
    }

    #[test]
    fn home_gate_denied_states_hide_profile_and_organizations() {
        let anonymous = render(
            profile_record,
            P {
                port: Arc::new(HomeGateStub {
                    session: Ok(None),
                    profile: Ok(stub_profile()),
                    pending_profile: false,
                }),
            },
        );
        assert_has(&anonymous, "Sign-in required");
        assert_has(&anonymous, "/login?next=%2Fmy-profile");
        assert_lacks(&anonymous, "ada@example.test");
        assert_lacks(&anonymous, "Save profile");
        assert_lacks(&anonymous, "Your organizations");
        assert_lacks(&anonymous, "Operations Co");
        let failed = render(
            profile_record,
            P {
                port: Arc::new(HomeGateStub {
                    session: Err(AccountError::Unavailable("session down".to_owned())),
                    profile: Ok(stub_profile()),
                    pending_profile: false,
                }),
            },
        );
        assert_has(&failed, "session down");
        assert_lacks(&failed, "ada@example.test");
        assert_lacks(&failed, "Save profile");
        assert_lacks(&failed, "Your organizations");
        assert_lacks(&failed, "Operations Co");
    }

    #[test]
    fn home_gate_profile_unauthorized_anonymous_shows_sign_in() {
        let rendered = render(
            profile_record,
            P {
                port: Arc::new(HomeGateStub {
                    session: Ok(None),
                    profile: Err(AccountError::Unauthorized),
                    pending_profile: false,
                }),
            },
        );
        assert_has(&rendered, "Sign-in required");
        assert_has(&rendered, "/login?next=%2Fmy-profile");
        assert_lacks(&rendered, "Retry");
        assert_lacks(&rendered, "ada@example.test");
        assert_lacks(&rendered, "Save profile");
        assert_lacks(&rendered, "Your organizations");
    }

    #[test]
    fn home_gate_profile_pending_session_error_shows_sign_in() {
        let rendered = render(
            profile_record,
            P {
                port: Arc::new(HomeGateStub {
                    session: Err(AccountError::Unauthorized),
                    profile: Err(AccountError::Unavailable("profile down".to_owned())),
                    pending_profile: true,
                }),
            },
        );
        assert_has(&rendered, "Sign-in required");
        assert_has(&rendered, "/login?next=%2Fmy-profile");
        assert_has(&rendered, "Retry");
        assert_lacks(&rendered, "profile down");
        assert_lacks(&rendered, "ada@example.test");
        assert_lacks(&rendered, "Save profile");
        assert_lacks(&rendered, "Your organizations");
    }

    #[test]
    fn product_entry_denied_hides_profile_and_organizations() {
        let denied = render(
            account_app,
            AppP {
                port: Arc::new(HomeGateStub {
                    session: Ok(None),
                    profile: Ok(stub_profile()),
                    pending_profile: false,
                }),
                route: crate::routes::AccountRoute::ProductEntry,
            },
        );
        assert_has(&denied, "Sign-in required");
        assert_lacks(&denied, "ada@example.test");
        assert_lacks(&denied, "Save profile");
        assert_lacks(&denied, "Your organizations");
        assert_lacks(&denied, "/holdings/acme/operations");
        let allowed = render(
            account_app,
            AppP {
                port: Arc::new(HomeGateStub {
                    session: Ok(Some(sample_session_info(None))),
                    profile: Ok(stub_profile()),
                    pending_profile: false,
                }),
                route: crate::routes::AccountRoute::ProductEntry,
            },
        );
        assert_has(&allowed, "Your organizations");
        assert_has(&allowed, "/holdings/acme/operations");
        assert_lacks(&allowed, "Sign-in required");
    }

    #[test]
    fn my_access_page_shows_activation_invitations() {
        let rendered = render(
            account_app,
            AppP {
                port: stub_port(),
                route: crate::routes::AccountRoute::MyAccessList,
            },
        );
        assert_has(&rendered, "My access");
        assert_has(&rendered, "Activation invitations");
    }

    #[test]
    fn live_view_rejects_stale_port_data_and_error() {
        let first: Arc<dyn AccountPort> = Arc::new(Stub);
        let second: Arc<dyn AccountPort> = Arc::new(Stub);
        let data: Option<(Arc<dyn AccountPort>, Result<i32, AccountError>)> =
            Some((first.clone(), Ok(7)));
        assert!(matches!(live_view(&data, &first), View::Ready(value) if *value == 7));
        assert!(matches!(live_view(&data, &second), View::Wait));
        let error: Option<(Arc<dyn AccountPort>, Result<i32, AccountError>)> = Some((
            first.clone(),
            Err(AccountError::Unavailable("stale".to_owned())),
        ));
        assert!(matches!(live_view(&error, &first), View::Fail(_)));
        assert!(matches!(live_view(&error, &second), View::Wait));
        let pending: Option<(Arc<dyn AccountPort>, Result<i32, AccountError>)> = None;
        assert!(matches!(live_view(&pending, &first), View::Wait));
    }

    #[test]
    fn invitation_action_rejects_stale_port_for_success_and_error() {
        let first: Arc<dyn AccountPort> = Arc::new(Stub);
        let second: Arc<dyn AccountPort> = Arc::new(Stub);
        let attempt = InvitationActionAttempt {
            port: first.clone(),
            input: InvitationActionInput {
                person_id: "person-1".to_owned(),
                invitation_id: "inv-1".to_owned(),
                retry: true,
                key: "key-1".to_owned(),
            },
        };
        let outcomes: [Result<AccessReceipt, AccountError>; 2] = [
            Ok(AccessReceipt {
                message: None,
                token: None,
                id: None,
            }),
            Err(AccountError::Unavailable("stale".to_owned())),
        ];
        for outcome in &outcomes {
            assert!(attempt_current(&attempt.port, &first));
            assert!(!attempt_current(&attempt.port, &second));
            let _ = outcome;
        }
        assert!(Arc::ptr_eq(&attempt.port, &first));
        assert_eq!(attempt.input.key, "key-1");
    }

    #[test]
    fn onboarding_helpers_mirror_port_rules() {
        assert_eq!(onboarding_issue("Acme Ltd", "Head Office", "acme-1"), None);
        assert_eq!(onboarding_issue(" Acme Ltd ", " Head Office ", "acme"), None);
        assert!(onboarding_issue("A", "Head Office", "acme").is_some());
        assert!(onboarding_issue(&"a".repeat(101), "Head Office", "acme").is_some());
        assert!(onboarding_issue("Ac\u{0007}me", "Head Office", "acme").is_some());
        assert!(onboarding_issue("Acme Ltd", "B", "acme").is_some());
        assert!(onboarding_issue("Acme Ltd", "Head Office", "ab").is_some());
        assert!(onboarding_issue("Acme Ltd", "Head Office", "Acme").is_some());
        assert!(onboarding_issue("Acme Ltd", "Head Office", "1acme").is_some());
        assert!(onboarding_issue("Acme Ltd", "Head Office", "-acme").is_some());
        assert!(onboarding_issue("Acme Ltd", "Head Office", "acme_x").is_some());
        assert_eq!(
            onboarding_input(" Acme Ltd ", " Head Office ", "acme"),
            OnboardingInput {
                company_name: "Acme Ltd".to_owned(),
                branch_name: "Head Office".to_owned(),
                slug: "acme".to_owned(),
            }
        );
        let slot = |state: &str, slug: &str| OnboardingSlot {
            state: state.to_owned(),
            slug: slug.to_owned(),
            company_name: "Acme Ltd".to_owned(),
            branch_name: "Head Office".to_owned(),
        };
        assert_eq!(
            onboarding_active_href(&slot("active", "acme")),
            Some("/holdings/acme/home".to_owned())
        );
        assert_eq!(onboarding_active_href(&slot("provisioning", "acme")), None);
        assert_eq!(onboarding_active_href(&slot("available", "acme")), None);
        assert_eq!(onboarding_active_href(&slot("active", "../evil")), None);
        assert_eq!(onboarding_active_href(&slot("active", "")), None);
        assert_eq!(
            onboarding_submit_href("/holdings/acme/home", "acme"),
            Some("/holdings/acme/home".to_owned())
        );
        assert_eq!(
            onboarding_submit_href("https://evil.test/holdings/acme/home", "acme"),
            None
        );
        assert_eq!(onboarding_submit_href("//evil.test/holdings/acme/home", "acme"), None);
        assert_eq!(onboarding_submit_href("/holdings/other/home", "acme"), None);
        assert_eq!(onboarding_submit_href("/holdings/acme/home?x=1", "acme"), None);
        assert_eq!(onboarding_login_href(), "/login?next=%2Fonboarding");
        assert_eq!(
            onboarding_unverified_line(),
            "Open the verification link in your email before continuing."
        );
        assert_eq!(
            onboarding_unavailable_line(),
            "Company onboarding is temporarily unavailable. Try again shortly."
        );
        assert_eq!(onboarding_closed_line(), "Public registration is closed.");
        assert_eq!(
            onboarding_waitlist_line(),
            "The first 20 company spaces are full. You are on the waiting list."
        );
        assert!(onboarding_verified(&Some(Ok(Some(sample_session_info(None))))));
        let mut unverified = sample_session_info(None);
        unverified.email_verified = false;
        assert!(!onboarding_verified(&Some(Ok(Some(unverified)))));
        let mut unnamed = sample_session_info(None);
        unnamed.user_id = String::new();
        assert!(!onboarding_verified(&Some(Ok(Some(unnamed)))));
        assert!(!onboarding_verified(&Some(Ok(None))));
        assert!(!onboarding_verified(&None));
    }

    fn onboarding(p: P) -> Element {
        OnboardingRecord(p.port)
    }

    struct OnboardingStub {
        session: Option<SessionInfo>,
        view: Result<OnboardingView, AccountError>,
    }

    impl AccountPort for OnboardingStub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            let session = self.session.clone();
            Box::pin(async move { Ok(session) })
        }

        fn get_onboarding<'a>(&'a self) -> Fut<'a, OnboardingView> {
            let view = self.view.clone();
            Box::pin(async move { view })
        }
    }

    fn onboarding_stub(
        session: Option<SessionInfo>,
        view: Result<OnboardingView, AccountError>,
    ) -> Arc<dyn AccountPort> {
        Arc::new(OnboardingStub { session, view })
    }

    fn onboarding_view(enabled: bool, slot: Option<OnboardingSlot>) -> OnboardingView {
        OnboardingView { enabled, slot }
    }

    fn onboarding_slot(state: &str) -> OnboardingSlot {
        OnboardingSlot {
            state: state.to_owned(),
            slug: "acme".to_owned(),
            company_name: "Acme Ltd".to_owned(),
            branch_name: "Head Office".to_owned(),
        }
    }

    #[test]
    fn onboarding_anonymous_shows_sign_in_without_form() {
        let rendered = render(
            onboarding,
            P {
                port: onboarding_stub(None, Ok(onboarding_view(true, None))),
            },
        );
        assert_has(&rendered, SIGN_IN_TEXT);
        assert_has(&rendered, onboarding_login_href());
        assert_lacks(&rendered, "Create my workspace");
    }

    #[test]
    fn onboarding_unverified_shows_verification_line_without_form() {
        let mut info = sample_session_info(None);
        info.email_verified = false;
        let rendered = render(
            onboarding,
            P {
                port: onboarding_stub(Some(info), Ok(onboarding_view(true, None))),
            },
        );
        assert_has(&rendered, &onboarding_unverified_line());
        assert_has(&rendered, "/verify-email");
        assert_lacks(&rendered, "Create my workspace");
    }

    #[test]
    fn onboarding_view_failure_shows_unavailable_line() {
        let rendered = render(
            onboarding,
            P {
                port: onboarding_stub(
                    Some(sample_session_info(None)),
                    Err(AccountError::Unavailable("down".to_owned())),
                ),
            },
        );
        assert_has(&rendered, &onboarding_unavailable_line());
        assert_lacks(&rendered, "Create my workspace");
    }

    #[test]
    fn onboarding_closed_shows_closed_line_without_form() {
        let rendered = render(
            onboarding,
            P {
                port: onboarding_stub(
                    Some(sample_session_info(None)),
                    Ok(onboarding_view(false, None)),
                ),
            },
        );
        assert_has(&rendered, &onboarding_closed_line());
        assert_lacks(&rendered, "Create my workspace");
    }

    #[test]
    fn onboarding_enabled_shows_workspace_form() {
        let rendered = render(
            onboarding,
            P {
                port: onboarding_stub(
                    Some(sample_session_info(None)),
                    Ok(onboarding_view(true, None)),
                ),
            },
        );
        assert_has(&rendered, "Bring your team together");
        assert_has(&rendered, &onboarding_intro_line());
        assert_has(&rendered, "Company name");
        assert_has(&rendered, "Company URL");
        assert_has(&rendered, "First branch");
        assert_has(&rendered, "Create my workspace");
    }

    #[test]
    fn onboarding_active_slot_shows_safe_workspace_link() {
        let rendered = render(
            onboarding,
            P {
                port: onboarding_stub(
                    Some(sample_session_info(None)),
                    Ok(onboarding_view(true, Some(onboarding_slot("active")))),
                ),
            },
        );
        assert_has(&rendered, "/holdings/acme/home");
        assert_has(&rendered, "Open your workspace");
        assert_lacks(&rendered, "Create my workspace");
    }

    #[test]
    fn access_review_day_end_and_start_issue_follow_server_bounds() {
        assert_eq!(day_end_ms("1970-01-01"), Some(86_399_000));
        assert_eq!(day_end_ms("2024-02-29"), Some(1_709_251_199_000));
        assert_eq!(day_end_ms("2023-02-29"), None);
        assert_eq!(day_end_ms("2026-13-01"), None);
        assert_eq!(day_end_ms("2026-1-1"), None);
        assert_eq!(day_end_ms(""), None);
        let now = 1_800_000_000_000;
        assert!(access_review_start_issue("Quarterly review", now + 1, "Certify access now", now).is_none());
        assert!(access_review_start_issue("Qu", now + 1, "Certify access now", now).is_some());
        assert!(access_review_start_issue("Quarterly review", now, "Certify access now", now).is_some());
        assert!(access_review_start_issue("Quarterly review", now + 366 * 86_400_000 + 1, "Certify access now", now).is_some());
        assert!(access_review_start_issue("Quarterly review", now + 1, "no", now).is_some());
    }

    #[test]
    fn access_review_decide_and_cancel_gates_mirror_legacy_panel() {
        let campaign = AccessReviewCampaign {
            id: "camp-1".to_owned(),
            name: "Quarterly access review".to_owned(),
            due_at: 1_800_864_000_000,
            status: "open".to_owned(),
            version: 1,
            created_by: "owner-1".to_owned(),
            reason: "Quarterly certification".to_owned(),
        };
        let item = AccessReviewItem {
            id: "item-1".to_owned(),
            campaign_id: "camp-1".to_owned(),
            user_id: "user-3".to_owned(),
            user_name: Some("User Three".to_owned()),
            role: "finance".to_owned(),
            scope_kind: "holding".to_owned(),
            scope_node_id: None,
            source: "manual".to_owned(),
            valid_until: 1_800_000_000_000,
            decision: "pending".to_owned(),
            decision_reason: None,
        };
        let reviews = AccessReviews {
            campaigns: vec![campaign.clone()],
            items: vec![item.clone()],
            current_user_id: "reviewer-1".to_owned(),
            person_user_ids: vec!["reviewer-1".to_owned()],
            evaluated_at: 1_800_000_000_000,
            scope_kind: "holding".to_owned(),
            can_review: true,
        };
        let row = review_item_row(&item);
        assert_eq!(row.title, "User Three");
        assert!(row.sub.contains("user-3"));
        assert!(row.sub.contains("finance"));
        let unnamed = AccessReviewItem { user_name: None, ..item.clone() };
        assert_eq!(review_item_row(&unnamed).title, "user-3");
        assert_eq!(campaign_counts(&reviews, "camp-1"), (1, 0, 1));
        assert!(can_decide_review_item(&campaign, &item, &reviews));
        let as_user = |id: &str, person: &[&str]| AccessReviews {
            current_user_id: id.to_owned(),
            person_user_ids: person.iter().map(|value| value.to_string()).collect(),
            ..reviews.clone()
        };
        assert!(!can_decide_review_item(&campaign, &item, &as_user("owner-1", &["owner-1"])));
        assert!(!can_decide_review_item(
            &campaign,
            &item,
            &as_user("reviewer-1", &["reviewer-1", "owner-1"])
        ));
        assert!(!can_decide_review_item(&campaign, &item, &as_user("owner-1", &["alias-1"])));
        assert!(!can_decide_review_item(&campaign, &item, &as_user("user-3", &["alias-3"])));
        assert!(!can_decide_review_item(&campaign, &item, &as_user("user-3", &["user-3"])));
        assert!(!can_decide_review_item(
            &campaign,
            &item,
            &as_user("reviewer-1", &["reviewer-1", "user-3"])
        ));
        let denied = AccessReviews { can_review: false, ..reviews.clone() };
        assert!(authorized_reviews(denied.clone()).is_none());
        assert!(authorized_reviews(AccessReviews {
            scope_kind: "branch".to_owned(),
            ..reviews.clone()
        }).is_none());
        assert!(authorized_reviews(AccessReviews {
            current_user_id: String::new(),
            ..reviews.clone()
        }).is_none());
        assert_eq!(authorized_reviews(reviews.clone()), Some(reviews.clone()));
        assert_ne!(review_identity(&reviews), review_identity(&as_user("other", &["other"])));
        assert_ne!(review_identity(&reviews), review_identity(&as_user("reviewer-1", &["reviewer-1", "other"])));
        assert_eq!(
            review_identity(&as_user("reviewer-1", &["reviewer-1", "other"])),
            review_identity(&as_user("reviewer-1", &["other", "reviewer-1"]))
        );
        assert!(!can_decide_review_item(&campaign, &item, &denied));
        assert!(!can_cancel_review(&campaign, &denied, "owner-1"));
        assert!(can_cancel_review(&campaign, &reviews, "owner-1"));
        assert!(!can_cancel_review(&campaign, &reviews, "reviewer-1"));
        let decided = AccessReviews {
            items: vec![AccessReviewItem {
                decision: "keep".to_owned(),
                ..item.clone()
            }],
            ..reviews.clone()
        };
        assert!(!can_cancel_review(&campaign, &decided, "owner-1"));
        assert_eq!(campaign_row(&campaign, &decided).amount, "1/1 certified · due 1800864000000");
        let branch = AccessReviews {
            scope_kind: "branch".to_owned(),
            ..reviews.clone()
        };
        assert!(!can_decide_review_item(&campaign, &item, &branch));
        assert!(!can_cancel_review(&campaign, &branch, "owner-1"));
        let mut rows = Vec::new();
        reason_set(&mut rows, "item-1", "Certified for this row.");
        reason_set(&mut rows, "item-2", "Revoke this row.");
        assert_eq!(reason_for(&rows, "item-1"), "Certified for this row.");
        assert_eq!(reason_for(&rows, "item-2"), "Revoke this row.");
        assert_eq!(reason_for(&rows, "item-3"), "");
        reason_set(&mut rows, "item-1", "Replaced for this row.");
        assert_eq!(reason_for(&rows, "item-1"), "Replaced for this row.");
        assert_eq!(reason_for(&rows, "item-2"), "Revoke this row.");
        reason_clear(&mut rows, "item-2");
        assert_eq!(reason_for(&rows, "item-2"), "");
        assert_eq!(reason_for(&rows, "item-1"), "Replaced for this row.");
    }

    #[test]
    fn onboarding_provisioning_slot_shows_resume_setup_with_slot_values() {
        let rendered = render(
            onboarding,
            P {
                port: onboarding_stub(
                    Some(sample_session_info(None)),
                    Ok(onboarding_view(true, Some(onboarding_slot("provisioning")))),
                ),
            },
        );
        assert_has(&rendered, "Resume setup");
        assert_has(&rendered, "Acme Ltd");
        assert_has(&rendered, "Head Office");
        assert_lacks(&rendered, "/holdings/acme/home");
    }
}
