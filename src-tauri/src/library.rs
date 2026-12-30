use crate::annotations::{history, tags_for, Bird, History};
use anyhow::{ensure, Context, Result};
use birdhub_preview::{render, Size};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

#[derive(Clone)]
pub struct Library {
    pub db: PathBuf,
    pub cache: PathBuf,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub path: String,
    pub online: bool,
}

#[derive(Serialize, Debug)]
pub struct Version {
    pub id: i64,
    pub name: String,
    pub format: String,
    pub bytes: i64,
    pub issue: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Photo {
    pub id: i64,
    pub folder_id: i64,
    pub stem: String,
    pub status: &'static str,
    pub note: String,
    pub birds: Vec<Bird>,
    pub files: Vec<Version>,
}

#[derive(Serialize, Debug)]
pub struct Snapshot {
    pub history: History,
    pub db: PathBuf,
    pub cache: PathBuf,
    pub folders: Vec<Folder>,
    pub photos: Vec<Photo>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub selected: Option<i64>,
    pub scanned: usize,
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
    pub offline: usize,
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().context("文件路径不是有效的 Unicode 文本")
}

fn name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .into()
}

pub(crate) fn format_of(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_uppercase();
    match ext.as_str() {
        "JPG" | "JPEG" | "PNG" | "ARW" | "ORF" | "CR2" | "CR3" | "NEF" | "RAF" | "DNG" | "RW2"
        | "PEF" | "SRW" | "NRW" | "RWL" => Some(ext),
        _ => None,
    }
}

// Reject replaced symlinks, including ones in the middle of a saved path.
fn unchanged_path(path: &Path) -> bool {
    path.canonicalize().is_ok_and(|p| p == path)
}

impl Library {
    pub fn open(data: &Path, cache: PathBuf) -> Result<Self> {
        fs::create_dir_all(data)?;
        fs::create_dir_all(&cache)?;
        let lib = Self {
            db: data.join("library.db"),
            cache: cache.canonicalize()?,
        };
        let db = lib.conn()?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        ensure!((0..=3).contains(&version), "图库来自更高版本的 BirdHub");
        if version == 1 || version == 2 {
            // Include committed WAL pages in the snapshot. Never replace an earlier backup.
            let base = format!("library.before-v{}", version + 1);
            let mut backup = data.join(format!("{base}.db"));
            let mut n = 1;
            while backup.try_exists()? {
                backup = data.join(format!("{base}-{n}.db"));
                n += 1;
            }
            db.execute("VACUUM INTO ?1", [text(&backup)?])
                .context("无法备份旧版图库，已停止升级")?;
        }
        if version < 3 {
            db.execute_batch(include_str!("schema.sql"))?;
        }
        Ok(lib)
    }

