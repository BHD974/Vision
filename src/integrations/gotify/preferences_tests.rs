use super::*;

#[test]
fn source_activation_resets_on_disable_and_preserves_active_boundary() {
    assert_eq!(activation(true, 0, 100), 100);
    assert_eq!(activation(true, 100, 200), 100);
    assert_eq!(activation(false, 100, 200), 0);
    assert_eq!(activation(true, 0, 300), 300);
}

#[test]
fn sentinel_alerts_require_explicit_opt_in() {
    let mut data = serde_json::to_value(NotificationPreferences::default()).unwrap();
    assert_eq!(data["sentinelAlerts"], false);
    data["sentinelAlerts"] = json!(true);
    let selected: NotificationPreferences = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(selected).unwrap()["sentinelAlerts"],
        true
    );
    data.as_object_mut().unwrap().remove("sentinelAlerts");
    let legacy: NotificationPreferences = serde_json::from_value(data).unwrap();
    assert_eq!(
        serde_json::to_value(legacy).unwrap()["sentinelAlerts"],
        false
    );
}

#[test]
fn settings_start_disabled_and_reject_unsafe_intervals() {
    let defaults = NotificationPreferences::default();
    assert!(!defaults.enabled);
    assert!(!defaults.delivery_enabled);
    assert_eq!(defaults.delivery_enabled_since, 0);
    assert_eq!(defaults.delivery_revision, 0);
    assert!(!defaults.group_notifications);
    assert_eq!(defaults.interval_minutes, 1);
    assert!(defaults.validate().is_ok());
    assert_eq!(defaults.priority, 5);
    assert!(defaults.include_artwork);
    assert_eq!(defaults.sources, NotificationSources::default());
    assert!(NotificationPreferences {
        priority: 11,
        ..defaults.clone()
    }
    .validate()
    .is_err());
    assert!(NotificationPreferences {
        enabled: false,
        delivery_enabled: true,
        ..defaults.clone()
    }
    .validate()
    .is_err());
    for interval_minutes in [0, 1441, u32::MAX] {
        let invalid = NotificationPreferences {
            interval_minutes,
            ..defaults.clone()
        };
        assert!(invalid.validate().is_err());
    }
    for allowed in [1, 2, 5, 15, 60, 1440] {
        let valid = NotificationPreferences {
            interval_minutes: allowed,
            ..defaults.clone()
        };
        assert!(valid.validate().is_ok());
    }
    for summary_items in [0, 21, u8::MAX] {
        let invalid = NotificationPreferences {
            summary_items,
            ..defaults.clone()
        };
        assert!(invalid.validate().is_err());
    }
    assert!(serde_json::from_value::<NotificationPreferences>(json!({
        "enabled":false,"intervalMinutes":60,"groupNotifications":true,
        "summaryItems":10,"token":"must-never-be-accepted"
    }))
    .is_err());
}

#[tokio::test]
async fn preferences_survive_restarts_and_require_gotify_before_enable() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-notification-preferences-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = crate::router_tests::test_state(&dir);
    assert!(!status(State(state.clone())).await.unwrap().0.enabled);
    let wanted = NotificationPreferences {
        interval_minutes: 90,
        summary_items: 5,
        sentinel_alerts: true,
        ..NotificationPreferences::default()
    };
    assert_eq!(
        save(State(state.clone()), Json(wanted.clone()))
            .await
            .unwrap()
            .0["saved"],
        true
    );
    let restarted = crate::router_tests::test_state(&dir);
    assert_eq!(status(State(restarted.clone())).await.unwrap().0, wanted);
    let enabled = NotificationPreferences {
        enabled: true,
        ..wanted.clone()
    };
    assert_eq!(
        save(State(restarted.clone()), Json(enabled.clone()))
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
    *restarted.gotify.write().await = Some(crate::models::RadarrSettings {
        url: "http://127.0.0.1:1".into(),
        api_key: "test".into(),
    });
    assert_eq!(
        save(State(restarted.clone()), Json(enabled.clone()))
            .await
            .unwrap()
            .0["enabled"],
        true
    );
    assert_eq!(status(State(restarted.clone())).await.unwrap().0, enabled);
    let delivery = NotificationPreferences {
        delivery_enabled: true,
        delivery_enabled_since: u64::MAX,
        ..enabled
    };
    assert_eq!(
        save(State(restarted.clone()), Json(delivery))
            .await
            .unwrap()
            .0["deliveryEnabled"],
        true
    );
    let armed = status(State(restarted.clone())).await.unwrap().0;
    assert!(armed.delivery_enabled_since > 0);
    assert_ne!(armed.delivery_enabled_since, u64::MAX);
    assert_eq!(armed.delivery_revision, 1);
    assert_eq!(status(State(restarted.clone())).await.unwrap().0, armed);
    let paused = NotificationPreferences {
        delivery_enabled: false,
        ..armed.clone()
    };
    assert_eq!(
        save(State(restarted.clone()), Json(paused))
            .await
            .unwrap()
            .0["deliveryEnabled"],
        false
    );
    let disabled = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(disabled.delivery_revision, 1);
    let reenabled = NotificationPreferences {
        delivery_enabled: true,
        ..disabled
    };
    assert_eq!(
        save(State(restarted.clone()), Json(reenabled))
            .await
            .unwrap()
            .0["deliveryEnabled"],
        true
    );
    let rearmed = status(State(restarted)).await.unwrap().0;
    assert_eq!(rearmed.delivery_revision, 2);
    assert!(rearmed.delivery_enabled_since > 0);
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
