use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::approvals::{
    CSS, bool_of, ctx_headers, ctx_stamp, data_of, fail_block, head, map_status,
};
use crate::port::ItError;

const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again.";
pub const CATEGORIES: [(&str, &str); 5] = [
    ("work", "Work assigned to me"),
    ("mention", "Mentions"),
    ("system", "Important system updates"),
    ("calendar", "Calendar reminders"),
    ("notice", "Notices"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushPreferences {
    pub enabled: bool,
    pub work_enabled: bool,
    pub mention_enabled: bool,
    pub system_enabled: bool,
    pub calendar_enabled: bool,
    pub notice_enabled: bool,
    pub quiet_start_minute: Option<i64>,
    pub quiet_end_minute: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushSettings {
    pub available: bool,
    pub public_key: Option<String>,
    pub preferences: Option<PushPreferences>,
    pub device_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushPreferenceInput {
    pub work: bool,
    pub mention: bool,
    pub system: bool,
    pub calendar: bool,
    pub notice: bool,
    pub quiet_start: Option<i64>,
    pub quiet_end: Option<i64>,
}

pub type PushFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait NotificationPort: Send + Sync {
    fn get_settings<'a>(&'a self) -> PushFut<'a, PushSettings> {
        Box::pin(async {
            Err(ItError::Invalid(
                "notification settings are not available on this access path".to_owned(),
            ))
        })
    }

    fn save_preferences<'a>(
        &'a self,
        _input: &'a PushPreferenceInput,
        _key: &'a str,
    ) -> PushFut<'a, ()> {
        Box::pin(async {
            Err(ItError::Invalid(
                "notification settings are not available on this access path".to_owned(),
            ))
        })
    }

    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpNotificationsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpNotificationsPort<T> {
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
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn scope_stamp(&self) -> String {
        ctx_stamp(&self.slug, self.context.as_ref())
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        ctx_headers(&self.headers, self.context.as_ref())
    }

    fn url(&self) -> String {
        format!("{}/api/v1/holdings/{}/push", self.base, escape(&self.slug))
    }

    fn check_slug(&self) -> Result<(), ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn get(&self) -> Result<TransportResponse, ItError> {
        self.check_slug()?;
        let reply = self
            .transport
            .get(&self.url(), &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(&self, body: &str, key: &str) -> Result<TransportResponse, ItError> {
        self.check_slug()?;
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(), &headers, body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> NotificationPort for HttpNotificationsPort<T> {
    fn scope_stamp(&self) -> String {
        HttpNotificationsPort::scope_stamp(self)
    }

    fn get_settings<'a>(&'a self) -> PushFut<'a, PushSettings> {
        Box::pin(async move {
            let reply = self.get()?;
            parse_settings(&reply.body)
        })
    }

    fn save_preferences<'a>(
        &'a self,
        input: &'a PushPreferenceInput,
        key: &'a str,
    ) -> PushFut<'a, ()> {
        Box::pin(async move {
            if !quiet_ok(input.quiet_start, input.quiet_end) {
                return Err(ItError::Invalid(
                    "choose valid quiet hours, or clear them".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(ItError::Invalid("idempotency key is invalid".into()));
            }
            let reply = self.post(&save_body(input), key)?;
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "save result could not be read; reload notification settings before trying again"
                        .into(),
                )
            })?;
            if data.get("saved").and_then(Value::as_bool) == Some(true) {
                return Ok(());
            }
            Err(ItError::Uncertain(
                "save receipt did not confirm the change; reload notification settings before trying again"
                    .into(),
            ))
        })
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid notification settings".into())
}

fn minute_of_value(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => {
            let minute = value.as_i64()?;
            if (0..=1439).contains(&minute) {
                Some(Some(minute))
            } else {
                None
            }
        }
    }
}

fn preferences_of(row: &Value) -> Option<PushPreferences> {
    let prefs = PushPreferences {
        enabled: bool_of(row, "enabled")?,
        work_enabled: bool_of(row, "work_enabled")?,
        mention_enabled: bool_of(row, "mention_enabled")?,
        system_enabled: bool_of(row, "system_enabled")?,
        calendar_enabled: bool_of(row, "calendar_enabled")?,
        notice_enabled: bool_of(row, "notice_enabled")?,
        quiet_start_minute: minute_of_value(row, "quiet_start_minute")?,
        quiet_end_minute: minute_of_value(row, "quiet_end_minute")?,
    };
    if quiet_ok(prefs.quiet_start_minute, prefs.quiet_end_minute) {
        Some(prefs)
    } else {
        None
    }
}

