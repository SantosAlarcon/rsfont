//! SQLite catalog adapter.
//!
//! The catalog is a rebuildable cache of font metadata plus a small install
//! ledger. Font files on disk remain the source of truth: deleting the
//! database and rescanning produces the same indexed data.

use std::path::{Path, PathBuf};

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use rsfont_core::{
    Axis, CatalogError, CatalogStats, CatalogStore, ContentHash, FaceMetadata, FaceNames,
    FileFingerprint, FontFormat, FontQuery, FontStyle, IndexedFace, InstallRecord, InstallTarget,
    NamedInstance, ScanSource, ScannedFile,
};

const SCHEMA_VERSION: i64 = 1;

const SCHEMA_V1: &str = r"
CREATE TABLE files (
    id            INTEGER PRIMARY KEY,
    path          TEXT NOT NULL UNIQUE,
    format        TEXT NOT NULL,
    size          INTEGER NOT NULL,
    modified_unix INTEGER NOT NULL,
    content_hash  BLOB NOT NULL,
    source        TEXT NOT NULL
);

CREATE TABLE faces (
    id              INTEGER PRIMARY KEY,
    file_id         INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    face_index      INTEGER NOT NULL,
    family          TEXT NOT NULL,
    subfamily       TEXT NOT NULL,
    full_name       TEXT NOT NULL,
    postscript_name TEXT,
    weight          INTEGER NOT NULL,
    stretch         INTEGER NOT NULL,
    style           TEXT NOT NULL,
    is_variable     INTEGER NOT NULL,
    UNIQUE (file_id, face_index)
);

CREATE TABLE axes (
    face_id       INTEGER NOT NULL REFERENCES faces(id) ON DELETE CASCADE,
    ordinal       INTEGER NOT NULL,
    tag           TEXT NOT NULL,
    min_value     REAL NOT NULL,
    default_value REAL NOT NULL,
    max_value     REAL NOT NULL,
    PRIMARY KEY (face_id, ordinal)
);

CREATE TABLE named_instances (
    id      INTEGER PRIMARY KEY,
    face_id INTEGER NOT NULL REFERENCES faces(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    name    TEXT NOT NULL
);

CREATE TABLE instance_coordinates (
    instance_id INTEGER NOT NULL REFERENCES named_instances(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    tag         TEXT NOT NULL,
    value       REAL NOT NULL,
    PRIMARY KEY (instance_id, ordinal)
);

CREATE TABLE installs (
    id               INTEGER PRIMARY KEY,
    installed_path   TEXT NOT NULL UNIQUE,
    content_hash     BLOB NOT NULL,
    target           TEXT NOT NULL,
    source_path      TEXT NOT NULL,
    family           TEXT NOT NULL,
    full_name        TEXT NOT NULL,
    installed_at_unix INTEGER NOT NULL
);

CREATE INDEX idx_faces_file ON faces(file_id);
CREATE INDEX idx_faces_family ON faces(family);
CREATE INDEX idx_installs_hash ON installs(content_hash);
";

/// SQLite-backed implementation of [`CatalogStore`].
pub struct SqliteCatalog {
    connection: Connection,
}

impl SqliteCatalog {
    /// Opens (or creates) the catalog database at `path`.
    pub fn open(path: &Path) -> Result<Self, CatalogError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                CatalogError(format!("could not create data directory: {error}"))
            })?;
        }
        let connection = Connection::open(path).map_err(|error| map_sqlite(&error))?;
        Self::from_connection(connection)
    }

    /// Opens a private in-memory catalog.
    pub fn open_in_memory() -> Result<Self, CatalogError> {
        let connection = Connection::open_in_memory().map_err(|error| map_sqlite(&error))?;
        Self::from_connection(connection)
    }

    fn from_connection(connection: Connection) -> Result<Self, CatalogError> {
        connection
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
            .map_err(|error| map_sqlite(&error))?;
        let mut catalog = Self { connection };
        catalog.migrate()?;
        Ok(catalog)
    }

    fn migrate(&mut self) -> Result<(), CatalogError> {
        let version: i64 = self
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|error| map_sqlite(&error))?;
        if version == 0 {
            self.connection
                .execute_batch(SCHEMA_V1)
                .map_err(|error| map_sqlite(&error))?;
            self.connection
                .pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(|error| map_sqlite(&error))?;
        } else if version > SCHEMA_VERSION {
            return Err(CatalogError(format!(
                "catalog schema version {version} is newer than supported version {SCHEMA_VERSION}"
            )));
        }
        Ok(())
    }

    fn load_axes(connection: &Connection, face_id: i64) -> Result<Vec<Axis>, CatalogError> {
        let mut statement = connection
            .prepare(
                "SELECT tag, min_value, default_value, max_value
                 FROM axes WHERE face_id = ?1 ORDER BY ordinal",
            )
            .map_err(|error| map_sqlite(&error))?;
        let rows = statement
            .query_map(params![face_id], |row| {
                Ok(Axis {
                    tag: row.get(0)?,
                    min_value: row.get(1)?,
                    default_value: row.get(2)?,
                    max_value: row.get(3)?,
                })
            })
            .map_err(|error| map_sqlite(&error))?;
        columns(rows)
    }

    fn load_instances(
        connection: &Connection,
        face_id: i64,
    ) -> Result<Vec<NamedInstance>, CatalogError> {
        let mut statement = connection
            .prepare("SELECT id, name FROM named_instances WHERE face_id = ?1 ORDER BY ordinal")
            .map_err(|error| map_sqlite(&error))?;
        let rows = statement
            .query_map(params![face_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|error| map_sqlite(&error))?;
        let instances = columns(rows)?;

        let mut result = Vec::with_capacity(instances.len());
        let mut coordinate_statement = connection
            .prepare(
                "SELECT tag, value FROM instance_coordinates
                 WHERE instance_id = ?1 ORDER BY ordinal",
            )
            .map_err(|error| map_sqlite(&error))?;
        for (instance_id, name) in instances {
            let rows = coordinate_statement
                .query_map(params![instance_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, f32>(1)?))
                })
                .map_err(|error| map_sqlite(&error))?;
            result.push(NamedInstance {
                name,
                coordinates: columns(rows)?,
            });
        }
        Ok(result)
    }
}

