//! Obsidian file coordination and URL opening adapters (spec §4.7).
//!
//! macOS uses `NSFileCoordinator` for coordinated reads/writes, `NSFileVersion`
//! for unresolved iCloud conflicts, and `NSWorkspace` to open
//! `obsidian://open` URLs. Other platforms get a portable atomic-rename
//! fallback (coordination is a no-op and conflicts cannot be detected).

use crate::error::AppError;
use std::path::Path;

/// Platform seam for Obsidian vault I/O and URL opening.
pub trait ObsidianPlatform: Send + Sync {
    fn coordinate_write(
        &self,
        path: &Path,
        replacing: bool,
        write: &mut dyn FnMut() -> Result<(), AppError>,
    ) -> Result<(), AppError>;

    fn coordinate_read(
        &self,
        path: &Path,
        read: &mut dyn FnMut() -> Result<Vec<u8>, AppError>,
    ) -> Result<Vec<u8>, AppError>;

    fn unresolved_conflicts(&self, path: &Path) -> Result<u32, AppError>;

    /// Resolve/remove remaining NSFileVersion conflict versions after the user
    /// chose overwrite, conflict copy, or manual-merge resume.
    fn resolve_unresolved_conflicts(&self, path: &Path) -> Result<(), AppError>;

    fn open_url(&self, url: &str) -> Result<(), AppError>;
}

/// Current local timezone offset in seconds east of UTC. Used only for
/// Obsidian local timestamps (`YYYY-MM-DDTHH:mm:ss`) and `added` dates.
pub fn current_utc_offset() -> time::UtcOffset {
    #[cfg(target_os = "macos")]
    {
        let seconds = unsafe { macos::prpa_obsidian_local_offset_seconds() };
        time::UtcOffset::from_whole_seconds(seconds).unwrap_or(time::UtcOffset::UTC)
    }
    #[cfg(not(target_os = "macos"))]
    {
        time::UtcOffset::UTC
    }
}

/// Portable fallback: no OS coordination, atomic writes still happen in the
/// caller's closure via hidden sibling temp file + rename.
#[derive(Debug, Default)]
pub struct PortableObsidianPlatform;

impl ObsidianPlatform for PortableObsidianPlatform {
    fn coordinate_write(
        &self,
        _path: &Path,
        _replacing: bool,
        write: &mut dyn FnMut() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        write()
    }

    fn coordinate_read(
        &self,
        _path: &Path,
        read: &mut dyn FnMut() -> Result<Vec<u8>, AppError>,
    ) -> Result<Vec<u8>, AppError> {
        read()
    }

    fn unresolved_conflicts(&self, _path: &Path) -> Result<u32, AppError> {
        Ok(0)
    }

    fn resolve_unresolved_conflicts(&self, _path: &Path) -> Result<(), AppError> {
        Ok(())
    }

    fn open_url(&self, _url: &str) -> Result<(), AppError> {
        Err(AppError::internal(
            "当前平台不支持原生 URL 打开（macOS 使用 NSWorkspace）",
        ))
    }
}

