use super::*;

#[test]
fn a_manual_clock_moves_only_when_told() {
    let clock = ManualClock::new();
    assert_eq!(clock.now(), Duration::ZERO);
    clock.advance(Duration::from_millis(250));
    clock.advance(Duration::from_millis(250));
    assert_eq!(clock.now(), Duration::from_millis(500));
}

#[test]
fn a_manual_clock_saturates_instead_of_overflowing() {
    let clock = ManualClock::new();
    clock.advance(Duration::MAX);
    clock.advance(Duration::from_secs(1));
    assert_eq!(clock.now(), Duration::MAX);
}

#[test]
fn the_system_clock_never_goes_back() {
    let clock = SystemClock::start();
    let a = clock.now();
    assert!(clock.now() >= a);
}
