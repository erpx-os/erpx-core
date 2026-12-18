use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::{Element, VirtualDom};
use erpx_account_product_ui::port::{
    AccountError, AccountPort, Assignment, CreatedFirstAdmin, Decision, DeviceAccount,
    DeviceAccounts, DeviceInitializeInput, DeviceSelection, EmergencyAccessRow, EmergencyActivated,
    EmergencyInput, EmergencyRevoked, EmergencyStatus, Family, FirstAdminInput, Fut, Invitation,
    ListedSession, MfaEnrollInput, MfaEnrollment, MfaVerified, MfaVerifyInput, Profile, ProfileSave,
    ProviderChoice, ProviderContext, QuickAccess, QuickArea, QuickSave, RevokeInput, Revoked,
    RoleSelected, RoleSelection, RoleVersion, Security, SessionInfo, SessionReceipt, SessionRevoke,
    SwitcherContext, SwitcherRole, SwitcherUser, SwitcherWorkspace, TimePreference,
    TimePreferenceSave,
};
use erpx_account_product_ui::screens::{
    ActivateRecord, DeviceAccountsRecord, FirstAdministratorRecord, MyAccess, ProfileRecord,
    QuickAccessShelf, RoleContext, SecurityRecord, SessionsRecord, TimePreferenceRecord,
};

#[derive(Clone)]
struct P {
    port: Arc<dyn AccountPort>,
}

#[derive(Clone)]
struct ProfileP {
    port: Arc<dyn AccountPort>,
}

#[derive(Clone)]
struct ActivateP {
    port: Arc<dyn AccountPort>,
    token: String,
}

#[derive(Clone)]
struct TimeP {
    port: Arc<dyn AccountPort>,
    user_id: String,
}

#[derive(Clone)]
struct QuickP {
    port: Arc<dyn AccountPort>,
    area: QuickArea,
    from: Option<String>,
    has_workspace: bool,
    has_roles: bool,
}

fn profile(p: ProfileP) -> Element {
    ProfileRecord(p.port)
}

fn security(p: P) -> Element {
    SecurityRecord(p.port)
}

fn access(p: P) -> Element {
    MyAccess(p.port)
}

fn activate(p: ActivateP) -> Element {
    ActivateRecord(p.port, p.token)
}

fn role(p: P) -> Element {
    RoleContext(p.port)
}

fn quick(p: QuickP) -> Element {
    QuickAccessShelf(p.port, p.area, p.from, p.has_workspace, p.has_roles)
}

fn first_admin(p: P) -> Element {
    FirstAdministratorRecord(p.port)
}

fn device_accounts(p: P) -> Element {
    DeviceAccountsRecord(p.port)
}

fn time(p: TimeP) -> Element {
    TimePreferenceRecord(p.port, p.user_id)
}

fn sessions(p: P) -> Element {
    SessionsRecord(p.port)
}

fn p(fake: Fake) -> P {
    P {
        port: Arc::new(fake),
    }
}

fn pp(fake: Fake) -> ProfileP {
    ProfileP {
        port: Arc::new(fake),
    }
}

fn tp(fake: Fake) -> TimeP {
    TimeP {
        port: Arc::new(fake),
        user_id: "user-1".to_owned(),
    }
}

fn ap(fake: Fake) -> ActivateP {
    ActivateP {
        port: Arc::new(fake),
        token: "tok-1".to_owned(),
    }
}