fn columns<T, F>(rows: rusqlite::MappedRows<'_, F>) -> Result<Vec<T>, CatalogError>
where
    F: FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
{
    let mut values = Vec::new();
    for row in rows {
        values.push(row.map_err(|error| map_sqlite(&error))?);
    }
    Ok(values)
}

fn map_sqlite(error: &rusqlite::Error) -> CatalogError {
    CatalogError(error.to_string())
}

fn path_to_db(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn path_from_db(value: String) -> PathBuf {
    PathBuf::from(value)
}

fn hash_to_blob(hash: &ContentHash) -> Vec<u8> {
    hash.as_bytes().to_vec()
}

fn hash_from_blob(bytes: Vec<u8>) -> Result<ContentHash, CatalogError> {
    let array: [u8; 32] = bytes
        .try_into()
        .map_err(|_| CatalogError("corrupt content hash in catalog".to_string()))?;
    Ok(ContentHash::from_bytes(array))
}

fn parse_format(value: &str) -> Result<FontFormat, CatalogError> {
    FontFormat::parse(value)
        .ok_or_else(|| CatalogError(format!("unknown font format in catalog: {value}")))
}

fn parse_source(value: &str) -> Result<ScanSource, CatalogError> {
    ScanSource::parse(value)
        .ok_or_else(|| CatalogError(format!("unknown scan source in catalog: {value}")))
}

fn parse_style(value: &str) -> Result<FontStyle, CatalogError> {
    FontStyle::parse(value)
        .ok_or_else(|| CatalogError(format!("unknown font style in catalog: {value}")))
}

fn parse_target(value: &str) -> Result<InstallTarget, CatalogError> {
    InstallTarget::parse(value)
        .ok_or_else(|| CatalogError(format!("unknown install target in catalog: {value}")))
}

fn escape_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(character);
            }
            other => escaped.push(other),
        }
    }
    escaped
}

