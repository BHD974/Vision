use super::*;

#[test]
fn saturated_tracker_preserves_heavily_throttled_addresses() {
    let high: IpAddr = "192.0.2.1".parse().unwrap();
    let low: IpAddr = "192.0.2.2".parse().unwrap();
    let incoming: IpAddr = "192.0.2.3".parse().unwrap();
    let mut attempts = LoginAttempts::default();
    for _ in 0..10 {
        attempts.fail(high, 100);
    }
    attempts.fail(low, 101);
    for offset in 0..(MAX_TRACKED_ADDRESSES - 2) {
        let address: IpAddr = format!("2001:db8:{:x}::1", offset + 1).parse().unwrap();
        attempts.fail(address, 102);
    }
    assert_eq!(attempts.by_ip.len(), MAX_TRACKED_ADDRESSES);
    attempts.fail(incoming, 103);
    assert_eq!(attempts.by_ip.len(), MAX_TRACKED_ADDRESSES);
    assert!(attempts.by_ip.contains_key(&high));
    assert!(!attempts.check(high, 104));
}

#[test]
fn successful_login_clears_only_its_own_throttle() {
    let first: IpAddr = "192.0.2.10".parse().unwrap();
    let second: IpAddr = "192.0.2.11".parse().unwrap();
    let mut attempts = LoginAttempts::default();
    for _ in 0..5 {
        attempts.fail(first, 100);
        attempts.fail(second, 100);
    }
    let failure_total = attempts.global_count;
    assert!(!attempts.check(first, 101));
    assert!(!attempts.check(second, 101));
    attempts.success(first);
    assert!(attempts.check(first, 101));
    assert!(!attempts.check(second, 101));
    assert_eq!(attempts.global_count, failure_total);
}
