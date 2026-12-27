"""Read-only, bounded retention recommendations for exact Vision snapshots."""
from datetime import datetime, timezone
import re

MAX_SNAPSHOTS = 1024
MAX_PERIODS = 365
REQUEST_TAG = re.compile(r"vision-request-[0-9a-f]{32}")
SNAPSHOT_ID = re.compile(r"[0-9a-f]{64}")
TIMESTAMP = re.compile(
    r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?(?:Z|[+-]\d{2}:\d{2})",
)


def preview(snapshots, package, daily, weekly, monthly):
    if any(type(n) is not int or not 1 <= n <= MAX_PERIODS
           for n in (daily, weekly, monthly)):
        raise ValueError("Invalid retention counts")
    if snapshots is None:
        snapshots = []
    if not isinstance(snapshots, list) or len(snapshots) > MAX_SNAPSHOTS:
        raise ValueError("Invalid or oversized inventory")
    candidates = []
    ids = set()
    for item in snapshots:
        if not isinstance(item, dict):
            raise ValueError("Invalid snapshot")
        # Never suggest removal for unrelated or legacy untagged snapshots.
        tags = item.get("tags")
        if (
            item.get("hostname") != "vision-recovery"
            or item.get("paths") != ["/" + package]
            or not isinstance(tags, list) or len(tags) != 1
            or not isinstance(tags[0], str) or not REQUEST_TAG.fullmatch(tags[0])
        ):
            continue
        identity, stamp = item.get("id"), item.get("time")
        if (
            not isinstance(identity, str) or not SNAPSHOT_ID.fullmatch(identity)
            or identity in ids or not isinstance(stamp, str)
            or not TIMESTAMP.fullmatch(stamp)
        ):
            raise ValueError("Invalid or duplicate snapshot evidence")
        date = datetime.fromisoformat(stamp.replace("Z", "+00:00")).astimezone(timezone.utc)
        ids.add(identity)
        candidates.append((date, identity, tags[0]))
    candidates.sort(reverse=True)
    daily_keys, weekly_keys, monthly_keys = set(), set(), set()
    tag_counts = {}
    for _, _, tag in candidates:
        tag_counts[tag] = tag_counts.get(tag, 0) + 1
    keep, outside = [], []
    for date, identity, tag in candidates:
        iso = date.isocalendar()
        periods = (
            (daily_keys, date.date(), daily),
            (weekly_keys, (iso.year, iso.week), weekly),
            (monthly_keys, (date.year, date.month), monthly),
        )
        selected = False
        for seen, key, limit in periods:
            if key not in seen and len(seen) < limit:
                seen.add(key)
                selected = True
        # Preserve every snapshot with an ambiguous request tag.
        if selected or tag_counts[tag] > 1:
            keep.append(identity)
        else:
            outside.append(identity)
    return {
        "inventoryCount": len(snapshots),
        "eligibleCount": len(candidates),
        "excludedCount": len(snapshots) - len(candidates),
        "keepIds": keep, "outsidePolicyIds": outside,
    }
