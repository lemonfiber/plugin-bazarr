use lemonfiber_ports::service::SubtitleProviderState;

use super::{longest_wait, offered, state, Offered, OFFERED};

const NOW: i64 = 1_800_000_000;

#[test]
fn every_provider_is_offered_once_and_found_by_its_name() {
    for one in OFFERED {
        assert_eq!(
            OFFERED
                .iter()
                .filter(|other| other.name == one.name)
                .count(),
            1,
            "{}",
            one.name
        );
        assert_eq!(offered(one.name), Some(one));
    }
    assert_eq!(offered("bsplayer"), None);
    assert_eq!(
        offered("titulky"),
        Some(Offered {
            name: "titulky",
            account: true,
            paid: true
        })
    );
    assert_eq!(
        offered("zimuku"),
        Some(Offered {
            name: "zimuku",
            account: false,
            paid: true
        })
    );
    assert_eq!(
        offered("embeddedsubtitles"),
        Some(Offered {
            name: "embeddedsubtitles",
            account: false,
            paid: false
        })
    );
}

#[test]
fn a_provider_bazarr_does_not_hold_back_is_working() {
    assert_eq!(state("Good", "-", NOW), SubtitleProviderState::Working);
}

#[test]
fn a_credential_it_does_not_take_is_refused_in_bazarrs_words() {
    for status in [
        "AuthenticationError",
        "ConfigurationError",
        "PaymentRequired",
    ] {
        assert_eq!(
            state(status, "in 12 hours", NOW),
            SubtitleProviderState::Refused {
                why: format!("Bazarr holds it back after {status}, and asks it again in 12 hours")
            }
        );
    }
}

#[test]
fn asking_too_often_is_rate_limited_until_the_latest_instant_the_retry_can_mean() {
    for status in [
        "TooManyRequests",
        "DownloadLimitExceeded",
        "APIThrottled",
        "SearchLimitReached",
    ] {
        assert_eq!(
            state(status, "in 2 hours", NOW),
            SubtitleProviderState::RateLimited {
                until: NOW + 2 * 3600 + 1801
            }
        );
    }
}

#[test]
fn a_retry_that_cannot_be_read_is_unavailable_with_no_instant() {
    assert_eq!(
        state("TooManyRequests", "2 hours ago", NOW),
        SubtitleProviderState::Unavailable {
            why: "Bazarr holds it back after TooManyRequests, and asks it again 2 hours ago"
                .to_owned()
        }
    );
}

#[test]
fn any_other_throttle_is_unavailable_in_bazarrs_words() {
    assert_eq!(
        state("ServiceUnavailable", "in 20 minutes", NOW),
        SubtitleProviderState::Unavailable {
            why: "Bazarr holds it back after ServiceUnavailable, and asks it again in 20 minutes"
                .to_owned()
        }
    );
}

#[test]
fn each_phrase_is_read_as_the_far_end_of_the_stretch_it_covers() {
    let day = 86_400;
    for (retry, wait) in [
        ("-", 10),
        ("in a minute", 120),
        ("in an hour", 7_200),
        ("tomorrow", 2 * day),
        ("day after", 3 * day),
        ("next week", 14 * day),
        ("next month", 61 * day),
        ("next year", 730 * day),
        ("in 45 seconds", 46),
        ("in 59 seconds", 60),
        ("in 2 minutes", 151),
        ("in 59 minutes", 3_571),
        ("in 3 hours", 3 * 3600 + 1801),
        ("in 23 hours", 84_601),
        ("in 4 days", 5 * day),
        ("in 6 days", 7 * day),
        ("in 2 weeks", 18 * day),
        ("in 4 weeks", 31 * day),
        ("in 3 months", 106 * day),
        ("in 12 months", 365 * day),
        ("in 2 years", (730 + 183) * day),
    ] {
        assert_eq!(longest_wait(retry), Some(wait), "{retry}");
    }
}

#[test]
fn a_phrase_it_cannot_read_is_none() {
    for retry in [
        "",
        "now",
        "today",
        "in",
        "in two hours",
        "in -2 hours",
        "in 2 fortnights",
        "in 2hours",
        "2 hours ago",
        "in 99999999999999999999 years",
        "in 99999999999999999 years",
    ] {
        assert_eq!(longest_wait(retry), None, "{retry}");
    }
}

#[test]
fn each_mark_a_provider_is_offered_with_says_what_it_needs() {
    assert_eq!(
        super::free("a"),
        Offered {
            name: "a",
            account: false,
            paid: false
        }
    );
    assert_eq!(
        super::signed_in("b"),
        Offered {
            name: "b",
            account: true,
            paid: false
        }
    );
    assert_eq!(
        super::paying("c", false),
        Offered {
            name: "c",
            account: false,
            paid: true
        }
    );
}