fn insert_faces(
    transaction: &rusqlite::Transaction<'_>,
    file_id: i64,
    file: &ScannedFile,
) -> Result<(), CatalogError> {
    for face in &file.faces {
        transaction
            .execute(
                "INSERT INTO faces
                    (file_id, face_index, family, subfamily, full_name, postscript_name,
                     weight, stretch, style, is_variable)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    file_id,
                    i64::from(face.face_index),
                    face.metadata.names.family,
                    face.metadata.names.subfamily,
                    face.metadata.names.full_name,
                    face.metadata.names.postscript_name,
                    i64::from(face.metadata.weight),
                    i64::from(face.metadata.stretch),
                    face.metadata.style.as_str(),
                    i64::from(face.metadata.is_variable)
                ],
            )
            .map_err(|error| map_sqlite(&error))?;
        let face_id = transaction.last_insert_rowid();

        for (ordinal, axis) in face.metadata.axes.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO axes (face_id, ordinal, tag, min_value, default_value, max_value)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        face_id,
                        i64::try_from(ordinal).unwrap_or(i64::MAX),
                        axis.tag,
                        axis.min_value,
                        axis.default_value,
                        axis.max_value
                    ],
                )
                .map_err(|error| map_sqlite(&error))?;
        }

        for (ordinal, instance) in face.metadata.named_instances.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO named_instances (face_id, ordinal, name) VALUES (?1, ?2, ?3)",
                    params![
                        face_id,
                        i64::try_from(ordinal).unwrap_or(i64::MAX),
                        instance.name
                    ],
                )
                .map_err(|error| map_sqlite(&error))?;
            let instance_id = transaction.last_insert_rowid();
            for (coordinate_ordinal, (tag, value)) in instance.coordinates.iter().enumerate() {
                transaction
                    .execute(
                        "INSERT INTO instance_coordinates (instance_id, ordinal, tag, value)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![
                            instance_id,
                            i64::try_from(coordinate_ordinal).unwrap_or(i64::MAX),
                            tag,
                            value
                        ],
                    )
                    .map_err(|error| map_sqlite(&error))?;
            }
        }
    }
    Ok(())
}

impl CatalogStore for SqliteCatalog {
    fn upsert_file(&mut self, file: &ScannedFile) -> Result<i64, CatalogError> {
        let path = path_to_db(&file.path);
        let hash = hash_to_blob(&file.content_hash);
        let transaction = self
            .connection
            .transaction()
            .map_err(|error| map_sqlite(&error))?;

        let existing: Option<i64> = transaction
            .query_row(
                "SELECT id FROM files WHERE path = ?1",
                params![path],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sqlite(&error))?;

        let file_id = if let Some(id) = existing {
            transaction
                .execute("DELETE FROM faces WHERE file_id = ?1", params![id])
                .map_err(|error| map_sqlite(&error))?;
            transaction
                .execute(
                    "UPDATE files
                     SET format = ?1, size = ?2, modified_unix = ?3, content_hash = ?4, source = ?5
                     WHERE id = ?6",
                    params![
                        file.format.as_str(),
                        i64::try_from(file.size).unwrap_or(i64::MAX),
                        file.modified_unix,
                        hash,
                        file.source.as_str(),
                        id
                    ],
                )
                .map_err(|error| map_sqlite(&error))?;
            id
        } else {
            transaction
                .execute(
                    "INSERT INTO files (path, format, size, modified_unix, content_hash, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        path,
                        file.format.as_str(),
                        i64::try_from(file.size).unwrap_or(i64::MAX),
                        file.modified_unix,
                        hash,
                        file.source.as_str()
                    ],
                )
                .map_err(|error| map_sqlite(&error))?;
            transaction.last_insert_rowid()
        };

        insert_faces(&transaction, file_id, file)?;

