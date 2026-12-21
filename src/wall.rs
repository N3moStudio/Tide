//! Optional, single-picture Windows wallpaper. Nothing runs during startup.
//! Call apply and restore from a COM-initialized worker.
#[cfg(any(windows, test))]
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

/// A bottom-up, uncompressed RGB bitmap. Leave oversized allocations to the
/// caller to handle as a failed render, including malformed display metrics.
pub fn bmp(w: i32, h: i32) -> Vec<u8> {
    if w <= 0 || h <= 0 || w > 16384 || h > 16384 || w as i64 * h as i64 > 33_554_432 {
        return Vec::new();
    }
    let stride = (w as usize * 3 + 3) & !3;
    let size = stride * h as usize;
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(54 + size).is_err() {
        return bytes;
    }
    bytes.resize(54 + size, 0);
    bytes[..2].copy_from_slice(b"BM");
    for (offset, value) in [
        (2, 54 + size as u32),
        (10, 54),
        (14, 40),
        (18, w as u32),
        (22, h as u32),
        (34, size as u32),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[26] = 1;
    bytes[28] = 24;
    for (y, row) in bytes[54..].chunks_exact_mut(stride).rev().enumerate() {
        for (x, pixel) in row[..w as usize * 3]
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .enumerate()
        {
            let [r, g, b] = crate::art::wallpaper(x as f32, y as f32, w as f32, h as f32);
            pixel.copy_from_slice(&[b, g, r]);
        }
    }
    bytes
}

// Publish complete content only. A hard link fails if the destination exists,
// even if another Tide instance created a backup while the image was rendering.
#[cfg(any(windows, test))]
fn publish(path: &Path, content: &[u8]) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = file.write_all(content).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::hard_link(&temp, path));
    let _ = fs::remove_file(temp);
    result
}

#[cfg(windows)]
pub use desktop::{apply, can_restore, restore};

