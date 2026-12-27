//! Report traversal separately from the evidence collected by each source.
use super::*;

fn source(task: &Task, completed: bool, failed: bool, hide_history: bool) -> Value {
    let state = if failed {
        "unavailable"
    } else if completed {
        if task.coverage_incomplete {
            "partial"
        } else {
            "covered"
        }
    } else if task.cursor.offset == 0 {
        "pending"
    } else {
        "inProgress"
    };
    let mut report = json!({
        "kind":task.kind.name(),
        "library":(task.kind != Kind::History).then_some(task.library),
        "state":state,
        "traversalFinished":completed
    });
    if task.kind != Kind::History || !hide_history {
        report["rowsScanned"] = json!(task.cursor.offset);
        report["reportedTotal"] = json!(task.cursor.total);
    }
    report
}

fn progress_percent(scan: &Scan, hide_history: bool) -> Option<f64> {
    if hide_history || !scan.source_tracking || scan.uncertain || scan.skipped > 0 {
        return None;
    }
    let mut total = 0_u64;
    let mut scanned = 0_u64;
    for task in scan.tasks.iter().chain(&scan.completed_sources) {
        total = total.checked_add(task.cursor.total?)?;
        scanned = scanned.checked_add(task.cursor.offset)?;
    }
    if scanned > total {
        return None;
    }
    if total == 0 {
        return scan.tasks.is_empty().then_some(100.0);
    }
    Some(100.0 * scanned as f64 / total as f64)
}

pub(super) fn annotate(report: &mut Value, scan: &Scan, hide_history: bool) {
    let done = scan.tasks.is_empty();
    let covered = report["coverage"] == "availablePagesScanned";
    let interrupted = report["interrupted"] == true || !scan.failed_sources.is_empty();
    let state = if done {
        if covered {
            "completed"
        } else {
            "partial"
        }
    } else if interrupted {
        "interrupted"
    } else {
        "inProgress"
    };
    let sources: Vec<_> = scan
        .tasks
        .iter()
        .map(|task| {
            let failed = scan.failed_sources.contains(&(task.library, task.kind));
            source(task, false, failed, hide_history)
        })
        .chain(
            scan.completed_sources
                .iter()
                .map(|task| source(task, true, false, hide_history)),
        )
        .collect();
    report["scanState"] = json!(state);
    report["scanTraversalFinished"] = json!(done);
    report["coverageComplete"] = json!(covered);
    report["sourceTrackingComplete"] = json!(scan.source_tracking);
    report["sourceCoverage"] = json!(sources);
    report["progressPercent"] = json!(progress_percent(scan, hide_history));
    report["providerCoverage"] = json!({
        "plex":report["coverage"],
        "quven":"notSupportedByGlobalPlayback"
    });
}

fn relevant(task: &Task, kind: Kind, library: Option<i64>) -> bool {
    task.kind == Kind::History
        || (library.is_none_or(|id| id == task.library)
            && (task.kind == kind
                || (matches!(kind, Kind::Series | Kind::Episode)
                    && matches!(task.kind, Kind::Series | Kind::Episode))))
}

/// A finished history and relevant catalogue permit scoped queries before other libraries finish.
pub(super) fn query_scope(scan: &Scan, kind: Kind, library: Option<i64>) -> (bool, bool) {
    let done = scan.tasks.is_empty();
    let pending = scan.tasks.iter().any(|task| relevant(task, kind, library));
    let covered_catalogue = scan
        .completed_sources
        .iter()
        .any(|task| task.kind == kind && relevant(task, kind, library));
    let history_present = scan
        .completed_sources
        .iter()
        .any(|task| task.kind == Kind::History);
    // A verified inventory can contain no catalogue of the requested kind.
    let catalogue_known = covered_catalogue || library.is_none();
    let ready = done || (scan.source_tracking && !pending && catalogue_known && history_present);
    let complete = ready
        && scan.source_tracking
        && catalogue_known
        && history_present
        && !scan.uncertain
        && scan.skipped == 0
        && !scan
            .completed_sources
            .iter()
            .any(|task| relevant(task, kind, library) && task.coverage_incomplete);
    (ready, complete)
}