        transaction.commit().map_err(|error| map_sqlite(&error))?;
        Ok(file_id)
    }

    fn remove_file(&mut self, path: &Path) -> Result<bool, CatalogError> {
        let path = path_to_db(path);
        let affected = self
            .connection
            .execute("DELETE FROM files WHERE path = ?1", params![path])
            .map_err(|error| map_sqlite(&error))?;
        Ok(affected > 0)
    }

    fn fingerprints(&self) -> Result<Vec<FileFingerprint>, CatalogError> {
        let mut statement = self
            .connection
            .prepare("SELECT path, size, modified_unix FROM files")
            .map_err(|error| map_sqlite(&error))?;
        let rows = statement
            .query_map([], |row| {
                Ok(FileFingerprint {
                    path: path_from_db(row.get(0)?),
                    size: row.get::<_, i64>(1)?.cast_unsigned(),
                    modified_unix: row.get(2)?,
                })
            })
            .map_err(|error| map_sqlite(&error))?;
        columns(rows)
    }

    fn list_faces(&self, query: &FontQuery) -> Result<Vec<IndexedFace>, CatalogError> {
        let text_pattern = query
            .text
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| format!("%{}%", escape_like(&text.to_lowercase())));
        let format_filter = query.format.map(FontFormat::as_str);
        let variable_only = i64::from(query.variable_only);

        let mut statement = self
            .connection
            .prepare(
                "SELECT f.id, f.file_id, fl.path, fl.format, f.face_index, fl.content_hash,
                        fl.source, f.family, f.subfamily, f.full_name, f.postscript_name,
                        f.weight, f.stretch, f.style, f.is_variable
                 FROM faces f
                 JOIN files fl ON fl.id = f.file_id
                 WHERE (?1 IS NULL
                        OR lower(f.family) LIKE ?1 ESCAPE '\\'
                        OR lower(f.subfamily) LIKE ?1 ESCAPE '\\'
                        OR lower(f.full_name) LIKE ?1 ESCAPE '\\'
                        OR lower(f.postscript_name) LIKE ?1 ESCAPE '\\')
                   AND (?2 IS NULL OR fl.format = ?2)
                   AND (?3 = 0 OR f.is_variable = 1)
                 ORDER BY f.family COLLATE NOCASE, f.subfamily COLLATE NOCASE,
                          f.full_name COLLATE NOCASE",
            )
            .map_err(|error| map_sqlite(&error))?;

        let rows = statement
            .query_map(params![text_pattern, format_filter, variable_only], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, Vec<u8>>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, i64>(11)?,
                    row.get::<_, i64>(12)?,
                    row.get::<_, String>(13)?,
                    row.get::<_, i64>(14)?,
                ))
            })
            .map_err(|error| map_sqlite(&error))?;
        let raw = columns(rows)?;

        let mut faces = Vec::with_capacity(raw.len());
        for (
            id,
            file_id,
            path,
            format,
            face_index,
            content_hash,
            source,
            family,
            subfamily,
            full_name,
            postscript_name,
            weight,
            stretch,
            style,
            is_variable,
        ) in raw
        {
            faces.push(IndexedFace {
                id,
                file_id,
                path: path_from_db(path),
                format: parse_format(&format)?,
                face_index: u32::try_from(face_index).unwrap_or(0),
                content_hash: hash_from_blob(content_hash)?,
                source: parse_source(&source)?,
                metadata: FaceMetadata {
                    names: FaceNames {
                        family,
                        subfamily,
                        full_name,
                        postscript_name,
                    },
                    weight: u16::try_from(weight).unwrap_or(400),
                    stretch: u16::try_from(stretch).unwrap_or(100),
                    style: parse_style(&style)?,
                    is_variable: is_variable != 0,
                    axes: Self::load_axes(&self.connection, id)?,
                    named_instances: Self::load_instances(&self.connection, id)?,
                },
            });
        }
        Ok(faces)
    }

    fn record_install(&mut self, record: &InstallRecord) -> Result<(), CatalogError> {
        self.connection
            .execute(
                "INSERT INTO installs
                    (installed_path, content_hash, target, source_path, family, full_name,
                     installed_at_unix)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(installed_path) DO UPDATE SET
                    content_hash = excluded.content_hash,
                    target = excluded.target,
                    source_path = excluded.source_path,
                    family = excluded.family,
                    full_name = excluded.full_name,
                    installed_at_unix = excluded.installed_at_unix",
                params![
                    path_to_db(&record.installed_path),
                    hash_to_blob(&record.content_hash),
                    record.target.as_str(),
                    path_to_db(&record.source_path),
                    record.family,
                    record.full_name,
                    record.installed_at_unix
                ],
            )
            .map_err(|error| map_sqlite(&error))?;
        Ok(())
    }

    fn remove_install(
        &mut self,
        installed_path: &Path,
    ) -> Result<Option<InstallRecord>, CatalogError> {
        let path = path_to_db(installed_path);
        let existing = self
            .connection
            .query_row(
                "SELECT installed_path, content_hash, target, source_path, family, full_name,
                        installed_at_unix
                 FROM installs WHERE installed_path = ?1",
                params![path],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, i64>(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| map_sqlite(&error))?;

        let Some((
            installed_path,
            content_hash,
            target,
            source_path,
            family,
            full_name,
            installed_at_unix,
        )) = existing
        else {
            return Ok(None);
        };

        self.connection
            .execute(
                "DELETE FROM installs WHERE installed_path = ?1",
                params![path],
            )
            .map_err(|error| map_sqlite(&error))?;

        Ok(Some(InstallRecord {
            installed_path: path_from_db(installed_path),
            content_hash: hash_from_blob(content_hash)?,
            target: parse_target(&target)?,
            source_path: path_from_db(source_path),
            family,
            full_name,
            installed_at_unix,
        }))
    }

    fn list_installs(&self) -> Result<Vec<InstallRecord>, CatalogError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT installed_path, content_hash, target, source_path, family, full_name,
                        installed_at_unix
                 FROM installs
                 ORDER BY family COLLATE NOCASE, full_name COLLATE NOCASE",
            )
            .map_err(|error| map_sqlite(&error))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            })
            .map_err(|error| map_sqlite(&error))?;
        let raw = columns(rows)?;

        let mut installs = Vec::with_capacity(raw.len());
        for (
            installed_path,
            content_hash,
            target,
            source_path,
            family,
            full_name,
            installed_at_unix,
        ) in raw
        {
            installs.push(InstallRecord {
                installed_path: path_from_db(installed_path),
                content_hash: hash_from_blob(content_hash)?,
                target: parse_target(&target)?,
                source_path: path_from_db(source_path),
                family,
                full_name,
                installed_at_unix,
            });
        }
        Ok(installs)
    }

    fn stats(&self) -> Result<CatalogStats, CatalogError> {
        let files = count(&self.connection, "files")?;
        let faces = count(&self.connection, "faces")?;
        let installs = count(&self.connection, "installs")?;
        Ok(CatalogStats {
            files,
            faces,
            installs,
        })
    }
}

