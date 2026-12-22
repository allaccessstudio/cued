//! Output masks: a PNG stretched over an output's picture, after the warp and
//! edge blend, that hides whatever falls on its dark or transparent parts —
//! QLab's projector masks (cut the picture off a proscenium, a set piece or
//! an awkward screen shape).  White and opaque = show; black or transparent
//! = hide; greys feather.

use anyhow::{anyhow, Result};

/// Largest mask we load (pixels per side); bigger images are refused rather
/// than eating GPU memory mid-show.
const MAX_SIDE: u32 = 8192;

/// A decoded mask: one coverage byte per pixel, rows top to bottom.
pub struct MaskImage {
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
}

/// Decode PNG bytes into coverage = luminance × alpha.
pub fn decode(bytes: &[u8]) -> Result<MaskImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| anyhow!("not a readable PNG: {e}"))?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(anyhow!(
            "mask is {width}×{height}; it must be 1–{MAX_SIDE} pixels a side"
        ));
    }
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| anyhow!("mask too large"))?
    ];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| anyhow!("PNG: {e}"))?;
    let data = &buf[..frame.buffer_size()];
    let channels = frame.color_type.samples();
    let stride = frame.line_size;
    let mut coverage = Vec::with_capacity((width * height) as usize);
    for row in 0..height as usize {
        let line = &data[row * stride..row * stride + width as usize * channels];
        for px in line.chunks_exact(channels) {
            let (luma, alpha) = match channels {
                1 => (px[0] as u32, 255),
                2 => (px[0] as u32, px[1] as u32),
                3 => (luma(px), 255),
                _ => (luma(px), px[3] as u32),
            };
            coverage.push(((luma * alpha + 127) / 255) as u8);
        }
    }
    Ok(MaskImage {
        width,
        height,
        coverage,
    })
}

fn luma(px: &[u8]) -> u32 {
    (2126 * px[0] as u32 + 7152 * px[1] as u32 + 722 * px[2] as u32 + 5000) / 10000
}

/// Read and decode a mask file.
pub fn load(path: &str) -> Result<MaskImage> {
    let bytes = std::fs::read(path).map_err(|e| anyhow!("can't read {path}: {e}"))?;
    decode(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(color);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(data).unwrap();
        }
        out
    }

    #[test]
    fn white_shows_black_and_transparent_hide() {
        // 2×2 RGBA: white, black, transparent white, half-grey.
        let data = [
            255, 255, 255, 255, 0, 0, 0, 255, //
            255, 255, 255, 0, 128, 128, 128, 255,
        ];
        let m = decode(&png(2, 2, png::ColorType::Rgba, &data)).unwrap();
        assert_eq!((m.width, m.height), (2, 2));
        assert_eq!(m.coverage, vec![255, 0, 0, 128]);
    }

    #[test]
    fn greyscale_and_rgb_masks_load() {
        let g = decode(&png(3, 1, png::ColorType::Grayscale, &[0, 100, 255])).unwrap();
        assert_eq!(g.coverage, vec![0, 100, 255]);
        let rgb = decode(&png(1, 1, png::ColorType::Rgb, &[255, 0, 0])).unwrap();
        assert_eq!(rgb.coverage, vec![54], "pure red is dark-ish");
    }

    #[test]
    fn junk_is_refused() {
        assert!(decode(b"not a png").is_err());
        assert!(load("/no/such/mask.png").is_err());
    }
}
