use super::library::*;
use anyhow::Result;
use image::{Rgb, RgbImage};
use rusqlite::{params, Connection};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{tempdir, TempDir};

fn setup() -> Result<(TempDir, Library, PathBuf)> {
    let tmp = tempdir()?;
    let lib = Library::open(&tmp.path().join("data"), tmp.path().join("cache"))?;
    let root = tmp.path().join("测试目录");
    fs::create_dir_all(root.join("上午"))?;
    fs::create_dir_all(root.join("下午"))?;
    Ok((tmp, lib, root))
}

fn jpg(path: impl AsRef<Path>) -> Result<()> {
    RgbImage::from_pixel(80, 50, Rgb([10, 125, 40])).save(path)?;
    Ok(())
}

#[test]
fn v1_upgrade_keeps_a_readable_snapshot_with_wal_changes() -> Result<()> {
    let (_dir, lib, root) = setup()?;
    let data = lib.db.parent().unwrap();
    jpg(root.join("a.jpg"))?;
    lib.import(&root, |_| {})?;
    let db = lib.conn()?;
    db.execute_batch(
        "DROP TABLE last_additions; DROP TABLE species_names;
                      PRAGMA user_version=1;
                      UPDATE photos SET note='升级前',confirmed_empty=1;",
    )?;
    let current = Library::open(data, lib.cache.clone())?;
    let photo = &current.snapshot()?.photos[0];
    assert_eq!((photo.note.as_str(), photo.status), ("升级前", "empty"));
    current.save_note(photo.id, "升级后")?;
    let backup = Connection::open_with_flags(
        data.join("library.before-v2.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let read_note = |db: &Connection| {
        db.query_row("SELECT note FROM photos", [], |row| row.get::<_, String>(0))
    };
    assert_eq!(read_note(&backup)?, "升级前");
    assert_eq!(
        backup.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?,
        1
    );
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?,
        3
    );
    Library::open(data, lib.cache.clone())?;
    assert_eq!(read_note(&db)?, "升级后");
    assert!(!data.join("library.before-v2-1.db").exists());
    Ok(())
}

#[test]
fn five_files_three_photos_and_overlapping_imports() -> Result<()> {
    let (_dir, lib, root) = setup()?;
    for relative in [
        "上午/TEST_0001.ARW",
        "上午/TEST_0001.JPG",
        "上午/TEST_0001.png",
        "上午/TEST_0002.ORF",
        "下午/TEST_0001.JPG",
        "上午/info.xmp",
    ] {
        fs::write(root.join(relative), b"example")?;
    }
    let first = lib.import(&root.join("上午"), |_| {})?;
    assert_eq!(first.added, 2);
    let parent = lib.import(&root, |_| {})?;
    assert_eq!((parent.scanned, parent.added), (5, 1));
    assert_eq!(lib.import(&root.join("下午"), |_| {})?.added, 0);
    let repeat = lib.rescan(None, false, |_| {})?;
    assert_eq!((repeat.scanned, repeat.added, repeat.updated), (5, 0, 0));
    let s = lib.snapshot()?;
    assert_eq!((s.photos.len(), s.folders.len()), (3, 3));
    assert_eq!(
        s.folders
            .iter()
            .filter(|f| f.parent_id == parent.selected)
            .count(),
        2
    );
    let group = s.photos.iter().find(|p| p.files.len() == 3).unwrap();
    assert_eq!(
        group
            .files
            .iter()
            .map(|f| f.format.as_str())
            .collect::<Vec<_>>(),
        ["JPG", "PNG", "ARW"]
    );
    Ok(())
}

