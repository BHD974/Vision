use crate::{error, now, ApiError, Shared};
use axum::http::{HeaderMap, StatusCode};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
};

const MAX_TRACKED_ADDRESSES: usize = 4096;
const ATTEMPT_WINDOW_SECONDS: u64 = 900;
const MAX_BACKOFF_EXPONENT: u32 = 8;
const GLOBAL_FAILURE_LIMIT: u64 = 50000;
const GLOBAL_WINDOW_SECONDS: u64 = 60;

#[derive(Clone, Copy)]
struct Attempt {
    count: u32,
    last_failure: u64,
}

#[derive(Default)]
pub(crate) struct LoginAttempts {
    by_ip: HashMap<IpAddr, Attempt>,
    global_count: u64,
    global_since: u64,
}

fn rate_limit_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return IpAddr::V4(mapped);
            }
            let masked = u128::from(v6) & (u128::MAX << 64);
            IpAddr::V6(masked.into())
        }
    }
}

impl LoginAttempts {
    fn cleanup(&mut self, current: u64) {
        self.by_ip.retain(|_, attempt| {
            current.saturating_sub(attempt.last_failure) < ATTEMPT_WINDOW_SECONDS
        });
        if current.saturating_sub(self.global_since) >= GLOBAL_WINDOW_SECONDS {
            self.global_since = current;
            self.global_count = 0;
        }
    }

    fn check(&mut self, ip: IpAddr, current: u64) -> bool {
        let ip = rate_limit_ip(ip);
        self.cleanup(current);
        if self.global_count >= GLOBAL_FAILURE_LIMIT {
            return false;
        }
        self.by_ip.get(&ip).is_none_or(|attempt| {
            let exponent = attempt.count.saturating_sub(1).min(MAX_BACKOFF_EXPONENT);
            let seconds = 1u64 << exponent;
            current.saturating_sub(attempt.last_failure) >= seconds
        })
    }

    fn fail(&mut self, ip: IpAddr, current: u64) {
        let ip = rate_limit_ip(ip);
        self.cleanup(current);
        self.global_count = self.global_count.saturating_add(1);
        if !self.by_ip.contains_key(&ip) && self.by_ip.len() >= MAX_TRACKED_ADDRESSES {
            // Evict the least-blocked address first, preserving longer backoffs.
            if let Some((&weakest, _)) = self
                .by_ip
                .iter()
                .min_by_key(|(_, attempt)| (attempt.count, attempt.last_failure))
            {
                self.by_ip.remove(&weakest);
            }
        }
        let attempt = self.by_ip.entry(ip).or_insert(Attempt {
            count: 0,
            last_failure: current,
        });
        attempt.count = attempt.count.saturating_add(1);
        attempt.last_failure = current;
    }

    fn success(&mut self, ip: IpAddr) {
        self.by_ip.remove(&rate_limit_ip(ip));
    }
}

/// Uses the direct peer unless explicitly configured as the trusted proxy.
pub(crate) fn requester_ip(
    peer: SocketAddr,
    headers: &HeaderMap,
    trusted_proxy: Option<IpAddr>,
) -> IpAddr {
    if trusted_proxy != Some(peer.ip()) {
        return peer.ip();
    }
    // Accept only the rightmost forwarded hop, supplied by the trusted proxy.
    headers
        .get("x-forwarded-for")
        .and_then(|header| header.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
        .unwrap_or_else(|| peer.ip())
}

/// Refuses requests that have exceeded the caller-specific retry interval.
pub(crate) async fn throttle(config: &Shared, ip: IpAddr) -> Result<(), ApiError> {
    if config.login_failures.lock().await.check(ip, now()) {
        Ok(())
    } else {
        Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Trop de tentatives, réessaie plus tard",
        ))
    }
}

/// Records a failed credential attempt without keeping the lock across Argon2.
pub(crate) async fn record_failure(config: &Shared, ip: IpAddr) {
    config.login_failures.lock().await.fail(ip, now());
}