fn qp(
    fake: Fake,
    area: QuickArea,
    from: Option<&str>,
    has_workspace: bool,
    has_roles: bool,
) -> QuickP {
    QuickP {
        port: Arc::new(fake),
        area,
        from: from.map(str::to_owned),
        has_workspace,
        has_roles,
    }
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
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
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn sample_user() -> SwitcherUser {
    SwitcherUser {
        id: "user-1".to_owned(),
        name: "Ada Lovelace".to_owned(),
        email: "ada@example.test".to_owned(),
    }
}

fn sample_time_preference() -> TimePreference {
    TimePreference {
        mode: "manual".to_owned(),
        time_zone: Some("Asia/Bangkok".to_owned()),
        hour_cycle: "h12".to_owned(),
        version: 4,
    }
}

fn sample_profile() -> Profile {
    Profile {
        name: "Ada Lovelace".to_owned(),
        email: "ada@example.test".to_owned(),
        language: "en".to_owned(),
        appearance: "system".to_owned(),
        version: 0,
    }
}

fn sample_security() -> Security {
    Security {
        account_key: "a".repeat(64),
        revision: "b".repeat(64),
        mfa_enabled: true,
        mfa_fresh_until: Some(1_800_000_300_000),
        families: vec![
            Family {
                handle: "c".repeat(64),
                current: true,
                created_at: 1_800_000_000_000,
                expires_at: 1_800_043_200_000,
                user_agent: Some("Ada Browser UA".to_owned()),
                audiences: vec!["account".to_owned()],
            },
            Family {
                handle: "d".repeat(64),
                current: false,
                created_at: 1_800_000_100_000,
                expires_at: 1_800_133_200_000,
                user_agent: None,
                audiences: Vec::new(),
            },
        ],
        legacy_sessions: 0,
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "assignment-1".to_owned(),
        company: "Acme HQ".to_owned(),
        role: "Finance".to_owned(),
        scope: "Company".to_owned(),
        expires_at: 1_800_000_000_000,
        active: true,
        identity: "local".to_owned(),
        holding_id: Some("holding-1".to_owned()),
        company_id: Some("company-1".to_owned()),
        decisions: vec![
            Decision {
                permission: "finance.read".to_owned(),
                result: "allowed".to_owned(),
                reasons: vec!["Granted by the selected role.".to_owned()],
                conditions: Vec::new(),
            },
            Decision {
                permission: "people.read".to_owned(),
                result: "unavailable".to_owned(),
                reasons: vec!["This capability is unavailable.".to_owned()],
                conditions: Vec::new(),
            },
            Decision {
                permission: "sales.write".to_owned(),
                result: "conditional".to_owned(),
                reasons: vec!["Identity-based participation.".to_owned()],
                conditions: vec!["Branch scope".to_owned()],
            },
        ],
    }
}

fn sample_workspace() -> SwitcherWorkspace {
    SwitcherWorkspace {
        key: "https://acme.example.test/launch".to_owned(),
        label: "Acme · Operations".to_owned(),
        kind: "work".to_owned(),
        holding: "Acme".to_owned(),
        company: "Operations Co".to_owned(),
        workspace: "Operations".to_owned(),
        branch: None,
        product_id: "operations".to_owned(),
        company_id: "co-1".to_owned(),
        target: "/launch".to_owned(),
    }
}

fn sample_switcher() -> SwitcherContext {
    SwitcherContext {
        user: sample_user(),
        workspaces: vec![sample_workspace()],
        workspace: None,
        roles: Vec::new(),
        revision: 0,
        provider: Some(ProviderContext {
            account_key: "user-1".to_owned(),
            context_key: "ctx-1".to_owned(),
            selected_id: "choice-1".to_owned(),
            revision: 4,
            choices: vec![
                ProviderChoice {
                    id: "choice-1".to_owned(),
                    label: "Platform".to_owned(),
                    version: "d".repeat(64),
                },
                ProviderChoice {
                    id: "choice-2".to_owned(),
                    label: "Auditor".to_owned(),
                    version: "f".repeat(64),
                },
            ],
        }),
    }
}

fn sample_roles_switcher() -> SwitcherContext {
    SwitcherContext {
        user: sample_user(),
        workspaces: vec![sample_workspace()],
        workspace: Some(sample_workspace()),
        roles: vec![
            SwitcherRole {
                id: "as-1".to_owned(),
                label: "Finance".to_owned(),
                version: RoleVersion::Number(3),
                selected: true,
            },
            SwitcherRole {
                id: "as-2".to_owned(),
                label: "Platform".to_owned(),
                version: RoleVersion::Text("e".repeat(64)),
                selected: false,
            },
        ],
        revision: 7,
        provider: None,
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
                image: Some("https://example.test/grace.png".to_owned()),
                current: false,
            },
        ],
    }
}

fn sample_sessions() -> Vec<ListedSession> {
    vec![
        ListedSession {
            id: "session-1".to_owned(),
            user_id: "user-1".to_owned(),
            expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
            created_at: "2027-01-15T08:30:00.000Z".to_owned(),
            updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
            ip_address: Some("203.0.113.7".to_owned()),
            user_agent: Some("ERPX/1.0".to_owned()),
        },
        ListedSession {
            id: "session-2".to_owned(),
            user_id: "user-1".to_owned(),
            expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
            created_at: "2027-01-15T08:30:00.000Z".to_owned(),
            updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
            ip_address: None,
            user_agent: None,
        },
    ]
}