#[test]
fn finished_version_keeps_private_records_and_restores_after_disconnect() -> Result<()> {
    let (dir, lib, root) = setup()?;
    let raw = root.join("上午/A.1.ORF");
    fs::write(&raw, b"raw")?;
    let id = lib.import(&root, |_| {})?.selected;
    let pid = lib.snapshot()?.photos[0].id;
    let conn = Connection::open(&lib.db)?;
    conn.execute(
        "UPDATE photos SET note=?1 WHERE id=?2",
        params!["不动\n备注", pid],
    )?;
    conn.execute("INSERT INTO photo_species VALUES(?1,'bird',1)", [pid])?;
    conn.execute("INSERT INTO species_covers VALUES('bird',?1)", [pid])?;
    let edited = raw.with_extension("JpEg");
    jpg(&edited)?;
    assert_eq!(lib.rescan(id, false, |_| {})?.added, 0);
    let s = lib.snapshot()?;
    assert_eq!(s.photos[0].files[0].format, "JPEG");
    fs::remove_file(&edited)?;
    lib.rescan(id, false, |_| {})?;
    let s = lib.snapshot()?;
    assert_eq!(s.photos[0].files[0].format, "ORF");
    assert!(s.photos[0].files[1].issue.is_some());
    let away = dir.path().join("offline");
    fs::rename(&root, &away)?;
    assert_eq!(lib.rescan(None, false, |_| {})?.offline, 1);
    assert!(lib.snapshot()?.folders.iter().all(|f| !f.online));
    fs::rename(&away, &root)?;
    jpg(&edited)?;
    let reopened = Library::open(lib.db.parent().unwrap(), lib.cache.clone())?;
    reopened.rescan(None, false, |_| {})?;
    let s = reopened.snapshot()?;
    assert_eq!(s.photos.len(), 1);
    assert_eq!((s.photos[0].id, s.photos[0].status), (pid, "tagged"));
    assert!(s.photos[0].files.iter().all(|f| f.issue.is_none()));
    let note:String=conn.query_row("SELECT note FROM photos JOIN photo_species s ON s.photo_id=photos.id
        JOIN species_covers c ON c.photo_id=s.photo_id AND c.species_id=s.species_id WHERE s.featured=1",[],|r|r.get(0))?;
    assert_eq!(note, "不动\n备注");
    assert_eq!(fs::read(raw)?, b"raw");
    Ok(())
}

#[test]
fn check_identifies_bad_version_and_skips_cycles() -> Result<()> {
    let (_dir, lib, root) = setup()?;
    jpg(root.join("a.png"))?;
    fs::write(root.join("a.jpg"), b"broken")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(&root, root.join("上午/loop"))?;
    lib.import(&root, |_| {})?;
    lib.rescan(None, true, |_| {})?;
    let s = lib.snapshot()?;
    assert_eq!(s.photos.len(), 1);
    assert_eq!(s.photos[0].files[0].format, "PNG");
    assert_eq!(s.photos[0].files[1].issue.as_deref(), Some("预览失败"));
    assert_eq!(lib.rescan(None, false, |_| {})?.updated, 0);
    assert_eq!(
        lib.snapshot()?.photos[0].files[1].issue.as_deref(),
        Some("预览失败")
    );
    jpg(root.join("a.jpg"))?;
    lib.rescan(None, true, |_| {})?;
    assert_eq!(lib.snapshot()?.photos[0].files[0].format, "JPG");
    Ok(())
}

#[test]
fn rescanning_one_folder_leaves_siblings_and_progress_alone() -> Result<()> {
    let (_dir, lib, root) = setup()?;
    let first = root.join("上午/a.jpg");
    let sibling = root.join("下午/a.jpg");
    jpg(&first)?;
    jpg(&sibling)?;
    lib.import(&root, |_| {})?;
    let before = lib.snapshot()?;
    let morning = before.folders.iter().find(|f| f.name == "上午").unwrap().id;
    let selected = before
        .photos
        .iter()
        .find(|p| p.folder_id == morning)
        .unwrap();
    let other = before
        .photos
        .iter()
        .find(|p| p.folder_id != morning)
        .unwrap();
    Connection::open(&lib.db)?.execute(
        "UPDATE photos SET confirmed_empty=1 WHERE id=?1",
        [selected.id],
    )?;
    fs::remove_file(&sibling)?;
    jpg(root.join("上午/b.jpg"))?;
    let report = lib.rescan(Some(morning), false, |_| {})?;
    assert_eq!((report.added, report.scanned), (1, 2));
    let after = lib.snapshot()?;
    assert_eq!(after.photos.len(), 3);
    assert_eq!(
        after
            .photos
            .iter()
            .find(|p| p.id == selected.id)
            .unwrap()
            .status,
        "empty"
    );
    assert!(after
        .photos
        .iter()
        .find(|p| p.id == other.id)
        .unwrap()
        .files[0]
        .issue
        .is_none());
    assert!(lib.file(other.files[0].id).is_err());
    assert_eq!(lib.rescan(None, false, |_| {})?.updated, 1);
    Ok(())
}

#[test]
#[ignore = "creates a few thousand temporary directory entries"]
fn scale() -> Result<()> {
    use std::time::Instant;
    let (_dir, lib, root) = setup()?;
    let first = root.join("上午/seed.jpg");
    jpg(&first)?;
    for n in 0..2999 {
        fs::hard_link(&first, root.join(format!("上午/{n:04}.jpg")))?;
    }
    let t = Instant::now();
    assert_eq!(lib.import(&root, |_| {})?.added, 3000);
    eprintln!("3000 initial {:?}", t.elapsed());
    let t = Instant::now();
    assert_eq!(lib.rescan(None, false, |_| {})?.updated, 0);
    eprintln!("3000 unchanged {:?}", t.elapsed());
    for n in 0..180 {
        fs::hard_link(&first, root.join(format!("下午/{n:04}.jpg")))?;
    }
    let t = Instant::now();
    assert_eq!(lib.rescan(None, false, |_| {})?.added, 180);
    eprintln!("180 added to 3000 {:?}", t.elapsed());
    let t = Instant::now();
    assert_eq!(lib.snapshot()?.photos.len(), 3180);
    eprintln!("3180 snapshot {:?}", t.elapsed());
    Ok(())
}

use super::annotations::{Catalogue, Edit, Scope};

// Build a tiny artificial tree in each test's temporary directory.
fn catalogue(dir: &Path) -> Result<Catalogue> {
    let path = dir.join("fixture.db");
    if !path.exists() {
        let mut db = Connection::open(&path)?;
        let tx = db.transaction()?;
        tx.execute_batch(include_str!("../../taxonomy/schema.sql"))?;
        tx.execute_batch(
            "INSERT INTO metadata VALUES('release','AviList test');
            INSERT INTO taxa(seq,rank,parent_seq,scientific) VALUES
            (1,'order',NULL,'Order'),(2,'family',1,'Family'),(3,'genus',2,'Genus');",
        )?;
        for n in 1..=24 {
            let id = format!("avibase-{n:08}");
            let name = match n {
                1 => "甲鸟".to_owned(),
                2 => "乙鸟".to_owned(),
                _ => format!("样例鸟{n}"),
            };
            tx.execute(
                "INSERT INTO taxa(seq,rank,parent_seq,scientific,zh,avibase_id)
                        VALUES(?1,'species',3,?2,?3,?4)",
                params![n + 3, format!("Species {n}"), name, id],
            )?;
            tx.execute(
                "INSERT INTO search_terms VALUES(?1,?2,'test')",
                params![name, id],
            )?;
        }
        tx.execute(
            "INSERT INTO distributions VALUES('avibase-00000001','CN','test','test')",
            [],
        )?;
        for term in ["示例", "sl", "shili", "testname", "testalias"] {
            tx.execute(
                "INSERT INTO search_terms VALUES(?1,'avibase-00000003','test')",
                [term],
            )?;
        }
        tx.commit()?;
    }
    Ok(Catalogue(path))
}

#[test]
fn bundled_catalogue_supports_search_backup_and_local_override() -> Result<()> {
    let (dir, lib, _) = setup()?;
    let bundled =
        Catalogue(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.cache/public/taxonomy.db"));
    bundled.validate()?;
    assert_eq!(lib.status(&bundled)?.total, 11172);
    let tree = bundled.classification()?;
    let first = tree.taxa.iter().find(|t| t.id.is_some()).unwrap();
    let name = first
        .english
        .as_ref()
        .unwrap()
        .to_lowercase()
        .replace(' ', "");
    let found = bundled.search(&lib, &name, Scope::Picker)?;
    assert_eq!(found.first().map(|b| &b.id), first.id.as_ref());
    let local = catalogue(dir.path())?;
    let change = lib.prepare(&bundled, Operation::Update, Some(&local.0))?;
    let saved = lib.apply(&bundled, change)?;
    assert!(lib.local_backup(&saved.name)?.exists());
    assert_eq!(lib.status(&bundled)?.total, 24);
    let reset = lib.prepare(&bundled, Operation::Builtin, None)?;
    lib.apply(&bundled, reset)?;
    assert_eq!(lib.status(&bundled)?.total, 11172);
    Ok(())
}

#[test]
fn offline_search_and_private_index() -> Result<()> {
    let (dir, lib, root) = setup()?;
    jpg(root.join("a.jpg"))?;
    lib.import(&root, |_| {})?;
    let c = catalogue(dir.path())?;
    for text in ["sl", "样例鸟3", "示例", "shili", "testname", "testalias"] {
        assert!(
            c.search(&lib, text, Scope::Picker)?
                .iter()
                .any(|b| b.zh == "样例鸟3"),
            "{text}"
        );
    }
    assert!(c.search(&lib, "sl", Scope::Collected)?.is_empty());
    let bird = c.search(&lib, "样例鸟3", Scope::Picker)?[0].clone();
    let id = lib.snapshot()?.photos[0].id;
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![id],
            species_id: bird.id.clone(),
        },
    )?;
    assert_eq!(c.search(&lib, "sl", Scope::Collected)?[0].id, bird.id);
    assert_eq!(c.search(&lib, "", Scope::Picker)?[0].id, bird.id);
    lib.edit(
        &c,
        Edit::Remove {
            id,
            species_id: bird.id,
        },
    )?;
    assert!(c.search(&lib, "sl", Scope::Collected)?.is_empty());
    assert_eq!(lib.snapshot()?.photos[0].status, "pending");
    Ok(())
}

