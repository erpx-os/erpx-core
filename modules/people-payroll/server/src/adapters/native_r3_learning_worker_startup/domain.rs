//! Pure types and bounded body rules for the native R3 Learning
//! worker-startup family (`.../people/learning-worker-startup[...]`).
//! Gates mirror the retired domain schemas exactly:
//! `learningWorkerSelectionSchema` (workspace query),
//! `learningWorkerAccountsSchema`, the `learningWorkerPrepareSchema`
//! create/link union over the Learning profile schema,
//! `learningWorkerPlacementSchema` /
//! `learningWorkerPlacementSubmitSchema` (placement preview/submit over
//! the picked `lifecycleInput` fields) and
//! `learningWorkerPlacementCancelSchema`. The people-options read is
//! owned by `native_r3_worker_people_options`. Orchestration
//! (Company-HR authority, purchase admission, account subject,
//! organization source, directory/lifecycle writers, replay/commit)
//! stays the retained cross-owner engine behind composition ports; the
//! four People-owned statements live in `postgres`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;
/// TS domain `id` is `z.string().min(1).max(180)`.
pub const MAX_ID: usize = 180;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LearningWorkerStartupTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SealedWorkAuthority {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LearningWorkerStartupActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub authority: Option<SealedWorkAuthority>,
    pub iam: Value,
    pub assignment_scope_kind: String,
    pub assignment_scope_node_id: Option<String>,
}

/// `learningWorkerSelectionSchema`: `{}`, `{accountId, personId?}` or
/// `{personId}`. Built from the strict GET query in `http`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LearningWorkerStartupSelection {
    pub account_id: Option<String>,
    pub person_id: Option<String>,
}

fn obj(body: &Value) -> Option<&Map<String, Value>> {
    body.as_object()
}

fn keys(body: &Value) -> Option<Vec<&str>> {
    obj(body).map(|map| map.keys().map(String::as_str).collect())
}

fn exact_keys(body: &Value, allowed: &[&str]) -> bool {
    match keys(body) {
        Some(mut got) => {
            got.sort_unstable();
            let mut want = allowed.to_vec();
            want.sort_unstable();
            got == want
        }
        None => false,
    }
}

fn subset_keys(body: &Value, allowed: &[&str]) -> bool {
    match keys(body) {
        Some(got) => got.iter().all(|key| allowed.contains(key)),
        None => false,
    }
}

fn str_field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

fn trimmed_len(value: &str) -> usize {
    value.trim().encode_utf16().count()
}

/// TS domain `id`: 1..=180 chars from the bounded identity charset.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_contract_id(value: &str) -> bool {
    (1..=MAX_ID).contains(&value.encode_utf16().count())
}

/// TS `contextKey` / placement `token`: exactly 64 lowercase hex chars.
pub fn valid_context_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn positive_int(body: &Value, key: &str) -> bool {
    body.get(key).and_then(Value::as_i64).is_some_and(|v| v > 0)
}

fn zero_int(body: &Value, key: &str) -> bool {
    body.get(key)
        .and_then(Value::as_u64)
        .is_some_and(|v| v == 0)
}

fn reason_ok(body: &Value, key: &str) -> bool {
    str_field(body, key).is_some_and(|v| (3..=1000).contains(&trimmed_len(v)))
}

/// Bounded email gate for the profile schema's `z.email()` (transformed to
/// lowercase by the retained engine; equality with the account email is
/// re-checked there).
fn valid_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || domain.contains('@')
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'\'' | b'+' | b'-' | b'.'))
        || !matches!(local.bytes().last(), Some(b) if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    let Some((tld, head)) = labels.split_last() else {
        return false;
    };
    head.len() >= 1
        && tld.len() >= 2
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
        && head.iter().all(|label| {
            label
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphanumeric())
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if leap { 29 } else { 28 },
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

fn short_text(body: &Value, key: &str, min: usize, max: usize, required: bool) -> bool {
    match str_field(body, key) {
        Some(value) => (min..=max).contains(&trimmed_len(value)),
        None => !required && body.get(key).is_none(),
    }
}

fn nullable_id(body: &Value, key: &str) -> bool {
    match body.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => valid_contract_id(value),
        Some(_) => false,
    }
}

fn nullable_text(body: &Value, key: &str) -> bool {
    match body.get(key) {
        None | Some(Value::Null) | Some(Value::String(_)) => true,
        Some(_) => false,
    }
}

fn nullable_nonempty(body: &Value, key: &str) -> bool {
    match body.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => !value.is_empty(),
        Some(_) => false,
    }
}

