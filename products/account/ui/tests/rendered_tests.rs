use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::html::geometry::{ClientPoint, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::html::{
    AnimationData, BeforeInputData, CancelData, ClipboardData, Code, CompositionData, DragData,
    FileData, FocusData, FormData, FormValue, HasFileData, HasFormData, HasKeyboardData,
    HasMouseData, HtmlEventConverter, ImageData, InteractionElementOffset, InteractionLocation,
    Key, KeyboardData, Location, MediaData, Modifiers, ModifiersInteraction, MountedData,
    MouseData, NamedKey, PlatformEventData, PointerData, PointerInteraction, ResizeData,
    ScrollData, SelectionData, ToggleData, TouchData, TransitionData, VisibleData, WheelData,
    set_event_converter,
};
use dioxus::prelude::{Element, ReadableExt, VirtualDom, WritableExt, use_effect, use_signal};
use erpx_account_product_ui::port::{
    AccountError, AccountPort, Assignment, CreatedFirstAdmin, Decision, DeviceAccount,
    DeviceAccounts, DeviceInitializeInput, DeviceSelection, EmergencyAccessRow, EmergencyActivated,
    EmergencyInput, EmergencyRevoked, EmergencyStatus, Family, FirstAdminInput, Fut, Invitation,
    ListedSession, MfaEnrollInput, MfaEnrollment, MfaVerified, MfaVerifyInput, Profile, ProfileSave,
    ProviderChoice, ProviderContext, QuickAccess, QuickArea, QuickSave, RevokeInput, Revoked,
    RoleSelected, RoleSelection, RoleVersion, Security, SessionInfo, SessionReceipt, SessionRevoke,
    SignInInput,
    SwitcherContext, SwitcherRole, SwitcherUser, SwitcherWorkspace, TimePreference,
    TimePreferenceSave,
};
use erpx_account_product_ui::screens::{
    ActivateRecord, AssignmentDetailRecord, DeviceAccountsRecord, FirstAdministratorRecord,
    MyAccess, ProfileRecord, QuickAccessShelf, RoleContext, SecurityRecord, SessionsRecord,
    TimePreferenceRecord,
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
    MyAccess(p.port, true)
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
        Box::pin(async move { Ok(sample_switcher()) })
    }
}

fn home_gate(stub: HomeGateStub) -> Rendered {
    render(
        profile,
        ProfileP {
            port: Arc::new(stub),
        },
    )
}

#[test]
fn home_gate_anonymous_hides_ready_profile() {
    let rendered = home_gate(HomeGateStub {
        session: Ok(None),
        profile: Ok(sample_profile()),
        pending_profile: false,
    });
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "/login?next=%2Fmy-profile");
    for needle in [
        "Retry",
        "Ada Lovelace",
        "ada@example.test",
        "Save profile",
        "Your organizations",
        "Operations Co",
    ] {
        assert_lacks(&rendered, needle);
    }
}

#[test]
fn home_gate_profile_unauthorized_anonymous_shows_sign_in() {
    let rendered = home_gate(HomeGateStub {
        session: Ok(None),
        profile: Err(AccountError::Unauthorized),
        pending_profile: false,
    });
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "/login?next=%2Fmy-profile");
    for needle in [
        "Retry",
        "Ada Lovelace",
        "ada@example.test",
        "Save profile",
        "Your organizations",
        "Operations Co",
    ] {
        assert_lacks(&rendered, needle);
    }
}

#[test]
fn home_gate_pending_profile_session_error_shows_sign_in_and_retry() {
    let rendered = home_gate(HomeGateStub {
        session: Err(AccountError::Unauthorized),
        profile: Err(AccountError::Unavailable("profile down".to_owned())),
        pending_profile: true,
    });
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "/login?next=%2Fmy-profile");
    assert_has(&rendered, "Retry");
    for needle in [
        "profile down",
        "Ada Lovelace",
        "ada@example.test",
        "Save profile",
        "Your organizations",
        "Operations Co",
    ] {
        assert_lacks(&rendered, needle);
    }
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
fn quick_work_role_platform_window_hides_catalogue_and_save() {
    let rendered = render(
        quick,
        qp(
            Fake::sample(),
            QuickArea::WorkRole,
            Some("/platform/manage"),
            true,
            true,
        ),
    );
    assert_has(
        &rendered,
        "Select a current workspace to save your shortcuts.",
    );
    for needle in [
        "Save shortcuts",
        "Choose a role",
        "Available workspaces",
        "Select an active work assignment",
        "#available-workspaces",
    ] {
        assert_lacks(&rendered, needle);
    }
}