#[test]
fn undo_only_new_rows_and_restore_prior_empty_flags() -> Result<()> {
    let (dir, lib, root) = setup()?;
    for n in 0..4 {
        jpg(root.join(format!("{n}.jpg")))?;
    }
    lib.import(&root, |_| {})?;
    let ids: Vec<_> = lib.snapshot()?.photos.iter().map(|p| p.id).collect();
    let c = catalogue(dir.path())?;
    let egret = c.search(&lib, "甲鸟", Scope::Picker)?[0].id.clone();
    let heron = c.search(&lib, "乙鸟", Scope::Picker)?[0].id.clone();
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![ids[0]],
            species_id: egret.clone(),
        },
    )?;
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![ids[1]],
            species_id: heron.clone(),
        },
    )?;
    lib.edit(
        &c,
        Edit::Empty {
            id: ids[2],
            value: true,
        },
    )?;
    lib.save_note(ids[0], "原备注")?;
    lib.save_note(ids[1], "另一份")?;
    let result = lib.edit(
        &c,
        Edit::Add {
            ids: vec![ids[3], ids[1], ids[0], ids[2], ids[1]],
            species_id: egret.clone(),
        },
    )?;
    assert_eq!(result.history.undo_count, 3);
    assert_eq!(result.marks.len(), 3);
    assert!(lib
        .edit(
            &c,
            Edit::Empty {
                id: ids[1],
                value: true
            }
        )
        .is_err());
    assert_eq!(
        lib.edit(
            &c,
            Edit::Add {
                ids: ids.clone(),
                species_id: egret
            }
        )?
        .marks
        .len(),
        0
    );
    assert_eq!(lib.snapshot()?.photos[1].birds.len(), 2);
    lib.save_note(ids[2], "批量后\n手记")?;
    let lib = Library::open(lib.db.parent().unwrap(), lib.cache.clone())?;
    let undo = lib.edit(&c, Edit::Undo)?;
    assert_eq!(undo.history.undo_count, 0);
    let s = lib.snapshot()?;
    assert_eq!(
        s.photos.iter().map(|p| p.status).collect::<Vec<_>>(),
        ["tagged", "tagged", "empty", "pending"]
    );
    assert_eq!(s.photos[0].birds[0].zh, "甲鸟");
    assert_eq!(s.photos[1].birds[0].id, heron);
    assert_eq!(s.photos[2].note, "批量后\n手记");
    assert!(lib.edit(&c, Edit::Undo).is_err());
    Ok(())
}