fn count(connection: &Connection, table: &str) -> Result<u64, CatalogError> {
    let sql = format!("SELECT COUNT(*) FROM {table}");
    let value: i64 = connection
        .query_row(&sql, [], |row| row.get(0))
        .map_err(|error| map_sqlite(&error))?;
    Ok(value.cast_unsigned())
}

// Silence unused-import warnings when the sqlite error carries a type.
const _: Option<Type> = None;

#[cfg(test)]
mod tests {
    use super::*;
    use rsfont_core::{FaceMetadata, FaceNames, ScannedFace};

    fn sample_file(path: &str, hash: u8, family: &str) -> ScannedFile {
        ScannedFile {
            path: PathBuf::from(path),
            format: FontFormat::Ttf,
            size: 1234,
            modified_unix: 1_700_000_000,
            content_hash: ContentHash([hash; 32]),
            source: ScanSource::User,
            faces: vec![ScannedFace {
                face_index: 0,
                metadata: FaceMetadata {
                    names: FaceNames {
                        family: family.to_string(),
                        subfamily: "Regular".to_string(),
                        full_name: format!("{family} Regular"),
                        postscript_name: Some(format!("{family}-Regular")),
                    },
                    weight: 400,
                    stretch: 100,
                    style: FontStyle::Normal,
                    is_variable: false,
                    axes: Vec::new(),
                    named_instances: Vec::new(),
                },
            }],
        }
    }

