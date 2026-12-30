//! Synchronous preview jobs for a bounded background worker, independent of Tauri.
mod jpeg;
mod raw;

use anyhow::{anyhow, ensure, Context, Result};
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageReader};
use raw::Raw;
pub use raw::{Embedded, RawMetadata};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};
use tempfile::NamedTempFile;

// Avoid concurrent full sensor buffers when users flip through a burst.
static DEVELOP: Mutex<()> = Mutex::new(());
const REVISION: &str = concat!("preview-v4-", env!("LIBRAW_REV"));

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Strip,
    Cover,
    Annotate,
    Detail,
    /// Compare camera rendering to the full LibRaw path even when full-size JPEG exists.
    Develop,
}

impl Size {
    fn edge(self) -> Option<u32> {
        match self {
            Self::Strip => Some(320),
            Self::Cover => Some(640),
            Self::Annotate => Some(2560),
            Self::Detail | Self::Develop => None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub source: Source,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Cached,
    Finished,
    Embedded(i32),
    Developed,
}

pub fn inspect(path: &Path) -> Result<RawMetadata> {
    Ok(Raw::open(path)?.info.clone())
}

fn candidates(thumbs: &[Embedded], target: u32) -> Vec<i32> {
    let mut ids: Vec<_> = (0..thumbs.len())
        .filter(|&i| {
            let longest = thumbs[i].width.max(thumbs[i].height);
            longest == 0 || longest >= target
        })
        .collect();
    ids.sort_by_key(|&i| {
        let edge = thumbs[i].width.max(thumbs[i].height);
        (edge == 0, edge, thumbs[i].bytes)
    });
    if thumbs.is_empty() {
        return vec![-1]; // LibRaw's default thumbnail
    }
    ids.into_iter().map(|i| i as i32).collect()
}

// Measure the midtones on a sparse grid so that zooming into a developed RAW
// doesn't jump from the camera exposure to LibRaw's default auto-brightening.
fn brightness(img: &DynamicImage) -> f32 {
    use image::GenericImageView;
    let mut values = Vec::new();
    for y in (0..img.height()).step_by((img.height() / 96).max(1) as usize) {
        for x in (0..img.width()).step_by((img.width() / 96).max(1) as usize) {
            let [r, g, b, _] = img.get_pixel(x, y).0;
            values.push((54 * u32::from(r) + 183 * u32::from(g) + 19 * u32::from(b)) >> 8);
        }
    }
    let index = values.len() * 3 / 4;
    *values.select_nth_unstable(index).1 as f32
}

fn match_brightness(img: &mut DynamicImage, target: f32) {
    let current = brightness(img);
    if current < 8. || target < 8. || current > 225. || target > 225. {
        return;
    }
    let gain = (target / current).clamp(0.6, 1.9);
    if (gain - 1.).abs() < 0.04 {
        return;
    }
    // Roll off highlights above the reference level, keeping white at white.
    let mut table = [0u8; 256];
    for (value, out) in table.iter_mut().enumerate() {
        let x = value as f32;
        let base = current * gain;
        let y = if x <= current {
            x * gain
        } else {
            base + (255. - base) * (x - current) / (255. - current)
        };
        *out = y.round() as u8;
    }
    if let Some(rgb) = img.as_mut_rgb8() {
        for channel in rgb.as_mut() {
            *channel = table[*channel as usize];
        }
    }
}

fn load(path: &Path, size: Size) -> Result<(DynamicImage, Orientation, Source)> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
        let mut decoder = ImageReader::open(path)?
            .with_guessed_format()?
            .into_decoder()?;
        let orientation = decoder.orientation()?;
        return Ok((
            DynamicImage::from_decoder(decoder)?,
            orientation,
            Source::Finished,
        ));
    }
    if size != Size::Develop {
        let mut raw = Raw::open(path)?;
        let max = raw.info.width.max(raw.info.height);
        let target = size.edge().unwrap_or(max).min(max);
        for index in candidates(&raw.info.embedded, target) {
            if let Ok((img, orientation)) = raw.embedded(index, size.edge()) {
                if img.width().max(img.height()) >= target {
                    return Ok((img, orientation, Source::Embedded(index)));
                }
            }
        }
    }
    // Reopen after a failed thumbnail: LibRaw may have recycled the handle.
    let _permit = DEVELOP.lock().map_err(|_| anyhow!("decoder unavailable"))?;
    let reference = {
        let mut raw = Raw::open(path)?;
        candidates(&raw.info.embedded, 320)
            .into_iter()
            .find_map(|i| {
                raw.embedded(i, Some(320))
                    .ok()
                    .map(|(img, _)| brightness(&img))
            })
    };
    let mut img = Raw::open(path)?.develop()?;
    if let Some(level) = reference {
        match_brightness(&mut img, level);
    }
    Ok((img, Orientation::NoTransforms, Source::Developed))
}

