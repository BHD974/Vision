use super::*;

pub(super) fn transfer(size: Option<u64>, done: Option<u64>, speed: Option<u64>) -> Value {
    let conflict = matches!((size, done), (Some(total), Some(bytes)) if bytes > total);
    json!({"sizeMissing":size.is_none(),"downloadedMissing":done.is_none(),
        "speedMissing":speed.is_none(),"downloadedExceedsSize":conflict,
        "completeCounters":!conflict && size.is_some() && done.is_some() && speed.is_some()})
}

pub(super) fn rdt(row: &Value) -> Value {
    let local = &row["localTransfer"];
    let counters = transfer(
        number(&local["sizeBytes"]),
        number(&local["downloadedBytes"]),
        number(&local["speedBytesPerSecond"]),
    );
    let progress = number(&row["providerProgressPercent"]);
    let speed = number(&row["providerSpeedBytesPerSecond"]);
    let missing = row["localCoverage"] == "available" && local.is_null();
    let invalid = row["providerProgressInvalid"] == true || progress.is_some_and(|p| p > 100);
    let negative = row["providerSpeedInvalid"] == true;
    json!({"local":counters,"coverageWithoutTransfer":missing,
        "providerProgressMissing":progress.is_none() && !invalid,
        "providerSpeedMissing":speed.is_none() && !negative,"providerSpeedInvalid":negative,
        "providerProgressOutOfRange":invalid,"localDetailRejected":row["localCoverage"]=="partial",
        "unknownState":row["state"].is_null() || row["state"] == "unknown",
        "providerCompletionProvesLocalCompletion":false})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_zero_missing_and_conflicting_counters_are_distinct() {
        let row = json!({"providerProgressPercent":100,"providerSpeedBytesPerSecond":0,
            "localTransfer":{"sizeBytes":10,"downloadedBytes":3,"speedBytesPerSecond":0}});
        let report = rdt(&row);
        assert_eq!(report["providerSpeedMissing"], false);
        assert_eq!(report["local"]["completeCounters"], true);
        assert_eq!(report["providerCompletionProvesLocalCompletion"], false);
        let absent = rdt(&json!({"localCoverage":"available"}));
        assert_eq!(absent["coverageWithoutTransfer"], true);
        assert_eq!(absent["providerProgressMissing"], true);
        let invalid = station_task(&json!({"size":5,"additional":{"transfer":{
            "size_downloaded":6,"speed_download":1}}}));
        assert_eq!(invalid["telemetry"]["downloadedExceedsSize"], true);
        assert!(invalid["hasError"].is_null());
        assert!(invalid["progressPercent"].is_null());
        assert!(invalid["estimatedSecondsRemaining"].is_null());
    }
}