const ZONES: &str = "\
Africa/Abidjan Africa/Accra Africa/Addis_Ababa Africa/Algiers Africa/Asmara Africa/Asmera Africa/Bamako Africa/Bangui \
Africa/Banjul Africa/Bissau Africa/Blantyre Africa/Brazzaville Africa/Bujumbura Africa/Cairo Africa/Casablanca Africa/Ceuta \
Africa/Conakry Africa/Dakar Africa/Dar_es_Salaam Africa/Djibouti Africa/Douala Africa/El_Aaiun Africa/Freetown Africa/Gaborone \
Africa/Harare Africa/Johannesburg Africa/Juba Africa/Kampala Africa/Khartoum Africa/Kigali Africa/Kinshasa Africa/Lagos \
Africa/Libreville Africa/Lome Africa/Luanda Africa/Lubumbashi Africa/Lusaka Africa/Malabo Africa/Maputo Africa/Maseru \
Africa/Mbabane Africa/Mogadishu Africa/Monrovia Africa/Nairobi Africa/Ndjamena Africa/Niamey Africa/Nouakchott Africa/Ouagadougou \
Africa/Porto-Novo Africa/Sao_Tome Africa/Timbuktu Africa/Tripoli Africa/Tunis Africa/Windhoek America/Adak America/Anchorage \
America/Anguilla America/Antigua America/Araguaina America/Argentina/Buenos_Aires America/Argentina/Catamarca America/Argentina/ComodRivadavia America/Argentina/Cordoba America/Argentina/Jujuy \
America/Argentina/La_Rioja America/Argentina/Mendoza America/Argentina/Rio_Gallegos America/Argentina/Salta America/Argentina/San_Juan America/Argentina/San_Luis America/Argentina/Tucuman America/Argentina/Ushuaia \
America/Aruba America/Asuncion America/Atikokan America/Atka America/Bahia America/Bahia_Banderas America/Barbados America/Belem \
America/Belize America/Blanc-Sablon America/Boa_Vista America/Bogota America/Boise America/Buenos_Aires America/Cambridge_Bay America/Campo_Grande \
America/Cancun America/Caracas America/Catamarca America/Cayenne America/Cayman America/Chicago America/Chihuahua America/Ciudad_Juarez \
America/Coral_Harbour America/Cordoba America/Costa_Rica America/Coyhaique America/Creston America/Cuiaba America/Curacao America/Danmarkshavn \
America/Dawson America/Dawson_Creek America/Denver America/Detroit America/Dominica America/Edmonton America/Eirunepe America/El_Salvador \
America/Ensenada America/Fort_Nelson America/Fort_Wayne America/Fortaleza America/Glace_Bay America/Godthab America/Goose_Bay America/Grand_Turk \
America/Grenada America/Guadeloupe America/Guatemala America/Guayaquil America/Guyana America/Halifax America/Havana America/Hermosillo \
America/Indiana/Indianapolis America/Indiana/Knox America/Indiana/Marengo America/Indiana/Petersburg America/Indiana/Tell_City America/Indiana/Vevay America/Indiana/Vincennes America/Indiana/Winamac \
America/Indianapolis America/Inuvik America/Iqaluit America/Jamaica America/Jujuy America/Juneau America/Kentucky/Louisville America/Kentucky/Monticello \
America/Knox_IN America/Kralendijk America/La_Paz America/Lima America/Los_Angeles America/Louisville America/Lower_Princes America/Maceio \
America/Managua America/Manaus America/Marigot America/Martinique America/Matamoros America/Mazatlan America/Mendoza America/Menominee \
America/Merida America/Metlakatla America/Mexico_City America/Miquelon America/Moncton America/Monterrey America/Montevideo America/Montreal \
America/Montserrat America/Nassau America/New_York America/Nipigon America/Nome America/Noronha America/North_Dakota/Beulah America/North_Dakota/Center \
America/North_Dakota/New_Salem America/Nuuk America/Ojinaga America/Panama America/Pangnirtung America/Paramaribo America/Phoenix America/Port-au-Prince \
America/Port_of_Spain America/Porto_Acre America/Porto_Velho America/Puerto_Rico America/Punta_Arenas America/Rainy_River America/Rankin_Inlet America/Recife \
America/Regina America/Resolute America/Rio_Branco America/Rosario America/Santa_Isabel America/Santarem America/Santiago America/Santo_Domingo \
America/Sao_Paulo America/Scoresbysund America/Shiprock America/Sitka America/St_Barthelemy America/St_Johns America/St_Kitts America/St_Lucia \
America/St_Thomas America/St_Vincent America/Swift_Current America/Tegucigalpa America/Thule America/Thunder_Bay America/Tijuana America/Toronto \
America/Tortola America/Vancouver America/Virgin America/Whitehorse America/Winnipeg America/Yakutat America/Yellowknife Antarctica/Casey \
Antarctica/Davis Antarctica/DumontDUrville Antarctica/Macquarie Antarctica/Mawson Antarctica/McMurdo Antarctica/Palmer Antarctica/Rothera Antarctica/South_Pole \
Antarctica/Syowa Antarctica/Troll Antarctica/Vostok Arctic/Longyearbyen Asia/Aden Asia/Almaty Asia/Amman Asia/Anadyr \
Asia/Aqtau Asia/Aqtobe Asia/Ashgabat Asia/Ashkhabad Asia/Atyrau Asia/Baghdad Asia/Bahrain Asia/Baku \
Asia/Bangkok Asia/Barnaul Asia/Beirut Asia/Bishkek Asia/Brunei Asia/Calcutta Asia/Chita Asia/Choibalsan \
Asia/Chongqing Asia/Chungking Asia/Colombo Asia/Dacca Asia/Damascus Asia/Dhaka Asia/Dili Asia/Dubai \
Asia/Dushanbe Asia/Famagusta Asia/Gaza Asia/Harbin Asia/Hebron Asia/Ho_Chi_Minh Asia/Hong_Kong Asia/Hovd \
Asia/Irkutsk Asia/Istanbul Asia/Jakarta Asia/Jayapura Asia/Jerusalem Asia/Kabul Asia/Kamchatka Asia/Karachi \
Asia/Kashgar Asia/Kathmandu Asia/Katmandu Asia/Khandyga Asia/Kolkata Asia/Krasnoyarsk Asia/Kuala_Lumpur Asia/Kuching \
Asia/Kuwait Asia/Macao Asia/Macau Asia/Magadan Asia/Makassar Asia/Manila Asia/Muscat Asia/Nicosia \
Asia/Novokuznetsk Asia/Novosibirsk Asia/Omsk Asia/Oral Asia/Phnom_Penh Asia/Pontianak Asia/Pyongyang Asia/Qatar \
Asia/Qostanay Asia/Qyzylorda Asia/Rangoon Asia/Riyadh Asia/Saigon Asia/Sakhalin Asia/Samarkand Asia/Seoul \
Asia/Shanghai Asia/Singapore Asia/Srednekolymsk Asia/Taipei Asia/Tashkent Asia/Tbilisi Asia/Tehran Asia/Tel_Aviv \
Asia/Thimbu Asia/Thimphu Asia/Tokyo Asia/Tomsk Asia/Ujung_Pandang Asia/Ulaanbaatar Asia/Ulan_Bator Asia/Urumqi \
Asia/Ust-Nera Asia/Vientiane Asia/Vladivostok Asia/Yakutsk Asia/Yangon Asia/Yekaterinburg Asia/Yerevan Atlantic/Azores \
Atlantic/Bermuda Atlantic/Canary Atlantic/Cape_Verde Atlantic/Faeroe Atlantic/Faroe Atlantic/Jan_Mayen Atlantic/Madeira Atlantic/Reykjavik \
Atlantic/South_Georgia Atlantic/St_Helena Atlantic/Stanley Australia/ACT Australia/Adelaide Australia/Brisbane Australia/Broken_Hill Australia/Canberra \
Australia/Currie Australia/Darwin Australia/Eucla Australia/Hobart Australia/LHI Australia/Lindeman Australia/Lord_Howe Australia/Melbourne \
Australia/NSW Australia/North Australia/Perth Australia/Queensland Australia/South Australia/Sydney Australia/Tasmania Australia/Victoria \
Australia/West Australia/Yancowinna Brazil/Acre Brazil/DeNoronha Brazil/East Brazil/West CET CST6CDT \
Canada/Atlantic Canada/Central Canada/Eastern Canada/Mountain Canada/Newfoundland Canada/Pacific Canada/Saskatchewan Canada/Yukon \
Chile/Continental Chile/EasterIsland Cuba EET EST EST5EDT Egypt Eire \
Etc/GMT Etc/GMT+0 Etc/GMT+1 Etc/GMT+10 Etc/GMT+11 Etc/GMT+12 Etc/GMT+2 Etc/GMT+3 \
Etc/GMT+4 Etc/GMT+5 Etc/GMT+6 Etc/GMT+7 Etc/GMT+8 Etc/GMT+9 Etc/GMT-0 Etc/GMT-1 \
Etc/GMT-10 Etc/GMT-11 Etc/GMT-12 Etc/GMT-13 Etc/GMT-14 Etc/GMT-2 Etc/GMT-3 Etc/GMT-4 \
Etc/GMT-5 Etc/GMT-6 Etc/GMT-7 Etc/GMT-8 Etc/GMT-9 Etc/GMT0 Etc/Greenwich Etc/UCT \
Etc/UTC Etc/Universal Etc/Zulu Europe/Amsterdam Europe/Andorra Europe/Astrakhan Europe/Athens Europe/Belfast \
Europe/Belgrade Europe/Berlin Europe/Bratislava Europe/Brussels Europe/Bucharest Europe/Budapest Europe/Busingen Europe/Chisinau \
Europe/Copenhagen Europe/Dublin Europe/Gibraltar Europe/Guernsey Europe/Helsinki Europe/Isle_of_Man Europe/Istanbul Europe/Jersey \
Europe/Kaliningrad Europe/Kiev Europe/Kirov Europe/Kyiv Europe/Lisbon Europe/Ljubljana Europe/London Europe/Luxembourg \
Europe/Madrid Europe/Malta Europe/Mariehamn Europe/Minsk Europe/Monaco Europe/Moscow Europe/Nicosia Europe/Oslo \
Europe/Paris Europe/Podgorica Europe/Prague Europe/Riga Europe/Rome Europe/Samara Europe/San_Marino Europe/Sarajevo \
Europe/Saratov Europe/Simferopol Europe/Skopje Europe/Sofia Europe/Stockholm Europe/Tallinn Europe/Tirane Europe/Tiraspol \
Europe/Ulyanovsk Europe/Uzhgorod Europe/Vaduz Europe/Vatican Europe/Vienna Europe/Vilnius Europe/Volgograd Europe/Warsaw \
Europe/Zagreb Europe/Zaporozhye Europe/Zurich GB GB-Eire GMT GMT+0 GMT-0 \
GMT0 Greenwich HST Hongkong Iceland Indian/Antananarivo Indian/Chagos Indian/Christmas \
Indian/Cocos Indian/Comoro Indian/Kerguelen Indian/Mahe Indian/Maldives Indian/Mauritius Indian/Mayotte Indian/Reunion \
Iran Israel Jamaica Japan Kwajalein Libya MET MST \
MST7MDT Mexico/BajaNorte Mexico/BajaSur Mexico/General NZ NZ-CHAT Navajo PRC \
PST8PDT Pacific/Apia Pacific/Auckland Pacific/Bougainville Pacific/Chatham Pacific/Chuuk Pacific/Easter Pacific/Efate \
Pacific/Enderbury Pacific/Fakaofo Pacific/Fiji Pacific/Funafuti Pacific/Galapagos Pacific/Gambier Pacific/Guadalcanal Pacific/Guam \
Pacific/Honolulu Pacific/Johnston Pacific/Kanton Pacific/Kiritimati Pacific/Kosrae Pacific/Kwajalein Pacific/Majuro Pacific/Marquesas \
Pacific/Midway Pacific/Nauru Pacific/Niue Pacific/Norfolk Pacific/Noumea Pacific/Pago_Pago Pacific/Palau Pacific/Pitcairn \
Pacific/Pohnpei Pacific/Ponape Pacific/Port_Moresby Pacific/Rarotonga Pacific/Saipan Pacific/Samoa Pacific/Tahiti Pacific/Tarawa \
Pacific/Tongatapu Pacific/Truk Pacific/Wake Pacific/Wallis Pacific/Yap Poland Portugal ROC \
ROK Singapore Turkey UCT US/Alaska US/Aleutian US/Arizona US/Central \
US/East-Indiana US/Eastern US/Hawaii US/Indiana-Starke US/Michigan US/Mountain US/Pacific US/Samoa \
UTC Universal W-SU WET Zulu \
";
fn valid_timezone(value: &str) -> bool {
    !value.is_empty() && value.len() <= 80 && ZONES.split(' ').any(|zone| zone == value)
}