    #[test]
    fn upsert_replaces_faces_and_cascades_axes() {
        let mut catalog = SqliteCatalog::open_in_memory().unwrap();
        let mut file = sample_file("/fonts/a.ttf", 1, "Alpha");
        file.faces[0].metadata.is_variable = true;
        file.faces[0].metadata.axes.push(Axis {
            tag: "wght".to_string(),
            min_value: 100.0,
            default_value: 400.0,
            max_value: 900.0,
        });
        let first_id = catalog.upsert_file(&file).unwrap();

        let faces = catalog.list_faces(&FontQuery::default()).unwrap();
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].metadata.axes.len(), 1);

        let mut updated = sample_file("/fonts/a.ttf", 2, "Alpha Renamed");
        updated.faces[0].metadata.axes.clear();
        let second_id = catalog.upsert_file(&updated).unwrap();
        assert_eq!(first_id, second_id);

        let faces = catalog.list_faces(&FontQuery::default()).unwrap();
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].metadata.names.family, "Alpha Renamed");
        assert!(faces[0].metadata.axes.is_empty());
        assert_eq!(faces[0].content_hash, ContentHash([2; 32]));
    }

    #[test]
    fn query_filters_by_text_format_and_variable() {
        let mut catalog = SqliteCatalog::open_in_memory().unwrap();
        catalog
            .upsert_file(&sample_file("/fonts/a.ttf", 1, "Alpha"))
            .unwrap();
        let mut beta = sample_file("/fonts/b.otf", 2, "Beta");
        beta.format = FontFormat::Otf;
        beta.faces[0].metadata.is_variable = true;
        catalog.upsert_file(&beta).unwrap();

        let text = FontQuery {
            text: Some("alp".to_string()),
            ..FontQuery::default()
        };
        assert_eq!(catalog.list_faces(&text).unwrap().len(), 1);

        let otf = FontQuery {
            format: Some(FontFormat::Otf),
            ..FontQuery::default()
        };
        assert_eq!(catalog.list_faces(&otf).unwrap().len(), 1);

        let variable = FontQuery {
            variable_only: true,
            ..FontQuery::default()
        };
        assert_eq!(catalog.list_faces(&variable).unwrap().len(), 1);
        assert_eq!(
            catalog.list_faces(&variable).unwrap()[0]
                .metadata
                .names
                .family,
            "Beta"
        );
    }

    #[test]
    fn like_wildcards_are_literal_in_search() {
        let mut catalog = SqliteCatalog::open_in_memory().unwrap();
        catalog
            .upsert_file(&sample_file("/fonts/a.ttf", 1, "100% Real"))
            .unwrap();
        let wildcard = FontQuery {
            text: Some("%".to_string()),
            ..FontQuery::default()
        };
        assert_eq!(catalog.list_faces(&wildcard).unwrap().len(), 1);
        let missing = FontQuery {
            text: Some("1_0".to_string()),
            ..FontQuery::default()
        };
        assert!(catalog.list_faces(&missing).unwrap().is_empty());
    }

    #[test]
    fn install_ledger_round_trips() {
        let mut catalog = SqliteCatalog::open_in_memory().unwrap();
        let record = InstallRecord {
            installed_path: PathBuf::from("/fonts/installed/a.ttf"),
            content_hash: ContentHash([7; 32]),
            target: InstallTarget::User,
            source_path: PathBuf::from("/src/a.ttf"),
            family: "Alpha".to_string(),
            full_name: "Alpha Regular".to_string(),
            installed_at_unix: 42,
        };
        catalog.record_install(&record).unwrap();
        assert_eq!(catalog.list_installs().unwrap(), vec![record.clone()]);
        assert_eq!(catalog.stats().unwrap().installs, 1);

        let removed = catalog
            .remove_install(Path::new("/fonts/installed/a.ttf"))
            .unwrap();
        assert_eq!(removed, Some(record));
        assert!(catalog.list_installs().unwrap().is_empty());
        assert!(
            catalog
                .remove_install(Path::new("/fonts/installed/a.ttf"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn deleting_database_and_rescanning_rebuilds_same_data() {
        let directory = tempfile::tempdir().unwrap();
        let db_path = directory.path().join("catalog.db");

        let first = {
            let mut catalog = SqliteCatalog::open(&db_path).unwrap();
            catalog
                .upsert_file(&sample_file("/fonts/a.ttf", 1, "Alpha"))
                .unwrap();
            catalog.list_faces(&FontQuery::default()).unwrap()
        };

        std::fs::remove_file(&db_path).unwrap();

        let second = {
            let mut catalog = SqliteCatalog::open(&db_path).unwrap();
            catalog
                .upsert_file(&sample_file("/fonts/a.ttf", 1, "Alpha"))
                .unwrap();
            catalog.list_faces(&FontQuery::default()).unwrap()
        };

        assert_eq!(first.len(), second.len());
        assert_eq!(first[0].metadata, second[0].metadata);
        assert_eq!(first[0].content_hash, second[0].content_hash);
    }
}
