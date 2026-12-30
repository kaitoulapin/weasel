use super::*;
#[test]
fn physical_release_is_independent_of_animation_deadline() {
    let now = Instant::now();
    let mut watch = ClickWatch {
        deadline: now + Duration::from_secs(1),
        physical: true,
        restored: false,
    };
    assert_eq!(watch.tick(now, true), ClickTick::Wait);
    assert_eq!(
        watch.tick(now + Duration::from_millis(16), false),
        ClickTick::Released
    );
    assert_eq!(
        watch.tick(now + Duration::from_secs(1), true),
        ClickTick::Restore
    );
    assert_eq!(
        watch.tick(now + Duration::from_secs(2), true),
        ClickTick::Wait
    );
    assert_eq!(
        watch.tick(now + Duration::from_secs(2), false),
        ClickTick::Released
    );
}
