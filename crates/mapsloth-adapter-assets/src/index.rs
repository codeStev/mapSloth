//! The SQLite index (ADR-0023, ADR-0024).

use std::{collections::HashSet, path::PathBuf};

use mapsloth_application::ports::{
    AssetError, AssetFacets, AssetLocation, AssetQuery, AssetSummary, FacetCount, PackInfo, TagSet,
};
use mapsloth_domain::scene::ContentHash;
use rusqlite::{Connection, OptionalExtension, ToSql, params};

use crate::sources::{Location, TagSets};

/// Bumped when the schema changes incompatibly; older indexes are rebuilt.
const SCHEMA_VERSION: i64 = 4;

const SCHEMA: &str = "
CREATE TABLE packs (
    id      TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    version TEXT NOT NULL,
    author  TEXT NOT NULL,
    kind    TEXT NOT NULL,
    source  TEXT NOT NULL,
    -- 0 = tag sets not read yet (index migrated from schema 2).
    tag_sets_read INTEGER NOT NULL DEFAULT 1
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
";

/// Full-text search, rowid = locations.rowid: the name apart from path and
/// tags, so name matches rank first (schema 4).
const SEARCH_TABLE: &str = "CREATE VIRTUAL TABLE locations_fts USING fts5(name, rest);";

/// Fills the search table for the locations matching `{where}`.
const FILL_SEARCH: &str = "INSERT INTO locations_fts (rowid, name, rest)
     SELECT rowid, lower(name), lower(path || ' ' || replace(tags, char(10), ' '))
     FROM locations";

/// How much a match in the name counts against one in path or tags.
const NAME_WEIGHT: f64 = 10.0;

/// Tables added in schema 3: tags per location, and Dungeondraft tag sets.
const TAG_TABLES: &str = "
CREATE TABLE asset_tags (
    pack TEXT NOT NULL,
    path TEXT NOT NULL,
    tag  TEXT NOT NULL,
    PRIMARY KEY (pack, path, tag)
);
CREATE INDEX asset_tags_tag ON asset_tags(tag);
CREATE TABLE tag_sets (
    pack TEXT NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    tag  TEXT NOT NULL,
    PRIMARY KEY (pack, name, tag)
);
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
    if version == 2 {
        migrate_from_2(&conn)?;
    }
    if (2..SCHEMA_VERSION).contains(&version) {
        migrate_search_table(&conn)?;
    } else if version != SCHEMA_VERSION {
        conn.execute_batch(
            "DROP TABLE IF EXISTS locations_fts; DROP TABLE IF EXISTS locations;
             DROP TABLE IF EXISTS assets; DROP TABLE IF EXISTS packs;
             DROP TABLE IF EXISTS asset_tags; DROP TABLE IF EXISTS tag_sets;",
        )
        .map_err(db)?;
        conn.execute_batch(SCHEMA).map_err(db)?;
        conn.execute_batch(SEARCH_TABLE).map_err(db)?;
        conn.execute_batch(TAG_TABLES).map_err(db)?;
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
            .map_err(db)?;
    }
    Ok(conn)
}

/// Schema 2 → 3: adds the tag tables, filled from the stored tag lists.
/// Tag sets aren't in schema 2; [`packs_missing_tag_sets`] lists the packs
/// to read them from.
fn migrate_from_2(conn: &Connection) -> Result<(), AssetError> {
    conn.execute_batch(&format!(
        "BEGIN;
         {TAG_TABLES}
         ALTER TABLE packs ADD COLUMN tag_sets_read INTEGER NOT NULL DEFAULT 0;
         UPDATE packs SET tag_sets_read = 1 WHERE kind <> 'dungeondraft';"
    ))
    .map_err(db)?;
    {
        let mut select = conn
            .prepare("SELECT pack, path, tags FROM locations WHERE tags <> ''")
            .map_err(db)?;
        let mut insert = conn
            .prepare("INSERT OR IGNORE INTO asset_tags (pack, path, tag) VALUES (?1, ?2, ?3)")
            .map_err(db)?;
        let rows = select
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(db)?;
        for row in rows {
            let (pack, path, tags) = row.map_err(db)?;
            for tag in tags.lines() {
                insert.execute(params![pack, path, tag]).map_err(db)?;
            }
        }
    }
    conn.execute_batch("PRAGMA user_version = 3; COMMIT;")
        .map_err(db)
}