#[cfg(windows)]
mod desktop {
    use super::*;
    use std::{os::windows::ffi::OsStrExt, path::PathBuf};
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL},
            UI::Shell::{DesktopWallpaper, IDesktopWallpaper},
        },
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
    };

    const ORIGINAL: &str = "previous-wallpaper.txt";
    const IMAGE: &str = "Tide.bmp";
    fn folder() -> Result<PathBuf, String> {
        let root = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("Cannot locate Local AppData.")?;
        Ok(root.join("Tide"))
    }

    fn validate(path: &Path) -> Result<(), String> {
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let name = path
            .to_str()
            .ok_or("Wallpaper path is not valid Unicode.")?;
        if !path.is_absolute()
            || name.starts_with(r"\\")
            || name.contains('\0')
            || name.encode_utf16().count() >= 260
            || !matches!(extension.as_str(), "bmp" | "jpg" | "jpeg" | "png")
            || !path.is_file()
            || fs::File::open(path).is_err()
        {
            return Err(
                "Tide requires an accessible local JPG, PNG or BMP for reliable restoration."
                    .into(),
            );
        }
        Ok(())
    }

    // A null monitor returns an empty string for a slideshow, solid color
    // or different pictures on different displays. SPI_GETDESKWALLPAPER alone
    // could give us just one image, losing the user's original configuration.
    fn current() -> Result<PathBuf, String> {
        unsafe {
            let shell: IDesktopWallpaper =
                CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
            let raw = shell
                .GetWallpaper(PCWSTR::null())
                .map_err(|e| e.to_string())?;
            let name = if raw.0.is_null() {
                None
            } else {
                let name = raw.to_string().ok();
                CoTaskMemFree(Some(raw.0.cast()));
                name
            };
            Ok(PathBuf::from(name.filter(|s| !s.is_empty()).ok_or(
                "Choose one static picture for all displays first.",
            )?))
        }
    }

    fn set(path: &Path) -> Result<(), String> {
        validate(path)?;
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        if unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                wide.as_mut_ptr().cast(),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        } == 0
        {
            return Err(
                "Windows could not change the wallpaper. Tide kept the recovery path.".into(),
            );
        }
        Ok(())
    }

    pub fn can_restore() -> bool {
        folder().is_ok_and(|dir| dir.join(ORIGINAL).is_file())
    }

    pub fn apply(w: i32, h: i32) -> Result<(), String> {
        let dir = folder()?;
        let image = dir.join(IMAGE);
        let backup = dir.join(ORIGINAL);
        if backup.exists() {
            return Err("Restore your previous wallpaper first.".into());
        }
        let previous = current()?;
        validate(&previous)?;
        let origin = previous.to_string_lossy().to_ascii_lowercase();
        if previous == image
            || origin.contains("contentdeliverymanager")
            || origin.contains(r"\irisservice")
            || origin.contains(r"\microsoft\windows\themes\cachedfiles")
        {
            return Err("Choose a static picture outside Tide or Windows Spotlight first.".into());
        }
        let bytes = bmp(w, h);
        if bytes.is_empty() {
            return Err("Unsupported wallpaper dimensions or insufficient memory.".into());
        }
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        publish(&image, &bytes)
            .map_err(|e| format!("Could not create {}: {e}", image.display()))?;
        drop(bytes);
        let prepare = || -> Result<(), String> {
            validate(&image)?;
            validate(&previous)?;
            if current()? != previous {
                return Err("Wallpaper changed during rendering. Try again.".into());
            }
            let name = previous
                .to_str()
                .ok_or("Cannot save this wallpaper path.")?;
            publish(&backup, name.as_bytes()).map_err(|e| e.to_string())
        };
        if let Err(err) = prepare() {
            let _ = fs::remove_file(&image);
            return Err(err);
        }
        set(&image)?;
        if current()? != image {
            return Err("Windows did not confirm the new wallpaper. Tide kept the backup.".into());
        }
        Ok(())
    }

    pub fn restore() -> Result<(), String> {
        let dir = folder()?;
        let backup = dir.join(ORIGINAL);
        let image = dir.join(IMAGE);
        if fs::metadata(&backup).map_err(|e| e.to_string())?.len() > 1040 {
            return Err("Invalid wallpaper backup.".into());
        }
        let previous = PathBuf::from(fs::read_to_string(&backup).map_err(|e| e.to_string())?);
        validate(&previous)?;
        if previous == image {
            return Err("Invalid wallpaper backup.".into());
        }
        let now = current()?;
        if now == image {
            set(&previous)?;
            if current()? != previous {
                return Err("Windows did not confirm restoration. Tide kept the backup.".into());
            }
        } else if now != previous {
            return Err(format!(
                "Wallpaper changed outside Tide. Recovery path saved in {}.",
                backup.display()
            ));
        }
        fs::remove_file(&backup).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(image);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_sizes() {
        for (w, h) in [(0, 1), (10, -1), (i32::MAX, i32::MAX), (16384, 16384)] {
            assert!(bmp(w, h).is_empty());
        }
    }
    #[test]
    fn bitmap_geometry_and_channels() {
        for width in 1..=4 {
            let bytes = bmp(width, 2);
            let stride = ((width as usize) * 3 + 3) & !3;
            assert_eq!(&bytes[..2], b"BM");
            assert_eq!(bytes.len(), 54 + stride * 2);
            assert_eq!(
                u32::from_le_bytes(bytes[2..6].try_into().unwrap()) as usize,
                bytes.len()
            );
            assert_eq!(&bytes[26..30], &[1, 0, 24, 0]);
            for y in 0..2 {
                let row = &bytes[54 + (1 - y) * stride..][..stride];
                for x in 0..width as usize {
                    let [r, g, b] = crate::art::wallpaper(x as f32, y as f32, width as f32, 2.);
                    assert_eq!(&row[x * 3..x * 3 + 3], &[b, g, r]);
                }
                assert!(row[width as usize * 3..].iter().all(|&v| v == 0));
            }
        }
    }
    #[test]
    fn cannot_replace_existing_backup() {
        let dir = std::env::temp_dir().join(format!(
            "tide-test-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("original.txt");
        publish(&file, "C:\\壁紙.jpg".as_bytes()).unwrap();
        assert_eq!(
            publish(&file, b"other").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "C:\\壁紙.jpg");
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
