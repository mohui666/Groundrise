use groundrise::core;
#[path = "../link/mod.rs"]
mod link;
fn main() -> std::process::ExitCode {
    link::start()
}
