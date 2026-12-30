//! A backup is a single SQLite container with two independently checksummed
//! databases. Never copy a live WAL database or open an external file for writing.
use crate::{
    annotations::Catalogue,
    library::{format_of, Library},
};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tempfile::{NamedTempFile, TempDir};

const PACKAGE: &str = "CREATE TABLE birdhub_backup (
    format INTEGER PRIMARY KEY, library BLOB NOT NULL, catalogue BLOB NOT NULL,
    library_hash TEXT NOT NULL, catalogue_hash TEXT NOT NULL
)";
const MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
    pub modified: u64,
}

fn info(path: &Path) -> Result<FileInfo> {
    let m = fs::metadata(path)?;
    Ok(FileInfo {
        name: path
            .file_name()
            .context("无效文件名")?
            .to_string_lossy()
            .into_owned(),
        size: m.len(),
        modified: m
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    })
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn read_standalone(path: &Path) -> Result<Vec<u8>> {
    let m = fs::metadata(path).context("文件不存在或不可访问")?;
    ensure!(
        m.is_file() && (100..=MAX_BYTES).contains(&m.len()),
        "文件为空、过大或不是数据库文件"
    );
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    ensure!(
        !fs::metadata(wal).is_ok_and(|f| f.len() > 0),
        "该文件仍有 WAL 日志，请选择已完成的独立备份或名录文件"
    );
    let bytes = fs::read(path)?;
    ensure!(
        bytes.starts_with(b"SQLite format 3\0"),
        "文件并非有效的 SQLite 数据库"
    );
    Ok(bytes)
}

pub fn readonly(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.pragma_update(None, "trusted_schema", false)?;
    Ok(db)
}

pub fn check(db: &Connection) -> Result<()> {
    let outcome: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    ensure!(outcome == "ok", "数据库完整性检查未通过，{outcome}");
    ensure!(
        !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "数据库存在无效的关联记录"
    );
    Ok(())
}

// Imported files must use the same tables and views as the local builder.
// Do not run SQL from an imported database or inherit triggers on restore.
fn schema(db: &Connection) -> Result<BTreeMap<String, String>> {
    let mut q=db.prepare("SELECT name,sql FROM sqlite_schema WHERE type IN ('table','view','trigger') AND name NOT LIKE 'sqlite_%'")?;
    let entries = q.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?.split_whitespace().collect(),
        ))
    })?;
    Ok(entries.collect::<rusqlite::Result<_>>()?)
}

pub fn expected_schema(db: &Connection, sql: &str, version: i64) -> Result<()> {
    let template = Connection::open_in_memory()?;
    template.execute_batch(sql)?;
    let mut expected = schema(&template)?;
    if version < 3 {
        for name in ["catalogue_slots", "former_terms", "unmatched"] {
            expected.remove(name);
        }
    }
    if version < 2 {
        for name in ["species_names", "last_additions"] {
            expected.remove(name);
        }
    }
    ensure!(
        schema(db)? == expected,
        "数据库结构不兼容，可能选错了文件或文件来自不同版本"
    );
    Ok(())
}

