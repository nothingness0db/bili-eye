import sqlite3
import unittest

from requeue_legacy_visibility import repair


class RepairTest(unittest.TestCase):
    def test_legacy_visibility_repair(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE video (bvid TEXT, valid INTEGER, deleted_at TEXT, path TEXT, download_status INTEGER);
            CREATE TABLE video_availability (bvid TEXT PRIMARY KEY, error_code INTEGER, checked_at TEXT, retry_at TEXT);
            INSERT INTO video_availability VALUES
                ('a',62012,'2020-01-01',NULL), ('b',62002,'2020-01-02','2020-01-03'),
                ('c',-404,'2020-01-03',NULL), ('d',62012,'2027-01-01',NULL),
                ('e',62012,'2020-01-04',NULL), ('f',62012,'2020-01-05','2030-01-01');
            INSERT INTO video SELECT bvid,0,'2020-01-01','saved',123 FROM video_availability WHERE bvid != 'e';
            INSERT INTO video VALUES ('a',0,'2020-01-01','saved',123), ('g',0,'2020-01-01','saved',123);
        """)
        self.assertEqual(repair(db, "2026-12-28"), (3, 3))
        self.assertEqual(repair(db, "2026-12-28"), (0, 0))
        rows = db.execute("SELECT bvid FROM video WHERE deleted_at IS NOT NULL ORDER BY bvid").fetchall()
        self.assertEqual(rows, [('c',), ('d',), ('f',), ('g',)])
        self.assertEqual(db.execute("SELECT DISTINCT valid,path,download_status FROM video").fetchall(),
                         [(0, "saved", 123)])
        times = [r[0] for r in db.execute("""
            SELECT strftime('%s', retry_at) FROM video_availability WHERE bvid IN ('a','b','e') ORDER BY retry_at
        """)]
        self.assertEqual([int(b)-int(a) for a,b in zip(times,times[1:])], [600, 600])


if __name__ == "__main__":
    unittest.main()
