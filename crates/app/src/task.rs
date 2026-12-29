//! Running with administrator rights without asking every time.
//! The installer registers a scheduled task; after that, both the Windows start-up and the
//! Start menu shortcut go through the task, and Windows doesn't show the prompt again.
use crate::util::wide;
use std::{os::windows::process::CommandExt, process::Command};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::{Authorization::ConvertSidToStringSidW, *};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken, CREATE_NO_WINDOW};
use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

const NAME: &str = "Minitoring";
/// Started by the task: if there are no administrator rights now, the task can't give them either.
pub const FROM_TASK: &str = "--from-task";

fn token<T>(f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        let r = f(t);
        let _ = CloseHandle(t);
        r
    }
}
/// The rights of a running program don't change, so Windows is asked once.
pub fn elevated() -> bool {
    static ELEVATED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ELEVATED.get_or_init(|| {
        token(|t| unsafe {
            let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
            GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut n).ok()?;
            Some(e.TokenIsElevated != 0)
        })
        .unwrap_or(false)
    })
}
fn user_sid() -> Option<String> {
    token(|t| unsafe {
        let (mut buf, mut n) = ([0u64; 32], 0);
        GetTokenInformation(t, TokenUser, Some(buf.as_mut_ptr() as *mut _), size_of_val(&buf) as u32, &mut n).ok()?;
        let mut s = PWSTR::null();
        ConvertSidToStringSidW((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid, &mut s).ok()?;
        let r = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as *mut _)));
        r
    })
}
/// What it printed, if it worked.
fn schtasks(args: &[&str]) -> Option<String> {
    let exe = minitoring_win::system::system_dir().join("schtasks.exe");
    let o = Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW.0).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `autostart` only switches the "at log on" trigger; the task itself stays for the shortcut.
pub fn install(autostart: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Not in the shared temporary folder: another program could swap the file before Windows reads it,
    // and get its own command started with administrator rights.
    let file = exe.with_file_name("task.xml");
    let (exe, sid) = (escape(&exe.to_string_lossy()), user_sid().ok_or("no user id")?);
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Minitoring: FPS, temperature and load overlay</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>{autostart}</Enabled><UserId>{sid}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings><MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>5</Priority></Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>{FROM_TASK}</Arguments></Exec></Actions>
</Task>"#
    );
    let bytes: Vec<u8> = [0xFEFFu16].into_iter().chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let ok = schtasks(&["/Create", "/F", "/TN", NAME, "/XML", &file.to_string_lossy()]).is_some();
    let _ = std::fs::remove_file(&file);
    ok.then_some(()).ok_or("schtasks failed".into())
}
pub fn remove() -> bool {
    schtasks(&["/Delete", "/F", "/TN", NAME]).is_some()
}
pub fn exists() -> bool {
    schtasks(&["/Query", "/TN", NAME]).is_some()
}
/// The task may belong to an installed copy while this one was built from the source.
fn starts(exe: &str) -> bool {
    schtasks(&["/Query", "/TN", NAME, "/XML"]).is_some_and(|xml| names_program(&xml, exe))
}
fn names_program(xml: &str, exe: &str) -> bool {
    xml.to_lowercase().contains(&format!("<command>{}</command>", escape(exe).to_lowercase()))
}
/// Starts the program again with the rights it needs.
pub fn relaunch_elevated() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = exe.to_string_lossy();
    if starts(&exe) && schtasks(&["/Run", "/TN", NAME]).is_some() {
        return true;
    }
    let exe = wide(&exe);
    unsafe { ShellExecuteW(None, w!("runas"), PCWSTR(exe.as_ptr()), None, None, SW_SHOWNORMAL).0 as usize > 32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn task_of_another_copy_is_told_apart() {
        let xml = r"<Exec><Command>C:\Program Files\Minitoring\minitoring.exe</Command><Arguments>--from-task</Arguments></Exec>";
        assert!(names_program(xml, r"c:\program files\Minitoring\Minitoring.exe"));
        assert!(!names_program(xml, r"D:\Projects\Minitoring\target\release\minitoring.exe"));
        assert!(names_program(r"<Command>D:\A &amp; B\minitoring.exe</Command>", r"D:\A & B\minitoring.exe"));
    }
}
