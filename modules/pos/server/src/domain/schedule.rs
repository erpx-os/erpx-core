//! Company-local menu admission. PostgreSQL resolves the injected server instant
//! through the Company's IANA timezone; this module never reads a client clock.
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PosMenuWeekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}
impl PosMenuWeekday {
    pub fn from_monday_index(value: u8) -> Option<Self> {
        [
            Self::Mon,
            Self::Tue,
            Self::Wed,
            Self::Thu,
            Self::Fri,
            Self::Sat,
            Self::Sun,
        ]
        .get(usize::from(value))
        .copied()
    }
}
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PosMenuSchedule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_from_local: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_until_local: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days_of_week: Option<Vec<PosMenuWeekday>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub demo_default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    #[serde(default)]
    pub disabled: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PosMenuLocalTime {
    pub weekday: PosMenuWeekday,
    pub minute: u16,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosMenuAvailability {
    pub available: bool,
    pub reason: Option<&'static str>,
    pub demo_default: bool,
    pub provenance: Vec<String>,
}
pub type PosMenuScheduleProfiles = BTreeMap<String, PosMenuSchedule>;
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_SCHEDULE_INVALID",
        "Review the menu hours and weekdays.",
    )
}
fn profile_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
fn minute(value: &str) -> Result<u16, BusinessError> {
    let b = value.as_bytes();
    if value.chars().count() != 5 || b[2] != b':' || ![b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit) {
        return Err(invalid());
    }
    let hour = u16::from(b[0] - b'0') * 10 + u16::from(b[1] - b'0');
    let minutes = u16::from(b[3] - b'0') * 10 + u16::from(b[4] - b'0');
    if hour > 23 || minutes > 59 {
        return Err(invalid());
    }
    Ok(hour * 60 + minutes)
}
impl PosMenuSchedule {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        if value.chars().count() > 8192 {
            return Err(invalid());
        }
        let raw: serde_json::Value = serde_json::from_str(value).map_err(|_| invalid())?;
        if !raw.is_object() {
            return Err(invalid());
        }
        let rule: Self = serde_json::from_value(raw).map_err(|_| invalid())?;
        rule.validate(true)?;
        Ok(rule)
    }
    pub fn validate(&self, allow_profile: bool) -> Result<(), BusinessError> {
        let from = self
            .available_from_local
            .as_deref()
            .map(minute)
            .transpose()?;
        let until = self
            .available_until_local
            .as_deref()
            .map(minute)
            .transpose()?;
        if from.is_some() && from == until {
            return Err(invalid());
        }
        if self
            .profile_id
            .as_deref()
            .is_some_and(|id| !allow_profile || !profile_id(id))
        {
            return Err(invalid());
        }
        if let Some(days) = &self.days_of_week
            && (days.is_empty()
                || days.len() > 7
                || days.iter().collect::<BTreeSet<_>>().len() != days.len())
        {
            return Err(invalid());
        }
        if self.provenance.as_deref().is_some_and(|text| {
            text.trim().is_empty() || text.chars().count() > 500 || text.chars().any(char::is_control)
        }) || self.demo_default && self.provenance.is_none()
        {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn requires_clock(&self, profiles: &PosMenuScheduleProfiles) -> bool {
        self.available_from_local.is_some()
            || self.available_until_local.is_some()
            || self.days_of_week.is_some()
            || self
                .profile_id
                .as_ref()
                .and_then(|id| profiles.get(id))
                .is_some_and(|p| {
                    p.available_from_local.is_some()
                        || p.available_until_local.is_some()
                        || p.days_of_week.is_some()
                })
    }
    fn own_reason(
        &self,
        local: Option<PosMenuLocalTime>,
    ) -> Result<Option<&'static str>, BusinessError> {
        self.validate(true)?;
        if self.disabled {
            return Ok(Some("Menu disabled in settings"));
        }
        if self.available_from_local.is_none()
            && self.available_until_local.is_none()
            && self.days_of_week.is_none()
        {
            return Ok(None);
        }
        let local = local.ok_or_else(invalid)?;
        if local.minute >= 1440 {
            return Err(invalid());
        }
        let from = self
            .available_from_local
            .as_deref()
            .map(minute)
            .transpose()?;
        let until = self
            .available_until_local
            .as_deref()
            .map(minute)
            .transpose()?;
        let overnight = from.zip(until).is_some_and(|(from, until)| from > until);
        let mut day = local.weekday;
        if overnight {
            let (from, until) = (from.unwrap(), until.unwrap());
            if local.minute < until {
                let index = match local.weekday {
                    PosMenuWeekday::Mon => 6,
                    PosMenuWeekday::Tue => 0,
                    PosMenuWeekday::Wed => 1,
                    PosMenuWeekday::Thu => 2,
                    PosMenuWeekday::Fri => 3,
                    PosMenuWeekday::Sat => 4,
                    PosMenuWeekday::Sun => 5,
                };
                day = PosMenuWeekday::from_monday_index(index).ok_or_else(invalid)?;
            } else if local.minute < from {
                return Ok(Some("Outside menu hours"));
            }
        } else if from.is_some_and(|from| local.minute < from)
            || until.is_some_and(|until| local.minute >= until)
        {
            return Ok(Some("Outside menu hours"));
        }
        if self
            .days_of_week
            .as_ref()
            .is_some_and(|days| !days.contains(&day))
        {
            return Ok(Some("Not offered on this weekday"));
        }
        Ok(None)
    }
    pub fn availability(
        &self,
        profiles: &PosMenuScheduleProfiles,
        local: Option<PosMenuLocalTime>,
    ) -> Result<PosMenuAvailability, BusinessError> {
        let mut result = PosMenuAvailability {
            available: true,
            reason: self.own_reason(local)?,
            demo_default: self.demo_default,
            provenance: self.provenance.clone().into_iter().collect(),
        };
        if let Some(id) = &self.profile_id {
            if let Some(profile) = profiles.get(id) {
                profile.validate(false)?;
                result.reason = result.reason.or(profile.own_reason(local)?);
                result.demo_default |= profile.demo_default;
                if let Some(source) = &profile.provenance
                    && !result.provenance.contains(source)
                {
                    result.provenance.push(source.clone());
                }
            } else {
                result.reason = Some("Menu schedule needs configuration");
            }
        }
        result.available = result.reason.is_none();
        Ok(result)
    }
}
pub fn parse_menu_schedule_profiles(value: &str) -> Result<PosMenuScheduleProfiles, BusinessError> {
    if value.chars().count() > 32768 {
        return Err(invalid());
    }
    let raw: serde_json::Value = serde_json::from_str(value).map_err(|_| invalid())?;
    let object = raw.as_object().ok_or_else(invalid)?;
    if object.values().any(|rule| !rule.is_object()) {
        return Err(invalid());
    }
    let profiles: PosMenuScheduleProfiles = serde_json::from_value(raw).map_err(|_| invalid())?;
    if profiles.len() > 20 {
        return Err(invalid());
    }
    for (id, rule) in &profiles {
        if !profile_id(id) {
            return Err(invalid());
        }
        rule.validate(false)?;
    }
    Ok(profiles)
}