#[test]
fn copy_does_not_touch_notes_and_failed_batch_rolls_back() -> Result<()> {
    let (dir, lib, root) = setup()?;
    jpg(root.join("a.jpg"))?;
    jpg(root.join("b.jpg"))?;
    lib.import(&root, |_| {})?;
    let s = lib.snapshot()?;
    let (a, b) = (s.photos[0].id, s.photos[1].id);
    let c = catalogue(dir.path())?;
    lib.save_note(a, "这张")?;
    lib.save_note(b, "下一张")?;
    assert_eq!(lib.snapshot()?.photos[0].status, "pending");
    let bird = c.search(&lib, "甲鸟", Scope::Picker)?[0].id.clone();
    assert!(lib
        .edit(
            &c,
            Edit::Add {
                ids: vec![a, 99999],
                species_id: bird.clone()
            }
        )
        .is_err());
    assert!(lib
        .edit(
            &c,
            Edit::Add {
                ids: vec![a],
                species_id: "fake".into()
            }
        )
        .is_err());
    assert!(lib.snapshot()?.photos[0].birds.is_empty());
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![a],
            species_id: bird,
        },
    )?;
    lib.edit(&c, Edit::Copy { id: b, previous: a })?;
    let second = &s.photos[1];
    jpg(root.join(format!("{}.png", second.stem)))?;
    lib.rescan(None, false, |_| {})?;
    let after = lib.snapshot()?;
    assert_eq!(after.photos[1].files.len(), 2);
    assert_eq!(after.photos[1].note, "下一张");
    assert_eq!(after.photos[1].birds[0].zh, "甲鸟");
    lib.save_note(b, "")?;
    lib.edit(&c, Edit::Undo)?;
    let s = lib.snapshot()?;
    assert_eq!(s.photos[0].note, "这张");
    assert!(s.photos[1].note.is_empty() && s.photos[1].birds.is_empty());
    Ok(())
}

