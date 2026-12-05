//! The providers Bazarr offers, what each needs, and where Bazarr says each stands.
//!
//! Bazarr's API answers no list of the providers it offers, so the list is the one its own
//! settings page offers that Bazarr runs as a subtitle provider, each marked as needing an account where that page asks for a
//! credential, a cookie or an address of the operator's own, and as needing a paid tier
//! where it says so or where it needs a paid captcha service to answer at all.

use lemonfiber_ports::service::SubtitleProviderState;

/// A provider Bazarr offers, by the name it keeps it under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offered {
    /// Its name, as Bazarr keeps it in `enabled_providers`.
    pub name: &'static str,
    /// Whether it needs an account, a cookie or a service of the operator's own.
    pub account: bool,
    /// Whether it needs a paid tier.
    pub paid: bool,
}

const fn free(name: &'static str) -> Offered {
    Offered {
        name,
        account: false,
        paid: false,
    }
}

const fn signed_in(name: &'static str) -> Offered {
    Offered {
        name,
        account: true,
        paid: false,
    }
}

const fn paying(name: &'static str, account: bool) -> Offered {
    Offered {
        name,
        account,
        paid: true,
    }
}

/// Every provider Bazarr's settings page offers, in its order.
pub const OFFERED: [Offered; 62] = [
    signed_in("addic7ed"),
    free("animekalesi"),
    free("animetosho"),
    free("animetosho_xyz"),
    free("tsukihime"),
    free("animesubinfo"),
    signed_in("avistaz"),
    free("bayflix"),
    signed_in("assrt"),
    signed_in("betaseries"),
    signed_in("cinemaz"),
    free("embeddedsubtitles"),
    free("gestdown"),
    free("greeksubs"),
    free("greeksubtitles"),
    signed_in("hdbits"),
    free("hosszupuska"),
    signed_in("jimaku"),
    signed_in("karagarga"),
    signed_in("ktuvit"),
    signed_in("pipocas"),
    signed_in("legendasdivx"),
    signed_in("legendasnet"),
    free("napiprojekt"),
    signed_in("napisy24"),
    free("nekur"),
    signed_in("opensubtitlescom"),
    free("prijevodionline"),
    free("regielive"),
    free("soustitreseu"),
    free("subclub"),
    signed_in("subdl"),
    free("subf2m"),
    signed_in("subsource"),
    signed_in("subsarr"),
    signed_in("subsdump"),
    free("subscenter"),
    free("subssabbz"),
    free("subs4free"),
    paying("subs4series", false),
    signed_in("subsro"),
    free("subsunacs"),
    free("subsynchro"),
    free("subtis"),
    free("subtitrarinoi"),
    free("subtitriid"),
    free("subtitulamostv"),
    signed_in("subx"),
    free("supersubtitles"),
    free("subtitlecat"),
    signed_in("titlovi"),
    free("titrari"),
    paying("titulky", true),
    free("tvsubtitles"),
    signed_in("turkcealtyaziorg"),
    signed_in("whisperai"),
    free("wizdom"),
    signed_in("xsubs"),
    free("yavkanet"),
    free("yifysubtitles"),
    free("vladoonmooo"),
    paying("zimuku", false),
];

/// The provider Bazarr offers under `name`, where it offers one.
#[must_use]
pub fn offered(name: &str) -> Option<Offered> {
    OFFERED.iter().copied().find(|one| one.name == name)
}

/// The throttles Bazarr sets for asking too often, by the exception it names.
const RATE_LIMITS: [&str; 4] = [
    "TooManyRequests",
    "DownloadLimitExceeded",
    "APIThrottled",
    "SearchLimitReached",
];

/// The throttles Bazarr sets for a credential or setting the provider does not take.
const REFUSALS: [&str; 3] = [
    "AuthenticationError",
    "ConfigurationError",
    "PaymentRequired",
];

/// What Bazarr answers for a provider it does not hold back.
const GOOD: &str = "Good";

/// The retry Bazarr answers where it would ask again now.
const NOW: &str = "-";

/// The most a retry of `now` may still be off by, in seconds: Bazarr says `now` for anything
/// under ten.
const NOW_WITHIN: i64 = 10;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Where one provider Bazarr uses stands, from the status and retry it answers, `now` being
/// the Unix second the answer was read at.
///
/// A throttle for asking too often is rate-limited until the latest instant Bazarr's retry
/// could mean, never earlier; one whose retry cannot be read is unavailable, saying why.
#[must_use]
pub fn state(status: &str, retry: &str, now: i64) -> SubtitleProviderState {
    if status == GOOD {
        return SubtitleProviderState::Working;
    }
    if REFUSALS.contains(&status) {
        return SubtitleProviderState::Refused {
            why: format!("Bazarr holds it back after {status}, and asks it again {retry}"),
        };
    }
    if RATE_LIMITS.contains(&status) {
        if let Some(wait) = longest_wait(retry) {
            return SubtitleProviderState::RateLimited { until: now + wait };
        }
    }
    SubtitleProviderState::Unavailable {
        why: format!("Bazarr holds it back after {status}, and asks it again {retry}"),
    }
}

/// The longest wait, in seconds, that a retry Bazarr answers could mean.
///
/// Bazarr writes the instant a throttle ends as a phrase rounded to the nearest whole unit,
/// with the phrases of its `pretty.date`; each is read as the far end of the stretch it
/// covers. A phrase it cannot be read as is none.
#[must_use]
pub fn longest_wait(retry: &str) -> Option<i64> {
    let fixed = match retry {
        NOW => Some(NOW_WITHIN),
        "in a minute" => Some(2 * MINUTE),
        "in an hour" => Some(2 * HOUR),
        "tomorrow" => Some(2 * DAY),
        "day after" => Some(3 * DAY),
        "next week" => Some(14 * DAY),
        "next month" => Some(61 * DAY),
        "next year" => Some(730 * DAY),
        _ => None,
    };
    fixed.or_else(|| counted(retry))
}

/// The longest wait an `in <n> <unit>` phrase could mean.
fn counted(retry: &str) -> Option<i64> {
    let (count, unit) = retry.strip_prefix("in ")?.split_once(' ')?;
    if !count.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let count: i64 = count.parse().ok()?;
    let (size, margin, most) = match unit {
        "seconds" => (1, 1, MINUTE),
        "minutes" => (MINUTE, MINUTE / 2 + 1, HOUR),
        "hours" => (HOUR, HOUR / 2 + 1, DAY),
        "days" => (DAY, DAY, 7 * DAY),
        "weeks" => (7 * DAY, 4 * DAY, 31 * DAY),
        "months" => (30 * DAY, 16 * DAY, 365 * DAY),
        "years" => (365 * DAY, 183 * DAY, i64::MAX),
        _ => return None,
    };
    count
        .checked_mul(size)?
        .checked_add(margin)
        .map(|wait| wait.min(most))
}

#[cfg(test)]
mod tests;
