use super::*;

const LIMIT: i64 = 50;

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Mode {
    #[default]
    Unwatched,
    All,
    Watched,
    OnlyMe,
    OthersNotMe,
    NotMe,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Args {
    #[serde(default)]
    mode: Mode,
    kind: Option<Kind>,
    library: Option<i64>,
    genre: Option<String>,
    year_before: Option<i64>,
    inactive_since: Option<i64>,
    min_viewers: Option<i64>,
    #[serde(default)]
    page: i64,
    #[serde(default)]
    most_popular: bool,
    #[serde(default)]
    pub(super) refresh: bool,
    #[serde(default)]
    pub(super) restart_scan: bool,
    #[serde(default = "advance")]
    pub(super) advance: bool,
    #[serde(skip)]
    pub(super) worker: Option<collector::Pass>,
}

fn advance() -> bool {
    true
}

impl Args {
    pub(super) fn crossed(&self) -> bool {
        matches!(self.mode, Mode::OnlyMe | Mode::OthersNotMe | Mode::NotMe)
    }
}

pub(super) fn parse(value: Value, personal: bool) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    let popularity = args.most_popular || args.min_viewers.is_some();
    if (args.crossed() && !personal)
        || (args.mode == Mode::NotMe && (popularity || args.inactive_since.is_some()))
        || args.kind == Some(Kind::History)
        || args.library.is_some_and(|id| id <= 0)
        || args.min_viewers.is_some_and(|n| n <= 0)
        || args.inactive_since.is_some_and(|n| n <= 0)
        || args.year_before.is_some_and(|n| !(1..=9999).contains(&n))
        || !(0..=200_000).contains(&args.page)
        || (args.refresh && (args.page != 0 || !args.advance))
        || (args.restart_scan && !args.refresh)
        || args.genre.as_ref().is_some_and(|s| {
            s.trim().is_empty() || s.len() > 120 || s.chars().any(char::is_control)
        })
    {
        return None;
    }
    Some(args)
}

/// Describes the same arguments for REST discovery and MCP.
pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"properties":{
        "kind":{"type":"string","enum":["movie","series","episode"],"default":"movie"},
        "mode":{"type":"string","enum":["unwatched","all","watched","onlyMe","othersNotMe","notMe"]},
        "library":{"type":"integer","minimum":1},
        "genre":{"type":"string","minLength":1,"maxLength":120},
        "yearBefore":{"type":"integer","minimum":1,"maximum":9999},
        "inactiveSince":{"type":"integer","minimum":1,"description":"UTC Unix seconds, exclusive"},
        "minViewers":{"type":"integer","minimum":1},
        "mostPopular":{"type":"boolean"},
        "page":{"type":"integer","minimum":0,"maximum":200000},
        "advance":{"type":"boolean","default":false,"description":"Compatibility flag. Reads indexed data only."},
        "refresh":{"type":"boolean","default":false,"description":"Admin only. Use Plex settings in Vision."},
        "restartScan":{"type":"boolean","default":false,"description":"Unavailable to assistants"}
    }})
}