/// Learning profile schema: `directorySchema` without
/// `linkedMemberUserId`, `workerType` pinned to `employee`, recommended
/// pay/leave pinned false; strict keys.
pub fn valid_profile(input: &Value) -> bool {
    const ALLOWED: [&str; 20] = [
        "legalName",
        "preferredName",
        "email",
        "phone",
        "workEmail",
        "workPhone",
        "countryCode",
        "branchId",
        "departmentId",
        "jobTitle",
        "workerType",
        "employmentType",
        "startDate",
        "currency",
        "managerPersonId",
        "levelId",
        "positionId",
        "acceptRecommendedPay",
        "acceptRecommendedLeave",
        "reason",
    ];
    if !subset_keys(input, &ALLOWED) || input.get("linkedMemberUserId").is_some() {
        return false;
    }
    let legal_ok = short_text(input, "legalName", 2, 200, true);
    let email_ok = str_field(input, "email").is_some_and(valid_email);
    let country_ok = str_field(input, "countryCode")
        .is_some_and(|v| v.len() == 2 && v.bytes().all(|b| b.is_ascii_uppercase()));
    let branch_ok = str_field(input, "branchId").is_some_and(|v| !v.is_empty());
    let title_ok = short_text(input, "jobTitle", 2, 160, true);
    let worker_ok = str_field(input, "workerType").is_some_and(|v| v == "employee");
    let employment_ok = ["salaried", "daily", "hourly", "shift", "contractor"]
        .iter()
        .any(|candidate| str_field(input, "employmentType") == Some(candidate));
    let date_ok = str_field(input, "startDate").is_some_and(valid_iso_date);
    let currency_ok = ["USD", "EUR", "GBP", "THB", "SGD", "CAD"]
        .iter()
        .any(|candidate| str_field(input, "currency") == Some(candidate));
    let preferred_ok = short_text(input, "preferredName", 0, 160, false);
    let phone_ok =
        short_text(input, "phone", 0, 60, false) && short_text(input, "workPhone", 0, 60, false);
    let work_email_ok = match input.get("workEmail") {
        None => true,
        Some(Value::String(value)) => value.is_empty() || valid_email(value),
        Some(_) => false,
    };
    let accept_ok = ["acceptRecommendedPay", "acceptRecommendedLeave"]
        .iter()
        .all(|key| input.get(*key).is_none_or(|v| v.as_bool() == Some(false)));
    let reason_field_ok = match input.get("reason") {
        None => true,
        Some(_) => reason_ok(input, "reason"),
    };
    legal_ok
        && email_ok
        && country_ok
        && branch_ok
        && title_ok
        && worker_ok
        && employment_ok
        && date_ok
        && currency_ok
        && preferred_ok
        && phone_ok
        && work_email_ok
        && nullable_text(input, "departmentId")
        && nullable_text(input, "managerPersonId")
        && nullable_nonempty(input, "levelId")
        && nullable_nonempty(input, "positionId")
        && accept_ok
        && reason_field_ok
}