    pub(crate) fn conn(&self) -> Result<Connection> {
        let db = Connection::open(&self.db)?;
        db.busy_timeout(Duration::from_secs(8))?;
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(db)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let mut db = self.conn()?;
        let tx = db.transaction()?;
        let mut folders = Vec::new();
        let mut photos = Vec::new();
        let mut index = HashMap::new();
        let mut stmt =
            tx.prepare("SELECT id, parent_id, path, online FROM folders ORDER BY path")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let path: String = row.get(2)?;
            let parent_id = row.get(1)?;
            let online = row.get::<_, bool>(3)?
                && Path::new(&path).is_dir()
                && unchanged_path(Path::new(&path));
            folders.push(Folder {
                id: row.get(0)?,
                name: name(&path),
                path,
                parent_id,
                online,
            });
        }
        let mut stmt = tx.prepare(
            "SELECT id,folder_id,stem,confirmed_empty,
            EXISTS(SELECT 1 FROM photo_species s WHERE s.photo_id=p.id),note
            FROM photos p ORDER BY id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            index.insert(id, photos.len());
            let status = if row.get(4)? {
                "tagged"
            } else if row.get(3)? {
                "empty"
            } else {
                "pending"
            };
            photos.push(Photo {
                id,
                folder_id: row.get(1)?,
                stem: row.get(2)?,
                status,
                note: row.get(5)?,
                birds: vec![],
                files: vec![],
            });
        }
        let mut stmt = tx.prepare("SELECT id,photo_id,path,format,bytes,issue FROM photo_files
            ORDER BY issue IS NOT NULL, CASE format WHEN 'JPG' THEN 0 WHEN 'JPEG' THEN 0 WHEN 'PNG' THEN 1 ELSE 2 END, path")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let pid: i64 = row.get(1)?;
            let path: String = row.get(2)?;
            photos[index[&pid]].files.push(Version {
                id: row.get(0)?,
                name: name(&path),
                format: row.get(3)?,
                bytes: row.get(4)?,
                issue: row.get(5)?,
            });
        }
        for (pid, bird) in tags_for(&tx, None)? {
            photos[index[&pid]].birds.push(bird);
        }
        Ok(Snapshot {
            history: history(&tx)?,
            db: self.db.clone(),
            cache: self.cache.clone(),
            folders,
            photos,
        })
    }

    pub fn file(&self, file_id: i64) -> Result<PathBuf> {
        let path: String =
            self.conn()?
                .query_row("SELECT path FROM photo_files WHERE id=?1", [file_id], |r| {
                    r.get(0)
                })?;
        let path = PathBuf::from(path);
        ensure!(
            path.is_file() && unchanged_path(&path),
            "原文件不可用，请检查目录后重新扫描"
        );
        Ok(path)
    }

    pub fn import(&self, path: &Path, progress: impl Fn(usize)) -> Result<Report> {
        let path = path.canonicalize().context("无法访问所选目录")?;
        ensure!(
            path.is_dir() && !path.starts_with(&self.cache),
            "请选择照片目录"
        );
        self.scan(vec![path], true, false, progress)
    }

    pub fn rescan(
        &self,
        folder: Option<i64>,
        verify: bool,
        progress: impl Fn(usize),
    ) -> Result<Report> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "SELECT path FROM folders WHERE id=?1 OR (?1 IS NULL AND parent_id IS NULL)",
        )?;
        let paths: Vec<PathBuf> = stmt
            .query_map([folder], |r| r.get::<_, String>(0).map(PathBuf::from))?
            .collect::<rusqlite::Result<_>>()?;
        ensure!(folder.is_none() || !paths.is_empty(), "目录不存在");
        self.scan(paths, false, verify, progress)
    }

    fn scan(
        &self,
        roots: Vec<PathBuf>,
        importing: bool,
        verify: bool,
        progress: impl Fn(usize),
    ) -> Result<Report> {
        let mut db = self.conn()?;
        let tx = db.transaction()?;
        let mut report = Report::default();
        let mut todo = Vec::new();
        for root in roots {
            let parent = root.parent().map(text).transpose()?;
            let id = tx
                .query_row("SELECT id FROM folders WHERE path=?1", [parent], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?;
            todo.push((root, id));
        }
        while let Some((path, parent)) = todo.pop() {
            if path.starts_with(&self.cache) {
                continue;
            }
            let path_str = text(&path)?;
            let folder: i64 = tx.query_row("INSERT INTO folders(path,parent_id) VALUES(?1,?2)
                ON CONFLICT(path) DO UPDATE SET parent_id=COALESCE(excluded.parent_id,folders.parent_id) RETURNING id",
                params![path_str,parent], |r| r.get(0))?;
            if importing && report.selected.is_none() {
                report.selected = Some(folder);
            }
            let online = unchanged_path(&path)
                .then(|| fs::read_dir(&path).ok())
                .flatten();
            let Some(entries) = online else {
                tx.execute("UPDATE folders SET online=0 WHERE id=?1", [folder])?;
                report.offline += 1;
                continue;
            };
            tx.execute(
                "UPDATE folders SET online=1 WHERE id=?1 AND online=0",
                [folder],
            )?;
            let mut seen = HashSet::new();
            let mut complete = true;
            for entry in entries {
                let Ok(entry) = entry else {
                    report.skipped += 1;
                    complete = false;
                    continue;
                };
                let p = entry.path();
                let Some(key) = p.to_str() else {
                    report.skipped += 1;
                    complete = false;
                    continue;
                };
                let Ok(kind) = entry.file_type() else {
                    report.skipped += 1;
                    complete = false;
                    continue;
                };
                if kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    seen.insert(key.to_owned());
                    todo.push((p, Some(folder)));
                } else if kind.is_file() {
                    let Some(format) = format_of(&p) else {
                        continue;
                    };
                    seen.insert(key.to_owned());
                    self.record(&tx, folder, &p, &format, verify, &mut report)?;
                    report.scanned += 1;
                    if report.scanned == 1 || report.scanned % 20 == 0 {
                        progress(report.scanned);
                    }
                }
            }
            if complete {
                mark_absent(&tx, folder, &seen, &mut report)?;
            }
        }
        tx.commit()?;
        Ok(report)
    }

    fn record(
        &self,
        tx: &Transaction,
        folder: i64,
        path: &Path,
        format: &str,
        verify: bool,
        report: &mut Report,
    ) -> Result<()> {
        let key = text(path)?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("无效文件名")?;
        let meta = fs::metadata(path).ok();
        let bytes = meta.as_ref().map_or(0, |m| m.len() as i64);
        let time = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i64);
        let old: Option<(i64, i64, Option<String>)> = tx
            .prepare_cached("SELECT bytes,modified_ns,issue FROM photo_files WHERE path=?1")?
            .query_row([key], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .optional()?;
        if !verify
            && old
                .as_ref()
                .is_some_and(|(n, t, err)| *n == bytes && *t == time && err.is_none())
        {
            return Ok(());
        }
        // An ordinary rescan must not silently clear a known decode failure.
        let check_preview = verify
            || old
                .as_ref()
                .is_some_and(|(_, _, err)| err.as_deref() == Some("预览失败"));
        let issue = if meta.is_none() || fs::File::open(path).is_err() {
            Some("无法读取")
        } else if check_preview && render(path, &self.cache, Size::Strip).is_err() {
            Some("预览失败")
        } else {
            None
        };
        if let Some((n, t, previous)) = old {
            if n != bytes || t != time || previous.as_deref() != issue {
                tx.prepare_cached(
                    "UPDATE photo_files SET bytes=?1,modified_ns=?2,issue=?3 WHERE path=?4",
                )?
                .execute(params![bytes, time, issue, key])?;
                report.updated += 1;
            }
        } else {
            report.added += tx
                .prepare_cached(
                    "INSERT INTO photos(folder_id,stem) VALUES(?1,?2)
                ON CONFLICT(folder_id,stem) DO NOTHING",
                )?
                .execute(params![folder, stem])?;
            tx.prepare_cached(
                "INSERT INTO photo_files(photo_id,path,format,bytes,modified_ns,issue)
                SELECT id,?3,?4,?5,?6,?7 FROM photos WHERE folder_id=?1 AND stem=?2",
            )?
            .execute(params![folder, stem, key, format, bytes, time, issue])?;
            report.updated += 1;
        }
        Ok(())
    }
}

fn mark_absent(
    tx: &Transaction,
    folder: i64,
    seen: &HashSet<String>,
    report: &mut Report,
) -> Result<()> {
    let mut stmt = tx.prepare_cached(
        "SELECT f.path FROM photos p JOIN photo_files f ON f.photo_id=p.id
        WHERE p.folder_id=?1 AND (f.issue IS NULL OR f.issue<>'文件缺失')",
    )?;
    let paths = stmt
        .query_map([folder], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for path in paths {
        if !seen.contains(&path) {
            tx.execute(
                "UPDATE photo_files SET issue='文件缺失' WHERE path=?1",
                [path],
            )?;
            report.updated += 1;
        }
    }
    let mut stmt = tx.prepare_cached("SELECT path FROM folders WHERE parent_id=?1")?;
    let paths = stmt
        .query_map([folder], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for path in paths {
        if !seen.contains(&path) {
            tx.execute("UPDATE folders SET online=0 WHERE path=?1", [path])?;
            report.offline += 1;
        }
    }
    Ok(())
}