pub fn validate_records(db: &Connection) -> Result<()> {
    check(db)?;
    let mut stmt =
        db.prepare("SELECT f.path,p.path FROM folders f LEFT JOIN folders p ON f.parent_id=p.id")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let path = PathBuf::from(row.get::<_, String>(0)?);
        ensure!(
            path.is_absolute()
                && !path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir)),
            "备份中的目录路径无效或来自不同操作系统"
        );
        if let Some(parent) = row.get::<_, Option<String>>(1)? {
            ensure!(
                path.parent() == Some(Path::new(&parent)),
                "备份中目录层级异常"
            );
        }
    }
    let mut stmt=db.prepare("SELECT v.path,v.format,f.path,p.stem FROM photo_files v JOIN photos p ON v.photo_id=p.id JOIN folders f ON p.folder_id=f.id")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let path = PathBuf::from(r.get::<_, String>(0)?);
        ensure!(
            format_of(&path) == Some(r.get(1)?)
                && path.parent() == Some(Path::new(&r.get::<_, String>(2)?))
                && path.file_stem().and_then(|n| n.to_str())
                    == Some(r.get::<_, String>(3)?.as_str()),
            "备份中的照片路径或文件版本无效"
        );
    }
    ensure!(!db.prepare("SELECT 1 FROM photos p WHERE NOT EXISTS(SELECT 1 FROM photo_files f WHERE f.photo_id=p.id)
        OR (p.confirmed_empty<>0 AND EXISTS(SELECT 1 FROM photo_species s WHERE s.photo_id=p.id))")?.exists([])?, "照片处理状态或文件关联无效");
    Ok(())
}

fn unpack(path: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    let db = readonly(path)?;
    expected_schema(&db, PACKAGE, 3)?;
    check(&db)?;
    let (lib,cat,lhash,chash):(Vec<u8>,Vec<u8>,String,String)=db.query_row(
        "SELECT library,catalogue,library_hash,catalogue_hash FROM birdhub_backup WHERE format=1",[],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
    ).context("不支持该备份格式")?;
    ensure!(
        digest(&lib) == lhash && digest(&cat) == chash,
        "备份校验失败，文件可能已损坏"
    );
    Ok((lib, cat))
}

pub fn stage_restore(path: &Path, work: &TempDir) -> Result<(PathBuf, Option<PathBuf>)> {
    let source = work.path().join("source.db");
    fs::write(&source, read_standalone(path)?)?;
    let db = readonly(&source)?;
    let is_package = db
        .prepare("SELECT 1 FROM sqlite_schema WHERE name='birdhub_backup' AND type='table'")?
        .exists([])?;
    drop(db);
    let library = work.path().join("library.db");
    let catalogue = if is_package {
        let (lib, cat) = unpack(&source)?;
        fs::write(&library, lib)?;
        let file = work.path().join("taxonomy.db");
        fs::write(&file, cat)?;
        Some(file)
    } else {
        fs::rename(source, &library)?;
        None
    };
    let db = readonly(&library)?;
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    ensure!((1..=3).contains(&version), "不支持的图库版本 {version}");
    expected_schema(&db, include_str!("schema.sql"), version)?;
    validate_records(&db)?;
    drop(db);
    // Migrate only the private staging copy. The source is left untouched.
    let staged = Library::open(work.path(), work.path().join("cache"))?;
    staged.snapshot().context("无法读取备份中的照片和标注")?;
    Ok((library, catalogue))
}

pub fn publish(bytes: &[u8], path: &Path) -> Result<()> {
    if path.try_exists()? {
        ensure!(fs::read(path)? == bytes, "已安装的名录副本损坏");
        return Ok(());
    }
    let parent = path.parent().context("名录路径无效")?;
    fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    Ok(())
}

impl Library {
    pub fn backups(&self) -> PathBuf {
        self.db.with_file_name("backups")
    }

    pub fn local_backup(&self, name: &str) -> Result<PathBuf> {
        ensure!(
            name.starts_with("BirdHub-")
                && name.ends_with(".birdhub")
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
            "无效的备份文件名"
        );
        let path = self.backups().join(name);
        ensure!(
            path.symlink_metadata()?.file_type().is_file(),
            "备份文件无效"
        );
        Ok(path)
    }

    pub fn saved_backups(&self) -> Result<Vec<FileInfo>> {
        let dir = self.backups();
        if !dir.try_exists()? {
            return Ok(vec![]);
        }
        let mut files = vec![];
        for entry in fs::read_dir(dir)? {
            let name = entry?.file_name();
            if let Some(file) = name.to_str().and_then(|s| self.local_backup(s).ok()) {
                files.push(info(&file)?)
            }
        }
        files.sort_by(|a, b| b.name.cmp(&a.name));
        Ok(files)
    }

    pub fn backup(&self, cat: &Catalogue, folder: &Path, reason: &str) -> Result<FileInfo> {
        fs::create_dir_all(folder)?;
        let db = self.conn()?;
        let snapshot = NamedTempFile::new_in(self.db.parent().context("无效图库目录")?)?;
        db.execute(
            "VACUUM INTO ?1",
            [snapshot.path().to_str().context("无效备份路径")?],
        )?;
        let checked = readonly(snapshot.path())?;
        expected_schema(&checked, include_str!("schema.sql"), 3)?;
        validate_records(&checked)?;
        drop(checked);
        let lib = read_standalone(snapshot.path())?;
        let taxonomy = read_standalone(&cat.0)?;
        let lhash = digest(&lib);
        let chash = digest(&taxonomy);
        ensure!(
            lib.len() as u64 + taxonomy.len() as u64 <= MAX_BYTES,
            "备份超过 512 MiB，未写入"
        );
        cat.validate()?;
        let time: String = db.query_row(
            "SELECT strftime('%Y%m%d-%H%M%f','now','localtime')",
            [],
            |r| r.get(0),
        )?;
        let path = folder.join(format!("BirdHub-{time}-{reason}.birdhub"));
        if path.try_exists()? {
            bail!("备份名重复，请重试")
        }
        let temp = NamedTempFile::new_in(folder)?;
        {
            let out = Connection::open(temp.path())?;
            out.execute_batch(PACKAGE)?;
            out.execute(
                "INSERT INTO birdhub_backup VALUES(1,?1,?2,?3,?4)",
                params![lib, taxonomy, lhash, chash],
            )?;
        }
        ensure!(
            temp.as_file().metadata()?.len() <= MAX_BYTES,
            "备份超过 512 MiB，未写入"
        );
        unpack(temp.path()).context("无法重新读取刚创建的备份")?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(&path)?;
        info(&path)
    }
}
