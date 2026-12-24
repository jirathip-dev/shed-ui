#[cfg(target_os = "macos")]
mod base;
#[cfg(target_os = "macos")]
mod features;
#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
fn main() {
    window::run();
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