/// `learningWorkerPrepareSchema` discriminated union (strict both arms):
/// create pins `expectedVersion: 0` and carries a bounded profile; link
/// carries both positive versions, the person and a 3..=1000 reason.
pub fn valid_prepare(body: &Value) -> bool {
    match str_field(body, "mode") {
        Some("create") => {
            exact_keys(
                body,
                &[
                    "mode",
                    "accountId",
                    "expectedVersion",
                    "contextKey",
                    "input",
                ],
            ) && str_field(body, "accountId").is_some_and(valid_contract_id)
                && zero_int(body, "expectedVersion")
                && str_field(body, "contextKey").is_some_and(valid_context_key)
                && body.get("input").is_some_and(valid_profile)
        }
        Some("link") => {
            exact_keys(
                body,
                &[
                    "mode",
                    "accountId",
                    "personId",
                    "expectedVersion",
                    "expectedEngagementVersion",
                    "contextKey",
                    "reason",
                ],
            ) && str_field(body, "accountId").is_some_and(valid_contract_id)
                && str_field(body, "personId").is_some_and(valid_contract_id)
                && positive_int(body, "expectedVersion")
                && positive_int(body, "expectedEngagementVersion")
                && str_field(body, "contextKey").is_some_and(valid_context_key)
                && reason_ok(body, "reason")
        }
        _ => false,
    }
}

