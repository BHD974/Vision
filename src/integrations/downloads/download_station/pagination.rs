use super::{error, ApiError, Session, StatusCode, Task, TaskPage};
use std::collections::HashSet;

const PAGE_LIMIT: usize = 500;
const MAX_PAGES: usize = 4;

/// Reads a bounded task page using the existing authenticated session.
pub(super) async fn page(
    session: &Session,
    offset: usize,
    limit: usize,
) -> Result<TaskPage, ApiError> {
    let offset = offset.to_string();
    let limit = limit.to_string();
    let args = [
        ("offset", offset.as_str()),
        ("limit", limit.as_str()),
        ("additional", "transfer"),
    ];
    session
        .task("list", &args)
        .await?
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Liste Download Station absente"))
}

#[derive(Default)]
struct Scan {
    items: Vec<Task>,
    seen: HashSet<String>,
    total: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    More,
    Complete,
    Partial,
}

impl Scan {
    fn append(&mut self, data: TaskPage) -> Step {
        let offset = self.items.len();
        if data.offset.is_some_and(|start| start != offset)
            || self.total.is_some_and(|total| total != data.total)
            || data.tasks.len() > PAGE_LIMIT
            || offset + data.tasks.len() > data.total
        {
            return Step::Partial;
        }
        self.total = Some(data.total);
        let empty = data.tasks.is_empty();
        let mut reliable = true;
        for task in data.tasks {
            if let Some(id) = task.id.clone().filter(|id| !id.trim().is_empty()) {
                if !self.seen.insert(id) {
                    reliable = false;
                    continue;
                }
            } else if offset > 0 {
                return Step::Partial;
            }
            self.items.push(task);
        }
        if !reliable {
            return Step::Partial;
        }
        if self.items.len() == data.total {
            return Step::Complete;
        }
        if empty || self.seen.len() != self.items.len() {
            return Step::Partial;
        }
        Step::More
    }
}

/// Keeps already observed tasks if a subsequent page fails or loses consistency.
pub(super) async fn collect(session: &Session) -> (&'static str, Vec<Task>) {
    let mut scan = Scan::default();
    for _ in 0..MAX_PAGES {
        let Ok(data) = page(session, scan.items.len(), PAGE_LIMIT).await else {
            if scan.total.is_none() {
                return ("unavailable", Vec::new());
            }
            break;
        };
        match scan.append(data) {
            Step::More => {}
            Step::Complete => return ("ok", scan.items),
            Step::Partial => break,
        }
    }
    ("partial", scan.items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn batch(offset: usize, total: usize, ids: &[&str]) -> TaskPage {
        let tasks: Vec<_> = ids
            .iter()
            .map(|id| json!({"id":id,"title":"sample","size":10,"status":"waiting"}))
            .collect();
        serde_json::from_value(json!({"offset":offset,"total":total,"tasks":tasks})).unwrap()
    }

    #[test]
    fn short_pages_keep_distinct_tasks_and_hide_native_ids() {
        let mut scan = Scan::default();
        assert_eq!(scan.append(batch(0, 2, &["first"])), Step::More);
        assert_eq!(scan.append(batch(1, 2, &["second"])), Step::Complete);
        assert_eq!(scan.items.len(), 2);
        assert!(!json!(scan.items).to_string().contains("first"));
    }

    #[test]
    fn inconsistent_pages_preserve_prior_observations() {
        for next in [
            batch(0, 2, &["other"]),
            batch(1, 3, &["other"]),
            batch(1, 2, &["first"]),
            batch(1, 2, &[]),
            batch(1, 2, &[""]),
            batch(1, 2, &["second", "third"]),
        ] {
            let mut scan = Scan::default();
            assert_eq!(scan.append(batch(0, 2, &["first"])), Step::More);
            assert_eq!(scan.append(next), Step::Partial);
            assert_eq!(scan.items.len(), 1);
        }
    }
}