#[test]
fn quick_work_role_holding_window_shows_catalogue_and_save() {
    let rendered = render(
        quick,
        qp(
            Fake::sample(),
            QuickArea::WorkRole,
            Some("/holdings/acme/front"),
            true,
            true,
        ),
    );
    for needle in [
        "Choose a role",
        "Available workspaces",
        "Select an active work assignment",
        "Save shortcuts",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(
        &rendered,
        "Select a current workspace to save your shortcuts.",
    );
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

#[derive(Clone)]
struct DetailP {
    port: Arc<dyn AccountPort>,
    assignment_id: String,
}

fn detail(p: DetailP) -> Element {
    AssignmentDetailRecord(p.port, p.assignment_id)
}

#[derive(Clone)]
struct DetailSwitchP {
    port: Arc<dyn AccountPort>,
    first: String,
    second: String,
}

fn detail_switch(p: DetailSwitchP) -> Element {
    let mut id = use_signal(|| p.first.clone());
    let mut flipped = use_signal(|| false);
    let second = p.second.clone();
    use_effect(move || {
        if flipped.read().clone() {
            return;
        }
        let mut f = flipped;
        f.set(true);
        let mut i = id;
        i.set(second.clone());
    });
    AssignmentDetailRecord(p.port, id.read().clone())
}

struct DetailStub {
    assignments: Vec<Assignment>,
    pending: Option<String>,
    error: Option<AccountError>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl AccountPort for DetailStub {
    fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "detail stub profile is unavailable".to_owned(),
            ))
        })
    }

    fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "detail stub profile save is unavailable".to_owned(),
            ))
        })
    }

    fn get_security<'a>(&'a self) -> Fut<'a, Security> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "detail stub security is unavailable".to_owned(),
            ))
        })
    }

    fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "detail stub invitation is unavailable".to_owned(),
            ))
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        self.calls
            .lock()
            .expect("calls lock")
            .push(id.to_owned());
        if self.pending.as_deref() == Some(id) {
            return Box::pin(std::future::pending::<Result<Option<Assignment>, AccountError>>());
        }
        let found = self
            .assignments
            .iter()
            .find(|seen| seen.id == id)
            .cloned();
        let error = self.error.clone();
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }
}

fn second_assignment() -> Assignment {
    let mut assignment = sample_assignment();
    assignment.id = "assignment-2".to_owned();
    assignment.company = "Northstar Ltd".to_owned();
    assignment.role = "People lead".to_owned();
    assignment.decisions = vec![Decision {
        permission: "people.read".to_owned(),
        result: "allowed".to_owned(),
        reasons: vec!["Granted by the selected role.".to_owned()],
        conditions: Vec::new(),
    }];
    assignment
}

#[test]
fn assignment_detail_stale_switch_shows_authorized_assignment_only() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn AccountPort> = Arc::new(DetailStub {
        assignments: vec![sample_assignment(), second_assignment()],
        pending: Some("assignment-1".to_owned()),
        error: None,
        calls: calls.clone(),
    });
    let rendered = render(
        detail_switch,
        DetailSwitchP {
            port,
            first: "assignment-1".to_owned(),
            second: "assignment-2".to_owned(),
        },
    );
    for needle in [
        "Assignment details",
        "People lead",
        "Northstar Ltd · Company · Active · local",
        "people.read: allowed. Granted by the selected role.",
        "All my access",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(&rendered, "Finance");
    assert_lacks(&rendered, "Assignment not found");
    assert_eq!(
        calls.lock().expect("calls lock").clone(),
        vec!["assignment-1".to_owned(), "assignment-2".to_owned()]
    );
}

