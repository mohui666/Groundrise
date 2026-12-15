#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[cfg(any(windows, target_os = "linux"))]
mod desktop;
#[cfg(target_os = "macos")]
mod mac_ui;
use anyhow::{Result, bail};
use groundrise::runtime::gateway::{self, ConfigAction};

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let cmd = args.first().map_or("open", String::as_str);
    #[cfg(all(windows, not(debug_assertions)))]
    if !matches!(
        cmd,
        "open" | "practice" | "settings" | "--practice" | "--settings"
    ) {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: An optional parent console is only used for explicit CLI invocations.
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    match cmd {
        "--version" | "version" | "-V" => println!("Groundrise {}", env!("CARGO_PKG_VERSION")),
        "help" | "-h" | "--help" => println!(
            "Groundrise\n  open         打开浮窗\n  settings     打开设置，配置 API Key\n  practice     练习相册\n  status       配置状态\n  test         测试两条实时连接，不共享声音或画面\n  setup        终端配置 API Key\n  connect      手动连接凭据\n  logout       移除本机凭据"
        ),
        "login" | "setup" => gateway::setup_cli()?,
        "status" | "test" | "connect" | "logout" | "--check-practice" | "--check-voice" => {
            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
                let mtm = objc2::MainThreadMarker::new()
                    .ok_or_else(|| anyhow::anyhow!("需要主线程。"))?;
                NSApplication::sharedApplication(mtm)
                    .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
            }
            if cmd == "--check-practice" {
                return groundrise::runtime::verify::practice();
            }
            if cmd == "--check-voice" {
                let file = args
                    .get(1)
                    .ok_or_else(|| anyhow::anyhow!("请指定合成 WAV 文件。"))?;
                return groundrise::runtime::verify::voice(std::path::Path::new(file));
            }
            let action = match cmd {
                "status" => ConfigAction::Status,
                "test" => ConfigAction::Test,
                "connect" => ConfigAction::Connect,
                _ => ConfigAction::Remove,
            };
            println!("{}", gateway::configure(action, Default::default())?);
        }
        #[cfg(target_os = "macos")]
        "open" | "practice" | "settings" | "--practice" | "--settings" => mac_ui::run()?,
        #[cfg(all(debug_assertions, target_os = "macos"))]
        "--preview-ui" => mac_ui::run()?,
        #[cfg(any(windows, target_os = "linux"))]
        "open" | "practice" | "settings" | "--practice" | "--settings" => desktop::run(cmd)?,
        #[cfg(all(debug_assertions, any(windows, target_os = "linux")))]
        "--preview-guide" => desktop::run(cmd)?,
        _ => bail!("请使用 groundrise help 查看可用命令。"),
    }
    Ok(())
}