/// `learningWorkerPlacementSchema` (preview) and its submit arm with the
/// extra `token`. `positionId` is a required id, `expectedVersion` pins 0,
/// `managerPersonId` is nullable/defaulted and `timezone` defaults in the
/// retained engine (existence is re-checked there).
pub fn valid_placement(body: &Value, submit: bool) -> bool {
    let mut allowed = vec![
        "positionId",
        "managerPersonId",
        "effectiveAt",
        "timezone",
        "reason",
        "expectedVersion",
        "contextKey",
    ];
    if submit {
        allowed.push("token");
    }
    subset_keys(body, &allowed)
        && str_field(body, "positionId").is_some_and(valid_contract_id)
        && nullable_id(body, "managerPersonId")
        && positive_int(body, "effectiveAt")
        && zero_int(body, "expectedVersion")
        && str_field(body, "contextKey").is_some_and(valid_context_key)
        && reason_ok(body, "reason")
        && match body.get("timezone") {
            None => true,
            Some(Value::String(value)) => valid_timezone(value),
            Some(_) => false,
        }
        && (!submit || str_field(body, "token").is_some_and(valid_context_key))
}

/// `learningWorkerPlacementCancelSchema`: one positive expected version.
pub fn valid_cancel(body: &Value) -> bool {
    exact_keys(body, &["expectedVersion"]) && positive_int(body, "expectedVersion")
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Learning worker setup route not found.",
    )
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_UNAVAILABLE",
        "The native People Payroll Learning worker-startup service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Retained-engine conflict codes (`LEARNING_WORKER_SOURCE_CHANGED`,