#[test]
fn assignment_detail_denied_suppresses_assignment_data() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn AccountPort> = Arc::new(DetailStub {
        assignments: vec![second_assignment()],
        pending: None,
        error: Some(AccountError::Unauthorized),
        calls: calls.clone(),
    });
    let rendered = render(
        detail,
        DetailP {
            port,
            assignment_id: "assignment-2".to_owned(),
        },
    );
    assert_has(
        &rendered,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    assert_has(&rendered, "Retry");
    for needle in ["People lead", "people.read", "All my access"] {
        assert_lacks(&rendered, needle);
    }
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
            kids: Vec::new(),
            parent: None,
        }
    }
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El::blank("#root")],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El::blank(&tag));
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    let mut el = El::blank("");
                    el.text = value;
                    self.els.push(el);
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                    let kids = std::mem::take(&mut self.els[node].kids);
                    for kid in kids {
                        self.els[kid].parent = None;
                    }
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut out = self.els[idx].text.clone();
        for (_, value) in &self.els[idx].attrs {
            out.push_str(value);
        }
        for kid in self.els[idx].kids.clone() {
            out.push_str(&self.text_of(kid));
        }
        out
    }

    fn attr(&self, idx: usize, name: &str) -> Option<&str> {
        self.els[idx]
            .attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut out = Vec::new();
        walk(self, 0, &mut out);
        out
    }

    fn field(&self, id: &str) -> usize {
        self.live()
            .into_iter()
            .find(|idx| self.attr(*idx, "id") == Some(id))
            .expect("field not found")
    }

    fn button(&self, needle: &str) -> usize {
        self.live()
            .into_iter()
            .find(|idx| {
                self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle)
            })
            .expect("button not found")
    }
}

struct ClickData;

