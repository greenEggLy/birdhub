use anyhow::Result;
use birdhub_preview::{render, Size, Source};
use image::{Rgb, RgbImage};
use std::{fs, process::Command};
use tempfile::tempdir;

#[test]
fn separate_paths_and_sizes_repair_truncated_cache() -> Result<()> {
    let dir = tempdir()?;
    let cache = dir.path().join("cache");
    let first = dir.path().join("一 号/照片.PNG");
    let second = dir.path().join("二号/照片.PNG");
    for file in [&first, &second] {
        fs::create_dir_all(file.parent().unwrap())?;
        RgbImage::from_pixel(800, 600, Rgb([44, 5, 17])).save(file)?;
    }
    let input = fs::read(&first)?;
    let p = render(&first, &cache, Size::Strip)?;
    assert_eq!(p.source, Source::Finished);
    assert_eq!((p.width, p.height), (320, 240));
    assert_eq!(render(&first, &cache, Size::Strip)?.source, Source::Cached);
    assert_ne!(p.path, render(&second, &cache, Size::Strip)?.path);
    let large = render(&first, &cache, Size::Annotate)?;
    assert_ne!(p.path, large.path);
    assert_eq!((large.width, large.height), (800, 600));

    let bytes = fs::read(&p.path)?;
    fs::write(&p.path, &bytes[..bytes.len() - 6])?;
    assert_eq!(
        render(&first, &cache, Size::Strip)?.source,
        Source::Finished
    );
    assert_eq!(fs::read(&p.path)?, bytes);
    assert_eq!(fs::read(&first)?, input);
    Ok(())
}

#[test]
fn replacement_even_with_same_length_and_mtime() -> Result<()> {
    let dir = tempdir()?;
    let cache = dir.path().join("cache");
    let file = dir.path().join("IMG.jpeg");
    RgbImage::from_pixel(48, 24, Rgb([30, 20, 10])).save(&file)?;
    let original = fs::metadata(&file)?;
    let first = render(&file, &cache, Size::Cover)?;
    // Alter a JPEG comment while preserving the timestamp and byte count.
    let mut data = fs::read(&file)?;
    let comment = [0xff, 0xfe, 0, 3, b'a'];
    data.splice(2..2, comment);
    fs::write(&file, &data)?;
    let commented = render(&file, &cache, Size::Cover)?;
    assert_ne!(first.path, commented.path);
    let modified = file.metadata()?.modified()?;
    data[6] = b'b';
    fs::write(&file, &data)?;
    fs::File::options()
        .write(true)
        .open(&file)?
        .set_modified(modified)?;
    assert_eq!(
        file.metadata()?.len(),
        original.len() + comment.len() as u64
    );
    assert_eq!(file.metadata()?.modified()?, modified);
    let replaced = render(&file, &cache, Size::Cover)?;
    assert_ne!(commented.path, replaced.path);
    assert_eq!(replaced.source, Source::Finished);
    Ok(())
}

#[test]
fn invalid_raw_does_not_stop_the_next_file() -> Result<()> {
    let dir = tempdir()?;
    let bad = dir.path().join("bad.ORF");
    fs::write(&bad, b"missing image data")?;
    let good = dir.path().join("good.JPG");
    RgbImage::new(16, 20).save(&good)?;
    let result = Command::new(env!("CARGO_BIN_EXE_birdhub-preview"))
        .arg(dir.path().join("cache"))
        .arg(bad)
        .arg(good)
        .output()?;
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("bad.ORF"));
    let rows = String::from_utf8(result.stdout)?;
    assert_eq!(rows.lines().count(), 3);
    for row in rows.lines() {
        let record: serde_json::Value = serde_json::from_str(row)?;
        assert_eq!(record["file"], "good.JPG");
        assert_eq!(record["preview"]["source"], "finished");
    }
    Ok(())
}