#[test]
fn complete_classification_and_search_have_no_picker_limit() -> Result<()> {
    let (dir, lib, _) = setup()?;
    let c = catalogue(dir.path())?;
    let tree = c.classification()?;
    assert_eq!(tree.release, "AviList test");
    let rows: std::collections::HashMap<_, _> = tree.taxa.iter().map(|n| (n.seq, n)).collect();
    assert_eq!(tree.taxa.iter().filter(|n| n.id.is_some()).count(), 24);
    let mut node = tree
        .taxa
        .iter()
        .find(|n| n.zh.as_deref() == Some("甲鸟"))
        .unwrap();
    assert!(node.china);
    for rank in ["species", "genus", "family", "order"] {
        assert_eq!(node.rank, rank);
        if let Some(parent) = node.parent {
            node = rows[&parent];
        }
    }
    assert!(node.parent.is_none());
    assert_eq!(c.search(&lib, "鸟", Scope::Picker)?.len(), 20);
    assert!(c.search(&lib, "鸟", Scope::Full)?.len() > 20);
    assert!(c.search(&lib, "鸟", Scope::Collected)?.is_empty());
    Ok(())
}

#[test]
fn features_and_covers_are_independent_per_species_and_survive_restart() -> Result<()> {
    let (dir, lib, root) = setup()?;
    jpg(root.join("a.jpg"))?;
    jpg(root.join("b.jpg"))?;
    lib.import(&root, |_| {})?;
    let photos = lib.snapshot()?.photos;
    let (a, b) = (photos[0].id, photos[1].id);
    let c = catalogue(dir.path())?;
    let egret = "avibase-00000001".to_string();
    let heron = "avibase-00000002".to_string();
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![a, b],
            species_id: egret.clone(),
        },
    )?;
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![a],
            species_id: heron.clone(),
        },
    )?;
    lib.edit(
        &c,
        Edit::Feature {
            id: a,
            species_id: egret.clone(),
            value: true,
        },
    )?;
    let cover = |id, s: &String, value| Edit::Cover {
        id,
        species_id: s.clone(),
        value,
    };
    assert!(lib.edit(&c, cover(b, &heron, true)).is_err());
    assert!(lib
        .edit(
            &c,
            Edit::Feature {
                id: b,
                species_id: heron.clone(),
                value: true
            }
        )
        .is_err());
    lib.edit(&c, cover(a, &heron, true))?;
    lib.edit(&c, cover(b, &egret, true))?;
    let changed = lib.edit(&c, cover(a, &egret, true))?;
    assert_eq!(changed.marks.len(), 2);
    assert!(!changed.marks[1].birds[0].cover);
    lib.rescan(None, false, |_| {})?;
    let lib = Library::open(lib.db.parent().unwrap(), lib.cache.clone())?;
    let photos = lib.snapshot()?.photos;
    assert!(photos[0].birds[0].featured && photos[0].birds[0].cover);
    assert!(!photos[0].birds[1].featured && photos[0].birds[1].cover);
    let undo = lib.edit(&c, Edit::Undo)?;
    assert_eq!(undo.marks[0].birds.len(), 1);
    assert!(undo.marks[0].birds[0].cover && undo.marks[0].birds[0].featured);
    lib.edit(&c, cover(a, &egret, false))?;
    let off = lib.edit(
        &c,
        Edit::Feature {
            id: a,
            species_id: egret.clone(),
            value: false,
        },
    )?;
    assert!(!off.marks[0].birds[0].cover && !off.marks[0].birds[0].featured);
    lib.edit(&c, cover(a, &egret, true))?;
    lib.edit(
        &c,
        Edit::Remove {
            id: a,
            species_id: egret,
        },
    )?;
    assert!(lib.snapshot()?.photos[0].birds.is_empty());
    assert_eq!(
        lib.conn()?
            .query_row("SELECT count(*) FROM species_covers", [], |r| r
                .get::<_, i64>(0))?,
        0
    );
    Ok(())
}