pub fn parse_settings(body: &str) -> Result<PushSettings, ItError> {
    let data = data_of(body)?;
    let available = bool_of(&data, "available").ok_or_else(bad)?;
    let public_key = match data.get("publicKey") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let key = value.as_str().ok_or_else(bad)?;
            if key.is_empty() || key.len() > 512 || key.chars().any(char::is_control) {
                return Err(bad());
            }
            Some(key.to_owned())
        }
    };
    let preferences = match data.get("preferences") {
        None | Some(Value::Null) => None,
        Some(row) if row.is_object() => Some(preferences_of(row).ok_or_else(bad)?),
        Some(_) => return Err(bad()),
    };
    let device_count = data
        .get("deviceCount")
        .and_then(Value::as_i64)
        .filter(|count| (0..=1_000_000).contains(count))
        .ok_or_else(bad)?;
    if !available && (public_key.is_some() || preferences.is_some() || device_count != 0) {
        return Err(bad());
    }
    Ok(PushSettings {
        available,
        public_key,
        preferences,
        device_count,
    })
}

pub fn minute_of(value: &str) -> Option<i64> {
    let text = value.trim();
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    let hour: i64 = text.get(0..2)?.parse().ok()?;
    let minute: i64 = text.get(3..5)?.parse().ok()?;
    if (0..=23).contains(&hour) && (0..=59).contains(&minute) {
        Some(hour * 60 + minute)
    } else {
        None
    }
}

pub fn hhmm(minute: Option<i64>) -> String {
    match minute {
        Some(minute) if (0..=1439).contains(&minute) => {
            format!("{:02}:{:02}", minute / 60, minute % 60)
        }
        _ => String::new(),
    }
}

pub fn quiet_ok(start: Option<i64>, end: Option<i64>) -> bool {
    match (start, end) {
        (None, None) => true,
        (Some(start), Some(end)) => {
            (0..=1439).contains(&start) && (0..=1439).contains(&end) && start != end
        }
        _ => false,
    }
}

pub fn parse_quiet(start: &str, end: &str) -> Option<(Option<i64>, Option<i64>)> {
    let start = start.trim();
    let end = end.trim();
    if start.is_empty() && end.is_empty() {
        return Some((None, None));
    }
    let start = minute_of(start)?;
    let end = minute_of(end)?;
    if quiet_ok(Some(start), Some(end)) {
        Some((Some(start), Some(end)))
    } else {
        None
    }
}

pub fn draft_of(prefs: &PushPreferences) -> PushPreferenceInput {
    PushPreferenceInput {
        work: prefs.work_enabled,
        mention: prefs.mention_enabled,
        system: prefs.system_enabled,
        calendar: prefs.calendar_enabled,
        notice: prefs.notice_enabled,
        quiet_start: prefs.quiet_start_minute,
        quiet_end: prefs.quiet_end_minute,
    }
}

pub fn flag_of(input: &PushPreferenceInput, key: &str) -> bool {
    match key {
        "work" => input.work,
        "mention" => input.mention,
        "system" => input.system,
        "calendar" => input.calendar,
        _ => input.notice,
    }
}

pub fn set_flag(input: &mut PushPreferenceInput, key: &str, value: bool) {
    match key {
        "work" => input.work = value,
        "mention" => input.mention = value,
        "system" => input.system = value,
        "calendar" => input.calendar = value,
        _ => input.notice = value,
    }
}

pub fn save_body(input: &PushPreferenceInput) -> String {
    serde_json::json!({
        "action": "preferences",
        "preferences": {
            "work": input.work,
            "mention": input.mention,
            "system": input.system,
            "calendar": input.calendar,
            "notice": input.notice,
            "quietStartMinute": input.quiet_start,
            "quietEndMinute": input.quiet_end,
        }
    })
    .to_string()
}