/// Clears only the successful caller's retry history.
pub(crate) async fn reset_failures(config: &Shared, ip: IpAddr) {
    config.login_failures.lock().await.success(ip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_per_ip_and_wait_grows_exponentially() {
        let first: IpAddr = "192.168.1.10".parse().unwrap();
        let second: IpAddr = "192.168.1.11".parse().unwrap();
        let mut attempts = LoginAttempts::default();
        attempts.fail(first, 100);
        assert!(!attempts.check(first, 100));
        assert!(attempts.check(second, 100));
        assert!(attempts.check(first, 101));
        attempts.fail(first, 101);
        assert!(!attempts.check(first, 102));
        assert!(attempts.check(first, 103));
        attempts.fail(first, 103);
        assert!(!attempts.check(first, 106));
        assert!(attempts.check(first, 107));
        attempts.success(first);
        assert!(attempts.check(first, 107));
    }

    #[test]
    fn ipv4_mapped_ipv6_and_ipv4_share_a_login_throttle() {
        let ipv4: IpAddr = "192.168.1.10".parse().unwrap();
        let mapped: IpAddr = "::ffff:192.168.1.10".parse().unwrap();
        assert_eq!(rate_limit_ip(ipv4), rate_limit_ip(mapped));
        let mut attempts = LoginAttempts::default();
        attempts.fail(ipv4, 100);
        assert!(!attempts.check(mapped, 100));
        assert!(attempts.check(mapped, 101));
        attempts.fail(mapped, 101);
        assert!(!attempts.check(ipv4, 102));
        assert!(attempts.check(ipv4, 103));
    }

    #[test]
    fn hostile_forwarded_headers_cannot_spoof_untrusted_peer() {
        let peer: SocketAddr = "10.0.0.8:5182".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "192.168.1.99, 10.0.0.8".parse().unwrap());
        assert_eq!(requester_ip(peer, &headers, None), peer.ip());
        assert_eq!(
            requester_ip(peer, &headers, Some("10.0.0.9".parse().unwrap())),
            peer.ip()
        );
        assert_eq!(
            requester_ip(peer, &headers, Some(peer.ip())),
            "10.0.0.8".parse::<IpAddr>().unwrap()
        );
        // A malicious prefix cannot choose another IP if the proxy appends the peer.
        headers.insert(
            "x-forwarded-for",
            "203.0.113.100, 198.51.100.12".parse().unwrap(),
        );
        assert_eq!(
            requester_ip(peer, &headers, Some(peer.ip())),
            "198.51.100.12".parse::<IpAddr>().unwrap()
        );
        headers.insert("x-forwarded-for", "garbage".parse().unwrap());
        assert_eq!(requester_ip(peer, &headers, Some(peer.ip())), peer.ip());
    }

    #[test]
    fn stale_entries_expire_without_blocking_another_ip() {
        let ip: IpAddr = "192.168.1.10".parse().unwrap();
        let mut attempts = LoginAttempts::default();
        for _ in 0..12 {
            attempts.fail(ip, 100);
        }
        assert!(!attempts.check(ip, 355));
        assert!(attempts.check(ip, 356));
        assert!(attempts.check(ip, 1000));
    }
    #[test]
    fn ipv6_addresses_in_same_subnet_share_throttle() {
        let first: IpAddr = "2001:db8:abcd:1234::11".parse().unwrap();
        let second: IpAddr = "2001:db8:abcd:1234::ff".parse().unwrap();
        let other: IpAddr = "2001:db8:abcd:1235::11".parse().unwrap();
        let mut attempts = LoginAttempts::default();
        attempts.fail(first, 100);
        assert!(!attempts.check(second, 100));
        assert!(attempts.check(other, 100));
        attempts.success(second);
        assert!(attempts.check(first, 100));
    }

    #[test]
    fn exponential_backoff_caps_at_actual_maximum() {
        let ip: IpAddr = "192.0.2.5".parse().unwrap();
        let mut attempts = LoginAttempts::default();
        for _ in 0..20 {
            attempts.fail(ip, 100);
        }
        assert!(!attempts.check(ip, 355));
        assert!(attempts.check(ip, 356));
    }
}

#[cfg(test)]
#[path = "login_capacity_tests.rs"]
mod capacity_tests;
