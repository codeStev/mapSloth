//! The SQLite index (ADR-0023, ADR-0024).

use std::{collections::HashSet, path::PathBuf};

use mapsloth_application::ports::{AssetError, AssetQuery, AssetSummary, PackInfo};
use mapsloth_domain::scene::ContentHash;
use rusqlite::{Connection, OptionalExtension, ToSql, params};

use crate::sources::Location;

/// Bumped when the schema changes incompatibly; older indexes are rebuilt.
const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE packs (
    id      TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    version TEXT NOT NULL,
    author  TEXT NOT NULL,
    kind    TEXT NOT NULL,
    source  TEXT NOT NULL
);
CREATE TABLE assets (
    hash   TEXT PRIMARY KEY,
    format TEXT NOT NULL,
    width  INTEGER NOT NULL,
    height INTEGER NOT NULL
);
-- Where each asset can be read from; one hash may live in several packs.
CREATE TABLE locations (
    pack     TEXT NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
    path     TEXT NOT NULL,
    hash     TEXT NOT NULL REFERENCES assets(hash),
    name     TEXT NOT NULL,
    category TEXT NOT NULL,
    tags     TEXT NOT NULL,
    search   TEXT NOT NULL,
    file     TEXT NOT NULL,
    offset   INTEGER,
    size     INTEGER NOT NULL,
    PRIMARY KEY (pack, path)
);
CREATE INDEX locations_hash ON locations(hash);
CREATE INDEX locations_name ON locations(name);
-- Full-text search over name, path and tags; rowid = locations.rowid.
CREATE VIRTUAL TABLE locations_fts USING fts5(search);
";

fn db(e: rusqlite::Error) -> AssetError {
    AssetError::Index(e.to_string())
}

/// Opens (or creates) the index. An index with another schema version is rebuilt.
pub fn open(path: &std::path::Path) -> Result<Connection, AssetError> {
    let conn = Connection::open(path).map_err(db)?;
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
        .map_err(db)?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db)?;
    if version != SCHEMA_VERSION {
        conn.execute_batch(
            "DROP TABLE IF EXISTS locations_fts; DROP TABLE IF EXISTS locations;
             DROP TABLE IF EXISTS assets; DROP TABLE IF EXISTS packs;",
        )
        .map_err(db)?;
        conn.execute_batch(SCHEMA).map_err(db)?;
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
            .map_err(db)?;
    }
    Ok(conn)
}

/// A hashed asset ready to be stored.
pub struct Row {
    pub hash: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub path: String,
    pub name: String,
    pub category: String,
    pub tags: Vec<String>,
    pub location: Location,
}

/// Replaces a pack's rows in one transaction. Returns the number of new hashes.
pub fn store_pack(
    conn: &mut Connection,
    pack: &PackInfo,
    kind: &str,
    rows: &[Row],
) -> Result<usize, AssetError> {
    let tx = conn.transaction().map_err(db)?;
    tx.execute(
        "DELETE FROM locations_fts WHERE rowid IN (SELECT rowid FROM locations WHERE pack = ?1)",
        [&pack.id],
    )
    .map_err(db)?;
    tx.execute("DELETE FROM locations WHERE pack = ?1", [&pack.id])
        .map_err(db)?;
    tx.execute(
        "INSERT INTO packs (id, name, version, author, kind, source) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET name = ?2, version = ?3, author = ?4, kind = ?5, source = ?6",
        params![pack.id, pack.name, pack.version, pack.author, kind, pack.source.to_string_lossy()],
    )
    .map_err(db)?;
    let mut new = 0;
    {
        let mut asset = tx
            .prepare("INSERT OR IGNORE INTO assets (hash, format, width, height) VALUES (?1, ?2, ?3, ?4)")
            .map_err(db)?;
        let mut location = tx
            .prepare(
                "INSERT INTO locations (pack, path, hash, name, category, tags, search, file, offset, size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )
            .map_err(db)?;
        for r in rows {
            new += asset
                .execute(params![r.hash, r.format, r.width, r.height])
                .map_err(db)?;
            let tags = r.tags.join("\n");
            let search = format!("{} {} {}", r.name, r.path, r.tags.join(" ")).to_lowercase();
            location
                .execute(params![
                    pack.id,
                    r.path,
                    r.hash,
                    r.name,
                    r.category,
                    tags,
                    search,
                    r.location.file.to_string_lossy(),
                    r.location.offset.map(|o| o as i64),
                    r.location.size as i64
                ])
                .map_err(db)?;
        }
    }
    tx.execute(
        "INSERT INTO locations_fts (rowid, search) SELECT rowid, search FROM locations WHERE pack = ?1",
        [&pack.id],
    )
    .map_err(db)?;
    tx.commit().map_err(db)?;
    Ok(new)
}

/// The stored version and source of pack `id`, if imported.
pub fn pack_version(conn: &Connection, id: &str) -> Result<Option<(String, String)>, AssetError> {
    conn.query_row(
        "SELECT version, source FROM packs WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(db)
}

pub fn packs(conn: &Connection) -> Result<Vec<PackInfo>, AssetError> {
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.name, p.version, p.author, p.source, COUNT(l.path)
             FROM packs p LEFT JOIN locations l ON l.pack = p.id GROUP BY p.id ORDER BY p.name",
        )
        .map_err(db)?;
    stmt.query_map([], |r| {
        Ok(PackInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            version: r.get(2)?,
            author: r.get(3)?,
            source: PathBuf::from(r.get::<_, String>(4)?),
            assets: r.get::<_, i64>(5)? as usize,
        })
    })
    .map_err(db)?
    .collect::<Result<_, _>>()
    .map_err(db)
}

