use crate::{
    annotations::Catalogue,
    archive::{
        check, digest, expected_schema, publish, read_standalone, readonly, stage_restore,
        validate_records, FileInfo,
    },
    library::Library,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Restore,
    Update,
    Rollback,
    Builtin,
}

#[derive(Serialize, Debug, Clone)]
pub struct Summary {
    pub photos: i64,
    pub files: i64,
    pub species: i64,
    pub notes: i64,
    pub featured: i64,
    pub covers: i64,
}

#[derive(Serialize, Debug, Clone)]
pub struct Change {
    pub id: String,
    pub before: String,
    pub after: Option<String>,
    pub photos: i64,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub operation: Operation,
    pub source: String,
    pub release: String,
    pub current: String,
    pub total: i64,
    pub added: i64,
    pub removed: i64,
    pub renamed: i64,
    pub library: Summary,
    pub changes: Vec<Change>,
    pub packed: bool,
    pub token: String,
}

// Staged files are private to this process. The UI can confirm a preview by
// token but cannot supply paths to the commit operation.
pub struct Pending {
    _work: TempDir,
    new_catalogue: Catalogue,
    restore: Option<PathBuf>,
    observer: Connection,
    stamp: i64,
    old_hash: String,
    new_hash: String,
    pub plan: Plan,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub release: String,
    pub previous: Option<String>,
    pub builtin: String,
    pub installed: bool,
    pub total: i64,
    pub library: Summary,
    pub backups: Vec<FileInfo>,
    pub directory: PathBuf,
}

fn summary(db: &Connection) -> Result<Summary> {
    Ok(db.query_row("SELECT (SELECT count(*) FROM photos), (SELECT count(*) FROM photo_files),
        (SELECT count(DISTINCT species_id) FROM photo_species), (SELECT count(*) FROM photos WHERE note<>''),
        (SELECT count(*) FROM photo_species WHERE featured<>0),(SELECT count(*) FROM species_covers)",[],
        |r| Ok(Summary{photos:r.get(0)?,files:r.get(1)?,species:r.get(2)?,notes:r.get(3)?,featured:r.get(4)?,covers:r.get(5)?}))?)
}
fn attach(db: &Connection, name: &str, path: &Path) -> Result<()> {
    db.execute(
        "ATTACH DATABASE ?1 AS ?2",
        params![path.to_str().context("数据库路径无效")?, name],
    )?;
    Ok(())
}
fn stamp(db: &Connection) -> Result<i64> {
    Ok(db.pragma_query_value(None, "data_version", |r| r.get(0))?)
}

impl Catalogue {
    fn version(&self) -> Result<(String, i64)> {
        Ok(self.open()?.query_row("SELECT (SELECT value FROM metadata WHERE key='release'),count(*) FROM taxa WHERE rank='species'",[],|r| Ok((r.get(0)?,r.get(1)?)))?)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        let db = self.open()?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            version == 1,
            "不支持的名录格式，请选择 BirdHub 构建的 taxonomy.db"
        );
        expected_schema(&db, include_str!("../../taxonomy/schema.sql"), 3)?;
        check(&db)?;
        let (release, total) = self.version()?;
        ensure!(
            release.starts_with("AviList ") && total > 0,
            "名录缺少 AviList 版本或鸟种"
        );
        let valid: i64 = db.query_row(
            "SELECT count(*) FROM taxa s JOIN taxa g ON s.parent_seq=g.seq
            JOIN taxa f ON g.parent_seq=f.seq JOIN taxa o ON f.parent_seq=o.seq
            WHERE s.rank='species' AND g.rank='genus' AND f.rank='family' AND o.rank='order'
            AND s.avibase_id GLOB 'avibase-????????' AND length(trim(s.scientific))>0",
            [],
            |r| r.get(0),
        )?;
        ensure!(valid == total, "名录的分类路径或 Avibase ID 无效");
        ensure!(
            !db.prepare(
                "SELECT avibase_id FROM taxa WHERE rank='species'
            EXCEPT SELECT avibase_id FROM search_terms"
            )?
            .exists([])?,
            "名录缺少检索词"
        );
        ensure!(
            !db.prepare(
                "SELECT 1 FROM taxa t WHERE rank<>'species' AND NOT EXISTS
            (SELECT 1 FROM taxa c WHERE c.parent_seq=t.seq)"
            )?
            .exists([])?,
            "名录包含空的分类分支"
        );
        self.classification()?;
        Ok(())
    }
}

impl Library {
    fn object(&self, hash: &str) -> Result<Catalogue> {
        ensure!(
            hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
            "名录标识损坏"
        );
        Ok(Catalogue(
            self.db
                .with_file_name("catalogues")
                .join(format!("{hash}.db")),
        ))
    }