/// `LEARNING_WORKER_CONTEXT_CHANGED`, `LEARNING_WORKER_ALREADY_READY`, ...).
pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn source_changed() -> BusinessError {
    conflict(
        "LEARNING_WORKER_SOURCE_CHANGED",
        "The selected Company account, worker or reviewed placement changed. Reload this worker preparation.",
    )
}

pub fn context_changed() -> BusinessError {
    conflict(
        "LEARNING_WORKER_CONTEXT_CHANGED",
        "The selected Company account or worker preparation changed. Keep the draft and review it again.",
    )
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.len() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn context() -> String {
        "a".repeat(64)
    }

    fn profile() -> Value {
        json!({
            "legalName": "Ada Lovelace",
            "preferredName": "",
            "email": "ada@example.com",
            "phone": "",
            "countryCode": "TH",
            "branchId": "br-1",
            "departmentId": null,
            "jobTitle": "Engineer",
            "workerType": "employee",
            "employmentType": "salaried",
            "startDate": "2026-01-05",
            "currency": "THB",
            "managerPersonId": null,
            "levelId": null,
            "positionId": null,
            "acceptRecommendedPay": false,
            "acceptRecommendedLeave": false
        })
    }

    #[test]
    fn prepare_union_gates_match_the_schema() {
        let create = json!({
            "mode": "create", "accountId": "acct-1", "expectedVersion": 0,
            "contextKey": context(), "input": profile()
        });
        assert!(valid_prepare(&create));

        let mut bad = create.clone();
        bad["expectedVersion"] = json!(1);
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["input"]["linkedMemberUserId"] = json!("acct-1");
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["input"]["workerType"] = json!("contractor");
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["input"]["acceptRecommendedPay"] = json!(true);
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["contextKey"] = json!("xyz");
        assert!(!valid_prepare(&bad));

        let link = json!({
            "mode": "link", "accountId": "acct-1", "personId": "p-1",
            "expectedVersion": 2, "expectedEngagementVersion": 1,
            "contextKey": context(), "reason": "Link the prepared worker"
        });
        assert!(valid_prepare(&link));

        let mut bad = link.clone();
        bad["expectedEngagementVersion"] = json!(0);
        assert!(!valid_prepare(&bad));

        let mut bad = link.clone();
        bad["reason"] = json!("no");
        assert!(!valid_prepare(&bad));

        let mut bad = link.clone();
        bad["surprise"] = json!(true);
        assert!(!valid_prepare(&bad));
    }

    #[test]
    fn placement_and_cancel_gates_match_the_schemas() {
        let preview = json!({
            "positionId": "pos-1", "managerPersonId": null,
            "effectiveAt": 1798761600000_i64, "timezone": "Asia/Bangkok",
            "reason": "Learning placement", "expectedVersion": 0,
            "contextKey": context()
        });
        assert!(valid_placement(&preview, false));

        let mut bad = preview.clone();
        bad["token"] = json!(context());
        assert!(!valid_placement(&bad, false));

        let mut submit = preview.clone();
        submit["token"] = json!(context());
        assert!(valid_placement(&submit, true));

        let mut bad = submit.clone();
        bad["token"] = json!("short");
        assert!(!valid_placement(&bad, true));

        let mut bad = preview.clone();
        bad["expectedVersion"] = json!(1);
        assert!(!valid_placement(&bad, false));

        let mut bad = preview.clone();
        bad["positionId"] = json!(null);
        assert!(!valid_placement(&bad, false));

        assert!(valid_cancel(&json!({"expectedVersion": 1})));
        assert!(!valid_cancel(&json!({"expectedVersion": 0})));
        assert!(!valid_cancel(&json!({"expectedVersion": 1, "extra": 2})));
        assert!(!valid_cancel(&json!({"expectedVersion": 1.5})));
    }

    #[test]
    fn ids_and_context_keys_are_bounded() {
        assert!(valid_id("person-abc-123"));
        assert!(!valid_id(""));
        assert!(!valid_id("x'; DROP TABLE hr_people --"));
        assert!(!valid_id(&"x".repeat(181)));
        assert!(valid_context_key(&context()));
        assert!(!valid_context_key(&"A".repeat(64)));
        assert!(!valid_context_key(&"a".repeat(63)));
    }

    #[test]
    fn contract_ids_are_length_only_utf16() {
        assert!(valid_contract_id("person-key with space+@"));
        assert!(valid_contract_id(&"\u{1f600}".repeat(90)));
        assert!(!valid_contract_id(&"\u{1f600}".repeat(91)));
        assert!(!valid_contract_id(""));

        let link = json!({
            "mode": "link", "accountId": "acct-1",
            "personId": "person-key with space+@",
            "expectedVersion": 2, "expectedEngagementVersion": 1,
            "contextKey": context(), "reason": "Link the prepared worker"
        });
        assert!(valid_prepare(&link));

        let mut empty_dept = profile();
        empty_dept["departmentId"] = json!("");
        empty_dept["managerPersonId"] = json!("");
        assert!(valid_profile(&empty_dept));

        let mut empty_level = profile();
        empty_level["levelId"] = json!("");
        assert!(!valid_profile(&empty_level));

        let mut spaced_branch = profile();
        spaced_branch["branchId"] = json!("br 1+@");
        assert!(valid_profile(&spaced_branch));

        let mut empty_branch = profile();
        empty_branch["branchId"] = json!("");
        assert!(!valid_profile(&empty_branch));
    }

    #[test]
    fn placement_timezones_reject_garbage_shapes() {
        let base = json!({
            "positionId": "pos-1", "managerPersonId": null,
            "effectiveAt": 1798761600000_i64, "timezone": "Asia/Bangkok",
            "reason": "Learning placement", "expectedVersion": 0,
            "contextKey": context()
        });
        assert!(valid_placement(&base, false));

        let mut absent = base.clone();
        absent.as_object_mut().unwrap().remove("timezone");
        assert!(valid_placement(&absent, false));

        for zone in [
            "UTC",
            "Etc/GMT+3",
            "America/New_York",
            "Europe/London",
            "Pacific/Auckland",
            "America/Argentina/Buenos_Aires",
            "GMT",
        ] {
            let mut ok = base.clone();
            ok["timezone"] = json!(zone);
            assert!(valid_placement(&ok, false));
        }
        for zone in [
            "",
            "not a zone",
            "Asia//Bangkok",
            "/Asia/Bangkok",
            "Asia/Bangkok/",
            "A/B/C/D",
            "Foo",
            "Foo/Bar",
            "A/B/C",
            "GMT+99",
            "Asia/Foo",
            "Etc/GMT+99",
        ] {
            let mut bad = base.clone();
            bad["timezone"] = json!(zone);
            assert!(!valid_placement(&bad, false));
        }
    }

    #[test]
    fn learning_error_codes_use_the_learning_prefix() {
        assert_eq!(source_changed().code, "LEARNING_WORKER_SOURCE_CHANGED");
        assert_eq!(context_changed().code, "LEARNING_WORKER_CONTEXT_CHANGED");
        assert_eq!(
            not_found().message,
            "Learning worker setup route not found."
        );
    }

    #[test]
    fn iso_dates_reject_impossible_calendar_days() {
        assert!(valid_iso_date("2024-02-29"));
        assert!(valid_iso_date("2000-02-29"));
        assert!(valid_iso_date("2026-01-31"));
        assert!(!valid_iso_date("2023-02-29"));
        assert!(!valid_iso_date("1900-02-29"));
        assert!(!valid_iso_date("2026-02-31"));
        assert!(!valid_iso_date("2026-04-31"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-00-10"));
        assert!(!valid_iso_date("2026-01-00"));

        let mut bad = profile();
        bad["startDate"] = json!("2026-02-31");
        assert!(!valid_profile(&bad));
    }

    #[test]
    fn trimmed_lengths_count_utf16_units_not_bytes() {
        let mut thai = profile();
        thai["legalName"] = json!("\u{0e01}".repeat(150));
        assert!(valid_profile(&thai));

        let mut emoji = profile();
        emoji["legalName"] = json!("\u{1f600}".repeat(100));
        assert!(valid_profile(&emoji));
        emoji["legalName"] = json!("\u{1f600}".repeat(101));
        assert!(!valid_profile(&emoji));

        let link = |reason: String| {
            json!({
                "mode": "link", "accountId": "acct-1", "personId": "p-1",
                "expectedVersion": 2, "expectedEngagementVersion": 1,
                "contextKey": context(), "reason": reason
            })
        };
        assert!(!valid_prepare(&link("\u{0e01}\u{0e01}".to_string())));
        assert!(valid_prepare(&link("\u{0e01}".repeat(3))));
    }

    #[test]
    fn emails_reject_empty_labels_and_edge_dots() {
        assert!(valid_email("ada@example.com"));
        assert!(!valid_email("ada@example..com"));
        assert!(!valid_email(".ada@example.com"));
        assert!(!valid_email("ada.@example.com"));
        assert!(!valid_email("a..da@example.com"));
        assert!(!valid_email("ada@-example.com"));
        assert!(valid_email("ada@example-.com"));
        assert!(valid_email(&format!("ada@{}.com", "a".repeat(64))));
        assert!(valid_email(&format!("ada@{}.com", "a".repeat(63))));
        assert!(!valid_email("ada@ex_ample.com"));
        assert!(!valid_email("ada@example.c"));
        assert!(!valid_email("ada@example.123"));
        assert!(!valid_email("ada!da@example.com"));
        assert!(!valid_email("ada#da@example.com"));
        assert!(!valid_email("\u{0e01}da@example.com"));
        assert!(!valid_email("ada@example.-com"));
        assert!(valid_email("a.da+tag-o'neil@example.co"));
        assert!(valid_email(&format!("{}@example.com", "a".repeat(65))));
    }
}
