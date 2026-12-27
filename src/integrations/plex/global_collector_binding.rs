//! Durable installation identity for an explicitly scheduled collection.
use super::*;

pub(in super::super) async fn bind_machine(
    c: &Shared,
    revision: u64,
    key: &str,
) -> Result<(), Value> {
    let _guard = c.gateway.playback_schedule.lock().await;
    if c.gateway.playback_revision.load(Ordering::SeqCst) != revision {
        return Err(unavailable("connectionChanged"));
    }
    let missing = |_| unavailable("scheduleUnavailable");
    let mut plan = load(c).await.map_err(missing)?;
    if plan.phase != Phase::Running || plan.scope.is_none() {
        return Err(unavailable("connectionChanged"));
    }
    if let Some(machine) = &plan.machine {
        if machine == key {
            return Ok(());
        }
        invalidate_locked(c).await.map_err(missing)?;
        return Err(unavailable("connectionChanged"));
    }
    plan.machine = Some(key.to_owned());
    file(c)
        .save(&plan)
        .await
        .map_err(|_| unavailable("scheduleUnavailable"))
}

/// Confirms the persisted machine binding under the caller's schedule lock.
#[cfg(target_os = "linux")]
pub(in super::super) async fn recovery_binding(c: &Shared, key: &str) -> bool {
    load(c)
        .await
        .is_ok_and(|plan| plan.scope.is_some() && plan.machine.as_deref() == Some(key))
}
