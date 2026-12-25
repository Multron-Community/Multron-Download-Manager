use super::{category_share, may_run, share_limit_reached, InQueue};
use crate::model::ShareLimit;

#[test]
fn all_share_limits_can_be_asked_for_together() {
    let min = 60_000i64;
    let both = ShareLimit {
        ratio: 1.0,
        minutes: 30,
        inactive_minutes: 0,
    };
    let hit = |all, up, now| share_limit_reached(all, &both, up, 100, 0, None, now);
    assert!(hit(false, 100, min) && !hit(true, 100, min));
    assert!(hit(false, 0, 30 * min) && !hit(true, 0, 30 * min));
    assert!(hit(true, 100, 30 * min));
    let none = ShareLimit::default();
    assert!(!share_limit_reached(
        true,
        &none,
        999,
        1,
        0,
        None,
        999 * min
    ));
}

#[test]
fn a_category_can_have_its_own_share_limit() {
    let mut s = crate::settings::Settings::default();
    let category = |name: &str, share| crate::settings::CustomCategory {
        name: name.into(),
        share,
        ..Default::default()
    };
    s.custom_categories = vec![
        category(
            "Linux",
            Some(ShareLimit {
                ratio: 9.0,
                ..Default::default()
            }),
        ),
        category("Books", None),
    ];
    let ratio = |c| category_share(&s, c).map(|l| l.ratio);
    assert_eq!(ratio(Some("custom:Linux")), Some(9.0));
    assert_eq!(ratio(Some("custom:Books")), None);
    assert_eq!(ratio(Some("Linux")), None);
    assert_eq!(ratio(None), None);
}

#[test]
fn slow_torrents_leave_their_place_to_others() {
    let q = |list: &[(bool, bool)]| -> Vec<InQueue> {
        list.iter()
            .map(|(seeds, slow)| InQueue {
                seeds: *seeds,
                order: 0,
                slow: *slow,
            })
            .collect()
    };
    let list = q(&[(false, false), (false, false), (true, false), (true, false)]);
    assert_eq!(may_run(list.iter(), (0, 0, 0)), [true; 4]);
    assert_eq!(may_run(list.iter(), (1, 0, 0)), [true, false, true, true]);
    assert_eq!(may_run(list.iter(), (0, 1, 0)), [true, true, true, false]);
    assert_eq!(may_run(list.iter(), (0, 0, 3)), [true, true, true, false]);
    assert_eq!(may_run(list.iter(), (1, 5, 2)), [true, false, true, false]);
    let list = q(&[(false, true), (false, false), (false, false)]);
    assert_eq!(may_run(list.iter(), (1, 0, 0)), [true, true, false]);
    assert_eq!(may_run(list.iter(), (1, 0, 1)), [true, true, false]);
}

#[test]
fn each_share_limit_stops_seeding_on_its_own() {
    let min = 60_000i64;
    let none = ShareLimit::default();
    assert!(!share_limit_reached(
        false,
        &none,
        10_000,
        100,
        0,
        None,
        1_000 * min
    ));
    let ratio = ShareLimit {
        ratio: 1.5,
        ..Default::default()
    };
    assert!(!share_limit_reached(false, &ratio, 149, 100, 0, None, min));
    assert!(share_limit_reached(false, &ratio, 150, 100, 0, None, min));
    assert!(
        !share_limit_reached(false, &ratio, 150, 0, 0, None, min),
        "an empty torrent never reaches a ratio"
    );
    let time = ShareLimit {
        minutes: 30,
        ..Default::default()
    };
    assert!(!share_limit_reached(
        false,
        &time,
        0,
        100,
        10 * min,
        None,
        39 * min
    ));
    assert!(share_limit_reached(
        false,
        &time,
        0,
        100,
        10 * min,
        None,
        40 * min
    ));
    let idle = ShareLimit {
        inactive_minutes: 20,
        ..Default::default()
    };
    assert!(!share_limit_reached(
        false,
        &idle,
        0,
        100,
        0,
        Some(50 * min),
        69 * min
    ));
    assert!(share_limit_reached(
        false,
        &idle,
        0,
        100,
        0,
        Some(50 * min),
        70 * min
    ));
    assert!(
        !share_limit_reached(false, &idle, 0, 100, 60 * min, Some(5 * min), 79 * min),
        "idle time counts from the finish, not from activity before it"
    );
    assert!(share_limit_reached(
        false,
        &idle,
        0,
        100,
        60 * min,
        None,
        80 * min
    ));
}