const CANDIDATES: &str = "
WITH selected AS (
 SELECT m.*, p.title series_title, p.genres inherited
 FROM media m LEFT JOIN media p ON p.id=m.parent AND p.kind='series'
 WHERE m.kind=?1 AND (?2 IS NULL OR m.library=?2)
 AND (?3 IS NULL OR m.year < ?3)
 AND (?4 IS NULL OR EXISTS (SELECT 1 FROM json_each(m.genres) WHERE value=?4)
 OR EXISTS (SELECT 1 FROM json_each(p.genres) WHERE value=?4))
), members AS (
 SELECT s.id owner, e.id child, e.bytes
 FROM selected s JOIN media e ON e.parent=s.id AND e.kind='episode'
 WHERE s.kind='series'
 UNION ALL SELECT id,id,bytes FROM selected WHERE kind!='series'
), sizes AS (
 SELECT owner, CASE WHEN COUNT(bytes)=COUNT(*) THEN SUM(bytes) END logical
 FROM members GROUP BY owner
), counts AS (
 SELECT k.owner, COUNT(*) plays, COUNT(DISTINCT h.viewer) viewers, MAX(h.stamp) latest,
 SUM(h.viewer IS NULL) missing, SUM(h.stamp IS NULL) undated,
 SUM(CASE WHEN h.viewer=?5 THEN 1 ELSE 0 END) mine
 FROM members k JOIN plays h ON h.media=k.child GROUP BY k.owner
), conflicts AS (
 SELECT k.owner, COUNT(DISTINCT h.event) disputed
 FROM members k JOIN play_conflicts h ON h.media=k.child GROUP BY k.owner
), candidates AS (
 SELECT s.*, z.logical, COALESCE(c.plays,0) n, COALESCE(c.viewers,0) v,
 c.latest, COALESCE(c.missing,0) unknown, COALESCE(c.mine,0) own,
 COALESCE(c.undated,0) undated, COALESCE(f.disputed,0) disputed
 FROM selected s LEFT JOIN sizes z ON z.owner=s.id LEFT JOIN counts c ON c.owner=s.id
 LEFT JOIN conflicts f ON f.owner=s.id
 WHERE (?6 IS NULL OR (COALESCE(f.disputed,0)=0 AND COALESCE(c.undated,0)=0
 AND (c.latest IS NULL OR c.latest < ?6)))
 AND COALESCE(c.viewers,0)>=?7
), matches AS (
 SELECT * FROM candidates WHERE CASE ?8
 WHEN 'all' THEN 1 WHEN 'watched' THEN n>0 WHEN 'unwatched' THEN n=0 AND disputed=0
 WHEN 'onlyMe' THEN own>0 AND own=n AND disputed=0
 WHEN 'othersNotMe' THEN n>0 AND own=0 AND unknown=0 AND disputed=0
 WHEN 'notMe' THEN own=0 AND unknown=0 AND disputed=0 ELSE 0 END
)";

const REPORT: &str = "
SELECT id,title,library,year,logical,n,v,latest,unknown,series_title,season,episode,
 COUNT(*) OVER(),SUM(logical) OVER(),COUNT(logical) OVER(),undated,disputed
FROM matches ORDER BY CASE WHEN ?8='notMe' THEN 0 WHEN ?9 THEN -v ELSE v END,
 CASE WHEN ?8='notMe' THEN 0 WHEN ?9 THEN -n ELSE n END,id LIMIT ?10 OFFSET ?11";

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Unwatched => "unwatched",
        Mode::All => "all",
        Mode::Watched => "watched",
        Mode::OnlyMe => "onlyMe",
        Mode::OthersNotMe => "othersNotMe",
        Mode::NotMe => "notMe",
    }
}

