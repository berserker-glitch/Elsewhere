use crate::model::*;
use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

/// Index and checkpoints live outside all shared roots. A checkpoint is advanced
/// only after every change in the corresponding page has been installed.
pub(crate) struct Db(Mutex<Connection>);

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Indexed> {
    let raw: String = r.get(0)?;
    let entry = serde_json::from_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Indexed {
        entry,
        modified: r.get(1)?,
        seq: r.get(2)?,
    })
}

fn folded(path: &str) -> String {
    path.nfc().flat_map(char::to_lowercase).collect()
}

impl Db {
    pub fn open(dir: &Path) -> Result<Self> {
        let conn = Connection::open(dir.join("index.sqlite3"))?;
        conn.execute_batch("
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA recursive_triggers = ON;
            PRAGMA cache_size = -4096;
            PRAGMA temp_store = FILE;
            CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY, json TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS files (
                seq INTEGER PRIMARY KEY AUTOINCREMENT, space TEXT NOT NULL, path TEXT NOT NULL,
                folded TEXT NOT NULL, json TEXT NOT NULL, modified INTEGER NOT NULL,
                lane INTEGER NOT NULL, size INTEGER NOT NULL, hash TEXT NOT NULL, live INTEGER NOT NULL,
                hidden INTEGER DEFAULT 0 NOT NULL, UNIQUE(space, path)
            );
            CREATE INDEX IF NOT EXISTS by_lane ON files(space, hidden, lane, seq);
            CREATE INDEX IF NOT EXISTS by_name ON files(space, folded, live);
            CREATE INDEX IF NOT EXISTS by_hash ON files(space, hash);
            CREATE TABLE IF NOT EXISTS stats (
                space TEXT PRIMARY KEY, files INTEGER NOT NULL, bytes INTEGER NOT NULL
            );
            CREATE TRIGGER IF NOT EXISTS count_added AFTER INSERT ON files
                WHEN NEW.live=1 AND NEW.hidden=0 AND NEW.hash!='' BEGIN
                INSERT INTO stats VALUES(NEW.space,1,NEW.size)
                    ON CONFLICT(space) DO UPDATE SET files=files+1,bytes=bytes+NEW.size;
            END;
            CREATE TRIGGER IF NOT EXISTS count_removed AFTER DELETE ON files
                WHEN OLD.live=1 AND OLD.hidden=0 AND OLD.hash!='' BEGIN
                UPDATE stats SET files=files-1,bytes=bytes-OLD.size WHERE space=OLD.space;
            END;
            CREATE TABLE IF NOT EXISTS checkpoints (
                space TEXT, peer TEXT, lane INTEGER, seq INTEGER NOT NULL, PRIMARY KEY(space,peer,lane)
            );
            CREATE TABLE IF NOT EXISTS git_filters (
                space TEXT PRIMARY KEY, digest BLOB NOT NULL
            );
            CREATE TABLE IF NOT EXISTS events (
                id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL,
                space TEXT, kind TEXT NOT NULL, message TEXT NOT NULL
            );
            CREATE TEMP TABLE unseen (space TEXT, path TEXT, seq INTEGER, PRIMARY KEY(space,path)) WITHOUT ROWID;
        ")?;
        Ok(Self(Mutex::new(conn)))
    }

    pub fn catalog(&self) -> Result<Catalog> {
        let text = self
            .0
            .lock()
            .query_row("SELECT json FROM settings WHERE id=1", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        Ok(match text {
            Some(s) => {
                serde_json::from_str(&s).context("Unable to read Elsewhere configuration")?
            }
            None => Catalog::default(),
        })
    }

    pub fn save(&self, catalog: &Catalog) -> Result<()> {
        self.0.lock().execute(
            "INSERT OR REPLACE INTO settings VALUES(1,?)",
            [serde_json::to_string(catalog)?],
        )?;
        Ok(())
    }

    pub fn get(&self, space: &str, path: &str) -> Result<Option<Indexed>> {
        Ok(self
            .0
            .lock()
            .query_row(
                "SELECT json,modified,seq FROM files WHERE space=? AND path=?",
                [space, path],
                row,
            )
            .optional()?)
    }

    pub fn is_hidden(&self, space: &str, path: &str) -> Result<bool> {
        Ok(self
            .0
            .lock()
            .query_row(
                "SELECT hidden FROM files WHERE space=? AND path=?",
                [space, path],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    pub fn check_name(&self, space: &str, path: &str) -> Result<()> {
        let other = self.0.lock().query_row(
            "SELECT path FROM files WHERE space=? AND folded=? AND path!=? AND live=1 AND hidden=0 LIMIT 1",
            [space, &folded(path), path], |r| r.get::<_,String>(0)).optional()?;
        if let Some(existing) = other {
            anyhow::bail!(
                "Name conflict between “{existing}” and “{path}”. Rename one to continue."
            );
        }
        Ok(())
    }

    pub fn put(&self, space: &str, entry: &Entry, modified: i64, hidden: bool) -> Result<i64> {
        let conn = self.0.lock();
        let lane = if entry.path == ".ignore" {
            2
        } else {
            i64::from(entry.size > LARGE)
        };
        conn.prepare_cached("INSERT OR REPLACE INTO files
            (space,path,folded,json,modified,lane,size,hash,live,hidden) VALUES (?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![space, entry.path, folded(&entry.path), serde_json::to_string(entry)?, modified,
                     lane, entry.size, entry.hash, entry.kind != Kind::Deleted, hidden])?;
        Ok(conn.last_insert_rowid())
    }

    pub fn touch(&self, space: &str, path: &str, modified: i64) -> Result<()> {
        self.0.lock().execute(
            "UPDATE files SET modified=? WHERE space=? AND path=?",
            params![modified, space, path],
        )?;
        Ok(())
    }

    pub fn totals(&self, space: &str) -> Result<Totals> {
        let conn = self.0.lock();
        let (count, bytes) = conn
            .query_row(
                "SELECT files,bytes FROM stats WHERE space=?",
                [space],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((0, 0));
        let mut seq = [0; 2];
        for (i, v) in seq.iter_mut().enumerate() {
            *v = conn.query_row(
                "SELECT COALESCE(MAX(seq),0) FROM files WHERE space=? AND hidden=0 AND lane=?",
                params![space, i],
                |r| r.get(0),
            )?;
        }
        Ok(Totals { count, bytes, seq })
    }

    pub fn page(&self, space: &str, lane: usize, after: i64, limit: usize) -> Result<Vec<Indexed>> {
        ensure!(lane < 2 && after >= 0, "Invalid index position.");
        let conn = self.0.lock();
        let mut st = conn.prepare_cached(
            "SELECT json,modified,seq FROM files WHERE space=? AND hidden=0 AND lane=? AND seq>? ORDER BY seq LIMIT ?")?;
        Ok(st
            .query_map(params![space, lane, after, limit], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn cursor(&self, space: &str, peer: &str) -> Result<[i64; 2]> {
        let conn = self.0.lock();
        let mut st =
            conn.prepare_cached("SELECT lane,seq FROM checkpoints WHERE space=? AND peer=?")?;
        let mut rows = st.query([space, peer])?;
        let mut seq = [0; 2];
        while let Some(r) = rows.next()? {
            let i: usize = r.get(0)?;
            if i < seq.len() {
                seq[i] = r.get(1)?;
            }
        }
        Ok(seq)
    }

    pub fn advance(&self, space: &str, peer: &str, lane: usize, seq: i64) -> Result<()> {
        self.0.lock().execute(
            "INSERT OR REPLACE INTO checkpoints VALUES(?,?,?,?)",
            params![space, peer, lane, seq],
        )?;
        Ok(())
    }

    pub fn rewind(&self, space: &str) -> Result<()> {
        self.0
            .lock()
            .execute("DELETE FROM checkpoints WHERE space=?", [space])?;
        Ok(())
    }

    /// Incoming pages can contain locally excluded files. Revisit them if
    /// rules change, even if the edit was made while Elsewhere was closed.
    pub fn remember_git_filters(&self, space: &str, digest: blake3::Hash) -> Result<()> {
        let mut conn = self.0.lock();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "INSERT INTO git_filters(space,digest) VALUES(?,?)
             ON CONFLICT(space) DO UPDATE SET digest=excluded.digest
             WHERE digest != excluded.digest",
            params![space, digest.as_bytes().as_slice()],
        )?;
        if changed != 0 {
            tx.execute("DELETE FROM checkpoints WHERE space=?", [space])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn begin_scan(&self, space: &str) -> Result<()> {
        let mut conn = self.0.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM unseen WHERE space=?", [space])?;
        tx.execute(
            "INSERT INTO unseen SELECT space,path,seq FROM files WHERE space=? AND path!='.ignore'
            AND (live=1 OR hidden=0)",
            [space],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn mark_seen(&self, space: &str, path: &str) -> Result<()> {
        self.0
            .lock()
            .prepare_cached("DELETE FROM unseen WHERE space=? AND path=?")?
            .execute([space, path])?;
        Ok(())
    }

    pub fn forget_hidden(&self, space: &str, path: &str) -> Result<()> {
        self.0.lock().execute(
            "DELETE FROM files WHERE space=? AND path=? AND hidden=1",
            [space, path],
        )?;
        Ok(())
    }

    pub fn pending_removals(&self, space: &str, limit: usize) -> Result<Vec<Indexed>> {
        let conn = self.0.lock();
        let mut st = conn.prepare_cached(
            "SELECT f.json,f.modified,f.seq FROM unseen u
            JOIN files f ON f.seq=u.seq WHERE u.space=? AND f.live=1 AND f.hidden=0
            ORDER BY length(u.path) DESC, u.path LIMIT ?",
        )?;
        Ok(st
            .query_map(params![space, limit], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn removal_summary(&self, space: &str) -> Result<crate::local::DeleteReview> {
        let conn = self.0.lock();
        let mut st = conn.prepare_cached(
            "SELECT u.path,u.seq FROM unseen u JOIN files f ON f.seq=u.seq
            WHERE u.space=? AND f.live=1 AND f.hidden=0 ORDER BY u.path",
        )?;
        let mut rows = st.query([space])?;
        let mut review = crate::local::DeleteReview::default();
        let mut hash = blake3::Hasher::new();
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let seq: i64 = row.get(1)?;
            hash.update(&seq.to_le_bytes());
            hash.update(name.as_bytes());
            if review.sample.len() < 6 {
                review.sample.push(name);
            }
            review.count += 1;
        }
        review.token = hash.finalize().to_hex().to_string();
        Ok(review)
    }

    pub fn unseen(&self, space: &str, after: i64, limit: usize) -> Result<Vec<(Indexed, bool)>> {
        let conn = self.0.lock();
        let mut st = conn.prepare_cached(
            "SELECT f.json,f.modified,f.seq,f.hidden FROM unseen u
            JOIN files f ON f.seq=u.seq WHERE u.space=? AND u.seq>? ORDER BY u.seq LIMIT ?",
        )?;
        Ok(st
            .query_map(params![space, after, limit], |r| Ok((row(r)?, r.get(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // A newly ignored dependency tree may already have thousands of indexed
    // paths. Retire one bounded page per transaction, retaining their clocks
    // and using the same replacement triggers as put() to update totals.
    pub fn hide_batch(&self, space: &str, sequences: &[i64]) -> Result<()> {
        if sequences.is_empty() {
            return Ok(());
        }
        let mut conn = self.0.lock();
        let tx = conn.transaction()?;
        {
            let mut hide = tx.prepare_cached(
                "INSERT OR REPLACE INTO files(space,path,folded,json,modified,lane,size,hash,live,hidden)
                 SELECT space,path,folded,json,modified,lane,size,hash,live,1 FROM files
                 WHERE space=? AND seq=? AND hidden=0"
            )?;
            for seq in sequences {
                hide.execute(params![space, seq])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn forget(&self, space: &str) -> Result<()> {
        let mut conn = self.0.lock();
        let tx = conn.transaction()?;
        for table in ["files", "stats", "checkpoints", "git_filters", "unseen"] {
            tx.execute(&format!("DELETE FROM {table} WHERE space=?"), [space])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn log(&self, space: Option<&str>, kind: &str, message: &str) -> Result<()> {
        let conn = self.0.lock();
        conn.execute(
            "INSERT INTO events(at,space,kind,message) VALUES(?,?,?,?)",
            params![now(), space, kind, message],
        )?;
        if conn.last_insert_rowid() % 32 == 0 {
            conn.execute(
                "DELETE FROM events WHERE id <= (SELECT max(id)-250 FROM events)",
                [],
            )?;
        }
        Ok(())
    }

    pub fn activity(&self) -> Result<Vec<Activity>> {
        let conn = self.0.lock();
        let mut st = conn.prepare_cached(
            "SELECT id,at,space,kind,message FROM events ORDER BY id DESC LIMIT 100",
        )?;
        Ok(st
            .query_map([], |r| {
                Ok(Activity {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    space: r.get(2)?,
                    kind: r.get(3)?,
                    message: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn clear_activity(&self) -> Result<()> {
        self.0.lock().execute("DELETE FROM events", [])?;
        Ok(())
    }
}