struct Fake {
    profile: Profile,
    security: Security,
    invitation: Invitation,
    assignments: Vec<Assignment>,
    switcher: SwitcherContext,
    roles_switcher: SwitcherContext,
    quick: QuickAccess,
    emergency: EmergencyStatus,
    devices: DeviceAccounts,
    time_preference: TimePreference,
    sessions: Vec<ListedSession>,
    fail: Option<AccountError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            profile: sample_profile(),
            security: sample_security(),
            invitation: Invitation {
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                existing_account: false,
            },
            assignments: vec![sample_assignment()],
            switcher: sample_switcher(),
            roles_switcher: sample_roles_switcher(),
            quick: QuickAccess {
                pinned_ids: Some(vec!["roles".to_owned()]),
                version: 1,
            },
            emergency: EmergencyStatus {
                access: vec![
                    EmergencyAccessRow {
                        company_id: "co-1".to_owned(),
                        holding_slug: Some("acme".to_owned()),
                        scope_label: "Acme · co-1".to_owned(),
                        reason: "Reviewed outage response drill".to_owned(),
                        expires_at: 1_800_003_600_000,
                    },
                    EmergencyAccessRow {
                        company_id: "platform".to_owned(),
                        holding_slug: None,
                        scope_label: "Platform administration".to_owned(),
                        reason: "Reviewed platform recovery".to_owned(),
                        expires_at: 1_800_003_600_000,
                    },
                ],
                unavailable_scopes: vec!["Missing · co-9".to_owned()],
            },
            devices: sample_devices(),
            time_preference: sample_time_preference(),
            sessions: sample_sessions(),
            fail: None,
        }
    }

    fn empty() -> Self {
        let mut fake = Self::sample();
        fake.assignments.clear();
        fake.emergency.access.clear();
        fake.devices.accounts.clear();
        fake.sessions.clear();
        fake.security.families.clear();
        fake.switcher.workspaces.clear();
        fake.switcher.provider = None;
        fake.switcher.roles.clear();
        fake.time_preference = TimePreference {
            mode: "system".to_owned(),
            time_zone: None,
            hour_cycle: "h23".to_owned(),
            version: 0,
        };
        fake
    }

    fn failing(error: AccountError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn ready<'a, T: Send + 'a>(&'a self, value: T) -> Fut<'a, T> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(value),
            }
        })
    }
}