/// Construct the platform default Obsidian adapter.
pub fn default_obsidian_platform() -> std::sync::Arc<dyn ObsidianPlatform> {
    #[cfg(target_os = "macos")]
    {
        std::sync::Arc::new(MacOsObsidianPlatform)
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::sync::Arc::new(PortableObsidianPlatform)
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::ObsidianPlatform;
    use crate::error::AppError;
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    type IoCallback = extern "C" fn(*mut c_void, *mut c_char, usize) -> c_int;

    extern "C" {
        fn prpa_obsidian_coordinate_write(
            path: *const c_char,
            replacing: c_int,
            callback: IoCallback,
            ctx: *mut c_void,
            errbuf: *mut c_char,
            errlen: usize,
        ) -> c_int;
        fn prpa_obsidian_coordinate_read(
            path: *const c_char,
            callback: IoCallback,
            ctx: *mut c_void,
            errbuf: *mut c_char,
            errlen: usize,
        ) -> c_int;
        fn prpa_obsidian_unresolved_conflicts(
            path: *const c_char,
            count: *mut u64,
            errbuf: *mut c_char,
            errlen: usize,
        ) -> c_int;
        fn prpa_obsidian_resolve_conflicts(
            path: *const c_char,
            errbuf: *mut c_char,
            errlen: usize,
        ) -> c_int;
        fn prpa_obsidian_open_url(url: *const c_char, errbuf: *mut c_char, errlen: usize) -> c_int;
        pub(super) fn prpa_obsidian_local_offset_seconds() -> c_int;
    }

    const ERR_BUF_LEN: usize = 512;

    fn write_err(buf: &mut [c_char], message: &str) {
        if buf.is_empty() {
            return;
        }
        let bytes = message.as_bytes();
        let take = bytes.len().min(buf.len() - 1);
        for (index, byte) in bytes.iter().take(take).enumerate() {
            buf[index] = *byte as c_char;
        }
        buf[take] = 0;
    }

    fn read_err(buf: &[c_char]) -> String {
        let bytes: Vec<u8> = buf
            .iter()
            .take_while(|value| **value != 0)
            .map(|value| *value as u8)
            .collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn path_cstring(path: &Path) -> Result<CString, AppError> {
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| AppError::validation("路径包含非法 NUL 字符"))
    }

    struct WriteCtx<'a> {
        write: &'a mut dyn FnMut() -> Result<(), AppError>,
        error: Option<AppError>,
    }

    extern "C" fn write_trampoline(raw: *mut c_void, errbuf: *mut c_char, errlen: usize) -> c_int {
        let ctx = unsafe { &mut *(raw as *mut WriteCtx<'_>) };
        match (ctx.write)() {
            Ok(()) => 0,
            Err(error) => {
                let message = error.message.clone();
                ctx.error = Some(error);
                if !errbuf.is_null() && errlen > 0 {
                    let slice = unsafe { std::slice::from_raw_parts_mut(errbuf, errlen) };
                    write_err(slice, &message);
                }
                1
            }
        }
    }

    struct ReadCtx<'a> {
        read: &'a mut dyn FnMut() -> Result<Vec<u8>, AppError>,
        data: Option<Vec<u8>>,
        error: Option<AppError>,
    }

    extern "C" fn read_trampoline(raw: *mut c_void, errbuf: *mut c_char, errlen: usize) -> c_int {
        let ctx = unsafe { &mut *(raw as *mut ReadCtx<'_>) };
        match (ctx.read)() {
            Ok(data) => {
                ctx.data = Some(data);
                0
            }
            Err(error) => {
                let message = error.message.clone();
                ctx.error = Some(error);
                if !errbuf.is_null() && errlen > 0 {
                    let slice = unsafe { std::slice::from_raw_parts_mut(errbuf, errlen) };
                    write_err(slice, &message);
                }
                1
            }
        }
    }

    #[derive(Debug, Default)]
    pub struct MacOsObsidianPlatform;

    impl ObsidianPlatform for MacOsObsidianPlatform {
        fn coordinate_write(
            &self,
            path: &Path,
            replacing: bool,
            write: &mut dyn FnMut() -> Result<(), AppError>,
        ) -> Result<(), AppError> {
            let c_path = path_cstring(path)?;
            let mut ctx = WriteCtx { write, error: None };
            let mut errbuf = [0 as c_char; ERR_BUF_LEN];
            let result = unsafe {
                prpa_obsidian_coordinate_write(
                    c_path.as_ptr(),
                    if replacing { 1 } else { 0 },
                    write_trampoline,
                    &mut ctx as *mut WriteCtx<'_> as *mut c_void,
                    errbuf.as_mut_ptr(),
                    errbuf.len(),
                )
            };
            if result == 1 {
                return Ok(());
            }
            if let Some(error) = ctx.error {
                return Err(error);
            }
            Err(AppError::io(format!(
                "NSFileCoordinator 写入协调失败：{}",
                read_err(&errbuf)
            )))
        }

        fn coordinate_read(
            &self,
            path: &Path,
            read: &mut dyn FnMut() -> Result<Vec<u8>, AppError>,
        ) -> Result<Vec<u8>, AppError> {
            let c_path = path_cstring(path)?;
            let mut ctx = ReadCtx {
                read,
                data: None,
                error: None,
            };
            let mut errbuf = [0 as c_char; ERR_BUF_LEN];
            let result = unsafe {
                prpa_obsidian_coordinate_read(
                    c_path.as_ptr(),
                    read_trampoline,
                    &mut ctx as *mut ReadCtx<'_> as *mut c_void,
                    errbuf.as_mut_ptr(),
                    errbuf.len(),
                )
            };
            if result == 1 {
                if let Some(data) = ctx.data {
                    return Ok(data);
                }
                return Ok(Vec::new());
            }
            if let Some(error) = ctx.error {
                return Err(error);
            }
            Err(AppError::io(format!(
                "NSFileCoordinator 读取协调失败：{}",
                read_err(&errbuf)
            )))
        }

        fn unresolved_conflicts(&self, path: &Path) -> Result<u32, AppError> {
            let c_path = path_cstring(path)?;
            let mut count: u64 = 0;
            let mut errbuf = [0 as c_char; ERR_BUF_LEN];
            let result = unsafe {
                prpa_obsidian_unresolved_conflicts(
                    c_path.as_ptr(),
                    &mut count as *mut u64,
                    errbuf.as_mut_ptr(),
                    errbuf.len(),
                )
            };
            if result == 1 {
                Ok(count as u32)
            } else {
                Err(AppError::io(format!(
                    "NSFileVersion 冲突检查失败：{}",
                    read_err(&errbuf)
                )))
            }
        }

        fn resolve_unresolved_conflicts(&self, path: &Path) -> Result<(), AppError> {
            let c_path = path_cstring(path)?;
            let mut errbuf = [0 as c_char; ERR_BUF_LEN];
            let result = unsafe {
                prpa_obsidian_resolve_conflicts(c_path.as_ptr(), errbuf.as_mut_ptr(), errbuf.len())
            };
            if result == 1 {
                Ok(())
            } else {
                Err(AppError::io(format!(
                    "NSFileVersion 冲突解决失败：{}",
                    read_err(&errbuf)
                )))
            }
        }

        fn open_url(&self, url: &str) -> Result<(), AppError> {
            let c_url =
                CString::new(url).map_err(|_| AppError::validation("URL 包含非法 NUL 字符"))?;
            let mut errbuf = [0 as c_char; ERR_BUF_LEN];
            let result = unsafe {
                prpa_obsidian_open_url(c_url.as_ptr(), errbuf.as_mut_ptr(), errbuf.len())
            };
            if result == 1 {
                Ok(())
            } else {
                Err(AppError::internal(format!(
                    "打开 Obsidian 失败：{}",
                    read_err(&errbuf)
                )))
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::MacOsObsidianPlatform;