pub fn save_key(input: &PushPreferenceInput) -> String {
    let canonical = format!(
        "{}|{}|{}|{}|{}|{:?}|{:?}",
        input.work as u8,
        input.mention as u8,
        input.system as u8,
        input.calendar as u8,
        input.notice as u8,
        input.quiet_start,
        input.quiet_end
    );
    command_key("it-push-preferences", &[&canonical])
}

fn settings_stamp(settings: &PushSettings) -> String {
    match &settings.preferences {
        Some(prefs) => format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}",
            settings.available,
            settings.device_count,
            prefs.enabled,
            prefs.work_enabled,
            prefs.mention_enabled,
            prefs.system_enabled,
            prefs.calendar_enabled,
            prefs.notice_enabled,
            prefs.quiet_start_minute,
            prefs.quiet_end_minute
        ),
        None => format!("{}|{}|none", settings.available, settings.device_count),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SaveAttempt {
    input: PushPreferenceInput,
    key: String,
}

#[allow(non_snake_case)]
pub fn Notifications(port: Arc<dyn NotificationPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let settings = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.get_settings().await;
            if stamp != p.scope_stamp() {
                Err(ItError::Uncertain(
                    "Your work context changed while loading. Reload notification settings, then review again."
                        .into(),
                ))
            } else {
                outcome
            }
        }
    });
    let mut shown = use_signal(|| None::<PushSettings>);
    use_effect(move || {
        let got = settings.read();
        if let Some(Ok(loaded)) = &*got {
            let next = loaded.clone();
            if shown.read().as_ref() != Some(&next) {
                shown.set(Some(next));
            }
        }
    });
    let mut seeded = use_signal(String::new);
    let mut draft = use_signal(|| None::<PushPreferenceInput>);
    let mut quiet_start_text = use_signal(String::new);
    let mut quiet_end_text = use_signal(String::new);
    use_effect(move || {
        let Some(loaded) = shown.read().clone() else {
            return;
        };
        let stamp = settings_stamp(&loaded);
        if seeded.read().as_str() == stamp {
            return;
        }
        seeded.set(stamp);
        match &loaded.preferences {
            Some(prefs) => {
                draft.set(Some(draft_of(prefs)));
                quiet_start_text.set(hhmm(prefs.quiet_start_minute));
                quiet_end_text.set(hhmm(prefs.quiet_end_minute));
            }
            None => {
                draft.set(None);
                quiet_start_text.set(String::new());
                quiet_end_text.set(String::new());
            }
        }
    });
    let mut attempt = use_signal(|| None::<SaveAttempt>);
    let mut notice = use_signal(|| None::<String>);
    let mut failed = use_signal(|| None::<ItError>);
    let second = port.clone();
    let trans = use_resource(move || {
        let p = second.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((
                    current.key.clone(),
                    p.save_preferences(&current.input, &current.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(()) => {
                notice.set(Some("Notification preferences saved.".to_owned()));
                failed.set(None);
                let mut reload = settings;
                reload.restart();
            }
            Err(error) => {
                failed.set(Some(error));
            }
        }
    });
    let retry = Callback::new(move |_: ()| {
        failed.set(None);
        notice.set(None);
        let mut reload = settings;
        reload.restart();
    });
    let check = Callback::new(move |_: ()| {
        failed.set(None);
        let mut reload = settings;
        reload.restart();
    });
    let got = settings.read();
    let load_error = (*got)
        .as_ref()
        .and_then(|result| result.as_ref().err())
        .cloned();
    let waiting = (*got).is_none() && shown.read().is_none();
    let loaded = shown.read().clone();
    let busy = attempt.read().is_some();
    let start_text = quiet_start_text.read().clone();
    let end_text = quiet_end_text.read().clone();
    let quiet = parse_quiet(&start_text, &end_text);
    let draft_now = draft.read().clone();
    let can_save = !busy
        && draft_now.is_some()
        && quiet.is_some()
        && loaded
            .as_ref()
            .is_some_and(|s| s.available && s.preferences.is_some());
    let got_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let alerts_line = match loaded.as_ref().and_then(|s| s.preferences.as_ref()) {
        Some(prefs) if prefs.enabled => "On",
        Some(_) => "Off",
        None => "—",
    };
    let device_line = loaded
        .as_ref()
        .map_or("—".to_owned(), |s| s.device_count.to_string());
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Notification settings", &format!("Technology · {holding_slug}"))}
            p { class: "it-muted",
                "Choose when this browser should show work alerts. Details stay in your Inbox and are checked again when opened."
            }
            if let Some(loaded_settings) = &loaded {
                if loaded_settings.available {
                    section { class: "it-tiles", aria_label: "Notification status",
                        div { class: "it-tile",
                            span { class: "it-tile-label", "Push alerts" }
                            span { class: "it-tile-value", "{alerts_line}" }
                            span { class: "it-tile-caption", "Registered devices on this session: {device_line}" }
                        }
                    }
                }
            }
            section { class: "it-card", aria_label: "Notification preferences",
                h2 { class: "it-h2", "Notification preferences" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &load_error {
                    {fail_block(error, retry, SIGN_IN_TEXT, "Notification settings were not found.")}
                }
                if let Some(loaded_settings) = &loaded {
                    if !loaded_settings.available {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "Push is not configured for this workspace" }
                            p { class: "it-muted", "Your in-app Inbox still works." }
                        }
                    } else if loaded_settings.preferences.is_none() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "Preferences are unavailable" }
                            p { class: "it-muted", "Reload notification settings, then try again." }
                            button {
                                class: "it-btn it-btn-ghost",
                                onclick: move |_| retry.call(()),
                                "Try again"
                            }
                        }
                    } else if let Some(current) = &draft_now {
                        fieldset { disabled: busy,
                            legend { class: "it-form-label", "Send alerts for" }
                            for (key, label) in CATEGORIES {
                                label { class: "it-check",
                                    input {
                                        r#type: "checkbox",
                                        checked: flag_of(current, key),
                                        disabled: busy,
                                        aria_label: "{label}",
                                        onclick: move |_| {
                                            if failed.read().clone().is_some() {
                                                failed.set(None);
                                            }
                                            notice.set(None);
                                            let current_draft = { draft.read().clone() };
                                            if let Some(mut next) = current_draft {
                                                let flag = flag_of(&next, key);
                                                set_flag(&mut next, key, !flag);
                                                draft.set(Some(next));
                                            }
                                        },
                                    }
                                    span { "{label}" }
                                }
                            }
                            div {
                                label { class: "it-form-label",
                                    "Quiet hours from (Asia/Bangkok)"
                                    input {
                                        class: "it-search-input",
                                        r#type: "time",
                                        value: "{start_text}",
                                        aria_label: "Quiet hours from",
                                        disabled: busy,
                                        oninput: move |evt| quiet_start_text.set(evt.value()),
                                    }
                                }
                                label { class: "it-form-label",
                                    "Quiet hours to (Asia/Bangkok)"
                                    input {
                                        class: "it-search-input",
                                        r#type: "time",
                                        value: "{end_text}",
                                        aria_label: "Quiet hours to",
                                        disabled: busy,
                                        oninput: move |evt| quiet_end_text.set(evt.value()),
                                    }
                                }
                                if quiet.is_none() {
                                    p { class: "it-error", role: "alert",
                                        "Set both quiet hours to different times, or clear both."
                                    }
                                }
                                button {
                                    class: "it-btn it-btn-ghost",
                                    r#type: "button",
                                    disabled: busy,
                                    onclick: move |_| {
                                        quiet_start_text.set(String::new());
                                        quiet_end_text.set(String::new());
                                    },
                                    "Clear quiet hours"
                                }
                            }
                            p { class: "it-muted",
                                "Saving categories and quiet hours does not turn push alerts on or off."
                            }
                            div { class: "it-action-row",
                                button {
                                    class: "it-btn",
                                    disabled: !can_save,
                                    onclick: move |_| {
                                        let Some(mut next) = draft.read().clone() else {
                                            return;
                                        };
                                        let Some((start, end)) = parse_quiet(&quiet_start_text.read(), &quiet_end_text.read()) else {
                                            return;
                                        };
                                        next.quiet_start = start;
                                        next.quiet_end = end;
                                        let key = save_key(&next);
                                        notice.set(None);
                                        failed.set(None);
                                        attempt.set(Some(SaveAttempt { input: next, key }));
                                    },
                                    "Save preferences"
                                }
                            }
                            if busy {
                                p { class: "it-muted", role: "status", "Saving…" }
                            }
                            if let Some(text) = &got_notice {
                                p { class: "it-done", role: "status", "{text}" }
                            }
                            if let Some(error) = &got_failed {
                                {fail_block(error, check, SIGN_IN_TEXT, "Notification settings were not found.")}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn run<T>(future: PushFut<'_, T>) -> Result<T, ItError> {
        use std::task::{Context as TaskContext, Poll, Waker};
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        get_body: String,
        post_body: String,
        status: u16,
        fail_post: bool,
    }

    impl Rec {
        fn new(get_body: &str, post_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                get_body: get_body.to_owned(),
                post_body: post_body.to_owned(),
                status: 200,
                fail_post: false,
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.get_body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            if self.fail_post {
                return Err("connection lost".to_owned());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.post_body.clone(),
            })
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            if self.fail_post {
                return Err("connection lost".to_owned());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.post_body.clone(),
            })
        }
    }

    fn settings_body() -> String {
        serde_json::json!({
            "data": {
                "available": true,
                "publicKey": "BExamplePublicKey",
                "preferences": {
                    "enabled": true,
                    "work_enabled": true,
                    "mention_enabled": false,
                    "system_enabled": true,
                    "calendar_enabled": false,
                    "notice_enabled": true,
                    "quiet_start_minute": 1320,
                    "quiet_end_minute": 420,
                },
                "deviceCount": 2,
            }
        })
        .to_string()
    }

    fn sample_input() -> PushPreferenceInput {
        PushPreferenceInput {
            work: true,
            mention: false,
            system: true,
            calendar: false,
            notice: true,
            quiet_start: Some(1320),
            quiet_end: Some(420),
        }
    }

    fn http(rec: Rec) -> HttpNotificationsPort<Rec> {
        let context = Context::new("company-1", "assignment-1", 7, 3, None, None).expect("context");
        HttpNotificationsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
                ("x-erpx-context-session".to_owned(), "session-1".to_owned()),
                (
                    "x-erpx-context-company".to_owned(),
                    "stale-company".to_owned(),
                ),
            ],
            rec,
        )
        .with_context(context)
    }

    #[test]
    fn settings_parse_matches_native_wire() {
        let parsed = parse_settings(&settings_body()).expect("settings");
        assert!(parsed.available);
        assert_eq!(parsed.public_key.as_deref(), Some("BExamplePublicKey"));
        assert_eq!(parsed.device_count, 2);
        let prefs = parsed.preferences.expect("preferences");
        assert!(prefs.enabled);
        assert!(!prefs.mention_enabled);
        assert_eq!(prefs.quiet_start_minute, Some(1320));
        assert_eq!(prefs.quiet_end_minute, Some(420));
        assert_eq!(draft_of(&prefs), sample_input());
    }

    #[test]
    fn settings_parse_rejects_bad_quiet_pair_and_unavailable_shape() {
        let bad_pair =
            settings_body().replace("\"quiet_end_minute\":420", "\"quiet_end_minute\":1320");
        assert!(matches!(
            parse_settings(&bad_pair),
            Err(ItError::Unavailable(_))
        ));
        let one_sided =
            settings_body().replace("\"quiet_end_minute\":420", "\"quiet_end_minute\":null");
        assert!(matches!(
            parse_settings(&one_sided),
            Err(ItError::Unavailable(_))
        ));
        let unavailable = serde_json::json!({
            "data": {"available": false, "publicKey": null, "preferences": null, "deviceCount": 0}
        })
        .to_string();
        let parsed = parse_settings(&unavailable).expect("unavailable");
        assert!(!parsed.available);
        assert!(parsed.preferences.is_none());
        let bad_unavailable = serde_json::json!({
            "data": {"available": false, "publicKey": "key", "preferences": null, "deviceCount": 0}
        })
        .to_string();
        assert!(matches!(
            parse_settings(&bad_unavailable),
            Err(ItError::Unavailable(_))
        ));
        assert!(matches!(parse_settings("{}"), Err(ItError::Unavailable(_))));
    }

    #[test]
    fn quiet_text_roundtrip_and_bounds() {
        assert_eq!(hhmm(Some(0)), "00:00");
        assert_eq!(hhmm(Some(1320)), "22:00");
        assert_eq!(hhmm(Some(1439)), "23:59");
        assert_eq!(hhmm(None), "");
        assert_eq!(hhmm(Some(1440)), "");
        assert_eq!(minute_of("07:30"), Some(450));
        assert_eq!(minute_of("24:00"), None);
        assert_eq!(minute_of("7:30"), None);
        assert_eq!(minute_of("07:60"), None);
        assert_eq!(parse_quiet("", ""), Some((None, None)));
        assert_eq!(parse_quiet("22:00", "07:00"), Some((Some(1320), Some(420))));
        assert_eq!(parse_quiet("22:00", ""), None);
        assert_eq!(parse_quiet("22:00", "22:00"), None);
        assert!(quiet_ok(None, None));
        assert!(!quiet_ok(Some(1), None));
        assert!(!quiet_ok(Some(1440), Some(2)));
    }

    #[test]
    fn save_body_uses_exact_preferences_action_shape() {
        let body: Value = serde_json::from_str(&save_body(&sample_input())).expect("body");
        assert_eq!(
            body,
            serde_json::json!({
                "action": "preferences",
                "preferences": {
                    "work": true,
                    "mention": false,
                    "system": true,
                    "calendar": false,
                    "notice": true,
                    "quietStartMinute": 1320,
                    "quietEndMinute": 420,
                }
            })
        );
        let key = save_key(&sample_input());
        assert!(valid_command_key(&key));
        assert_eq!(key, save_key(&sample_input()));
        let mut changed = sample_input();
        changed.notice = false;
        assert_ne!(key, save_key(&changed));
    }

    #[test]
    fn http_get_and_post_use_push_route_context_and_receipt() {
        let rec = Rec::new(&settings_body(), "{\"data\":{\"saved\":true}}");
        let port = http(rec.clone());
        let settings = run(port.get_settings()).expect("settings");
        assert_eq!(settings.device_count, 2);
        let input = sample_input();
        let key = save_key(&input);
        run(port.save_preferences(&input, &key)).expect("save");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/push"
        );
        let has = |index: usize, name: &str, value: &str| {
            calls[index]
                .2
                .iter()
                .any(|(seen_name, seen_value)| seen_name == name && seen_value == value)
        };
        assert!(has(0, "x-erpx-context-company", "company-1"));
        assert!(has(0, "x-erpx-context-assignment", "assignment-1"));
        assert!(has(0, "x-erpx-context-user", "user-1"));
        assert!(has(0, "x-erpx-context-session", "session-1"));
        assert!(!has(0, "x-erpx-context-company", "stale-company"));
        assert_eq!(calls[1].0, "POST");
        assert_eq!(
            calls[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/push"
        );
        assert_eq!(calls[1].3, save_body(&input));
        assert!(has(1, "idempotency-key", &key));
        assert!(has(1, "content-type", "application/json"));
    }

    #[test]
    fn http_save_rejects_bad_input_without_calling_and_uncertain_receipt() {
        let rec = Rec::new(&settings_body(), "{\"data\":{\"saved\":false}}");
        let port = http(rec.clone());
        let mut bad_input = sample_input();
        bad_input.quiet_end = None;
        assert_eq!(
            run(port.save_preferences(&bad_input, &save_key(&bad_input))),
            Err(ItError::Invalid(
                "choose valid quiet hours, or clear them".to_owned()
            ))
        );
        assert_eq!(
            run(port.save_preferences(&sample_input(), "short")),
            Err(ItError::Invalid("idempotency key is invalid".to_owned()))
        );
        assert!(rec.calls().is_empty());
        let input = sample_input();
        assert!(matches!(
            run(port.save_preferences(&input, &save_key(&input))),
            Err(ItError::Uncertain(_))
        ));
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn http_post_transport_failure_is_uncertain() {
        let mut rec = Rec::new(&settings_body(), "");
        rec.fail_post = true;
        let port = http(rec);
        let input = sample_input();
        assert_eq!(
            run(port.save_preferences(&input, &save_key(&input))),
            Err(ItError::Uncertain("connection lost".to_owned()))
        );
    }
}