impl AccountPort for Fake {
    fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
        self.ready(self.profile.clone())
    }

    fn save_profile<'a>(&'a self, input: &'a ProfileSave) -> Fut<'a, Profile> {
        let mut saved = self.profile.clone();
        saved.name = input.name.clone();
        saved.language = input.language.clone();
        saved.appearance = input.appearance.clone();
        saved.version = self.profile.version + 1;
        self.ready(saved)
    }

    fn get_security<'a>(&'a self) -> Fut<'a, Security> {
        self.ready(self.security.clone())
    }

    fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
        self.ready(self.invitation.clone())
    }

    fn accept_invitation<'a>(
        &'a self,
        _token: &'a str,
        _password: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ()> {
        self.ready(())
    }

    fn revoke_security<'a>(&'a self, _input: &'a RevokeInput) -> Fut<'a, Revoked> {
        self.ready(Revoked {
            revoked: true,
            count: 1,
            reauthenticate: false,
        })
    }

    fn enroll_mfa<'a>(&'a self, _input: &'a MfaEnrollInput) -> Fut<'a, MfaEnrollment> {
        self.ready(MfaEnrollment {
            secret: "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".to_owned(),
            uri: "otpauth://totp/ERPX:Ada?secret=ABCDEFGHIJKLMNOPQRSTUVWXYZ234567&issuer=ERPX&algorithm=SHA1&digits=6&period=30".to_owned(),
        })
    }

    fn verify_mfa<'a>(&'a self, _input: &'a MfaVerifyInput) -> Fut<'a, MfaVerified> {
        self.ready(MfaVerified {
            verified_until: 1_800_000_300_000,
        })
    }

    fn get_emergency<'a>(&'a self) -> Fut<'a, EmergencyStatus> {
        self.ready(self.emergency.clone())
    }

    fn activate_emergency<'a>(&'a self, _input: &'a EmergencyInput) -> Fut<'a, EmergencyActivated> {
        self.ready(EmergencyActivated {
            expires_at: 1_800_003_600_000,
            message: "Emergency access activated for up to one hour.".to_owned(),
        })
    }

    fn revoke_emergency<'a>(&'a self, _input: &'a EmergencyInput) -> Fut<'a, EmergencyRevoked> {
        self.ready(EmergencyRevoked {
            revoked: true,
            message: "Temporary emergency access was revoked for this session.".to_owned(),
        })
    }

    fn list_device_accounts<'a>(&'a self) -> Fut<'a, DeviceAccounts> {
        self.ready(self.devices.clone())
    }

    fn initialize_device_accounts<'a>(
        &'a self,
        _input: &'a DeviceInitializeInput,
    ) -> Fut<'a, DeviceAccounts> {
        let mut done = self.devices.clone();
        done.initialized = true;
        self.ready(done)
    }

    fn set_active_device<'a>(&'a self, input: &'a DeviceSelection) -> Fut<'a, DeviceAccounts> {
        let mut done = self.devices.clone();
        done.revision += 1;
        for account in &mut done.accounts {
            account.current = account.handle == input.handle;
        }
        self.ready(done)
    }

    fn list_sessions<'a>(&'a self) -> Fut<'a, Vec<ListedSession>> {
        self.ready(self.sessions.clone())
    }

    fn revoke_other_sessions<'a>(&'a self, _input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        self.ready(SessionReceipt { status: true })
    }

    fn revoke_all_sessions<'a>(&'a self, _input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        self.ready(SessionReceipt { status: true })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, Vec<Assignment>> {
        self.ready(self.assignments.clone())
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        let found = self.assignments.iter().find(|seen| seen.id == id).cloned();
        self.ready(found)
    }

    fn get_switcher_context<'a>(&'a self, workspace: Option<&'a str>) -> Fut<'a, SwitcherContext> {
        let got = if workspace.is_some() {
            self.roles_switcher.clone()
        } else {
            self.switcher.clone()
        };
        self.ready(got)
    }

    fn select_role<'a>(&'a self, _input: &'a RoleSelection) -> Fut<'a, RoleSelected> {
        self.ready(RoleSelected {
            href: Some("/operations".to_owned()),
        })
    }

    fn get_quick_access<'a>(
        &'a self,
        _area: QuickArea,
        _from: Option<&'a str>,
    ) -> Fut<'a, QuickAccess> {
        self.ready(self.quick.clone())
    }

    fn save_quick_access<'a>(&'a self, input: &'a QuickSave) -> Fut<'a, QuickAccess> {
        let saved = QuickAccess {
            pinned_ids: input.pinned_ids.clone(),
            version: input.expected_version + 1,
        };
        self.ready(saved)
    }

    fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
        self.ready(Some(SessionInfo {
            user_id: "user-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            email_verified: true,
            image: None,
            session_id: "session-1".to_owned(),
            expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
            created_at: "2027-01-15T08:30:00.000Z".to_owned(),
            updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
        }))
    }

    fn get_time_preference<'a>(&'a self, _user_id: &'a str) -> Fut<'a, TimePreference> {
        self.ready(self.time_preference.clone())
    }

    fn save_time_preference<'a>(
        &'a self,
        input: &'a TimePreferenceSave,
    ) -> Fut<'a, TimePreference> {
        let saved = TimePreference {
            mode: input.mode.clone(),
            time_zone: input.time_zone.clone(),
            hour_cycle: input.hour_cycle.clone(),
            version: input.expected_version + 1,
        };
        self.ready(saved)
    }

    fn create_first_administrator<'a>(
        &'a self,
        _input: &'a FirstAdminInput,
    ) -> Fut<'a, CreatedFirstAdmin> {
        self.ready(CreatedFirstAdmin {
            user_id: "usr_first_admin_1".to_owned(),
            assignment_id: "as-first".to_owned(),
            created_at: 1_800_000_000_000,
        })
    }
}

#[test]
fn profile_shows_fields_and_save_control() {
    let rendered = render(profile, pp(Fake::sample()));
    for needle in [
        "My profile",
        "Ada Lovelace",
        "ada@example.test",
        "Preferences version",
        "Save profile",
    ] {
        assert_has(&rendered, needle);
    }
}

#[test]
fn profile_shows_error_and_retry() {
    let rendered = render(
        profile,
        pp(Fake::failing(AccountError::Unavailable(
            "account profile store is down".to_owned(),
        ))),
    );
    assert_has(&rendered, "account profile store is down");
    assert_has(&rendered, "Retry");
    assert_lacks(&rendered, "Save profile");
}