impl InteractionLocation for ClickData {
    fn client_coordinates(&self) -> ClientPoint {
        ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> ScreenPoint {
        ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> PagePoint {
        PagePoint::new(0.0, 0.0)
    }
}

impl InteractionElementOffset for ClickData {
    fn element_coordinates(&self) -> ElementPoint {
        ElementPoint::new(0.0, 0.0)
    }
}

impl ModifiersInteraction for ClickData {
    fn modifiers(&self) -> Modifiers {
        Modifiers::empty()
    }
}

impl PointerInteraction for ClickData {
    fn trigger_button(&self) -> Option<MouseButton> {
        Some(MouseButton::Primary)
    }

    fn held_buttons(&self) -> MouseButtonSet {
        MouseButtonSet::new()
    }
}

impl HasMouseData for ClickData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct KeyData {
    key: Key,
    code: Code,
}

impl ModifiersInteraction for KeyData {
    fn modifiers(&self) -> Modifiers {
        Modifiers::empty()
    }
}

impl HasKeyboardData for KeyData {
    fn key(&self) -> Key {
        self.key.clone()
    }

    fn code(&self) -> Code {
        self.code
    }

    fn location(&self) -> Location {
        Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Text {
    value: String,
}

impl HasFileData for Text {
    fn files(&self) -> Vec<FileData> {
        Vec::new()
    }
}

impl HasFormData for Text {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, FormValue)> {
        vec![("value".to_owned(), FormValue::Text(self.value.clone()))]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _event: &PlatformEventData) -> AnimationData {
        panic!("unsupported test event conversion")
    }

    fn convert_before_input_data(&self, _event: &PlatformEventData) -> BeforeInputData {
        panic!("unsupported test event conversion")
    }

    fn convert_cancel_data(&self, _event: &PlatformEventData) -> CancelData {
        panic!("unsupported test event conversion")
    }

    fn convert_clipboard_data(&self, _event: &PlatformEventData) -> ClipboardData {
        panic!("unsupported test event conversion")
    }

    fn convert_composition_data(&self, _event: &PlatformEventData) -> CompositionData {
        panic!("unsupported test event conversion")
    }

    fn convert_drag_data(&self, _event: &PlatformEventData) -> DragData {
        panic!("unsupported test event conversion")
    }

    fn convert_focus_data(&self, _event: &PlatformEventData) -> FocusData {
        panic!("unsupported test event conversion")
    }

    fn convert_form_data(&self, event: &PlatformEventData) -> FormData {
        let data = event.downcast::<Text>().expect("test text events carry text");
        FormData::new(Text {
            value: data.value.clone(),
        })
    }

    fn convert_image_data(&self, _event: &PlatformEventData) -> ImageData {
        panic!("unsupported test event conversion")
    }

    fn convert_keyboard_data(&self, event: &PlatformEventData) -> KeyboardData {
        let data = event
            .downcast::<KeyData>()
            .expect("test key events carry key data");
        KeyboardData::new(KeyData {
            key: data.key.clone(),
            code: data.code,
        })
    }

    fn convert_media_data(&self, _event: &PlatformEventData) -> MediaData {
        panic!("unsupported test event conversion")
    }

    fn convert_mounted_data(&self, _event: &PlatformEventData) -> MountedData {
        panic!("unsupported test event conversion")
    }

    fn convert_mouse_data(&self, event: &PlatformEventData) -> MouseData {
        event
            .downcast::<MouseData>()
            .expect("test clicks carry mouse data");
        MouseData::new(ClickData)
    }

    fn convert_pointer_data(&self, _event: &PlatformEventData) -> PointerData {
        panic!("unsupported test event conversion")
    }

    fn convert_resize_data(&self, _event: &PlatformEventData) -> ResizeData {
        panic!("unsupported test event conversion")
    }

    fn convert_scroll_data(&self, _event: &PlatformEventData) -> ScrollData {
        panic!("unsupported test event conversion")
    }

    fn convert_selection_data(&self, _event: &PlatformEventData) -> SelectionData {
        panic!("unsupported test event conversion")
    }

    fn convert_toggle_data(&self, _event: &PlatformEventData) -> ToggleData {
        panic!("unsupported test event conversion")
    }

    fn convert_touch_data(&self, _event: &PlatformEventData) -> TouchData {
        panic!("unsupported test event conversion")
    }

    fn convert_transition_data(&self, _event: &PlatformEventData) -> TransitionData {
        panic!("unsupported test event conversion")
    }

    fn convert_visible_data(&self, _event: &PlatformEventData) -> VisibleData {
        panic!("unsupported test event conversion")
    }

    fn convert_wheel_data(&self, _event: &PlatformEventData) -> WheelData {
        panic!("unsupported test event conversion")
    }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| set_event_converter(Box::new(Conv)));
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
}

impl Live {
    fn start(port: Arc<dyn AccountPort>) -> Self {
        Self::start_with(device_accounts, P { port })
    }

    fn start_with<Props: Clone + 'static>(root: fn(Props) -> Element, props: Props) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        let mut empty = 0;
        for _ in 0..128 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                empty += 1;
                if empty >= 3 {
                    break;
                }
            } else {
                empty = 0;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, idx: usize) {
        let id = self.tree.id_of(idx).expect("element id");
        let event = Event::new(
            Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn type_in(&mut self, field: &str, value: &str) {
        let idx = self.tree.field(field);
        self.send(
            "input",
            Box::new(Text {
                value: value.to_owned(),
            }),
            idx,
        );
    }

    fn click_button(&mut self, needle: &str) {
        let idx = self.tree.button(needle);
        self.send("click", Box::new(MouseData::new(ClickData)), idx);
    }

    fn press_enter(&mut self, field: &str) {
        let idx = self.tree.field(field);
        self.send(
            "keydown",
            Box::new(KeyData {
                key: Key::Named(NamedKey::Enter),
                code: Code::Enter,
            }),
            idx,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

struct DeviceSignInStub {
    pending: bool,
    keys: Arc<Mutex<Vec<String>>>,
}

impl AccountPort for DeviceSignInStub {
    fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "device sign-in stub profile is unavailable".to_owned(),
            ))
        })
    }

    fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "device sign-in stub profile save is unavailable".to_owned(),
            ))
        })
    }

    fn get_security<'a>(&'a self) -> Fut<'a, Security> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "device sign-in stub security is unavailable".to_owned(),
            ))
        })
    }

    fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "device sign-in stub invitation is unavailable".to_owned(),
            ))
        })
    }

    fn list_device_accounts<'a>(&'a self) -> Fut<'a, DeviceAccounts> {
        Box::pin(async move {
            Ok(DeviceAccounts {
                initialized: true,
                revision: 3,
                maximum: 5,
                accounts: Vec::new(),
            })
        })
    }

    fn sign_in_device_account<'a>(
        &'a self,
        input: &'a SignInInput,
    ) -> Fut<'a, DeviceAccounts> {
        self.keys
            .lock()
            .expect("keys lock")
            .push(input.key.clone());
        if self.pending {
            return Box::pin(std::future::pending::<Result<DeviceAccounts, AccountError>>());
        }
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "device sign-in store is down".to_owned(),
            ))
        })
    }
}

fn fill_device_sign_in(live: &mut Live) {
    live.type_in("acc-device-signin-email", "ada@example.test");
    live.type_in("acc-device-signin-password", "correct horse battery staple");
}

