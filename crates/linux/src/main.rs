#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    minitoring_linux::app::main()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
