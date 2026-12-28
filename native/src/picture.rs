//! Image files: reading any of the formats we show, writing PNG and JPEG.
use crate::canvas::{Pixels, Px};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader};
use std::io::Cursor;
use std::path::Path;

const JPEG_QUALITY: u8 = 92;
/// Largest side of a picture, new or resized.
pub const MAX_SIDE: usize = 10_000;

/// What a file says about its picture; goes back in when it is saved.
#[derive(Clone, Default)]
pub struct Meta {
    icc: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
}

fn ext(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn is_picture(path: &Path) -> bool {
    matches!(ext(path).as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico")
}

pub fn is_jpeg(path: &Path) -> bool {
    matches!(ext(path).as_str(), "jpg" | "jpeg")
}

/// The formats we write. Others open, but are saved under a new name.
pub fn can_write(path: &Path) -> bool {
    is_jpeg(path) || ext(path) == "png"
}

pub fn decode(bytes: &[u8]) -> Result<(Pixels, Meta), String> {
    let read = || {
        let mut d = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
        let turn = d.orientation().unwrap_or(Orientation::NoTransforms);
        let mut meta = Meta { icc: d.icc_profile().ok().flatten(), exif: d.exif_metadata().ok().flatten() };
        if let Some(exif) = &mut meta.exif {
            let _ = Orientation::remove_from_exif_chunk(exif); // the pixels are upright from here on
        }
        let mut img = DynamicImage::from_decoder(d)?;
        img.apply_orientation(turn);
        Ok((img.into_rgba8(), meta))
    };
    let (img, meta) = read().map_err(|e: image::ImageError| e.to_string())?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    Ok((Pixels::new(w, h, img.into_raw().as_chunks::<4>().0.to_vec()), meta))
}

pub fn encode(p: &Pixels, meta: &Meta, jpeg: bool) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    let result = if jpeg {
        // No transparency in JPEG: clear parts turn white.
        let on_white = |p: &Px| {
            let a = p[3] as u32;
            [0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
        };
        let rgb: Vec<u8> = p.px.iter().flat_map(on_white).collect();
        write(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY), &rgb, p, meta, ExtendedColorType::Rgb8)
    } else {
        let e = PngEncoder::new_with_quality(&mut out, CompressionType::Default, FilterType::Adaptive);
        write(e, p.px.as_flattened(), p, meta, ExtendedColorType::Rgba8)
    };
    result.map(|_| out).map_err(|e| e.to_string())
}

/// PNG as quickly as possible, for recovery copies.
pub fn encode_fast(p: &Pixels, meta: &Meta) -> Vec<u8> {
    let mut out = vec![];
    let e = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Up);
    let _ = write(e, p.px.as_flattened(), p, meta, ExtendedColorType::Rgba8);
    out
}

fn write(mut e: impl ImageEncoder, bytes: &[u8], p: &Pixels, meta: &Meta, kind: ExtendedColorType) -> image::ImageResult<()> {
    if let Some(icc) = &meta.icc {
        let _ = e.set_icc_profile(icc.clone());
    }
    if let Some(exif) = &meta.exif {
        let _ = e.set_exif_metadata(exif.clone());
    }
    e.write_image(bytes, p.w as u32, p.h as u32, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_keeps_every_pixel_even_under_clear_ones() {
        let px: Vec<Px> = (0..64u8).map(|i| [i * 4, 255 - i, i, i.wrapping_mul(9)]).collect();
        let p = Pixels::new(8, 8, px);
        let meta = Meta { icc: Some(vec![7; 200]), exif: None };
        let (back, m) = decode(&encode(&p, &meta, false).unwrap()).unwrap();
        assert!(back == p && m.icc == meta.icc);
        assert!(decode(&encode_fast(&p, &meta)).unwrap().0 == p);
    }

    #[test]
    fn jpeg_turns_clear_parts_white() {
        let p = Pixels::filled(16, 16, [0, 0, 0, 0]);
        let (back, _) = decode(&encode(&p, &Meta::default(), true).unwrap()).unwrap();
        assert!(back.px.iter().all(|p| *p == [255; 4]));
    }

    #[test]
    fn sideways_photos_open_upright_and_stay_that_way() {
        // The smallest EXIF there is: one entry, orientation 6 (turn right to view).
        let exif = |o: u8| [&b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0"[..], &[o, 0, 0, 0, 0, 0, 0, 0]].concat();
        let p = Pixels::filled(32, 16, [200, 0, 0, 255]);
        let stored = encode(&p, &Meta { icc: None, exif: Some(exif(6)) }, true).unwrap();
        let (up, meta) = decode(&stored).unwrap();
        assert_eq!((up.w, up.h, meta.exif.clone()), (16, 32, Some(exif(1))));
        let (again, _) = decode(&encode(&up, &meta, true).unwrap()).unwrap();
        assert_eq!((again.w, again.h), (16, 32), "turned twice");
    }

    #[test]
    fn names_and_garbage() {
        assert!(is_picture(Path::new("a.PNG")) && !is_picture(Path::new("png")) && !can_write(Path::new("a.gif")));
        assert!(decode(b"not an image").is_err());
    }
}
