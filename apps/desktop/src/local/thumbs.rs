//! Thumbnails from the Windows shell (the same ones File Explorer shows).
#![allow(dead_code)]

use std::path::Path;

/// Straight (not premultiplied) RGBA, rows top to bottom.
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Thumbnail fitting inside `px` x `px`; files without one give their shell icon.
///
/// Blocking: call on a background worker. Initialises COM on the calling thread.
#[cfg(windows)]
pub fn thumbnail(path: &Path, px: u32) -> Option<Thumb> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
    };
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT};
    use windows_core::HSTRING;

    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            // SAFETY: we own the bitmap returned by GetImage.
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }

    // The shell parser rejects relative paths and forward slashes.
    let path = std::path::absolute(path).ok()?;
    let side = i32::try_from(px).ok().filter(|&s| s > 0)?;

    // SAFETY: plain FFI; every pointer refers to a live local of the right size.
    unsafe {
        // ponytail: never uninitialised; workers are long-lived, and repeating this is harmless.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);

        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let bitmap = Bitmap(factory.GetImage(SIZE { cx: side, cy: side }, SIIGBF_RESIZETOFIT).ok()?);

        let mut bm = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        if GetObjectW(bitmap.0.into(), size, Some((&raw mut bm).cast())) == 0 {
            return None;
        }
        let (width, height) = (bm.bmWidth, bm.bmHeight.abs());
        if width <= 0 || height <= 0 {
            return None;
        }

        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // negative: top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bitmap.0, 0, height as u32, Some(rgba.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if lines != height {
            return None;
        }
        to_straight_rgba(&mut rgba);
        Some(Thumb { width: width as u32, height: height as u32, rgba })
    }
}

/// Images are decoded here; on macOS everything else (video, PDF) comes from QuickLook, the same previews Finder shows.
#[cfg(not(windows))]
pub fn thumbnail(path: &Path, px: u32) -> Option<Thumb> {
    let from_image = |img: image::DynamicImage| {
        let t = img.thumbnail(px, px).to_rgba8();
        Thumb { width: t.width(), height: t.height(), rgba: t.into_raw() }
    };
    if let Ok(img) = image::open(path) {
        return Some(from_image(img));
    }
    if !cfg!(target_os = "macos") {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ztorage-ql-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir).ok()?;
    let ran = std::process::Command::new("qlmanage")
        .args(["-t", "-s", &px.to_string(), "-o"])
        .arg(&dir)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let png = dir.join(format!("{}.png", path.file_name()?.to_string_lossy()));
    let thumb = if ran { image::open(&png).ok().map(from_image) } else { None };
    let _ = std::fs::remove_dir_all(&dir);
    thumb
}

/// Shell bitmaps are premultiplied BGRA; some have no alpha channel at all (all zero).
fn to_straight_rgba(data: &mut [u8]) {
    let opaque = data.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in data.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        } else if p[3] != 0 && p[3] != 255 {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = (u32::from(*c) * 255 / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_bgra() {
        let mut opaque = [1, 2, 3, 0];
        to_straight_rgba(&mut opaque);
        assert_eq!(opaque, [3, 2, 1, 255]);
        let mut half = [0, 0, 64, 128];
        to_straight_rgba(&mut half);
        assert_eq!(half, [127, 0, 0, 128]);
    }

    #[cfg(windows)]
    #[test]
    fn thumbnail_of_png() {
        let path = std::env::temp_dir().join(format!("ztorage-thumb-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(64, 32, image::Rgba([255, 0, 0, 255])).save(&path).unwrap();
        let thumb = thumbnail(&path, 32);
        let _ = std::fs::remove_file(&path);
        let t = thumb.expect("no thumbnail");
        assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
        assert!(t.width <= 32 && t.height <= 32);
        // CI's Windows Server has no PNG thumbnail provider and returns the file icon, so the colour only holds on a desktop.
        if std::env::var_os("CI").is_some() {
            return;
        }
        let mid = ((t.height / 2 * t.width + t.width / 2) * 4) as usize;
        let p = &t.rgba[mid..mid + 4];
        assert!(p[0] > 200 && p[2] < 50 && p[3] == 255, "pixel {p:?}");
    }
}
