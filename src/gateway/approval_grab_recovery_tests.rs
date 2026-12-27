use super::*;
use std::time::Duration;

impl Fault {
    pub(super) fn before(self) -> bool {
        matches!(self, Self::Before | Self::TimeoutBefore)
    }

    pub(super) fn interrupts(self) -> bool {
        !matches!(self, Self::None | Self::Refuse)
    }

    pub(super) async fn interrupt(
        self,
        confirm: impl std::future::Future<Output = Result<Value, ApiError>>,
        reached: Arc<tokio::sync::Notify>,
    ) {
        if matches!(self, Self::TimeoutBefore | Self::TimeoutAfter) {
            let error = tokio::time::timeout(Duration::from_secs(15), confirm)
                .await
                .unwrap()
                .unwrap_err();
            assert_eq!(error.0, StatusCode::GATEWAY_TIMEOUT);
            let Json(body) = error.1;
            assert_eq!(body["dispatchReserved"], !self.before());
            assert_eq!(body["retryAllowed"], false);
            return;
        }
        tokio::select! {
            _ = reached.notified() => {}
            _ = confirm => panic!("unexpected early return"),
            _ = tokio::time::sleep(Duration::from_secs(5)) => panic!("fixture timeout"),
        }
    }
}

pub(super) async fn verify(
    restored: &Shared,
    send: Value,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    fault: Fault,
    calls: &AtomicUsize,
) {
    let retry = |args| operation_confirmation::handle(restored, origin, credential, args);
    let query = json!({"action":"status","confirmation_id":send["confirmation_id"]});
    assert!(retry(send).await.is_err());
    let expected = usize::from(!fault.before());
    assert_eq!(calls.load(Ordering::SeqCst), expected);
    let status = retry(query.clone()).await.unwrap();
    if fault == Fault::Before {
        assert_eq!(status["status"], "accepted");
    }
    if fault == Fault::TimeoutBefore {
        assert_eq!(status["status"], "refused");
    }
    let stranger = GrantedOrigin("other".into());
    let other = GrantedCredential::for_test("another-token");
    let handle = operation_confirmation::handle;
    assert!(handle(restored, &stranger, credential, query.clone())
        .await
        .is_err());
    assert!(handle(restored, origin, &other, query.clone())
        .await
        .is_err());
    restored.gateway.settings.write().await.keys[0].revoked = true;
    assert!(retry(query).await.is_err());
    assert_eq!(status["retryAllowed"], false);
    assert_eq!(calls.load(Ordering::SeqCst), expected);
}

#[tokio::test]
async fn provider_deadlines_preserve_the_dispatch_boundary() {
    tokio::join!(
        exercise_candidate(false, false, false, None, Fault::TimeoutBefore),
        exercise_candidate(true, true, false, None, Fault::TimeoutAfter),
        exercise_candidate(false, true, false, None, Fault::TimeoutBefore),
        exercise_candidate(true, false, false, None, Fault::TimeoutAfter),
    );
}
