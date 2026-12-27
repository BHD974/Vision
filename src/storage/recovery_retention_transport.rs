//! Bounded advisory retention response; never authorizes repository deletion.
use super::{connect, full_id, invalid, Destination, VERIFY_DEADLINE};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

const MAX_SNAPSHOTS: usize = 1024;
const MAX_RESPONSE: u64 = 80 * 1024;

/// Retention policy counts for occupied UTC days, weeks and months.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::storage) struct Policy {
    daily: u16,
    weekly: u16,
    monthly: u16,
}

impl Policy {
    /// Each count must be between one and 365 inclusive.
    pub(in crate::storage) fn valid(self) -> bool {
        [self.daily, self.weekly, self.monthly]
            .into_iter()
            .all(|n| (1..=365).contains(&n))
    }
}

/// Advisory snapshot classification for one authenticated repository.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::storage) struct Preview {
    schema: u8,
    repository_id: String,
    daily: u16,
    weekly: u16,
    monthly: u16,
    inventory_count: usize,
    eligible_count: usize,
    excluded_count: usize,
    keep_ids: Vec<String>,
    outside_policy_ids: Vec<String>,
}

fn parse(repository: &str, policy: Policy, data: &[u8]) -> io::Result<Preview> {
    let report: Preview = serde_json::from_slice(data).map_err(|_| invalid())?;
    if report.schema != 1
        || report.repository_id != repository
        || report.daily != policy.daily
        || report.weekly != policy.weekly
        || report.monthly != policy.monthly
        || report.inventory_count > MAX_SNAPSHOTS
        || report.eligible_count.checked_add(report.excluded_count) != Some(report.inventory_count)
        || report.keep_ids.len() + report.outside_policy_ids.len() != report.eligible_count
        || (report.eligible_count > 0 && report.keep_ids.is_empty())
    {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    if !report
        .keep_ids
        .iter()
        .chain(&report.outside_policy_ids)
        .all(|id| full_id(id) && ids.insert(id))
    {
        return Err(invalid());
    }
    Ok(report)
}

async fn exchange(mut stream: UnixStream, repository: &str, policy: Policy) -> io::Result<Preview> {
    let header = format!(
        "VRETENTION1 {repository} {} {} {}\n",
        policy.daily, policy.weekly, policy.monthly
    );
    stream.write_all(header.as_bytes()).await?;
    stream.shutdown().await?;
    let mut data = Vec::new();
    stream.take(MAX_RESPONSE + 1).read_to_end(&mut data).await?;
    if data.len() as u64 > MAX_RESPONSE {
        return Err(invalid());
    }
    parse(repository, policy, &data)
}

/// Reads a bounded advisory preview through the selected trusted Unix socket.
pub(in crate::storage) async fn preview(
    destination: Destination,
    repository: &str,
    policy: Policy,
) -> io::Result<Preview> {
    if !full_id(repository) || !policy.valid() {
        return Err(invalid());
    }
    tokio::time::timeout(VERIFY_DEADLINE, async {
        exchange(connect(destination).await?, repository, policy).await
    })
    .await
    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_wrong_repository_counts_and_overlapping_ids() {
        let repository = "a".repeat(64);
        let policy = Policy {
            daily: 7,
            weekly: 4,
            monthly: 12,
        };
        let report = json!({
            "schema":1,"repositoryId":repository,"daily":7,"weekly":4,"monthly":12,
            "inventoryCount":3,"eligibleCount":2,"excludedCount":1,
            "keepIds":["b".repeat(64)],"outsidePolicyIds":["c".repeat(64)]
        });
        let check = |value: &serde_json::Value| {
            parse(&repository, policy, &serde_json::to_vec(value).unwrap())
        };
        assert!(check(&report).is_ok());
        for (field, bad) in [
            ("repositoryId", json!("d".repeat(64))),
            ("daily", json!(8)),
            ("inventoryCount", json!(1025)),
            ("eligibleCount", json!(3)),
            ("outsidePolicyIds", json!(["b".repeat(64)])),
            ("keepIds", json!(["short"])),
            ("excludedCount", json!(usize::MAX)),
        ] {
            let mut altered = report.clone();
            altered[field] = bad;
            assert!(check(&altered).is_err());
        }
    }

    #[tokio::test]
    async fn bounded_exchange_refuses_large_response() {
        let repository = "a".repeat(64);
        let policy = Policy {
            daily: 7,
            weekly: 4,
            monthly: 12,
        };
        let (client, mut server) = UnixStream::pair().unwrap();
        let reply = async {
            let mut request = Vec::new();
            server.read_to_end(&mut request).await.unwrap();
            assert_eq!(
                request,
                format!("VRETENTION1 {repository} 7 4 12\n").as_bytes()
            );
            server
                .write_all(&vec![b'x'; MAX_RESPONSE as usize + 1])
                .await
                .unwrap();
        };
        let (result, _) = tokio::join!(exchange(client, &repository, policy), reply);
        assert!(result.is_err());
    }
}