    fn slot(&self, slot: &str) -> Result<Option<Catalogue>> {
        let hash: Option<String> = self
            .conn()?
            .query_row(
                "SELECT digest FROM catalogue_slots WHERE slot=?1",
                [slot],
                |r| r.get(0),
            )
            .optional()?;
        hash.map(|s| self.object(&s)).transpose()
    }

    pub fn current(&self, builtin: &Catalogue) -> Result<Catalogue> {
        Ok(self.slot("active")?.unwrap_or_else(|| builtin.clone()))
    }

    pub fn status(&self, builtin: &Catalogue) -> Result<Status> {
        let db = self.conn()?;
        let cat = self.current(builtin)?;
        let (release, total) = cat.version()?;
        let previous = db
            .query_row(
                "SELECT release FROM catalogue_slots WHERE slot='previous'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(Status {
            release,
            total,
            previous,
            installed: cat.0 != builtin.0
                && digest(&read_standalone(&builtin.0)?) != digest(&read_standalone(&cat.0)?),
            builtin: builtin.version()?.0,
            library: summary(&db)?,
            backups: self.saved_backups()?,
            directory: self.backups(),
        })
    }

    pub fn prepare(
        &self,
        builtin: &Catalogue,
        op: Operation,
        source: Option<&Path>,
    ) -> Result<Pending> {
        let observer = self.conn()?;
        let start = stamp(&observer)?;
        let work = tempfile::tempdir_in(self.db.parent().context("图库目录无效")?)?;
        let old = self.current(builtin)?;
        let (current, _) = old.version()?;
        let old_hash = digest(&read_standalone(&old.0)?);
        let mut packed = false;
        let (restore, candidate) = match op {
            Operation::Restore => {
                let (file, cat) = stage_restore(source.context("请选择图库备份")?, &work)
                    .context("图库备份检查失败")?;
                packed = cat.is_some();
                (Some(file), cat.unwrap_or_else(|| old.0.clone()))
            }
            Operation::Update => (None, source.context("请选择名录文件")?.to_owned()),
            Operation::Rollback => (
                None,
                self.slot("previous")?.context("没有可回退的名录版本")?.0,
            ),
            Operation::Builtin => (None, builtin.0.clone()),
        };
        let new_catalogue = Catalogue(work.path().join("candidate.db"));
        let bytes = read_standalone(&candidate)?;
        let new_hash = digest(&bytes);
        ensure!(
            restore.is_some() || old_hash != new_hash,
            "该名录与当前名录完全相同，无需切换"
        );
        fs::write(&new_catalogue.0, bytes)?;
        new_catalogue.validate().context("名录检查失败")?;
        let (release, total) = new_catalogue.version()?;
        let db = readonly(restore.as_ref().unwrap_or(&self.db))?;
        attach(&db, "prior", &old.0)?;
        attach(&db, "next", &new_catalogue.0)?;
        let (added, removed, renamed) = db.query_row(
            "SELECT (SELECT count(*) FROM next.taxa n WHERE n.rank='species' AND NOT EXISTS
               (SELECT 1 FROM prior.taxa p WHERE p.avibase_id=n.avibase_id)),
             (SELECT count(*) FROM prior.taxa p WHERE p.rank='species' AND NOT EXISTS
               (SELECT 1 FROM next.taxa n WHERE n.avibase_id=p.avibase_id)),
             (SELECT count(*) FROM prior.taxa p JOIN next.taxa n USING(avibase_id)
              WHERE p.zh IS NOT n.zh OR p.english IS NOT n.english OR p.scientific<>n.scientific)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut stmt=db.prepare(
            "SELECT p.species_id,
             CASE WHEN s.zh=n.zh AND s.english IS NOT n.english THEN s.zh||' · '||s.english
                  WHEN s.zh=n.zh AND s.scientific IS NOT n.scientific THEN s.zh||' · '||s.scientific
                  ELSE coalesce(s.zh,p.species_id) END,
             CASE WHEN s.zh=n.zh AND s.english IS NOT n.english THEN n.zh||' · '||coalesce(n.english,'')
                  WHEN s.zh=n.zh AND s.scientific IS NOT n.scientific THEN n.zh||' · '||n.scientific
                  ELSE coalesce(n.zh,n.english,n.scientific) END,count(*)
             FROM main.photo_species p LEFT JOIN main.species_names s USING(species_id)
             LEFT JOIN next.taxa n ON n.avibase_id=p.species_id
             WHERE n.avibase_id IS NULL OR s.zh IS NOT n.zh OR s.english IS NOT n.english OR s.scientific IS NOT n.scientific
             GROUP BY p.species_id ORDER BY n.avibase_id IS NOT NULL, s.zh")?;
        let changes = stmt
            .query_map([], |r| {
                Ok(Change {
                    id: r.get(0)?,
                    before: r.get(1)?,
                    after: r.get(2)?,
                    photos: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let token: String = db.query_row("SELECT hex(randomblob(16))", [], |r| r.get(0))?;
        let plan = Plan {
            operation: op,
            source: source
                .unwrap_or(&candidate)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            release,
            current,
            total,
            added,
            removed,
            renamed,
            changes,
            library: summary(&db)?,
            packed,
            token,
        };
        Ok(Pending {
            _work: work,
            restore,
            new_catalogue,
            old_hash,
            new_hash,
            plan,
            observer,
            stamp: start,
        })
    }

    pub fn apply(&self, builtin: &Catalogue, pending: Pending) -> Result<FileInfo> {
        let old = self.current(builtin)?;
        let mut db = self.conn()?;
        db.pragma_update(None, "trusted_schema", false)?;
        if let Some(path) = pending.restore.as_ref() {
            attach(&db, "incoming", path)?;
        }
        let token_changed = stamp(&pending.observer)? != pending.stamp;
        ensure!(!token_changed, "预览后图库已更改，请重新检查");
        let cat = read_standalone(&pending.new_catalogue.0)?;
        let prior = read_standalone(&old.0)?;
        ensure!(
            digest(&cat) == pending.new_hash && digest(&prior) == pending.old_hash,
            "名录已变化，请重新检查"
        );
        let target = self.object(&pending.new_hash)?;
        publish(&cat, &target.0)?;
        publish(&prior, &self.object(&pending.old_hash)?.0)?;
        attach(&db, "next", &target.0)?;
        if pending.restore.is_none() {
            attach(&db, "prior", &self.object(&pending.old_hash)?.0)?;
        }
        // Only the local library is modified. Catalogue files remain immutable,
        // so rolling back this transaction also rolls back the active pointer.
        let reason = if pending.restore.is_some() {
            "before-restore"
        } else {
            "before-catalogue"
        };
        let saved = self
            .backup(&old, &self.backups(), reason)
            .context("自动备份失败，未改动图库")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            stamp(&pending.observer)? == pending.stamp,
            "图库已更改，请重新检查"
        );
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        if pending.restore.is_some() {
            tx.execute_batch(
                "DELETE FROM last_additions; DELETE FROM species_covers; DELETE FROM photo_species;
                 DELETE FROM species_names; DELETE FROM photo_files; DELETE FROM photos; DELETE FROM folders;
                 DELETE FROM former_terms;
                 INSERT INTO folders SELECT * FROM incoming.folders;
                 INSERT INTO photos SELECT * FROM incoming.photos;
                 INSERT INTO photo_files SELECT * FROM incoming.photo_files;
                 INSERT INTO species_names SELECT * FROM incoming.species_names;
                 INSERT INTO photo_species SELECT * FROM incoming.photo_species ORDER BY rowid;
                 INSERT INTO species_covers SELECT * FROM incoming.species_covers;
                 INSERT INTO last_additions SELECT * FROM incoming.last_additions;
                 INSERT INTO former_terms SELECT * FROM incoming.former_terms;")?;
        } else {
            // Old terms still find a renamed taxon, but never resolve a missing
            // identifier by guessing from a similar spelling or a reused name.
            tx.execute_batch(
                "INSERT OR IGNORE INTO former_terms(term,species_id)
                SELECT term,avibase_id FROM prior.search_terms
                EXCEPT SELECT term,avibase_id FROM next.search_terms;",
            )?;
        }
        tx.execute_batch(
            "DELETE FROM unmatched;
             INSERT INTO unmatched SELECT species_id FROM
                (SELECT species_id FROM species_names UNION SELECT species_id FROM photo_species)
                WHERE NOT EXISTS(SELECT 1 FROM next.taxa WHERE avibase_id=species_id);
             INSERT INTO species_names(species_id,zh,english,scientific,release,last_used)
                SELECT n.avibase_id,coalesce(n.zh,n.english,n.scientific),coalesce(n.english,''),n.scientific,
                  (SELECT value FROM next.metadata WHERE key='release'),0
                FROM next.taxa n WHERE n.avibase_id IN
                  (SELECT species_id FROM species_names UNION SELECT species_id FROM photo_species)
                ON CONFLICT(species_id) DO UPDATE SET zh=excluded.zh,english=excluded.english,
                  scientific=excluded.scientific,release=excluded.release;")?;
        if pending.new_hash != pending.old_hash {
            tx.execute(
                "INSERT OR REPLACE INTO catalogue_slots VALUES('previous',?1,?2)",
                params![pending.old_hash, pending.plan.current],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO catalogue_slots VALUES('active',?1,?2)",
            params![pending.new_hash, pending.plan.release],
        )?;
        validate_records(&tx)?;
        tx.commit()?;
        Ok(saved)
    }
}