use super::maintenance::Operation;

fn sample_records() -> Result<(TempDir, Library, PathBuf)> {
    let (dir, lib, root) = setup()?;
    jpg(root.join("a.jpg"))?;
    fs::write(root.join("a.ORF"), b"sample")?;
    jpg(root.join("b.jpg"))?;
    lib.import(&root, |_| {})?;
    let c = catalogue(dir.path())?;
    let s = lib.snapshot()?;
    let a = s.photos.iter().find(|p| p.stem == "a").unwrap().id;
    let b = s.photos.iter().find(|p| p.stem == "b").unwrap().id;
    let egret = "avibase-00000001".to_string();
    lib.edit(&c, Edit::Empty { id: b, value: true })?;
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![a],
            species_id: egret.clone(),
        },
    )?;
    lib.edit(
        &c,
        Edit::Add {
            ids: vec![a],
            species_id: "avibase-00000002".into(),
        },
    )?;
    lib.edit(
        &c,
        Edit::Cover {
            id: a,
            species_id: egret.clone(),
            value: true,
        },
    )?;
    lib.edit(
        &c,
        Edit::Feature {
            id: a,
            species_id: egret,
            value: true,
        },
    )?;
    lib.save_note(a, "记录\n第二行")?;
    Ok((dir, lib, root))
}

