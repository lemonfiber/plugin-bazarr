use std::sync::Arc;

use lemonfiber_fixtures::http::{Answer, Fake};
use lemonfiber_ports::http::Method;
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{
    ChosenProviders, EpisodeNumbers, Failure, Finding, MissingSubtitles, SubtitleFlag,
    SubtitleFlagged, SubtitleLanguages, SubtitlePlacement, SubtitleProviderState, SubtitledItem,
    SubtitlesFetched, UnfoundSubtitle,
};

use super::{episode_numbers, now, profile_id, HOUSEHOLD};
use crate::bazarr::Bazarr;

const BASE: &str = "http://127.0.0.1:6767";

const SERIES: &str = concat!("seri", "e");

fn defaults(series: (bool, &str), films: (bool, &str)) -> String {
    format!(
        r#"{{"general": {{"{SERIES}_default_enabled": {}, "{SERIES}_default_profile": {}, "movie_default_enabled": {}, "movie_default_profile": {}}}}}"#,
        series.0, series.1, films.0, films.1
    )
}

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn nothing_default() -> &'static str {
    leaked(defaults((false, r#""""#), (false, r#""""#)))
}

fn series_default() -> &'static str {
    leaked(defaults((true, "2"), (false, r#""""#)))
}

const PROFILES: &str = r#"[
    {"profileId": 1, "name": "Mine", "cutoff": null, "items": [{"id": 1, "language": "fr"}], "mustContain": [], "mustNotContain": [], "originalFormat": null, "tag": null},
    {"profileId": 2, "name": "lemonfiber household", "cutoff": null, "items": [{"id": 1, "language": "nl"}, {"id": 2, "language": "pb"}, {"id": 3, "language": "en"}, {"id": 4, "language": "nl"}], "mustContain": [], "mustNotContain": [], "originalFormat": null, "tag": null}
]"#;

const LANGUAGES: &str = r#"[
    {"name": "Dutch", "code2": "nl", "code3": "dut", "enabled": true},
    {"name": "English", "code2": "en", "code3": "eng", "enabled": false},
    {"name": "French", "code2": "fr", "code3": "fra", "enabled": true},
    {"name": "German", "code2": "de", "code3": "ger", "enabled": false}
]"#;

const PATH: &str = "/movies/Film (2020)/Film (2020).nl.srt";

const NEW_PATH: &str = "/movies/Film (2020)/Film (2020).nl.1.srt";

fn client(replies: Vec<(u16, &str)>) -> (Bazarr, Arc<Fake>) {
    let http = Fake::in_turn(
        replies
            .into_iter()
            .map(|(status, body)| Answer::reply(status, body.to_owned()))
            .collect(),
    );
    (
        Bazarr::new(http.clone(), BASE, Arc::new("the-key".to_owned())),
        http,
    )
}

fn film(id: i64) -> SubtitledItem {
    SubtitledItem {
        which: Kind::Movies,
        id,
        episode: None,
    }
}

fn series(id: i64, episode: Option<(u32, u32)>) -> SubtitledItem {
    SubtitledItem {
        which: Kind::Tv,
        id,
        episode: episode.map(|(season, number)| EpisodeNumbers { season, number }),
    }
}

fn asked(http: &Fake) -> Vec<(Method, String, Option<String>)> {
    http.requests()
        .into_iter()
        .map(|one| {
            (
                one.method,
                one.url.trim_start_matches(BASE).to_owned(),
                one.body,
            )
        })
        .collect()
}

fn detail<T>(result: Result<T, Failure>) -> Option<String> {
    match result {
        Err(Failure::Refused { service, detail }) if service == "bazarr" => Some(detail),
        _ => None,
    }
}

#[tokio::test]
async fn no_default_profile_holds_no_languages() {
    let (bazarr, http) = client(vec![(200, nothing_default())]);
    assert_eq!(
        bazarr.held_languages().await.ok(),
        Some(SubtitleLanguages::default())
    );
    assert_eq!(asked(&http).len(), 1);
}

#[tokio::test]
async fn the_default_profile_answers_its_iso_languages_once_each_in_order() {
    let (bazarr, _) = client(vec![(200, series_default()), (200, PROFILES)]);
    assert_eq!(
        bazarr.held_languages().await.ok(),
        Some(SubtitleLanguages {
            codes: vec!["nl".to_owned(), "en".to_owned()]
        })
    );
}

#[tokio::test]
async fn the_films_default_answers_where_series_have_none_and_a_lost_profile_holds_none() {
    let (bazarr, _) = client(vec![
        (200, leaked(defaults((false, "1"), (true, r#""7""#)))),
        (200, PROFILES),
    ]);
    assert_eq!(
        bazarr.held_languages().await.ok(),
        Some(SubtitleLanguages::default())
    );
}

#[tokio::test]
async fn profiles_not_in_their_shape_are_refused() {
    let (bazarr, _) = client(vec![(200, series_default()), (200, r#"[{"name": "x"}]"#)]);
    assert_eq!(
        detail(bazarr.held_languages().await),
        Some("the subtitle finder's language profiles are not in the shape expected".to_owned())
    );
}

#[tokio::test]
async fn languages_rewrite_the_household_profile_make_it_the_default_and_assign_it_everywhere() {
    let (bazarr, http) = client(vec![
        (200, series_default()),
        (200, PROFILES),
        (200, LANGUAGES),
        (200, PROFILES),
        (204, ""),
        (
            200,
            r#"{"data": [{"sonarrSeriesId": 3}, {"sonarrSeriesId": 5}], "total": 2}"#,
        ),
        (204, ""),
        (200, r#"{"data": [{"radarrId": 4}], "total": 1}"#),
        (204, ""),
    ]);
    let before = bazarr
        .languages(&SubtitleLanguages {
            codes: vec!["de".to_owned(), "nl".to_owned()],
        })
        .await;
    assert_eq!(
        before.ok(),
        Some(SubtitleLanguages {
            codes: vec!["nl".to_owned(), "en".to_owned()]
        })
    );
    let asked = asked(&http);
    let (method, path, body) = asked.get(4).cloned().unwrap_or_default_parts();
    assert_eq!(
        (method, path.as_str()),
        (Method::Post, "/api/system/settings")
    );
    let fields: Vec<(String, String)> = form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect();
    let enabled: Vec<&str> = fields
        .iter()
        .filter(|(name, _)| name == "languages-enabled")
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(enabled, ["nl", "fr", "de"]);
    for (name, value) in [
        (format!("settings-general-{SERIES}_default_enabled"), "true"),
        (format!("settings-general-{SERIES}_default_profile"), "2"),
        ("settings-general-movie_default_enabled".to_owned(), "true"),
        ("settings-general-movie_default_profile".to_owned(), "2"),
    ] {
        assert!(fields.contains(&(name.clone(), value.to_owned())), "{name}");
    }
    let profiles: serde_json::Value = fields
        .iter()
        .find(|(name, _)| name == "languages-profiles")
        .map(|(_, value)| serde_json::from_str(value))
        .and_then(Result::ok)
        .unwrap_or_default();
    assert_eq!(
        profiles,
        serde_json::json!([
            {"profileId": 1, "name": "Mine", "cutoff": null, "items": [{"id": 1, "language": "fr"}], "mustContain": [], "mustNotContain": [], "originalFormat": null, "tag": null},
            {"profileId": 2, "name": HOUSEHOLD, "cutoff": null, "items": [
                {"id": 1, "language": "de", "audio_exclude": "False", "audio_only_include": "False", "hi": "False", "forced": "False"},
                {"id": 2, "language": "nl", "audio_exclude": "False", "audio_only_include": "False", "hi": "False", "forced": "False"}
            ], "mustContain": [], "mustNotContain": [], "originalFormat": null, "tag": null}
        ])
    );
    assert_eq!(
        asked.get(5).map(|one| one.1.as_str()),
        Some("/api/series?start=0&length=-1")
    );
    assert_eq!(
        asked.get(6).cloned(),
        Some((
            Method::Post,
            "/api/series".to_owned(),
            Some("seriesid=3&profileid=2&seriesid=5&profileid=2".to_owned())
        ))
    );
    assert_eq!(
        asked.get(8).cloned(),
        Some((
            Method::Post,
            "/api/movies".to_owned(),
            Some("radarrid=4&profileid=2".to_owned())
        ))
    );
}

trait Parts {
    fn unwrap_or_default_parts(self) -> (Method, String, String);
}

impl Parts for Option<(Method, String, Option<String>)> {
    fn unwrap_or_default_parts(self) -> (Method, String, String) {
        self.map_or(
            (Method::Get, String::new(), String::new()),
            |(method, path, body)| (method, path, body.unwrap_or_default()),
        )
    }
}

#[tokio::test]
async fn a_new_household_profile_takes_the_next_id_and_nothing_held_is_assigned_nothing() {
    let (bazarr, http) = client(vec![
        (200, nothing_default()),
        (200, LANGUAGES),
        (200, r#"[{"profileId": 4, "name": "Mine", "items": []}]"#),
        (204, ""),
        (200, r#"{"data": [], "total": 0}"#),
        (200, r#"{"data": [], "total": 0}"#),
    ]);
    assert_eq!(
        bazarr.languages(&SubtitleLanguages::default()).await.ok(),
        Some(SubtitleLanguages::default())
    );
    let asked = asked(&http);
    assert_eq!(asked.len(), 6);
    let body = asked.get(3).cloned().unwrap_or_default_parts().2;
    assert!(body.contains(&format!("settings-general-{SERIES}_default_profile=5")));
    assert!(body.contains("%22profileId%22%3A5"));
}

#[tokio::test]
async fn a_language_the_finder_does_not_offer_is_refused_and_nothing_is_written() {
    for code in ["xx", "zu"] {
        let (bazarr, http) = client(vec![(200, nothing_default()), (200, LANGUAGES)]);
        assert_eq!(
            detail(
                bazarr
                    .languages(&SubtitleLanguages {
                        codes: vec![code.to_owned()]
                    })
                    .await
            ),
            Some(format!("the subtitle finder offers no language {code}"))
        );
        assert_eq!(asked(&http).len(), 2);
    }
}

#[tokio::test]
async fn each_provider_offered_says_where_it_stands_and_what_it_needs() {
    let (bazarr, _) = client(vec![
        (
            200,
            r#"{"general": {"enabled_providers": ["embeddedsubtitles", "opensubtitlescom", "gestdown"]}}"#,
        ),
        (
            200,
            r#"{"data": [{"name": "embeddedsubtitles", "status": "Good", "retry": "-"}, {"name": "opensubtitlescom", "status": "TooManyRequests", "retry": "in an hour"}]}"#,
        ),
    ]);
    let providers = bazarr.providers().await.unwrap_or_default();
    assert_eq!(providers.len(), super::OFFERED.len());
    let of = |name: &str| providers.iter().find(|one| one.name == name).cloned();
    assert_eq!(
        of("embeddedsubtitles").map(|one| (one.state, one.account, one.paid)),
        Some((SubtitleProviderState::Working, false, false))
    );
    let limited = of("opensubtitlescom").map(|one| (one.state, one.account));
    assert!(matches!(
        limited,
        Some((SubtitleProviderState::RateLimited { until }, true)) if until > now()
    ));
    assert_eq!(
        of("gestdown").map(|one| one.state),
        Some(SubtitleProviderState::Unavailable {
            why: "Bazarr does not run it".to_owned()
        })
    );
    assert_eq!(
        of("titulky").map(|one| (one.state, one.paid)),
        Some((SubtitleProviderState::Off, true))
    );
}

#[tokio::test]
async fn the_providers_chosen_are_written_and_read_back() {
    let (bazarr, http) = client(vec![
        (204, ""),
        (
            200,
            r#"{"general": {"enabled_providers": ["gestdown", "embeddedsubtitles"]}}"#,
        ),
    ]);
    assert_eq!(
        bazarr
            .use_providers(&ChosenProviders {
                names: vec!["embeddedsubtitles".to_owned(), "gestdown".to_owned()],
            })
            .await
            .ok(),
        Some(())
    );
    assert_eq!(
        asked(&http).first().cloned(),
        Some((
            Method::Post,
            "/api/system/settings".to_owned(),
            Some(
                "settings-general-enabled_providers=embeddedsubtitles&settings-general-enabled_providers=gestdown"
                    .to_owned()
            )
        ))
    );
}

#[tokio::test]
async fn choosing_none_switches_every_provider_off() {
    let (bazarr, http) = client(vec![(204, ""), (200, r#"{"general": {}}"#)]);
    assert_eq!(
        bazarr.use_providers(&ChosenProviders::default()).await.ok(),
        Some(())
    );
    assert_eq!(
        asked(&http).first().and_then(|one| one.2.clone()),
        Some("settings-general-enabled_providers=".to_owned())
    );
}

#[tokio::test]
async fn providers_not_held_after_the_write_are_refused() {
    let (bazarr, _) = client(vec![(204, ""), (200, r#"{"general": {}}"#)]);
    assert_eq!(
        detail(
            bazarr
                .use_providers(&ChosenProviders {
                    names: vec!["gestdown".to_owned()],
                })
                .await
        ),
        Some("the subtitle finder does not hold the providers written".to_owned())
    );
}

#[tokio::test]
async fn a_provider_the_finder_does_not_offer_is_refused_and_nothing_is_written() {
    let (bazarr, http) = client(vec![]);
    assert_eq!(
        detail(
            bazarr
                .use_providers(&ChosenProviders {
                    names: vec!["bsplayer".to_owned()],
                })
                .await
        ),
        Some("the subtitle finder offers no provider bsplayer".to_owned())
    );
    assert!(asked(&http).is_empty());
}

const FILM_MISSING: &str = r#"{"data": [{"radarrId": 12, "subtitles": [{"code2": "en", "path": null, "forced": false, "hi": false}], "missing_subtitles": [{"code2": "nl", "forced": false, "hi": false}, {"code2": "fr", "forced": null, "hi": true}, {"code2": "pb", "forced": false, "hi": false}]}]}"#;

const FILM_FETCHED: &str = r#"{"data": [{"radarrId": 12, "subtitles": [{"code2": "nl", "path": "/movies/Film (2020)/Film (2020).nl.srt", "forced": false, "hi": false}], "missing_subtitles": [{"code2": "fr", "forced": false, "hi": true}]}]}"#;

const FILM_HISTORY: &str = r#"{"data": [{"provider": "opensubtitlescom", "subs_id": "9", "subtitles_path": "/movies/Film (2020)/Film (2020).nl.srt", "language": {"code2": "nl"}}], "total": 1}"#;

#[tokio::test]
async fn a_fetch_asks_each_wanted_language_and_answers_what_was_placed_and_what_was_not() {
    let (bazarr, http) = client(vec![
        (200, FILM_MISSING),
        (204, ""),
        (204, ""),
        (200, FILM_FETCHED),
        (200, FILM_HISTORY),
    ]);
    assert_eq!(
        bazarr.fetch(film(12)).await.ok(),
        Some(SubtitlesFetched {
            placed: vec![SubtitlePlacement {
                language: "nl".to_owned(),
                provider: "opensubtitlescom".to_owned(),
                file: PATH.to_owned(),
            }],
            unfound: vec![UnfoundSubtitle {
                language: "fr".to_owned(),
                why: "Bazarr found no subtitle in it".to_owned(),
            }],
        })
    );
    let asked = asked(&http);
    assert_eq!(
        asked.first().map(|one| one.1.as_str()),
        Some("/api/movies?radarrid%5B%5D=12")
    );
    assert_eq!(
        asked.get(1).cloned(),
        Some((
            Method::Patch,
            "/api/movies/subtitles".to_owned(),
            Some("radarrid=12&language=nl&forced=False&hi=False".to_owned())
        ))
    );
    assert_eq!(
        asked.get(2).and_then(|one| one.2.clone()),
        Some("radarrid=12&language=fr&forced=False&hi=True".to_owned())
    );
    assert_eq!(
        asked.get(4).map(|one| one.1.as_str()),
        Some("/api/movies/history?radarrid=12")
    );
}

const EPISODES: &str = r#"{"data": [
    {"sonarrSeriesId": 7, "sonarrEpisodeId": 70, "season": 1, "episode": 1, "subtitles": [], "missing_subtitles": []},
    {"sonarrSeriesId": 7, "sonarrEpisodeId": 71, "season": 1, "episode": 2, "subtitles": [{"code2": "en", "path": "/tv/Show/S01E02.en.srt", "forced": false, "hi": false}], "missing_subtitles": [{"code2": "nl", "forced": false, "hi": false}]},
    {"sonarrSeriesId": 8, "sonarrEpisodeId": 80, "season": 1, "episode": 2, "subtitles": [], "missing_subtitles": [{"code2": "nl"}]}
]}"#;

const EPISODE_FETCHED: &str = r#"{"data": [
    {"sonarrSeriesId": 7, "sonarrEpisodeId": 71, "season": 1, "episode": 2, "subtitles": [{"code2": "nl", "path": "/tv/Show/S01E02.nl.srt", "forced": false, "hi": false}], "missing_subtitles": []}
]}"#;

const EPISODE_UNFOUND: &str = r#"{"data": [
    {"sonarrSeriesId": 7, "sonarrEpisodeId": 71, "season": 1, "episode": 2, "subtitles": [], "missing_subtitles": [{"code2": "nl"}]}
]}"#;

const EPISODE_HISTORY: &str = r#"{"data": [{"provider": "gestdown", "subs_id": "3", "subtitles_path": "/tv/Show/other.srt", "language": {"code2": "nl"}}]}"#;

#[tokio::test]
async fn a_fetch_for_one_episode_acts_on_that_episode_alone() {
    let (bazarr, http) = client(vec![
        (200, EPISODES),
        (204, ""),
        (200, EPISODE_FETCHED),
        (200, EPISODE_HISTORY),
    ]);
    assert_eq!(
        bazarr.fetch(series(7, Some((1, 2)))).await.ok(),
        Some(SubtitlesFetched {
            placed: vec![SubtitlePlacement {
                language: "nl".to_owned(),
                provider: "gestdown".to_owned(),
                file: "/tv/Show/S01E02.nl.srt".to_owned(),
            }],
            unfound: Vec::new(),
        })
    );
    let asked = asked(&http);
    assert_eq!(
        asked.get(1).cloned(),
        Some((
            Method::Patch,
            "/api/episodes/subtitles".to_owned(),
            Some("seriesid=7&episodeid=71&language=nl&forced=False&hi=False".to_owned())
        ))
    );
    assert_eq!(
        asked.get(3).map(|one| one.1.as_str()),
        Some("/api/episodes/history?episodeid=71")
    );
}

#[tokio::test]
async fn a_fetch_for_a_series_names_the_episode_a_language_was_not_found_for() {
    let (bazarr, _) = client(vec![
        (200, EPISODES),
        (204, ""),
        (200, EPISODE_UNFOUND),
        (200, r#"{"data": []}"#),
    ]);
    assert_eq!(
        bazarr.fetch(series(7, None)).await.ok(),
        Some(SubtitlesFetched {
            placed: Vec::new(),
            unfound: vec![UnfoundSubtitle {
                language: "nl".to_owned(),
                why: "Bazarr found no subtitle in it for season 1 episode 2".to_owned(),
            }],
        })
    );
}

#[tokio::test]
async fn a_title_the_finder_does_not_hold_is_refused() {
    let (bazarr, _) = client(vec![(200, r#"{"data": [], "total": 0}"#)]);
    assert_eq!(
        detail(bazarr.fetch(film(0)).await),
        Some("the subtitle finder holds no such title".to_owned())
    );
    let (bazarr, _) = client(vec![(200, EPISODES), (204, ""), (200, r#"{"data": []}"#)]);
    assert_eq!(
        detail(bazarr.fetch(series(7, Some((1, 2)))).await),
        Some("the subtitle finder holds no such title".to_owned())
    );
}

#[tokio::test]
async fn what_is_missing_is_each_film_and_episode_lacking_a_wanted_language() {
    let (bazarr, http) = client(vec![
        (
            200,
            r#"{"data": [{"radarrId": 12, "missing_subtitles": [{"code2": "nl"}, {"code2": "nl", "forced": true}]}, {"radarrId": 13, "missing_subtitles": [{"code2": "pb"}]}], "total": 2}"#,
        ),
        (
            200,
            r#"{"data": [{"sonarrSeriesId": 7, "sonarrEpisodeId": 71, "episode_number": "1x2", "missing_subtitles": [{"code2": "en"}]}], "total": 1}"#,
        ),
    ]);
    assert_eq!(
        bazarr.missing().await.ok(),
        Some(vec![
            MissingSubtitles {
                item: film(12),
                languages: vec!["nl".to_owned()],
            },
            MissingSubtitles {
                item: series(7, Some((1, 2))),
                languages: vec!["en".to_owned()],
            },
        ])
    );
    let asked = asked(&http);
    assert_eq!(
        asked.iter().map(|one| one.1.as_str()).collect::<Vec<_>>(),
        [
            "/api/movies/wanted?start=0&length=-1",
            "/api/episodes/wanted?start=0&length=-1"
        ]
    );
}

#[tokio::test]
async fn an_episode_named_without_a_season_and_number_is_refused() {
    let (bazarr, _) = client(vec![
        (200, r#"{"data": []}"#),
        (
            200,
            r#"{"data": [{"sonarrSeriesId": 7, "episode_number": "special", "missing_subtitles": []}]}"#,
        ),
    ]);
    assert_eq!(
        detail(bazarr.missing().await),
        Some(
            "the subtitle finder names an episode special that is not a season and a number"
                .to_owned()
        )
    );
}

#[tokio::test]
async fn what_was_placed_is_each_subtitle_file_in_an_iso_language() {
    let (bazarr, http) = client(vec![
        (
            200,
            r#"{"data": [{"radarrId": 12, "subtitles": [{"code2": "nl", "path": "/movies/Film (2020)/Film (2020).nl.srt"}, {"code2": "en", "path": null}, {"code2": "pb", "path": "/movies/x.pb.srt"}, {"code2": null, "path": "/movies/x.srt"}, {"code2": "fr", "path": "/movies/x.fr.srt"}]}]}"#,
        ),
        (200, FILM_HISTORY),
    ]);
    assert_eq!(
        bazarr.placed(film(12)).await.ok(),
        Some(vec![
            SubtitlePlacement {
                language: "nl".to_owned(),
                provider: "opensubtitlescom".to_owned(),
                file: PATH.to_owned(),
            },
            SubtitlePlacement {
                language: "fr".to_owned(),
                provider: String::new(),
                file: "/movies/x.fr.srt".to_owned(),
            },
        ])
    );
    assert_eq!(asked(&http).len(), 2);
    let (bazarr, http) = client(vec![(200, EPISODES)]);
    assert_eq!(
        bazarr.placed(series(7, Some((1, 1)))).await.ok(),
        Some(Vec::new())
    );
    assert_eq!(asked(&http).len(), 1);
}

fn flagged(item: SubtitledItem, file: &str) -> SubtitleFlag {
    SubtitleFlag {
        item,
        placement: SubtitlePlacement {
            language: "nl".to_owned(),
            provider: "opensubtitlescom".to_owned(),
            file: file.to_owned(),
        },
    }
}

#[tokio::test]
async fn a_flagged_subtitle_is_blacklisted_and_what_replaced_it_answered() {
    let replaced = r#"{"data": [{"radarrId": 12, "subtitles": [{"code2": "nl", "path": "/movies/Film (2020)/Film (2020).nl.1.srt"}], "missing_subtitles": []}]}"#;
    let (bazarr, http) = client(vec![
        (200, FILM_FETCHED),
        (200, FILM_HISTORY),
        (200, ""),
        (200, replaced),
        (
            200,
            r#"{"data": [{"provider": "gestdown", "subs_id": "4", "subtitles_path": "/movies/Film (2020)/Film (2020).nl.1.srt"}]}"#,
        ),
    ]);
    assert_eq!(
        bazarr.flag(&flagged(film(12), PATH)).await.ok(),
        Some(SubtitleFlagged::Replaced {
            placement: SubtitlePlacement {
                language: "nl".to_owned(),
                provider: "gestdown".to_owned(),
                file: NEW_PATH.to_owned(),
            }
        })
    );
    assert_eq!(
        asked(&http).get(2).cloned(),
        Some((
            Method::Post,
            "/api/movies/blacklist".to_owned(),
            Some(
                "radarrid=12&provider=opensubtitlescom&subs_id=9&language=nl&subtitles_path=%2Fmovies%2FFilm+%282020%29%2FFilm+%282020%29.nl.srt"
                    .to_owned()
            )
        ))
    );
}

#[tokio::test]
async fn a_flagged_episode_subtitle_left_with_nothing_in_its_place_says_so() {
    let (bazarr, http) = client(vec![
        (200, EPISODE_FETCHED),
        (
            200,
            r#"{"data": [{"provider": "gestdown", "subs_id": "3", "subtitles_path": "/tv/Show/S01E02.nl.srt"}]}"#,
        ),
        (200, ""),
        (200, EPISODE_UNFOUND),
    ]);
    assert_eq!(
        bazarr
            .flag(&flagged(series(7, Some((1, 2))), "/tv/Show/S01E02.nl.srt"))
            .await
            .ok(),
        Some(SubtitleFlagged::Unreplaced {
            why: "Bazarr found no other subtitle in it".to_owned()
        })
    );
    assert_eq!(
        asked(&http).get(2).map(|one| one.1.as_str()),
        Some("/api/episodes/blacklist")
    );
}

#[tokio::test]
async fn a_flag_of_a_subtitle_not_held_or_not_recorded_is_refused() {
    let (bazarr, _) = client(vec![(200, FILM_FETCHED)]);
    assert_eq!(
        detail(bazarr.flag(&flagged(film(12), "/elsewhere.srt")).await),
        Some("the subtitle finder holds no such subtitle for that title".to_owned())
    );
    let (bazarr, _) = client(vec![(200, FILM_FETCHED), (200, r#"{"data": []}"#)]);
    assert_eq!(
        detail(bazarr.flag(&flagged(film(12), PATH)).await),
        Some("the subtitle finder keeps no record of where that subtitle came from".to_owned())
    );
}

#[tokio::test]
async fn forgetting_a_title_deletes_every_subtitle_file_placed_for_it() {
    let (bazarr, http) = client(vec![
        (
            200,
            r#"{"data": [{"sonarrSeriesId": 7, "sonarrEpisodeId": 71, "season": 1, "episode": 2, "subtitles": [{"code2": "nl", "path": "/tv/a.nl.srt", "forced": true, "hi": false}, {"code2": "en", "path": null}], "missing_subtitles": []}]}"#,
        ),
        (204, ""),
    ]);
    assert_eq!(bazarr.forget(series(7, None)).await.ok(), Some(()));
    assert_eq!(
        asked(&http).get(1).cloned(),
        Some((
            Method::Delete,
            "/api/episodes/subtitles".to_owned(),
            Some(
                "seriesid=7&episodeid=71&language=nl&forced=True&hi=False&path=%2Ftv%2Fa.nl.srt"
                    .to_owned()
            )
        ))
    );
    let (bazarr, http) = client(vec![(200, r#"{"data": []}"#)]);
    assert_eq!(bazarr.forget(film(0)).await.ok(), Some(()));
    assert_eq!(asked(&http).len(), 1);
}

#[test]
fn a_profile_id_is_a_number_or_its_digits_and_an_episode_a_season_and_number() {
    assert_eq!(profile_id(&serde_json::json!(3)), Some(3));
    assert_eq!(profile_id(&serde_json::json!("3")), Some(3));
    assert_eq!(profile_id(&serde_json::json!("")), None);
    assert_eq!(
        episode_numbers("2x15"),
        Some(EpisodeNumbers {
            season: 2,
            number: 15
        })
    );
    assert_eq!(episode_numbers("2x"), None);
    assert_eq!(episode_numbers("x2"), None);
    assert!(now() > 1_700_000_000);
}
