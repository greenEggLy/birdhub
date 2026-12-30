use crate::library::Library;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Debug, Serialize, Clone)]
pub struct Bird {
    pub id: String,
    pub zh: String,
    pub english: String,
    pub scientific: String,
    pub featured: bool,
    pub cover: bool,
}

fn bird(row: &Row<'_>) -> rusqlite::Result<Bird> {
    Ok(Bird {
        id: row.get(0)?,
        zh: row.get(1)?,
        english: row.get(2)?,
        scientific: row.get(3)?,
        featured: false,
        cover: false,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub recent: Vec<Bird>,
    pub undo_count: usize,
    pub review: Vec<Bird>,
}

pub fn history(db: &Connection) -> Result<History> {
    let mut stmt = db.prepare(
        "SELECT species_id,zh,english,scientific FROM species_names
        WHERE species_id NOT IN (SELECT species_id FROM unmatched) ORDER BY last_used DESC LIMIT 8",
    )?;
    let recent = stmt.query_map([], bird)?.collect::<rusqlite::Result<_>>()?;
    let undo_count = db.query_row(
        "SELECT count(DISTINCT photo_id) FROM last_additions",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = db.prepare("SELECT u.species_id,coalesce(n.zh,u.species_id),coalesce(n.english,''),coalesce(n.scientific,'')
       FROM unmatched u LEFT JOIN species_names n USING(species_id)
       WHERE EXISTS(SELECT 1 FROM photo_species p WHERE p.species_id=u.species_id) ORDER BY n.zh")?;
    let review = stmt.query_map([], bird)?.collect::<rusqlite::Result<_>>()?;
    Ok(History {
        recent,
        undo_count,
        review,
    })
}

pub fn tags_for(db: &Connection, ids: Option<&str>) -> Result<Vec<(i64, Bird)>> {
    let mut stmt = db.prepare(
        "SELECT s.species_id,coalesce(n.zh,s.species_id),coalesce(n.english,''),coalesce(n.scientific,''),s.photo_id,
                s.featured,c.photo_id IS NOT NULL
        FROM photo_species s LEFT JOIN species_names n USING(species_id)
        LEFT JOIN species_covers c USING(species_id,photo_id)
        WHERE ?1 IS NULL OR s.photo_id IN (SELECT value FROM json_each(?1)) ORDER BY s.rowid")?;
    let results = stmt
        .query_map([ids], |r| {
            let mut b = bird(r)?;
            b.featured = r.get(5)?;
            b.cover = r.get(6)?;
            Ok((r.get(4)?, b))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}

#[derive(Clone)]
pub struct Catalogue(pub PathBuf);

impl Catalogue {
    pub(crate) fn open(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(&self.0, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .context("未能打开离线鸟种名录，已有标注仍保留在图库中")?;
        db.pragma_update(None, "trusted_schema", false)?;
        Ok(db)
    }

    pub fn search(&self, lib: &Library, term: &str, scope: Scope) -> Result<Vec<Bird>> {
        let local = lib.conn()?;
        let recent = history(&local)?.recent;
        if term.is_empty() {
            return Ok(recent);
        }
        let order: Vec<_> = recent.iter().map(|b| &b.id).collect();
        let mut aliases =
            local.prepare("SELECT term,species_id FROM former_terms WHERE instr(term,?1)>0")?;
        let aliases = aliases
            .query_map([term], |r| Ok([r.get::<_, String>(0)?, r.get(1)?]))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let db = self.open()?;
        // Same precedence as taxonomy/search.py. Gallery lookup only needs collected IDs.
        let mut stmt = db.prepare(
            "WITH candidates AS (
                SELECT term,avibase_id FROM search_terms WHERE instr(term,?1)>0
                UNION ALL SELECT value->>0,value->>1 FROM json_each(?4)
             ), best AS (
                SELECT avibase_id,min(CASE WHEN term=?1 THEN 0 WHEN instr(term,?1)=1 THEN 1 ELSE 2 END) AS score
                FROM candidates GROUP BY avibase_id
             )
             SELECT s.avibase_id,coalesce(s.zh,s.english,s.scientific),coalesce(s.english,''),s.scientific
             FROM best b JOIN species s USING(avibase_id)
             LEFT JOIN json_each(?2) r ON r.value=s.avibase_id
             ORDER BY b.score,s.in_china DESC,r.key IS NULL,r.key,s.seq LIMIT ?3")?;
        let hits = stmt
            .query_map(
                params![
                    term,
                    serde_json::to_string(&order)?,
                    if matches!(scope, Scope::Picker) {
                        20
                    } else {
                        -1
                    },
                    serde_json::to_string(&aliases)?
                ],
                bird,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !matches!(scope, Scope::Collected) {
            return Ok(hits);
        }
        let mut stmt = local.prepare("SELECT DISTINCT species_id FROM photo_species")?;
        let collected = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<BTreeSet<_>>>()?;
        Ok(hits
            .into_iter()
            .filter(|b| collected.contains(&b.id))
            .collect())
    }

    fn lookup(&self, id: &str) -> Result<(Bird, String)> {
        self.open()?
            .query_row(
                "SELECT avibase_id,coalesce(zh,english,scientific),coalesce(english,''),scientific,
                    (SELECT value FROM metadata WHERE key='release')
             FROM species WHERE avibase_id=?1",
                [id],
                |r| Ok((bird(r)?, r.get(4)?)),
            )
            .context("名录中没有该鸟种")
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Picker,
    Collected,
    Full,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Edit {
    Add {
        ids: Vec<i64>,
        species_id: String,
    },
    Copy {
        id: i64,
        previous: i64,
    },
    Remove {
        id: i64,
        species_id: String,
    },
    Empty {
        id: i64,
        value: bool,
    },
    Feature {
        id: i64,
        species_id: String,
        value: bool,
    },
    Cover {
        id: i64,
        species_id: String,
        value: bool,
    },
    Undo,
}

#[derive(Serialize, Debug)]
pub struct Mark {
    pub id: i64,
    pub birds: Vec<Bird>,
    pub status: &'static str,
}
#[derive(Serialize, Debug)]
pub struct Changes {
    pub marks: Vec<Mark>,
    pub history: History,
}

fn require_photo(db: &Connection, id: i64) -> Result<bool> {
    db.query_row(
        "SELECT confirmed_empty FROM photos WHERE id=?1",
        [id],
        |r| r.get(0),
    )
    .context("照片不存在，请刷新图库")
}

// Store a delta, not a copy of the entire photo. Earlier labels, notes and
// featured flags must stay unchanged even when some targets already match.
fn append(db: &Connection, targets: Vec<i64>, species: Vec<String>) -> Result<Vec<i64>> {
    ensure!(
        !targets.is_empty() && !species.is_empty(),
        "请选择照片和鸟种"
    );
    let mut changed = vec![];
    let mut touched = BTreeSet::new();
    let mut insert = db.prepare(
        "INSERT INTO photo_species(photo_id,species_id) VALUES(?1,?2)
                                 ON CONFLICT(photo_id,species_id) DO NOTHING",
    )?;
    let mut delta = db.prepare("INSERT INTO last_additions VALUES(?1,?2,?3)")?;
    for id in targets.into_iter().collect::<BTreeSet<_>>() {
        let empty = require_photo(db, id)?;
        let mut added = false;
        for sid in &species {
            if insert.execute(params![id, sid])? == 0 {
                continue;
            }
            if changed.is_empty() && !added {
                db.execute("DELETE FROM last_additions", [])?;
            }
            delta.execute(params![id, sid, empty])?;
            touched.insert(sid);
            added = true;
        }
        if added {
            if empty {
                db.execute("UPDATE photos SET confirmed_empty=0 WHERE id=?1", [id])?;
            }
            changed.push(id);
        }
    }
    for sid in touched {
        db.execute("UPDATE species_names SET last_used=(SELECT coalesce(max(last_used),0)+1 FROM species_names)
                    WHERE species_id=?1",[sid])?;
    }
    Ok(changed)
}

impl Library {
    pub fn save_note(&self, id: i64, note: &str) -> Result<()> {
        ensure!(
            self.conn()?
                .execute("UPDATE photos SET note=?1 WHERE id=?2", params![note, id])?
                == 1,
            "找不到照片，备注未保存"
        );
        Ok(())
    }

    pub fn edit(&self, catalogue: &Catalogue, edit: Edit) -> Result<Changes> {
        let mut db = self.conn()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ids = match edit {
            Edit::Feature {
                id,
                species_id,
                value,
            } => {
                ensure!(
                    tx.execute(
                        "UPDATE photo_species SET featured=?3 WHERE photo_id=?1 AND species_id=?2",
                        params![id, species_id, value],
                    )? == 1,
                    "该照片已不包含此鸟种"
                );
                vec![id]
            }
            Edit::Cover {
                id,
                species_id,
                value,
            } => {
                let old: Option<i64> = tx
                    .query_row(
                        "SELECT photo_id FROM species_covers WHERE species_id=?1",
                        [&species_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if value {
                    // The composite foreign key requires the photo to be tagged with this species.
                    tx.execute(
                        "INSERT INTO species_covers(species_id,photo_id) VALUES(?1,?2)
                         ON CONFLICT(species_id) DO UPDATE SET photo_id=excluded.photo_id",
                        params![species_id, id],
                    )
                    .context("无法设置封面，请检查照片的鸟种标注")?;
                } else {
                    ensure!(
                        tx.execute(
                            "DELETE FROM species_covers WHERE species_id=?1 AND photo_id=?2",
                            params![species_id, id],
                        )? == 1,
                        "封面已更改，请刷新图库"
                    );
                }
                let mut changed = vec![id];
                if let Some(old) = old.filter(|&n| n != id) {
                    changed.push(old);
                    changed.sort_unstable();
                }
                changed
            }
            Edit::Add { ids, species_id } => {
                let (b, version) = catalogue.lookup(&species_id)?;
                tx.execute(
                    "INSERT INTO species_names VALUES(?1,?2,?3,?4,?5,0)
                    ON CONFLICT(species_id) DO UPDATE SET zh=excluded.zh,english=excluded.english,
                    scientific=excluded.scientific,release=excluded.release",
                    params![b.id, b.zh, b.english, b.scientific, version],
                )?;
                append(&tx, ids, vec![species_id])?
            }
            Edit::Copy { id, previous } => {
                ensure!(id != previous, "请选择不同的照片");
                let mut stmt =
                        tx.prepare("SELECT species_id FROM photo_species WHERE photo_id=?1 AND species_id NOT IN (SELECT species_id FROM unmatched)")?;
                let species = stmt
                    .query_map([previous], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<String>>>()?;
                ensure!(!species.is_empty(), "上一张没有鸟种可沿用");
                append(&tx, vec![id], species)?
            }
            Edit::Remove { id, species_id } => {
                tx.execute(
                    "DELETE FROM species_covers WHERE photo_id=?1 AND species_id=?2",
                    params![id, species_id],
                )?;
                ensure!(
                    tx.execute(
                        "DELETE FROM photo_species WHERE photo_id=?1 AND species_id=?2",
                        params![id, species_id]
                    )? == 1,
                    "标注已不存在"
                );
                tx.execute("DELETE FROM last_additions", [])?;
                vec![id]
            }
            Edit::Empty { id, value } => {
                let old = require_photo(&tx, id)?;
                ensure!(
                    !tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM photo_species WHERE photo_id=?1)",
                        [id],
                        |r| r.get::<_, bool>(0)
                    )?,
                    "已有鸟种，请先移除标注再确认留空"
                );
                if old != value {
                    tx.execute(
                        "UPDATE photos SET confirmed_empty=?1 WHERE id=?2",
                        params![value, id],
                    )?;
                    tx.execute("DELETE FROM last_additions", [])?;
                }
                vec![id]
            }
            Edit::Undo => {
                let mut stmt =
                    tx.prepare("SELECT DISTINCT photo_id FROM last_additions ORDER BY photo_id")?;
                let ids = stmt
                    .query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<i64>>>()?;
                ensure!(!ids.is_empty(), "没有可撤销的添加");
                tx.execute(
                    "DELETE FROM species_covers WHERE (photo_id,species_id) IN
                    (SELECT photo_id,species_id FROM last_additions)",
                    [],
                )?;
                tx.execute(
                    "UPDATE photos SET confirmed_empty=1 WHERE id IN
                    (SELECT photo_id FROM last_additions WHERE was_empty=1)",
                    [],
                )?;
                tx.execute(
                    "DELETE FROM photo_species WHERE (photo_id,species_id) IN
                    (SELECT photo_id,species_id FROM last_additions)",
                    [],
                )?;
                ids
            }
        };
        let json = serde_json::to_string(&ids)?;
        let mut marks: Vec<_> = ids
            .into_iter()
            .map(|id| Mark {
                id,
                birds: vec![],
                status: "pending",
            })
            .collect();
        for (pid, bird) in tags_for(&tx, Some(&json))? {
            let index = marks
                .binary_search_by_key(&pid, |m| m.id)
                .expect("requested photo");
            marks[index].birds.push(bird);
        }
        for m in &mut marks {
            m.status = if !m.birds.is_empty() {
                "tagged"
            } else if require_photo(&tx, m.id)? {
                "empty"
            } else {
                "pending"
            };
        }
        let history = history(&tx)?;
        tx.commit()?;
        Ok(Changes { marks, history })
    }
}