fn fixture_catalogue(dir: &Path) -> Result<PathBuf> {
    let path = dir.join("test-taxonomy.db");
    fs::copy(catalogue(dir)?.0, &path)?;
    let db = Connection::open(&path)?;
    db.execute_batch("PRAGMA foreign_keys=OFF;
        UPDATE metadata SET value='AviList fixture' WHERE key='release';
        UPDATE taxa SET zh='测试甲鸟' WHERE avibase_id='avibase-00000001';
        UPDATE search_terms SET term='测试甲鸟' WHERE term='甲鸟' AND avibase_id='avibase-00000001';
        UPDATE taxa SET avibase_id='avibase-AABBCCDD' WHERE avibase_id='avibase-00000002';
        UPDATE taxon_names SET avibase_id='avibase-AABBCCDD' WHERE avibase_id='avibase-00000002';
        UPDATE search_terms SET avibase_id='avibase-AABBCCDD' WHERE avibase_id='avibase-00000002';
        UPDATE distributions SET avibase_id='avibase-AABBCCDD' WHERE avibase_id='avibase-00000002';")?;
    Ok(path)
}

#[test]
fn archive_restores_wal_records_and_saves_pre_restore_state() -> Result<()> {
    let (dir, lib, root) = sample_records()?;
    let c = catalogue(dir.path())?;
    let wal = lib.conn()?;
    wal.execute("UPDATE photos SET note='新备注' WHERE stem='b'", [])?;
    let external = dir.path().join("异地备份");
    let backup = lib.backup(&c, &external, "manual")?;
    let path = external.join(&backup.name);
    let old = fs::read(&path)?;
    let fresh = Library::open(&dir.path().join("restored"), dir.path().join("fresh-cache"))?;
    jpg(root.join("c.jpg"))?;
    fresh.import(&root, |_| {})?;
    let stage = fresh.prepare(&c, Operation::Restore, Some(&path))?;
    assert!(stage.plan.packed);
    assert_eq!(
        (
            stage.plan.library.photos,
            stage.plan.library.files,
            stage.plan.library.notes
        ),
        (2, 3, 2)
    );
    let automatic = fresh.apply(&c, stage)?;
    assert_eq!(fs::read(&path)?, old);
    let s = fresh.snapshot()?;
    let a = s.photos.iter().find(|p| p.stem == "a").unwrap();
    assert_eq!(
        (a.files.len(), a.birds.len(), a.note.as_str()),
        (2, 2, "记录\n第二行")
    );
    assert!(a.birds.iter().any(|b| b.cover && b.featured));
    let b = s.photos.iter().find(|p| p.stem == "b").unwrap();
    assert_eq!((b.status, b.note.as_str()), ("empty", "新备注"));
    assert_eq!(s.history.undo_count, 1);
    assert!(fresh.file(a.files[0].id)?.exists());
    let previous = fresh.prepare(
        &c,
        Operation::Restore,
        Some(&fresh.local_backup(&automatic.name)?),
    )?;
    fresh.apply(&c, previous)?;
    assert_eq!(fresh.snapshot()?.photos.len(), 3);
    assert!(fresh.snapshot()?.photos.iter().all(|p| p.birds.is_empty()));
    Ok(())
}

#[test]
fn catalogue_update_keeps_aliases_and_unresolved_ids_then_rolls_back() -> Result<()> {
    let (dir, lib, _) = sample_records()?;
    let c = catalogue(dir.path())?;
    let candidate = fixture_catalogue(dir.path())?;
    let stage = lib.prepare(&c, Operation::Update, Some(&candidate))?;
    assert_eq!(
        (stage.plan.renamed, stage.plan.added, stage.plan.removed),
        (1, 1, 1)
    );
    assert_eq!(stage.plan.changes.len(), 2);
    assert_eq!(stage.plan.changes[0].id, "avibase-00000002");
    assert!(stage.plan.changes[0].after.is_none());
    fs::remove_file(candidate)?;
    let backup = lib.apply(&c, stage)?;
    assert!(lib.local_backup(&backup.name)?.exists());
    let lib = Library::open(lib.db.parent().unwrap(), lib.cache.clone())?;
    let active = lib.current(&c)?;
    assert_eq!(active.classification()?.release, "AviList fixture");
    let s = lib.snapshot()?;
    assert_eq!(s.history.review.len(), 1);
    assert_eq!(s.history.review[0].zh, "乙鸟");
    assert_eq!(s.history.review[0].id, "avibase-00000002");
    assert!(!s.history.recent.iter().any(|b| b.zh == "乙鸟"));
    let a = s.photos.iter().find(|p| p.stem == "a").unwrap();
    assert!(a
        .birds
        .iter()
        .any(|b| b.zh == "测试甲鸟" && b.cover && b.featured));
    assert_eq!(
        active.search(&lib, "甲鸟", Scope::Collected)?[0].zh,
        "测试甲鸟"
    );
    assert_eq!(a.note, "记录\n第二行");
    lib.save_note(a.id, "更新后的备注")?;
    let after = lib.backup(&active, &lib.backups(), "manual")?;
    let rollback = lib.prepare(&c, Operation::Rollback, None)?;
    lib.apply(&c, rollback)?;
    let s = lib.snapshot()?;
    assert!(s.history.review.is_empty());
    assert!(s.photos.iter().any(|p| p.note == "更新后的备注"));
    assert_eq!(lib.status(&c)?.release, "AviList test");
    let fresh = Library::open(&dir.path().join("new"), dir.path().join("new-cache"))?;
    let restore = fresh.prepare(
        &c,
        Operation::Restore,
        Some(&lib.local_backup(&after.name)?),
    )?;
    fresh.apply(&c, restore)?;
    assert_eq!(
        fresh.current(&c)?.classification()?.release,
        "AviList fixture"
    );
    assert_eq!(fresh.snapshot()?.history.review.len(), 1);
    assert_eq!(
        fresh
            .current(&c)?
            .search(&fresh, "甲鸟", Scope::Collected)?[0]
            .zh,
        "测试甲鸟"
    );
    Ok(())
}

#[test]
fn damaged_wrong_or_stale_input_never_overwrites_library() -> Result<()> {
    let (dir, lib, _) = sample_records()?;
    let c = catalogue(dir.path())?;
    let path = lib.local_backup(&lib.backup(&c, &lib.backups(), "manual")?.name)?;
    let stage = lib.prepare(&c, Operation::Restore, Some(&path))?;
    let first = lib.snapshot()?.photos[0].id;
    lib.save_note(first, "预览后有修改")?;
    assert!(lib.apply(&c, stage).is_err());
    assert!(lib.prepare(&c, Operation::Update, Some(&path)).is_err());
    assert!(lib.prepare(&c, Operation::Update, Some(&c.0)).is_err());
    assert!(lib.prepare(&c, Operation::Restore, Some(&c.0)).is_err());
    Connection::open(&path)?.execute("UPDATE birdhub_backup SET library_hash='bad'", [])?;
    assert!(lib.prepare(&c, Operation::Restore, Some(&path)).is_err());
    let invalid = fixture_catalogue(dir.path())?;
    Connection::open(&invalid)?.execute(
        "DELETE FROM search_terms WHERE avibase_id='avibase-00000001'",
        [],
    )?;
    assert!(lib.prepare(&c, Operation::Update, Some(&invalid)).is_err());
    assert!(lib.local_backup("../library.db").is_err());
    assert_eq!(lib.snapshot()?.photos[0].note, "预览后有修改");
    assert_eq!(lib.current(&c)?.0, c.0);
    Ok(())
}

#[test]
fn restore_rolls_back_on_transaction_failure_and_keeps_safety_copy() -> Result<()> {
    let (dir, lib, _) = sample_records()?;
    let c = catalogue(dir.path())?;
    lib.conn()?
        .execute("UPDATE photos SET note='相同的备注'", [])?;
    let file = lib.local_backup(&lib.backup(&c, &lib.backups(), "manual")?.name)?;
    // Force a constraint failure during the INSERT after the DELETEs, without
    // adding a trigger to a database intended to be a recovery snapshot.
    lib.conn()?.execute_batch(
        "UPDATE photos SET note='不可丢失'||id;
        CREATE UNIQUE INDEX simulate_failure ON photos(note);",
    )?;
    let stage = lib.prepare(&c, Operation::Restore, Some(&file))?;
    assert!(lib.apply(&c, stage).is_err());
    assert!(lib
        .snapshot()?
        .photos
        .iter()
        .all(|p| p.note.starts_with("不可丢失")));
    assert_eq!(lib.saved_backups()?.len(), 2);
    assert_eq!(lib.current(&c)?.0, c.0);
    Ok(())
}

#[test]
fn legacy_database_is_migrated_only_in_staging_and_missing_originals_are_retained() -> Result<()> {
    let (dir, lib, root) = sample_records()?;
    let c = catalogue(dir.path())?;
    let path = dir.path().join("prior.db");
    lib.conn()?
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])?;
    Connection::open(&path)?.execute_batch(
        "DROP TABLE unmatched; DROP TABLE catalogue_slots;
        DROP TABLE former_terms; PRAGMA user_version=2;",
    )?;
    let original = fs::read(&path)?;
    fs::rename(root, dir.path().join("offline"))?;
    let stage = lib.prepare(&c, Operation::Restore, Some(&path))?;
    assert!(!stage.plan.packed);
    lib.apply(&c, stage)?;
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(lib.status(&c)?.release, c.classification()?.release);
    let s = lib.snapshot()?;
    assert!(s.folders.iter().all(|f| !f.online));
    assert_eq!(s.photos.len(), 2);
    assert!(s
        .photos
        .iter()
        .any(|p| p.birds.iter().any(|b| b.featured && b.cover)));
    Ok(())
}

#[test]
fn failed_safety_backup_prevents_catalogue_switch() -> Result<()> {
    let (dir, lib, _) = sample_records()?;
    let c = catalogue(dir.path())?;
    let stage = lib.prepare(&c, Operation::Update, Some(&fixture_catalogue(dir.path())?))?;
    fs::write(lib.backups(), b"occupied")?;
    let result = lib.apply(&c, stage).unwrap_err();
    assert!(result.to_string().contains("自动备份失败"));
    assert_eq!(lib.current(&c)?.0, c.0);
    assert!(lib.snapshot()?.history.review.is_empty());
    Ok(())
}
