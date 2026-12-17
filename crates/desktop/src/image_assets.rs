//! Decode the original WebP and PNG assets without consulting GLib/GIO loader plugins.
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
    fit(pixels, max_edge)
}

fn fit(pixels: pixbuf::Pixbuf, max_edge: Option<i32>) -> Result<pixbuf::Pixbuf, String> {
    let Some(edge) = max_edge.filter(|&n| n > 0) else {
        return Ok(pixels);
    };
    let (width, height) = (pixels.width(), pixels.height());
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
        return Err("image exceeds the scaled size limit".into());
    }
    pixels
        .scale_simple(w, h, pixbuf::InterpType::Bilinear)
        .ok_or_else(|| "could not scale image pixels".into())
}

pub fn png(bytes: &[u8], max_edge: Option<i32>) -> Result<pixbuf::Pixbuf, String> {
    // Limit dimensions from IHDR before GDK's built-in PNG decoder allocates.
    if bytes.get(..16) != Some(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR") {
        return Err("invalid PNG header".into());
    }
    let dimension = |start| {
        bytes
            .get(start..start + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(|b| u32::from_be_bytes(b) as usize)
            .filter(|&n| n != 0)
    };
    let size = dimension(16)
        .and_then(|w| w.checked_mul(dimension(20)?))
        .and_then(|n| n.checked_mul(4));
    if size.is_none_or(|n| n > MAX_RGBA) {
        return Err("PNG image exceeds the decoded size limit".into());
    }
    let texture =
        gtk4::gdk::Texture::from_bytes(&glib::Bytes::from(bytes)).map_err(|e| e.to_string())?;
    let pixels =
        gtk4::gdk::pixbuf_get_from_texture(&texture).ok_or("could not read original PNG pixels")?;
    fit(pixels, max_edge)
}

pub fn pixbuf_from_path(path: &Path, max_edge: Option<i32>) -> Result<pixbuf::Pixbuf, String> {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    let decode = if ext.eq_ignore_ascii_case("webp") {
        webp
    } else if ext.eq_ignore_ascii_case("png") {
        png
    } else {
        return Err("unsupported project artwork format".into());
    };
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("image file exceeds size limit".into());
    }
    decode(&bytes, max_edge)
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
    #[test]
    fn native_png_decoder_loads_the_exact_header_and_rejects_bad_data() {
        let logo = include_bytes!("../../../assets/branding/planner.png");
        let p = png(logo, Some(22)).unwrap();
        assert_eq!((p.width(), p.height()), (22, 22));
        assert!(png(&logo[..24], None).is_err());
    }
}