/// `WHERE` clause and parameters for a query. Search words become quoted
/// prefix terms of one FTS5 query: `"oak"* AND "bar"*`.
fn filter(query: &AssetQuery) -> (String, Vec<String>) {
    let mut clauses = Vec::new();
    let mut values = Vec::new();
    let terms: Vec<String> = query
        .text
        .split_whitespace()
        .map(|w| format!("\"{}\"*", w.to_lowercase().replace('"', "\"\"")))
        .collect();
    if !terms.is_empty() {
        clauses.push(
            "l.rowid IN (SELECT rowid FROM locations_fts WHERE locations_fts MATCH ?)".to_string(),
        );
        values.push(terms.join(" AND "));
    }
    if let Some(category) = &query.category {
        clauses.push("l.category = ?".to_string());
        values.push(category.clone());
    }
    let clause = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    (clause, values)
}

fn summary(r: &rusqlite::Row) -> rusqlite::Result<AssetSummary> {
    let hash: String = r.get(0)?;
    let hash = ContentHash::parse(&hash).ok_or_else(|| {
        rusqlite::Error::InvalidColumnName(format!("invalid content hash {hash:?} in the index"))
    })?;
    Ok(AssetSummary {
        hash,
        name: r.get(1)?,
        category: r.get(2)?,
        pack: r.get(3)?,
        width: r.get(4)?,
        height: r.get(5)?,
        colorable: r
            .get::<_, String>(6)?
            .lines()
            .any(|t| t.eq_ignore_ascii_case(COLORABLE_TAG)),
    })
}

/// Dungeondraft's tag for assets with a recolorable red mask.
const COLORABLE_TAG: &str = "colorable";

const SUMMARY_COLUMNS: &str =
    "l.hash, MIN(l.name), l.category, l.pack, a.width, a.height, MAX(l.tags)";

/// Matching assets ordered by name, each hash once (under its
/// alphabetically first name). Streams rows in name order from the name
/// index and stops as soon as `offset + limit` distinct assets were seen, so
/// a first page is cheap and a full listing needs no grouping.
pub fn search(conn: &Connection, query: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
    let (clause, values) = filter(query);
    let sql = format!(
        "SELECT l.hash, l.name, l.category, l.pack, a.width, a.height, l.tags
         FROM locations l JOIN assets a ON a.hash = l.hash {clause} ORDER BY l.name, l.hash"
    );
    let mut stmt = conn.prepare(&sql).map_err(db)?;
    let params: Vec<&dyn ToSql> = values.iter().map(|v| v as &dyn ToSql).collect();
    let mut rows = stmt.query_map(params.as_slice(), summary).map_err(db)?;
    let wanted = query.offset.saturating_add(query.limit);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    while seen.len() < wanted {
        let Some(row) = rows.next() else { break };
        let asset = row.map_err(db)?;
        if seen.insert(asset.hash.clone()) && seen.len() > query.offset {
            out.push(asset);
        }
    }
    Ok(out)
}

pub fn count(conn: &Connection, query: &AssetQuery) -> Result<usize, AssetError> {
    let (clause, values) = filter(query);
    let sql = format!("SELECT COUNT(DISTINCT l.hash) FROM locations l {clause}");
    let params: Vec<&dyn ToSql> = values.iter().map(|v| v as &dyn ToSql).collect();
    conn.query_row(&sql, params.as_slice(), |r| r.get::<_, i64>(0))
        .map(|n| n as usize)
        .map_err(db)
}

pub fn asset(conn: &Connection, hash: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
    let sql = format!(
        "SELECT {SUMMARY_COLUMNS} FROM locations l JOIN assets a ON a.hash = l.hash WHERE l.hash = ?1 GROUP BY l.hash"
    );
    conn.query_row(&sql, [hash.as_str()], summary)
        .optional()
        .map_err(db)
}

/// Every place `hash` can be read from, with the owning pack id.
pub fn locations(
    conn: &Connection,
    hash: &ContentHash,
) -> Result<Vec<(String, Location)>, AssetError> {
    let mut stmt = conn
        .prepare("SELECT pack, file, offset, size FROM locations WHERE hash = ?1")
        .map_err(db)?;
    stmt.query_map([hash.as_str()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Location {
                file: PathBuf::from(r.get::<_, String>(1)?),
                offset: r.get::<_, Option<i64>>(2)?.map(|o| o as u64),
                size: r.get::<_, i64>(3)? as u64,
            },
        ))
    })
    .map_err(db)?
    .collect::<Result<_, _>>()
    .map_err(db)
}