/// Schema 3 → 4: the search table gets the name as a column of its own
/// (for ranking), rebuilt from the locations; no re-import needed.
fn migrate_search_table(conn: &Connection) -> Result<(), AssetError> {
    conn.execute_batch(&format!(
        "BEGIN;
         DROP TABLE IF EXISTS locations_fts;
         {SEARCH_TABLE}
         {FILL_SEARCH};
         PRAGMA user_version = {SCHEMA_VERSION};
         COMMIT;"
    ))
    .map_err(db)
}

/// Dungeondraft packs whose tag sets haven't been read yet: (id, source).
pub fn packs_missing_tag_sets(conn: &Connection) -> Result<Vec<(String, String)>, AssetError> {
    let mut stmt = conn
        .prepare("SELECT id, source FROM packs WHERE tag_sets_read = 0")
        .map_err(db)?;
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(db)?
        .collect::<Result<_, _>>()
        .map_err(db)
}

/// Stores pack `id`'s tag sets (replacing any) and marks them read.
pub fn store_tag_sets(conn: &mut Connection, id: &str, sets: &TagSets) -> Result<(), AssetError> {
    let tx = conn.transaction().map_err(db)?;
    write_tag_sets(&tx, id, sets)?;
    tx.execute("UPDATE packs SET tag_sets_read = 1 WHERE id = ?1", [id])
        .map_err(db)?;
    tx.commit().map_err(db)
}

