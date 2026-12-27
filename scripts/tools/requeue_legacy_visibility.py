"""One-time offline repair for databases upgraded from 8495fa1 or earlier.

Stop the old writer and back up the database first. Pass the UTC upgrade
time as the cutoff. Never advance that cutoff on subsequent runs.
"""

import argparse
import sqlite3
from datetime import datetime
from pathlib import Path


def repair(db, cutoff):
    if not db.execute("SELECT julianday(?)", (cutoff,)).fetchone()[0]:
        raise ValueError("invalid cutoff")
    with db:
        db.execute("BEGIN IMMEDIATE")
        db.execute("""CREATE TEMP TABLE recheck_queue AS
SELECT a.bvid,
       max(coalesce(a.retry_at, ''), datetime(a.checked_at, '+24 hours', '+1 second'),
           datetime('now', '+' || (10 * row_number() OVER (ORDER BY a.checked_at, a.bvid)) || ' minutes')) AS due
FROM video_availability a
WHERE julianday(a.checked_at) < julianday(:cutoff)
  AND ((a.error_code = 62012 AND a.retry_at IS NULL)
       OR (a.error_code = 62002 AND EXISTS (
           SELECT 1 FROM video v WHERE v.bvid = a.bvid AND v.deleted_at IS NOT NULL
       )))""", {"cutoff": cutoff})
        db.execute("CREATE UNIQUE INDEX recheck_queue_bvid ON recheck_queue(bvid)")
        count = db.execute("""UPDATE video_availability
SET retry_at = (SELECT due FROM recheck_queue q WHERE q.bvid = video_availability.bvid)
WHERE bvid IN (SELECT bvid FROM recheck_queue)""").rowcount
        rows = db.execute("""UPDATE video SET valid = 0, deleted_at = NULL
WHERE bvid IN (SELECT bvid FROM recheck_queue) AND (valid <> 0 OR deleted_at IS NOT NULL)""").rowcount
        db.execute("DROP TABLE temp.recheck_queue")
    return count, rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("database", type=Path)
    parser.add_argument("cutoff", type=datetime.fromisoformat)
    args = parser.parse_args()
    conn = sqlite3.connect(args.database.resolve(strict=True).as_uri() + "?mode=rw", uri=True)
    try:
        count, rows = repair(conn, args.cutoff.isoformat())
        print(f"queued_bvids={count} updated_video_rows={rows}")
    finally:
        conn.close()
