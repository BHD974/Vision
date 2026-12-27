"""Diagnostic SQL snapshot, not an application test or production implementation.
Baseline dae7c9e9ab138534c083747b34fc1f661ffc9574. Run with Python 3; no dependencies or provider access.
The SQL below is frozen so later versions can be compared with the same baseline.
"""
import json
import os
import platform
import resource
import sqlite3
import statistics
import tempfile
import time
from pathlib import Path

SCHEMA = "CREATE TABLE IF NOT EXISTS progress(id INTEGER PRIMARY KEY, body TEXT NOT NULL);\n         CREATE TABLE IF NOT EXISTS media(\n           id INTEGER PRIMARY KEY, library INTEGER, kind TEXT, title TEXT, year INTEGER,\n           parent INTEGER, genres TEXT, bytes INTEGER, season INTEGER, episode INTEGER);\n         CREATE INDEX IF NOT EXISTS by_parent ON media(parent);\n         CREATE TABLE IF NOT EXISTS plays(\n           event TEXT PRIMARY KEY, media INTEGER, viewer TEXT, stamp INTEGER);\n         CREATE INDEX IF NOT EXISTS by_media ON plays(media,viewer,stamp);\n         CREATE TABLE IF NOT EXISTS play_conflicts(\n           event TEXT NOT NULL, media INTEGER NOT NULL, PRIMARY KEY(event,media));\n         CREATE INDEX IF NOT EXISTS conflict_media ON play_conflicts(media);"
CANDIDATES = "\nWITH selected AS (\n SELECT m.*, p.title series_title, p.genres inherited\n FROM media m LEFT JOIN media p ON p.id=m.parent AND p.kind='series'\n WHERE m.kind=?1 AND (?2 IS NULL OR m.library=?2)\n AND (?3 IS NULL OR m.year < ?3)\n AND (?4 IS NULL OR EXISTS (SELECT 1 FROM json_each(m.genres) WHERE value=?4)\n OR EXISTS (SELECT 1 FROM json_each(p.genres) WHERE value=?4))\n), members AS (\n SELECT s.id owner, e.id child, e.bytes\n FROM selected s JOIN media e ON e.parent=s.id AND e.kind='episode'\n WHERE s.kind='series'\n UNION ALL SELECT id,id,bytes FROM selected WHERE kind!='series'\n), sizes AS (\n SELECT owner, CASE WHEN COUNT(bytes)=COUNT(*) THEN SUM(bytes) END logical\n FROM members GROUP BY owner\n), counts AS (\n SELECT k.owner, COUNT(*) plays, COUNT(DISTINCT h.viewer) viewers, MAX(h.stamp) latest,\n SUM(h.viewer IS NULL) missing, SUM(h.stamp IS NULL) undated,\n SUM(CASE WHEN h.viewer=?5 THEN 1 ELSE 0 END) mine\n FROM members k JOIN plays h ON h.media=k.child GROUP BY k.owner\n), conflicts AS (\n SELECT k.owner, COUNT(DISTINCT h.event) disputed\n FROM members k JOIN play_conflicts h ON h.media=k.child GROUP BY k.owner\n), candidates AS (\n SELECT s.*, z.logical, COALESCE(c.plays,0) n, COALESCE(c.viewers,0) v,\n c.latest, COALESCE(c.missing,0) unknown, COALESCE(c.mine,0) own,\n COALESCE(c.undated,0) undated, COALESCE(f.disputed,0) disputed\n FROM selected s LEFT JOIN sizes z ON z.owner=s.id LEFT JOIN counts c ON c.owner=s.id\n LEFT JOIN conflicts f ON f.owner=s.id\n WHERE (?6 IS NULL OR (COALESCE(f.disputed,0)=0 AND COALESCE(c.undated,0)=0\n AND (c.latest IS NULL OR c.latest < ?6)))\n AND COALESCE(c.viewers,0)>=?7\n), matches AS (\n SELECT * FROM candidates WHERE CASE ?8\n WHEN 'all' THEN 1 WHEN 'watched' THEN n>0 WHEN 'unwatched' THEN n=0 AND disputed=0\n WHEN 'onlyMe' THEN own>0 AND own=n AND disputed=0\n WHEN 'othersNotMe' THEN n>0 AND own=0 AND unknown=0 AND disputed=0\n WHEN 'notMe' THEN own=0 AND unknown=0 AND disputed=0 ELSE 0 END\n)"
REPORT = "\nSELECT id,title,library,year,logical,n,v,latest,unknown,series_title,season,episode,\n COUNT(*) OVER(),SUM(logical) OVER(),COUNT(logical) OVER(),undated,disputed\nFROM matches ORDER BY CASE WHEN ?8='notMe' THEN 0 WHEN ?9 THEN -v ELSE v END,\n CASE WHEN ?8='notMe' THEN 0 WHEN ?9 THEN -n ELSE n END,id LIMIT ?10 OFFSET ?11"


def main():
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "index.sqlite"
        db = sqlite3.connect(path)
        db.executescript(SCHEMA)
        media = [
            (i, 1, "movie", f"Synthetic {i}", 2000 + i % 25,
             None, '["drama"]', 1000, None, None)
            for i in range(1, 10001)
        ]
        start = time.perf_counter()
        cpu = time.process_time()
        for i in range(0, len(media), 50):
            with db:
                db.executemany("INSERT INTO media VALUES(?,?,?,?,?,?,?,?,?,?)", media[i:i+50])
        for start_id in range(0, 150000, 50):
            batch = []
            for i in range(start_id, start_id + 50):
                target = i % 8000 + 1
                viewer = (
                    "me" if target <= 2000 or
                    (target <= 4000 and i // 8000 % 2 == 0)
                    else f"other-{i % 7}"
                )
                batch.append((str(i), target, viewer, 1700000000 + i))
            with db:
                db.executemany("INSERT INTO plays VALUES(?,?,?,?)", batch)
        elapsed = time.perf_counter() - start
        print(json.dumps({
            "sqlite": sqlite3.sqlite_version, "python": platform.python_version(),
            "cpu_count": os.cpu_count(), "movies": 10000, "plays": 150000,
            "write_seconds": round(elapsed, 3),
            "write_rows_per_s": round(160000 / elapsed),
            "write_cpu_seconds": round(time.process_time() - cpu, 3),
            "db_bytes": path.stat().st_size,
            "peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        }))
        expected = {
            "all": 10000, "watched": 8000, "unwatched": 2000,
            "onlyMe": 2000, "othersNotMe": 4000, "notMe": 6000, "popularity": 8000,
        }
        for mode, count in expected.items():
            params = (
                "movie", None, None, None, "me", None, 0,
                "watched" if mode == "popularity" else mode,
                mode == "popularity", 50, 0,
            )
            rows = db.execute(CANDIDATES + REPORT, params).fetchall()
            assert rows[0][12] == count, (mode, rows[0][12], count)
            samples = []
            for _ in range(20):
                start = time.perf_counter()
                db.execute(CANDIDATES + REPORT, params).fetchall()
                samples.append((time.perf_counter() - start) * 1000)
            print(json.dumps({
                "mode": mode, "matched": count,
                "p50_ms": round(statistics.median(samples), 2),
                "p95_ms": round(sorted(samples)[18], 2),
            }))
        print(json.dumps({
            "peak_rss_kib_final": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        }))
        db.close()


if __name__ == "__main__":
    main()