#[test]
fn device_sign_in_pending_submit_ignores_repeated_click_and_enter() {
    let keys = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn AccountPort> = Arc::new(DeviceSignInStub {
        pending: true,
        keys: keys.clone(),
    });
    let mut live = Live::start(port);
    assert!(live.showing("Sign in on this device"), "{}", live.tree.text_of(0));
    fill_device_sign_in(&mut live);
    live.click_button("Sign in on this device");
    assert_eq!(keys.lock().expect("keys lock").len(), 1);
    assert!(live.showing("Working…"), "{}", live.tree.text_of(0));
    live.click_button("Sign in on this device");
    live.press_enter("acc-device-signin-password");
    live.press_enter("acc-device-signin-email");
    assert_eq!(keys.lock().expect("keys lock").len(), 1);
}

#[test]
fn device_sign_in_unknown_outcome_holds_attempt_without_second_key() {
    let keys = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn AccountPort> = Arc::new(DeviceSignInStub {
        pending: false,
        keys: keys.clone(),
    });
    let mut live = Live::start(port);
    fill_device_sign_in(&mut live);
    live.click_button("Sign in on this device");
    assert_eq!(keys.lock().expect("keys lock").len(), 1);
    assert!(
        live.showing("device sign-in store is down"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Retry device sign-in"), "{}", live.tree.text_of(0));
    live.click_button("Sign in on this device");
    live.press_enter("acc-device-signin-password");
    assert_eq!(keys.lock().expect("keys lock").len(), 1);
    live.click_button("Retry device sign-in");
    let held = keys.lock().expect("keys lock").clone();
    assert_eq!(held.len(), 2);
    assert_eq!(held[0], held[1]);
    assert!(
        live.showing("device sign-in store is down"),
        "{}",
        live.tree.text_of(0)
    );
}

struct ActorGate {
    open: Mutex<bool>,
    waker: Mutex<Option<std::task::Waker>>,
}

impl ActorGate {
    fn new() -> Self {
        Self {
            open: Mutex::new(false),
            waker: Mutex::new(None),
        }
    }

    fn release(&self) {
        *self.open.lock().expect("actor gate") = true;
        if let Some(waker) = self.waker.lock().expect("actor gate").take() {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let open = self.open.lock().expect("actor gate");
            if *open {
                std::task::Poll::Ready(())
            } else {
                *self.waker.lock().expect("actor gate") = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        })
        .await;
    }
}

struct ActorStub {
    profile: Profile,
    account_key: String,
    user_id: String,
    gate: Option<Arc<ActorGate>>,
    security_error: Option<AccountError>,
    orgs_error: Option<AccountError>,
    saves: Arc<Mutex<Vec<ProfileSave>>>,
}

impl ActorStub {
    async fn hold(&self) {
        if let Some(gate) = &self.gate {
            gate.wait().await;
        }
    }
}

impl AccountPort for ActorStub {
    fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
        Box::pin(async move {
            self.hold().await;
            Ok(self.profile.clone())
        })
    }

    fn save_profile<'a>(&'a self, input: &'a ProfileSave) -> Fut<'a, Profile> {
        self.saves
            .lock()
            .expect("actor saves")
            .push(input.clone());
        let mut saved = self.profile.clone();
        saved.name = input.name.clone();
        saved.language = input.language.clone();
        saved.appearance = input.appearance.clone();
        saved.version = input.expected_version + 1;
        Box::pin(async move { Ok(saved) })
    }

    fn get_security<'a>(&'a self) -> Fut<'a, Security> {
        Box::pin(async move {
            self.hold().await;
            if let Some(error) = &self.security_error {
                return Err(error.clone());
            }
            Ok(Security {
                account_key: self.account_key.clone(),
                revision: "b".repeat(64),
                mfa_enabled: true,
                mfa_fresh_until: Some(1_800_000_300_000),
                families: Vec::new(),
                legacy_sessions: 0,
            })
        })
    }

    fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
        Box::pin(async move {
            self.hold().await;
            Err(AccountError::Unavailable(
                "actor stub invitation is unavailable".to_owned(),
            ))
        })
    }

    fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
        Box::pin(async move {
            self.hold().await;
            Ok(Some(SessionInfo {
                user_id: self.user_id.clone(),
                name: self.profile.name.clone(),
                email: self.profile.email.clone(),
                email_verified: true,
                image: None,
                session_id: "session-actor".to_owned(),
                expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
                created_at: "2027-01-15T08:30:00.000Z".to_owned(),
                updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
            }))
        })
    }

    fn get_switcher_context<'a>(&'a self, _workspace: Option<&'a str>) -> Fut<'a, SwitcherContext> {
        Box::pin(async move {
            self.hold().await;
            if let Some(error) = &self.orgs_error {
                return Err(error.clone());
            }
            Ok(SwitcherContext {
                user: SwitcherUser {
                    id: self.user_id.clone(),
                    name: self.profile.name.clone(),
                    email: self.profile.email.clone(),
                },
                workspaces: Vec::new(),
                workspace: None,
                roles: Vec::new(),
                revision: 0,
                provider: None,
            })
        })
    }
}

