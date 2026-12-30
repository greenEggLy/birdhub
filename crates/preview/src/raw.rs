//! The only unsafe boundary is the pinned bridge in native/bridge.cpp.
use anyhow::{bail, ensure, Result};
use image::{metadata::Orientation, DynamicImage, ImageFormat, RgbImage};
use serde::Serialize;
use std::{
    ffi::{c_char, c_void, CStr},
    path::Path,
    ptr, slice,
};

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[repr(C)]
pub struct Embedded {
    pub width: u32,
    pub height: u32,
    pub flip: u32,
    pub bytes: u32,
}

#[repr(C)]
struct RawInfo {
    width: u32,
    height: u32,
    flip: u32,
    count: u32,
    make: [u8; 64],
    model: [u8; 64],
    thumbs: [Embedded; 8],
}

extern "C" {
    fn bh_open(path: *const c_void, info: *mut RawInfo, raw: *mut *mut c_void) -> i32;
    fn bh_close(raw: *mut c_void);
    fn bh_error(code: i32) -> *const c_char;
    fn bh_thumb(raw: *mut c_void, index: i32, bytes: *mut *const u8, len: *mut u32) -> i32;
    fn bh_process(raw: *mut c_void, width: *mut i32, height: *mut i32) -> i32;
    fn bh_copy(raw: *mut c_void, pixels: *mut u8, size: usize) -> i32;
}

fn check(code: i32) -> Result<()> {
    if code != 0 {
        // SAFETY: libraw_strerror returns a static NUL-terminated string.
        let reason = unsafe { CStr::from_ptr(bh_error(code)) };
        bail!("LibRaw {code}: {}", reason.to_string_lossy());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct RawMetadata {
    pub make: String,
    pub model: String,
    pub width: u32,
    pub height: u32,
    pub flip: u32,
    pub embedded: Vec<Embedded>,
}

pub(crate) struct Raw {
    handle: *mut c_void,
    pub info: RawMetadata,
}

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: Raw is the sole owner and is constructed only after successful open.
        unsafe { bh_close(self.handle) };
    }
}

fn orientation(flip: u32) -> Orientation {
    // LibRaw's three flip bits differ from the EXIF orientation value.
    let exif = [1, 2, 4, 3, 5, 8, 6, 7]
        .get(flip as usize)
        .copied()
        .unwrap_or(1);
    Orientation::from_exif(exif).unwrap()
}

fn label(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
}

impl Raw {
    pub fn open(path: &Path) -> Result<Self> {
        #[cfg(windows)]
        let native = {
            use std::os::windows::ffi::OsStrExt;
            let mut buf: Vec<u16> = path.as_os_str().encode_wide().collect();
            ensure!(!buf.contains(&0), "invalid path");
            buf.push(0);
            buf
        };
        #[cfg(unix)]
        let native = {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::CString::new(path.as_os_str().as_bytes())?
        };

        // SAFETY: RawInfo is POD; the bridge initializes it while native is alive.
        let mut info: RawInfo = unsafe { std::mem::zeroed() };
        let mut handle = ptr::null_mut();
        check(unsafe { bh_open(native.as_ptr().cast(), &mut info, &mut handle) })?;
        ensure!(!handle.is_null(), "missing decoder handle");
        Ok(Self {
            handle,
            info: RawMetadata {
                make: label(&info.make),
                model: label(&info.model),
                width: info.width,
                height: info.height,
                flip: info.flip,
                embedded: info.thumbs[..info.count as usize].to_vec(),
            },
        })
    }

    pub fn embedded(
        &mut self,
        index: i32,
        edge: Option<u32>,
    ) -> Result<(DynamicImage, Orientation)> {
        let mut data = ptr::null();
        let mut size = 0;
        // SAFETY: exclusive handle; the returned byte slice is consumed before
        // another LibRaw operation or drop can invalidate it.
        check(unsafe { bh_thumb(self.handle, index, &mut data, &mut size) })?;
        ensure!(!data.is_null() && size > 0, "empty embedded image");
        let bytes = unsafe { slice::from_raw_parts(data, size as usize) };
        // Keep the previous decoder available for atypical camera JPEGs.
        let image = crate::jpeg::embedded(bytes, edge)
            .or_else(|_| image::load_from_memory_with_format(bytes, ImageFormat::Jpeg))?;
        let flip = self
            .info
            .embedded
            .get(index as usize)
            .map(|t| t.flip)
            .filter(|n| *n <= 7)
            .unwrap_or(self.info.flip);
        Ok((image, orientation(flip)))
    }

    pub fn develop(self) -> Result<DynamicImage> {
        let (mut w, mut h) = (0, 0);
        // SAFETY: the native bridge checks RGB8 output and verifies the destination
        // length again before copying. LibRaw applies orientation in copy_mem_image.
        check(unsafe { bh_process(self.handle, &mut w, &mut h) })?;
        ensure!(
            w > 0 && h > 0 && i64::from(w) * i64::from(h) <= 120_000_000,
            "unexpected dimensions: {w}x{h}"
        );
        let mut buf = RgbImage::new(w as u32, h as u32);
        check(unsafe { bh_copy(self.handle, buf.as_mut_ptr(), buf.len()) })?;
        Ok(DynamicImage::ImageRgb8(buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_orientation_codes() {
        for (flip, expected) in [1, 2, 4, 3, 5, 8, 6, 7].into_iter().enumerate() {
            assert_eq!(orientation(flip as u32).to_exif(), expected);
        }
    }
}