#[test]
fn security_shows_mfa_sessions_and_sign_out_controls() {
    let rendered = render(security, p(Fake::sample()));
    for needle in [
        "Account security",
        "Enabled",
        "Current session",
        "Ada Browser UA",
        "Unknown device",
        "Sign out this sign-in",
        "Sign out all devices",
        "Security review reason",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(&rendered, "Verify an authenticator code");
}

#[test]
fn security_blocks_revoke_without_mfa() {
    let mut fake = Fake::sample();
    fake.security.mfa_enabled = false;
    let rendered = render(security, p(fake));
    assert_has(&rendered, "Disabled");
    assert_has(
        &rendered,
        "Verify an authenticator code before revoking sessions.",
    );
    assert_lacks(&rendered, "Enabled");
}

#[test]
fn security_shows_error_and_retry() {
    let rendered = render(security, p(Fake::failing(AccountError::Unauthorized)));
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "Retry");
    assert_lacks(&rendered, "Sign out all devices");
}

#[test]
fn access_shows_assignment_and_visible_decisions() {
    let rendered = render(access, p(Fake::sample()));
    for needle in [
        "My access",
        "Finance",
        "Acme HQ · Company · Active · local",
        "finance.read: allowed. Granted by the selected role.",
        "sales.write: conditional. Identity-based participation. Branch scope",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(&rendered, "people.read");
}

#[test]
fn access_shows_empty_state() {
    let rendered = render(access, p(Fake::empty()));
    assert_has(&rendered, "No assignments yet");
    assert_has(
        &rendered,
        "Ask your company administrator to arrange reviewed access.",
    );
    assert_lacks(&rendered, "finance.read");
}

#[test]
fn access_shows_error() {
    let rendered = render(access, p(Fake::failing(AccountError::NotFound)));
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "No assignments yet");
}

#[test]
fn activate_shows_new_account_password_fields() {
    let rendered = render(activate, ap(Fake::sample()));
    for needle in [
        "Activate your ERPX account",
        "Ada Lovelace",
        "ada@example.test",
        "New account",
        "Confirm password",
        "Activate account",
    ] {
        assert_has(&rendered, needle);
    }
}

#[test]
fn activate_shows_existing_account_password_field() {
    let mut fake = Fake::sample();
    fake.invitation.existing_account = true;
    let rendered = render(activate, ap(fake));
    assert_has(&rendered, "Existing account");
    assert_has(&rendered, "Existing account password");
    assert_lacks(&rendered, "Confirm password");
}

#[test]
fn activate_shows_error() {
    let rendered = render(activate, ap(Fake::failing(AccountError::NotFound)));
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Activate account");
}

#[test]
fn role_shows_provider_workspaces_and_user() {
    let rendered = render(role, p(Fake::sample()));
    for needle in [
        "Work role",
        "Ada Lovelace",
        "ada@example.test",
        "Platform role",
        "choice-1",
        "Auditor",
        "Selected",
        "Available",
        "Acme · Operations",
        "Operations Co",
        "Show roles",
        "Use this role",
    ] {
        assert_has(&rendered, needle);
    }
}

#[test]
fn role_shows_empty_workspaces() {
    let rendered = render(role, p(Fake::empty()));
    assert_has(&rendered, "No workspaces yet");
    assert_lacks(&rendered, "Show roles");
}

#[test]
fn role_shows_error_and_retry() {
    let rendered = render(role, p(Fake::failing(AccountError::Unauthorized)));
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "Retry");
    assert_lacks(&rendered, "Show roles");
}

#[test]
fn quick_shows_my_access_items() {
    let rendered = render(
        quick,
        qp(Fake::sample(), QuickArea::MyAccess, None, true, false),
    );
    for needle in [
        "Quick access",
        "Roles & permissions",
        "Review your current assignments",
        "Account security",
        "Open workspace",
        "Save shortcuts",
    ] {
        assert_has(&rendered, needle);
    }
}

#[test]
fn quick_gates_work_role_without_from() {
    let rendered = render(
        quick,
        qp(Fake::sample(), QuickArea::WorkRole, None, true, true),
    );
    assert_has(&rendered, "Quick access");
    assert_has(
        &rendered,
        "Select a current workspace to save your shortcuts.",
    );
    assert_lacks(&rendered, "Save shortcuts");
}

#[test]
fn quick_shows_error() {
    let rendered = render(
        quick,
        qp(
            Fake::failing(AccountError::NotFound),
            QuickArea::MyAccess,
            None,
            false,
            false,
        ),
    );
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Save shortcuts");
}