#[derive(Clone)]
struct ActorSwitchP {
    old: Arc<dyn AccountPort>,
    new: Arc<dyn AccountPort>,
}

fn actor_switch(p: ActorSwitchP) -> Element {
    let mut port = use_signal(|| p.old.clone());
    let mut flipped = use_signal(|| false);
    let new = p.new.clone();
    use_effect(move || {
        if flipped.read().clone() {
            return;
        }
        let mut f = flipped;
        f.set(true);
        let mut cur = port;
        cur.set(new.clone());
    });
    ProfileRecord(port.read().clone())
}

#[test]
fn profile_actor_switch_drops_old_in_flight_and_saves_under_new_actor() {
    let gate = Arc::new(ActorGate::new());
    let old_saves = Arc::new(Mutex::new(Vec::new()));
    let new_saves = Arc::new(Mutex::new(Vec::new()));
    let old: Arc<dyn AccountPort> = Arc::new(ActorStub {
        profile: Profile {
            name: "Old Actor Person".to_owned(),
            email: "old-actor@example.test".to_owned(),
            language: "en".to_owned(),
            appearance: "system".to_owned(),
            version: 41,
        },
        account_key: "a".repeat(64),
        user_id: "user-old".to_owned(),
        gate: Some(gate.clone()),
        security_error: Some(AccountError::Unavailable(
            "old actor security store down".to_owned(),
        )),
        orgs_error: Some(AccountError::Unavailable(
            "old actor organizations store down".to_owned(),
        )),
        saves: old_saves.clone(),
    });
    let new: Arc<dyn AccountPort> = Arc::new(ActorStub {
        profile: Profile {
            name: "New Actor Person".to_owned(),
            email: "new-actor@example.test".to_owned(),
            language: "en".to_owned(),
            appearance: "system".to_owned(),
            version: 7,
        },
        account_key: "e".repeat(64),
        user_id: "user-new".to_owned(),
        gate: None,
        security_error: None,
        orgs_error: None,
        saves: new_saves.clone(),
    });
    let mut live = Live::start_with(
        actor_switch,
        ActorSwitchP {
            old: old.clone(),
            new: new.clone(),
        },
    );
    let shown = |live: &Live, needle: &str| {
        assert!(
            live.showing(needle),
            "missing {needle:?} in {}",
            live.tree.text_of(0)
        );
    };
    let hidden = |live: &Live, needle: &str| {
        assert!(
            !live.showing(needle),
            "unexpected {needle:?} in {}",
            live.tree.text_of(0)
        );
    };
    shown(&live, "New Actor Person");
    shown(&live, "new-actor@example.test");
    for needle in [
        "Old Actor Person",
        "old-actor@example.test",
        "old actor security store down",
        "old actor organizations store down",
    ] {
        hidden(&live, needle);
    }
    gate.release();
    live.settle();
    shown(&live, "New Actor Person");
    shown(&live, "new-actor@example.test");
    for needle in [
        "Old Actor Person",
        "old-actor@example.test",
        "old actor security store down",
        "old actor organizations store down",
    ] {
        hidden(&live, needle);
    }
    live.type_in("acc-profile-name", "New Actor Renamed");
    live.click_button("Save profile");
    let recorded = new_saves.lock().expect("new actor saves").clone();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].account_key, "e".repeat(64));
    assert_eq!(recorded[0].expected_name, "New Actor Person");
    assert_eq!(recorded[0].expected_version, 7);
    assert_eq!(recorded[0].name, "New Actor Renamed");
    assert!(old_saves.lock().expect("old actor saves").is_empty());
    shown(&live, "Profile saved. Preferences version 8.");
    shown(&live, "new-actor@example.test");
    for needle in [
        "Old Actor Person",
        "old-actor@example.test",
        "old actor security store down",
        "old actor organizations store down",
    ] {
        hidden(&live, needle);
    }
}