pub(super) fn result(
    db: &Connection,
    args: Args,
    account: Option<String>,
    scan: Scan,
    interrupted: bool,
) -> rusqlite::Result<Value> {
    let done = scan.tasks.is_empty();
    let catalogue_done = !scan.tasks.iter().any(|task| task.kind != Kind::History);
    let history_done = !scan.tasks.iter().any(|task| task.kind == Kind::History);
    let coverage = if !done || interrupted || scan.skipped > 0 {
        "partial"
    } else if scan.uncertain {
        "unknown"
    } else {
        "availablePagesScanned"
    };
    if args.crossed() && account.is_none() {
        return Ok(unavailable("personalIdentityUnavailable"));
    }
    let selected_kind = args.kind.unwrap_or(Kind::Movie);
    let (query_ready, query_covered) = coverage::query_scope(&scan, selected_kind, args.library);
    let kind = selected_kind.name();
    let scope = match args.mode {
        Mode::NotMe => "personal",
        Mode::OnlyMe | Mode::OthersNotMe => "crossed",
        Mode::All | Mode::Watched | Mode::Unwatched => "global",
    };
    let mode = mode_name(args.mode);
    let now = crate::security::session::now();
    let age = |stamp: Option<u64>| stamp.and_then(|value| now.checked_sub(value));
    let mut report = json!({
        "readOnly":true,"scope":scope,
        "kind":kind,"mode":mode,"coverage":coverage,"scanFinished":done,
        "availability":if coverage=="availablePagesScanned" {"confirmed"} else {"partial"},
        "interrupted":interrupted,"absenceProvesUnwatched":false,"allTimeExhaustive":false,
        "logicalBytesAreReclaimable":false,"startedAtUnix":scan.started,
        "lastPageAtUnix":scan.updated,"observedCatalogueRows":scan.titles,
        "observedHistoryRows":scan.events,"incompleteRows":scan.skipped,
        "remainingSources":scan.tasks.len(),"items":[],"nextPage":null,
        "scanRequired":!done,"page":args.page,"pageSize":LIMIT,
        "catalogueScanFinished":catalogue_done,
        "historyScanFinished":history_done,
        "matchCountComplete":query_covered,
        "matchesPending":false,
        "paginationMayChange":!query_covered,
        "countsAreObservedLowerBounds":true,"snapshotMayBeStale":true,
        "catalogueLastPageAtUnix":scan.catalogue_updated,
        "historyLastPageAtUnix":scan.history_updated,
        "catalogueAgeSeconds":age(scan.catalogue_updated),
        "historyAgeSeconds":age(scan.history_updated),
        "scanAgeSeconds":age(Some(scan.started).filter(|stamp| *stamp > 0)),
        "refreshRequiredForCurrentData":done,
        "matchSemantics":"availableIndexedObservations",
        "rankingIsExhaustive":false,"completionEstablished":false
    });
    if args.crossed() {
        report["identityEvidence"] = json!({
            "scope":"administratorSelectedPersonalAccount",
            "selectionMethod":"explicitAdministratorConfiguration",
            "providerAdminRoleVerified":false
        });
    }
    if args.mode == Mode::NotMe {
        // Personal comparisons must not reveal server-wide playback totals.
        if let Some(fields) = report.as_object_mut() {
            fields.remove("observedHistoryRows");
            fields.remove("incompleteRows");
        }
    }
    coverage::annotate(&mut report, &scan, args.mode == Mode::NotMe);
    let requires_complete =
        args.inactive_since.is_some() || !matches!(args.mode, Mode::Watched | Mode::All);
    report["queryScopeReady"] = json!(query_ready);
    report["queryCoverageComplete"] = json!(query_covered);
    report["matchesMayChangeWithCoverage"] = json!(!query_covered);
    if requires_complete && !query_ready {
        report["reason"] = json!("scanInProgress");
        report["matchesPending"] = json!(true);
        return Ok(report);
    }
    if args.mode != Mode::NotMe {
        let (events, missing, undated, unmatched): (i64, i64, i64, i64) = db.query_row(
            "SELECT COUNT(*),COUNT(*)-COUNT(viewer),COUNT(*)-COUNT(stamp),
             COUNT(*)-COUNT(m.id) FROM plays p LEFT JOIN media m
             ON p.media=m.id AND m.kind IN ('movie','episode')",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        report["indexedHistoryObservations"] = json!(events);
        report["observationsWithoutViewer"] = json!(missing);
        report["observationsWithoutDate"] = json!(undated);
        report["observationsWithoutCatalogueMatch"] = json!(unmatched);
        let conflicts: i64 = db.query_row(
            "SELECT COUNT(DISTINCT event) FROM play_conflicts",
            [],
            |row| row.get(0),
        )?;
        report["conflictingHistoryObservations"] = json!(conflicts);
    }
    let genre = args.genre.as_ref().map(|g| g.trim().to_lowercase());
    let offset = args.page * LIMIT;
    let sql = format!("{CANDIDATES}{REPORT}");
    let mut stmt = db.prepare(&sql)?;
    let mut rows = stmt.query(params![
        kind,
        args.library,
        args.year_before,
        genre,
        account,
        args.inactive_since,
        args.min_viewers.unwrap_or_default(),
        mode,
        args.most_popular,
        LIMIT,
        offset
    ])?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        let n: i64 = row.get(5)?;
        let total: i64 = row.get(12)?;
        let unknown: i64 = row.get(8)?;
        let undated: i64 = row.get(15)?;
        let disputed: i64 = row.get(16)?;
        report["matched"] = json!(total);
        report["knownLogicalBytes"] = json!(row.get::<_, Option<i64>>(13)?);
        report["unknownSizes"] = json!(total - row.get::<_, i64>(14)?);
        if offset + LIMIT < total {
            report["nextPage"] = json!(args.page + 1);
        }
        let number = |i: usize| row.get::<_, Option<i64>>(i);
        let mut item = json!({
            "id":number(0)?,"title":row.get::<_,String>(1)?,"library":number(2)?,
            "year":number(3)?,"logicalBytes":number(4)?,"plays":n,
            "observedDistinctViewers":number(6)?,"lastObservedAtUnix":number(7)?,
            "viewerCountIncomplete":unknown>0 || disputed>0,"series":row.get::<_,Option<String>>(9)?,
            "season":number(10)?,"episode":number(11)?,
            "observationsWithoutDate":undated,"lastObservationIncomplete":undated>0 || disputed>0,
            "conflictingHistoryObservations":disputed,
            "evidence":if n>0 {"observed"} else {"noneObservedInAvailableHistory"},
            "matchEvidence":match args.mode {
                Mode::OnlyMe => "onlyPersonalViewerObserved",
                Mode::OthersNotMe => "otherViewersObservedWithoutPersonalMatch",
                Mode::NotMe => "noPersonalPlayObserved",
                Mode::Watched | Mode::Unwatched | Mode::All => "indexedObservations",
            }
        });
        let absence_scoped = query_covered && unknown == 0 && disputed == 0;
        item["coverageEvidence"] = json!(if n > 0 && !args.crossed() {
            "observed"
        } else if absence_scoped {
            "establishedWithinIndexedScope"
        } else {
            "inconclusiveOutsideObservedEvidence"
        });
        if args.crossed() {
            item["personalEvidence"] = json!(match args.mode {
                Mode::OnlyMe if absence_scoped => "onlySelectedViewerWithinIndexedScope",
                Mode::OnlyMe => "onlySelectedViewerObserved",
                Mode::OthersNotMe | Mode::NotMe if absence_scoped => {
                    "selectedViewerNotObservedWithinIndexedScope"
                }
                Mode::OthersNotMe | Mode::NotMe => "selectedViewerAbsenceInconclusive",
                Mode::All | Mode::Watched | Mode::Unwatched => "notRequested",
            });
        }
        if !history_done && n == 0 {
            item["evidence"] = json!("historyNotFullyScanned");
            item["plays"] = Value::Null;
            item["observedDistinctViewers"] = Value::Null;
            item["viewerCountIncomplete"] = json!(true);
            item["lastObservationIncomplete"] = json!(true);
        }
        if kind == "series" && !catalogue_done {
            item["logicalBytes"] = Value::Null;
        }
        if args.mode == Mode::NotMe {
            item["plays"] = json!(0);
            item["evidence"] = json!("noPersonalPlayObserved");
            item["observedDistinctViewers"] = Value::Null;
            item["lastObservedAtUnix"] = Value::Null;
            item["viewerCountIncomplete"] = Value::Null;
            item["observationsWithoutDate"] = Value::Null;
            item["lastObservationIncomplete"] = Value::Null;
            item["conflictingHistoryObservations"] = Value::Null;
        }
        items.push(item);
    }
    if items.is_empty() {
        let aggregate =
            format!("{CANDIDATES} SELECT COUNT(*),SUM(logical),COUNT(logical) FROM matches");
        let (total, bytes, known): (i64, Option<i64>, i64) = db.query_row(
            &aggregate,
            params![
                kind,
                args.library,
                args.year_before,
                genre,
                account,
                args.inactive_since,
                args.min_viewers.unwrap_or_default(),
                mode
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        report["matched"] = json!(total);
        report["knownLogicalBytes"] = json!(bytes);
        report["unknownSizes"] = json!(total - known);
    }
    if kind == "series" && !catalogue_done {
        report["knownLogicalBytes"] = Value::Null;
        report["unknownSizes"] = report["matched"].clone();
    }
    report["resultEvidence"] = json!(if report["matched"] == 0 {
        if query_covered {
            "noMatchesWithinIndexedScope"
        } else {
            "noMatchesInPartialScope"
        }
    } else {
        "indexedMatches"
    });
    report["items"] = json!(items);
    Ok(report)
}