fn key(input: &Path, size: Size) -> Result<String> {
    let mut file = File::open(input)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "expected a regular file");
    let mut h = Sha256::new();
    h.update(REVISION.as_bytes());
    h.update([size as u8]);
    h.update(input.as_os_str().as_encoded_bytes());
    h.update(meta.len().to_le_bytes());
    h.update(
        meta.modified()?
            .duration_since(UNIX_EPOCH)?
            .as_nanos()
            .to_le_bytes(),
    );
    // Header changes include orientation changes even if mtime and file size are preserved.
    let mut header = vec![0; meta.len().min(65536) as usize];
    file.read_exact(&mut header)?;
    h.update(header);
    Ok(format!("{:x}", h.finalize()))
}

fn cache_hit(path: &Path) -> Option<Preview> {
    let mut file = File::open(path).ok()?;
    let mut tail = [0u8; 2];
    file.seek(SeekFrom::End(-2)).ok()?;
    file.read_exact(&mut tail).ok()?;
    if tail != [0xff, 0xd9] {
        return None;
    }
    let (width, height) = image::image_dimensions(path).ok()?;
    Some(Preview {
        path: path.to_owned(),
        width,
        height,
        source: Source::Cached,
    })
}

/// Return an upright JPEG in the separate cache. The input is always read-only.
pub fn render(input: &Path, cache: &Path, size: Size) -> Result<Preview> {
    let path = fs::canonicalize(input)?;
    let fingerprint = key(&path, size)?;
    let destination = cache.join(format!("{fingerprint}.jpg"));
    if let Some(hit) = cache_hit(&destination) {
        return Ok(hit);
    }
    let (mut img, orientation, source) =
        load(&path, size).with_context(|| format!("previewing {}", input.display()))?;
    if let Some(edge) = size.edge() {
        if img.width().max(img.height()) > edge {
            img = jpeg::fit(img, edge)?;
        }
    }
    // A 33 MP portrait can rotate after resizing, without an extra full-size copy.
    img.apply_orientation(orientation);
    let (width, height) = (img.width(), img.height());
    fs::create_dir_all(cache)?;
    let mut tmp = NamedTempFile::new_in(cache)?;
    {
        let quality = if size.edge().is_some() { 90 } else { 95 };
        tmp.write_all(&jpeg::encode(&img.into_rgb8(), quality)?)?;
    }
    ensure!(
        key(&path, size)? == fingerprint,
        "input changed during preview"
    );
    tmp.persist(&destination)?;
    Ok(Preview {
        path: destination,
        width,
        height,
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_smallest_sufficient_and_falls_back_when_too_small() {
        let items = [1616, 160, 7008].map(|width| Embedded {
            width,
            ..Default::default()
        });
        assert_eq!(candidates(&items, 320), [0, 2]);
        assert_eq!(candidates(&items, 2560), [2]);
        assert!(candidates(&items, 7100).is_empty());
    }
}
