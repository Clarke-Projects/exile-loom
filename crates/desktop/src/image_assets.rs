//! Decode the original WebP assets without consulting GLib/GIO loader plugins.
use gtk4::{gdk_pixbuf as pixbuf, glib};
use std::io::Read;
use std::path::Path;

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_RGBA: usize = 96 * 1024 * 1024; // largest pinned sprite is 4008²
#[link(name = "webp")]
unsafe extern "C" {
    fn WebPGetInfo(data: *const u8, len: usize, width: *mut i32, height: *mut i32) -> i32;
    fn WebPDecodeRGBAInto(
        data: *const u8,
        len: usize,
        output: *mut u8,
        output_len: usize,
        stride: i32,
    ) -> *mut u8;
}

pub fn webp(bytes: &[u8], max_edge: Option<i32>) -> Result<pixbuf::Pixbuf, String> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: the input points to bytes.len() initialized bytes and dimensions
    // are writable integers. The decoder does not keep these pointers.
    if unsafe { WebPGetInfo(bytes.as_ptr(), bytes.len(), &mut width, &mut height) } == 0
        || width <= 0
        || height <= 0
    {
        return Err("invalid WebP header".into());
    }
    let stride = width.checked_mul(4).ok_or("WebP stride overflow")?;
    let size = (stride as usize)
        .checked_mul(height as usize)
        .filter(|&n| n <= MAX_RGBA)
        .ok_or("WebP image exceeds the decoded size limit")?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(size).map_err(|e| e.to_string())?;
    rgba.resize(size, 0);
    // SAFETY: output is initialized, disjoint from the input, and exactly
    // stride * height bytes. Into never allocates or transfers ownership of
    // our buffer. On failure it returns null, and no pixels are shown.
    let decoded = unsafe {
        WebPDecodeRGBAInto(
            bytes.as_ptr(),
            bytes.len(),
            rgba.as_mut_ptr(),
            rgba.len(),
            stride,
        )
    };
    if decoded.is_null() {
        return Err("invalid or truncated WebP pixels".into());
    }
    let pixels = pixbuf::Pixbuf::from_bytes(
        &glib::Bytes::from_owned(rgba),
        pixbuf::Colorspace::Rgb,
        true,
        8,
        width,
        height,
        stride,
    );
    let Some(edge) = max_edge.filter(|&n| n > 0) else {
        return Ok(pixels);
    };
    let largest = width.max(height);
    if largest == edge {
        return Ok(pixels);
    }
    // Preserve the artwork's aspect ratio and scale already-decoded pixels.
    let dimension = |n: i32| {
        ((i64::from(n) * i64::from(edge) + i64::from(largest) / 2) / i64::from(largest)).max(1)
            as i32
    };
    let (w, h) = (dimension(width), dimension(height));
    if (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .is_none_or(|n| n > MAX_RGBA)
    {
        return Err("WebP image exceeds the scaled size limit".into());
    }
    pixels
        .scale_simple(w, h, pixbuf::InterpType::Bilinear)
        .ok_or_else(|| "could not scale WebP pixels".into())
}

pub fn pixbuf_from_path(path: &Path, max_edge: Option<i32>) -> Result<pixbuf::Pixbuf, String> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"))
    {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_FILE {
            return Err("WebP file exceeds size limit".into());
        }
        return webp(&bytes, max_edge);
    }
    // Keep using the normal PNG/SVG path for assets that are not WebP.
    match max_edge {
        Some(edge) => pixbuf::Pixbuf::from_file_at_scale(path, edge, edge, true),
        None => pixbuf::Pixbuf::from_file(path),
    }
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_decoder_preserves_original_sprite_pixels_and_rejects_bad_data() {
        let sprite = include_bytes!("../../../assets/passive-tree/bonus/a4hinekora.webp");
        let p = webp(sprite, None).unwrap();
        assert_eq!((p.width(), p.height(), p.n_channels()), (168, 168, 4));
        let data = p.read_pixel_bytes();
        assert!(data.as_ref().as_chunks::<4>().0.iter().any(|p| p[3] == 0));
        assert!(data.as_ref().as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        assert_eq!(webp(sprite, Some(56)).unwrap().width(), 56);
        assert!(webp(sprite, Some(i32::MAX)).is_err());
        assert!(webp(b"not WebP", None).is_err());
        assert!(webp(&sprite[..32], None).is_err());
    }
}