#[test]
fn first_admin_shows_cli_notice() {
    let rendered = render(first_admin, p(Fake::sample()));
    for needle in [
        "First administrator",
        "erpx-server first-admin",
        "The browser never creates the first administrator.",
        "sign in with the created administrator account",
    ] {
        assert_has(&rendered, needle);
    }
}

#[test]
fn security_shows_authenticator_setup_and_emergency_access() {
    let rendered = render(security, p(Fake::sample()));
    for needle in [
        "Authenticator",
        "Set up authenticator",
        "Six-digit code",
        "Verify code",
        "Temporary emergency access",
        "Only independently designated local recovery administrators can activate access.",
        "Acme · co-1",
        "Reviewed outage response drill",
        "Platform administration",
        "Deactivate for this session",
        "Status could not be checked for: Missing · co-9",
        "Holding slug (blank for platform)",
        "Company ID (or platform)",
        "Recovery reason",
        "Activate temporary access",
    ] {
        assert_has(&rendered, needle);
    }
}

#[test]
fn security_shows_mfa_setup_while_revoke_stays_gated_without_mfa() {
    let mut fake = Fake::sample();
    fake.security.mfa_enabled = false;
    let rendered = render(security, p(fake));
    assert_has(
        &rendered,
        "Verify an authenticator code before revoking sessions.",
    );
    assert_has(&rendered, "Set up authenticator");
    assert_has(&rendered, "Verify code");
}

#[test]
fn security_shows_empty_emergency_access() {
    let rendered = render(security, p(Fake::empty()));
    assert_has(
        &rendered,
        "No temporary emergency access is active in this session.",
    );
    assert_has(&rendered, "Status could not be checked for: Missing · co-9");
    assert_lacks(&rendered, "Deactivate for this session");
}

#[test]
fn devices_shows_saved_accounts_and_current_gate() {
    let rendered = render(device_accounts, p(Fake::sample()));
    for needle in [
        "Saved accounts",
        "Ada Lovelace",
        "ada@example.test",
        "Current account",
        "Grace Hopper",
        "grace@example.test",
        "Saved account",
        "Use this account",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(&rendered, "No saved accounts yet");
}

#[test]
fn devices_shows_empty_state() {
    let rendered = render(device_accounts, p(Fake::empty()));
    assert_has(&rendered, "Saved accounts");
    assert_has(&rendered, "No saved accounts yet");
    assert_has(
        &rendered,
        "Sign in with an account to save it on this device.",
    );
    assert_lacks(&rendered, "Use this account");
}

#[test]
fn devices_shows_error_and_retry() {
    let rendered = render(
        device_accounts,
        p(Fake::failing(AccountError::Unauthorized)),
    );
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "Retry");
    assert_lacks(&rendered, "No saved accounts yet");
    assert_lacks(&rendered, "Use this account");
}

#[test]
fn time_shows_populated_settings() {
    let rendered = render(time, tp(Fake::sample()));
    for needle in [
        "Time settings",
        "Asia/Bangkok",
        "Time settings version",
        "Save time settings",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(&rendered, "Sign-in required");
}

#[test]
fn time_shows_default_system_settings() {
    let rendered = render(time, tp(Fake::empty()));
    assert_has(&rendered, "Time settings");
    assert_has(&rendered, "System");
    assert_has(&rendered, "Time settings version");
    assert_has(&rendered, "Save time settings");
}

#[test]
fn time_shows_error_and_retry() {
    let rendered = render(time, tp(Fake::failing(AccountError::Unauthorized)));
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "Retry");
    assert_lacks(&rendered, "Save time settings");
}

#[test]
fn sessions_shows_sign_ins_and_sign_out_controls() {
    let rendered = render(sessions, p(Fake::sample()));
    for needle in [
        "Active sign-ins",
        "ERPX/1.0",
        "203.0.113.7",
        "2027-01-15T20:30:00.000Z",
        "Unknown device",
        "Unknown network",
        "Sign out other sign-ins",
        "Sign out all sign-ins",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(&rendered, "No active sign-ins");
}

#[test]
fn sessions_shows_empty_state() {
    let rendered = render(sessions, p(Fake::empty()));
    assert_has(&rendered, "Active sign-ins");
    assert_has(&rendered, "No active sign-ins");
    assert_has(&rendered, "Sign in to see your active sign-ins.");
    assert_lacks(&rendered, "ERPX/1.0");
}

#[test]
fn sessions_shows_error_and_retry() {
    let rendered = render(sessions, p(Fake::failing(AccountError::Unauthorized)));
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "Retry");
    assert_lacks(&rendered, "Sign out all sign-ins");
}