fn write_tag_sets(conn: &Connection, id: &str, sets: &TagSets) -> Result<(), AssetError> {
    conn.execute("DELETE FROM tag_sets WHERE pack = ?1", [id])
        .map_err(db)?;
    let mut insert = conn
        .prepare("INSERT OR IGNORE INTO tag_sets (pack, name, tag) VALUES (?1, ?2, ?3)")
        .map_err(db)?;
    for (name, tags) in sets {
        for tag in tags {
            insert.execute(params![id, name, tag]).map_err(db)?;
        }
    }
    Ok(())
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
    tag_sets: &TagSets,
) -> Result<usize, AssetError> {
    let tx = conn.transaction().map_err(db)?;
    tx.execute(
        "DELETE FROM locations_fts WHERE rowid IN (SELECT rowid FROM locations WHERE pack = ?1)",
        [&pack.id],
    )
    .map_err(db)?;
    tx.execute("DELETE FROM locations WHERE pack = ?1", [&pack.id])
        .map_err(db)?;
    tx.execute("DELETE FROM asset_tags WHERE pack = ?1", [&pack.id])
        .map_err(db)?;
    tx.execute(
        "INSERT INTO packs (id, name, version, author, kind, source) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET name = ?2, version = ?3, author = ?4, kind = ?5, source = ?6,
             tag_sets_read = 1",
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
        let mut tag = tx
            .prepare("INSERT OR IGNORE INTO asset_tags (pack, path, tag) VALUES (?1, ?2, ?3)")
            .map_err(db)?;
        for r in rows {
            for t in &r.tags {
                tag.execute(params![pack.id, r.path, t]).map_err(db)?;
            }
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
    tx.execute(&format!("{FILL_SEARCH} WHERE pack = ?1"), [&pack.id])
        .map_err(db)?;
    write_tag_sets(&tx, &pack.id, tag_sets)?;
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

/// The search words as one FTS5 query of quoted prefix terms:
/// `"oak"* AND "bar"*`; `None` without words.
fn match_terms(query: &AssetQuery) -> Option<String> {
    let terms: Vec<String> = query
        .text
        .split_whitespace()
        .map(|w| format!("\"{}\"*", w.to_lowercase().replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" AND "))
}

/// Conditions on `l` (locations) other than the search words, with their
/// parameters.
fn conditions(query: &AssetQuery) -> (Vec<String>, Vec<String>) {
    let mut clauses = Vec::new();
    let mut values = Vec::new();
    if let Some(category) = &query.category {
        clauses.push("l.category = ?".to_string());
        values.push(category.clone());
    }
    if let Some(pack) = &query.pack {
        clauses.push("l.pack = ?".to_string());
        values.push(pack.clone());
    }
    if !query.tags.is_empty() {
        // A value is a tag or a tag set's name (all of the set's tags, from
        // any pack, as the facets count them).
        let marks = vec!["?"; query.tags.len()].join(", ");
        clauses.push(format!(
            "EXISTS (SELECT 1 FROM asset_tags t WHERE t.pack = l.pack AND t.path = l.path \
             AND (t.tag IN ({marks}) OR t.tag IN (SELECT s.tag FROM tag_sets s WHERE s.name IN ({marks}))))"
        ));
        values.extend(query.tags.iter().cloned());
        values.extend(query.tags.iter().cloned());
    }
    (clauses, values)
}

/// `WHERE` clause and parameters for a query, search words included.
fn filter(query: &AssetQuery) -> (String, Vec<String>) {
    let (mut clauses, mut values) = conditions(query);
    if let Some(terms) = match_terms(query) {
        clauses.insert(
            0,
            "l.rowid IN (SELECT rowid FROM locations_fts WHERE locations_fts MATCH ?)".to_string(),
        );
        values.insert(0, terms);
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
    let tags: String = r.get(6)?;
    let path: String = r.get(7)?;
    Ok(AssetSummary {
        hash,
        name: r.get(1)?,
        category: r.get(2)?,
        pack: r.get(3)?,
        width: r.get(4)?,
        height: r.get(5)?,
        colorable: tags.lines().any(|t| t.eq_ignore_ascii_case(COLORABLE_TAG)),
        wall_mounted: tags.lines().any(is_wall_mounted_tag),
        tintable: is_tintable_path(&path),
    })
}

/// Words in tag names of assets that hang on walls, e.g. Forgotten
/// Adventures' "[FA] Lights - Interior Wall" or "[FA] Torches and Sconces".
const WALL_MOUNTED_WORDS: [&str; 7] = [
    "interior wall",
    "wall decoration",
    "wall head",
    "wall mounted",
    "wall-mounted",
    "wall hanging",
    "sconce",
];

fn is_wall_mounted_tag(tag: &str) -> bool {
    let tag = tag.to_lowercase();
    WALL_MOUNTED_WORDS.iter().any(|w| tag.contains(w))
}

/// Dungeondraft marks textures to be tinted by a `colorable` folder, e.g.
/// `textures/patterns/colorable/Acid_A_Colorable.webp` (no tag).
fn is_tintable_path(path: &str) -> bool {
    path.to_lowercase()
        .split('/')
        .any(|part| part == "colorable")
}

/// Dungeondraft's tag for assets with a recolorable red mask.
const COLORABLE_TAG: &str = "colorable";

const SUMMARY_COLUMNS: &str =
    "l.hash, MIN(l.name), l.category, l.pack, a.width, a.height, MAX(l.tags), MIN(l.path)";

/// Matching assets, each hash once: with search words the most relevant
/// first (FTS5's bm25, matches in the name weighing [`NAME_WEIGHT`] times
/// more than in path or tags, shorter names first among equals), without
/// them (or with a single letter) by name. Streams rows in that order and stops as soon as
/// `offset + limit` distinct assets were seen, so a first page is cheap.
pub fn search(conn: &Connection, query: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
    let columns = "l.hash, l.name, l.category, l.pack, a.width, a.height, l.tags, l.path";
    // A single letter matches most of a library and says nothing about
    // relevance: it stays in (cheap) name order.
    let ranked = query.text.trim().chars().count() > 1;
    let (sql, values) = match match_terms(query).filter(|_| ranked) {
        Some(terms) => {
            let (clauses, mut values) = conditions(query);
            values.insert(0, terms);
            let more: String = clauses.iter().map(|c| format!(" AND {c}")).collect();
            let sql = format!(
                "SELECT {columns}
                 FROM locations_fts f JOIN locations l ON l.rowid = f.rowid
                 JOIN assets a ON a.hash = l.hash
                 WHERE locations_fts MATCH ?{more}
                 ORDER BY bm25(locations_fts, {NAME_WEIGHT}, 1.0), length(l.name), l.name, l.hash"
            );
            (sql, values)
        }
        None => {
            let (clause, values) = filter(query);
            let sql = format!(
                "SELECT {columns}
                 FROM locations l JOIN assets a ON a.hash = l.hash {clause} ORDER BY l.name, l.hash"
            );
            (sql, values)
        }
    };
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

/// The image called `<name>_end` beside `hash`, in a pack that has one.
pub fn wall_end(conn: &Connection, hash: &ContentHash) -> Result<Option<ContentHash>, AssetError> {
    let mut stmt = conn
        .prepare_cached("SELECT pack, path FROM locations WHERE hash = ?1 ORDER BY pack, path")
        .map_err(db)?;
    let places = stmt
        .query_map([hash.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(db)?
        .collect::<Result<Vec<(String, String)>, _>>()
        .map_err(db)?;
    for (pack, path) in places {
        if let Some((stem, extension)) = path.rsplit_once('.')
            && let Some(end) = find(conn, &pack, &format!("{stem}_end.{extension}"))?
        {
            return Ok(Some(end));
        }
    }
    Ok(None)
}

/// The hash at `path` in `pack`; else one whose path differs only in the
/// image extension.
pub fn find(conn: &Connection, pack: &str, path: &str) -> Result<Option<ContentHash>, AssetError> {
    let exact: Option<String> = conn
        .query_row(
            "SELECT hash FROM locations WHERE pack = ?1 AND path = ?2",
            [pack, path],
            |r| r.get(0),
        )
        .optional()
        .map_err(db)?;
    let hash = match exact {
        Some(h) => Some(h),
        None => {
            let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
            let mut stmt = conn
                .prepare(
                    "SELECT hash, path FROM locations WHERE pack = ?1 AND path >= ?2 AND path < ?3",
                )
                .map_err(db)?;
            let lower = format!("{stem}.");
            let upper = format!("{stem}/");
            let rows = stmt
                .query_map([pack, lower.as_str(), upper.as_str()], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(db)?;
            let mut found = None;
            for row in rows {
                let (hash, p) = row.map_err(db)?;
                // Same name, another extension (no further dots).
                if !p[lower.len()..].contains(['.', '/']) {
                    found = Some(hash);
                    break;
                }
            }
            found
        }
    };
    Ok(hash.and_then(|h| ContentHash::parse(&h)))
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

/// Where `hash` is stored, per pack: the pack's name, the file and, for a
/// pack file, the asset's path in it. Paths are made absolute where the
/// file still exists.
pub fn file_locations(
    conn: &Connection,
    hash: &ContentHash,
) -> Result<Vec<AssetLocation>, AssetError> {
    let mut stmt = conn
        .prepare(
            "SELECT l.pack, p.name, l.file, l.path, l.offset FROM locations l \
             JOIN packs p ON p.id = l.pack WHERE l.hash = ?1 ORDER BY p.name, l.path",
        )
        .map_err(db)?;
    stmt.query_map([hash.as_str()], |r| {
        let file = PathBuf::from(r.get::<_, String>(2)?);
        Ok(AssetLocation {
            pack: r.get(0)?,
            pack_name: r.get(1)?,
            file: std::fs::canonicalize(&file).unwrap_or(file),
            inside: r
                .get::<_, Option<i64>>(4)?
                .map(|_| r.get::<_, String>(3))
                .transpose()?,
        })
    })
    .map_err(db)?
    .collect::<Result<_, _>>()
    .map_err(db)
}

/// Runs a `(value, label, count)` grouping query.
fn grouped(conn: &Connection, sql: &str, values: &[String]) -> Result<Vec<FacetCount>, AssetError> {
    let mut stmt = conn.prepare(sql).map_err(db)?;
    let params: Vec<&dyn ToSql> = values.iter().map(|v| v as &dyn ToSql).collect();
    stmt.query_map(params.as_slice(), |r| {
        Ok(FacetCount {
            value: r.get(0)?,
            label: r.get(1)?,
            count: r.get::<_, i64>(2)? as usize,
        })
    })
    .map_err(db)?
    .collect::<Result<_, _>>()
    .map_err(db)
}

/// Category, pack, tag-set and tag counts under `query`; each dimension
/// ignores its own filter.
pub fn facets(conn: &Connection, query: &AssetQuery) -> Result<AssetFacets, AssetError> {
    let (clause, values) = filter(&AssetQuery {
        category: None,
        ..query.clone()
    });
    let categories = grouped(
        conn,
        &format!(
            "SELECT l.category, l.category, COUNT(DISTINCT l.hash) FROM locations l {clause}
             GROUP BY l.category ORDER BY l.category"
        ),
        &values,
    )?;
    let (clause, values) = filter(&AssetQuery {
        pack: None,
        ..query.clone()
    });
    let packs = grouped(
        conn,
        &format!(
            "SELECT l.pack, p.name, COUNT(DISTINCT l.hash) FROM locations l JOIN packs p ON p.id = l.pack
             {clause} GROUP BY l.pack ORDER BY p.name"
        ),
        &values,
    )?;
    let (clause, values) = filter(&AssetQuery {
        tags: Vec::new(),
        ..query.clone()
    });
    let tags = grouped(
        conn,
        &format!(
            "SELECT t.tag, t.tag, COUNT(DISTINCT l.hash)
             FROM locations l JOIN asset_tags t ON t.pack = l.pack AND t.path = l.path
             {clause} GROUP BY t.tag ORDER BY t.tag"
        ),
        &values,
    )?;
    let set_counts = grouped(
        conn,
        &format!(
            "SELECT s.name, s.name, COUNT(DISTINCT l.hash)
             FROM locations l JOIN asset_tags t ON t.pack = l.pack AND t.path = l.path
             JOIN (SELECT DISTINCT name, tag FROM tag_sets) s ON s.tag = t.tag
             {clause} GROUP BY s.name ORDER BY s.name"
        ),
        &values,
    )?;
    let mut members: TagSets = TagSets::new();
    {
        let mut stmt = conn
            .prepare("SELECT DISTINCT name, tag FROM tag_sets")
            .map_err(db)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(db)?;
        for row in rows {
            let (name, tag) = row.map_err(db)?;
            members.entry(name).or_default().push(tag);
        }
    }
    let tag_sets = set_counts
        .into_iter()
        .map(|set| {
            let names = members.get(&set.value).cloned().unwrap_or_default();
            TagSet {
                tags: tags
                    .iter()
                    .filter(|t| names.contains(&t.value))
                    .cloned()
                    .collect(),
                name: set.value,
                count: set.count,
            }
        })
        .collect();
    Ok(AssetFacets {
        categories,
        packs,
        tag_sets,
        tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorable_folders_mark_textures_to_tint() {
        assert!(is_tintable_path(
            "textures/patterns/colorable/Acid_A_Colorable.webp"
        ));
        assert!(is_tintable_path("textures/terrain/Colorable/Moss.png"));
        assert!(
            !is_tintable_path("textures/objects/Colorable_Crate.png"),
            "only folders count"
        );
    }

    #[test]
    fn wall_mounted_tags_are_recognized() {
        for tag in [
            "[FA] Lights - Interior Wall",
            "[FA] Torches and Sconces",
            "[FA] Fountains - Wall Decorations",
            "Wall Mounted",
        ] {
            assert!(is_wall_mounted_tag(tag), "{tag}");
        }
        for tag in [
            "[FA] Walls Stone",
            "[FA] Basin Walls",
            "Colorable",
            "[FA] Rugs",
        ] {
            assert!(!is_wall_mounted_tag(tag), "{tag}");
        }
    }
}
