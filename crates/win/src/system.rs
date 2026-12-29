//! Folders and safeguards. Both programs usually run with administrator rights, while their settings folder
//! and environment belong to the person's ordinary programs, so neither may decide what gets started or overwritten.
use minitoring_core::{ipc, update};
use std::path::{Path, PathBuf};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{ProcessRedirectionTrustPolicy, SetProcessMitigationPolicy};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// The first thing both programs do.
pub fn harden() {
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        // Don't follow folder links made without administrator rights: the settings folder could be
        // turned into one that leads to a file only administrators may change. Older Windows can't do this.
        const ENFORCE: u32 = 1;
        let _ = SetProcessMitigationPolicy(ProcessRedirectionTrustPolicy, &ENFORCE as *const u32 as *const _, size_of::<u32>());
    }
}

/// `C:\Windows\System32`, asked from Windows: a variable of the same name can be changed by anyone.
pub fn system_dir() -> PathBuf {
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
}
/// `C:\Windows`, where Explorer is.
pub fn windows_dir() -> PathBuf {
    system_dir().parent().map(Path::to_path_buf).unwrap_or_default()
}
/// The language Windows shows its own windows in, as a code such as "ru".
pub fn language() -> &'static str {
    // the low ten bits are the language, the rest is the country
    match unsafe { GetUserDefaultUILanguage() } & 0x3FF {
        0x19 => "ru",
        _ => "en",
    }
}
pub fn program_files() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}
/// The folder of the running program.
pub fn program_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}
/// A folder for the settings of a test copy, see CONTRIBUTING.md. An installed copy doesn't listen to it.
pub fn test_dir() -> Option<PathBuf> {
    std::env::var_os("MINITORING_DIR").filter(|_| !update::is_installed(&program_dir())).map(PathBuf::from)
}
/// Where the settings and the log are.
pub fn data_dir() -> PathBuf {
    test_dir().unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(ipc::APP_DIR))
}
