//! Decode camera JPEGs close to their display size. Keep the original
//! aspect ratio even when the JPEG decoder rounds scaled dimensions up.
use anyhow::{ensure, Context, Result};
use fast_image_resize::{
    images::{Image, ImageRef},
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
};
use image::{DynamicImage, RgbImage};
use turbojpeg::{Decompressor, PixelFormat, ScalingFactor, Subsamp};

fn fitted(width: u32, height: u32, edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= edge {
        return (width, height);
    }
    let scale = |side| {
        ((u64::from(side) * u64::from(edge) + u64::from(longest / 2)) / u64::from(longest)).max(1)
            as u32
    };
    (scale(width), scale(height))
}

fn factor(longest: usize, edge: usize) -> ScalingFactor {
    // Stay on the power-of-two IDCT paths and never upsample to fill the target.
    [
        ScalingFactor::ONE_EIGHTH,
        ScalingFactor::ONE_QUARTER,
        ScalingFactor::ONE_HALF,
    ]
    .into_iter()
    .find(|s| s.scale(longest) >= edge)
    .unwrap_or(ScalingFactor::ONE)
}

fn resize(rgb: RgbImage, (w, h): (u32, u32)) -> Result<RgbImage> {
    if rgb.dimensions() == (w, h) {
        return Ok(rgb);
    }
    let src = ImageRef::new(rgb.width(), rgb.height(), rgb.as_raw(), PixelType::U8x3)?;
    let mut dst = Image::new(w, h, PixelType::U8x3);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear));
    Resizer::new().resize(&src, &mut dst, &options)?;
    RgbImage::from_raw(w, h, dst.into_vec()).context("invalid resized image")
}

pub fn fit(img: DynamicImage, edge: u32) -> Result<DynamicImage> {
    let dims = fitted(img.width(), img.height(), edge);
    match img {
        DynamicImage::ImageRgb8(rgb) => Ok(DynamicImage::ImageRgb8(resize(rgb, dims)?)),
        other => Ok(other.resize(edge, edge, image::imageops::FilterType::Triangle)),
    }
}

pub fn embedded(bytes: &[u8], edge: Option<u32>) -> Result<DynamicImage> {
    let mut decoder = Decompressor::new()?;
    decoder.set_scan_limit(100)?;
    let header = decoder.read_header(bytes)?;
    let (w, h) = (header.width, header.height);
    ensure!(
        w > 0 && h > 0 && w.saturating_mul(h) <= 120_000_000,
        "invalid embedded JPEG dimensions"
    );
    let edge = edge.unwrap_or(w.max(h) as u32);
    let dims = fitted(w as u32, h as u32, edge);
    let ratio = if header.is_lossless {
        ScalingFactor::ONE
    } else {
        factor(w.max(h), edge as usize)
    };
    decoder.set_scaling_factor(ratio)?;
    let (width, height) = (ratio.scale(w), ratio.scale(h));
    let mut rgb = RgbImage::new(width as u32, height as u32);
    decoder.decompress(
        bytes,
        turbojpeg::Image {
            pixels: rgb.as_mut(),
            width,
            height,
            pitch: width * 3,
            format: PixelFormat::RGB,
        },
    )?;
    Ok(DynamicImage::ImageRgb8(resize(rgb, dims)?))
}

pub fn encode(rgb: &RgbImage, quality: i32) -> Result<turbojpeg::OwnedBuf> {
    let image = turbojpeg::Image {
        pixels: rgb.as_raw().as_slice(),
        width: rgb.width() as usize,
        height: rgb.height() as usize,
        pitch: rgb.width() as usize * 3,
        format: PixelFormat::RGB,
    };
    Ok(turbojpeg::compress(image, quality, Subsamp::None)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_scaling_keeps_enough_detail() {
        assert_eq!(factor(7008, 2560), ScalingFactor::ONE_HALF);
        assert_eq!(factor(3200, 2560), ScalingFactor::ONE);
        assert_eq!(factor(3200, 320), ScalingFactor::ONE_EIGHTH);
        assert_eq!(factor(7008, 7008), ScalingFactor::ONE);
    }

    #[test]
    fn odd_dimensions_round_once_and_never_enlarge() -> Result<()> {
        let jpeg = encode(&RgbImage::new(1617, 1081), 90)?;
        for (size, expected) in [
            (Some(320), (320, 214)),
            (Some(2560), (1617, 1081)),
            (None, (1617, 1081)),
        ] {
            let img = embedded(&jpeg, size)?;
            assert_eq!((img.width(), img.height()), expected);
        }
        assert!(embedded(b"not a jpeg", Some(320)).is_err());
        Ok(())
    }
}
