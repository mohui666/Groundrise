//! Only the private helper reads the store. The GUI can send a replacement via
//! stdin, but there is no command that returns a stored key or accepts it in argv.
use anyhow::{Context, Result, ensure};
use zeroize::Zeroizing;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Quiet,
    Interactive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Install {
    Bundle,
    Standalone,
}

pub type Secret = Zeroizing<String>;
pub const MISSING: &str = "尚未配置 API Key，请打开设置。";
pub fn validate(key: &str) -> Result<()> {
    ensure!(
        (12..=2048).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
        "API Key 格式无效。"
    );
    Ok(())
}
pub fn load(access: Access) -> Result<Secret> {
    let key = store::read(access)?;
    validate(&key)?;
    Ok(key)
}
pub fn save(key: &str) -> Result<()> {
    validate(key)?;
    store::write(key)
}
pub fn clear() -> Result<()> {
    store::clear()
}
pub fn parent() -> Result<()> {
    use std::io::IsTerminal;
    ensure!(
        !std::io::stdin().is_terminal() && !std::io::stdout().is_terminal(),
        "请从 Groundrise 打开连接。"
    );
    let exe = std::env::current_exe()?.canonicalize()?;
    let dir = exe.parent().context("组件安装不完整。")?;
    let (expected, install) = if cfg!(target_os = "macos") && dir.ends_with("Contents/Helpers") {
        (dir.join("../MacOS/Groundrise"), Install::Bundle)
    } else {
        (
            dir.join(format!("groundrise{}", std::env::consts::EXE_SUFFIX)),
            Install::Standalone,
        )
    };
    store::verify(
        &expected
            .canonicalize()
            .context("未找到 Groundrise 主程序。")?,
        install,
    )
}
#[cfg(target_os = "macos")]
mod store {
    use super::*;
    use crate::core::protocol::{ENDPOINT, MODEL};
    use security_framework::{
        os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement},
        passwords,
    };
    use serde::{Deserialize, Serialize};
    use std::{path::Path, str::FromStr};
    const SERVICE: &str = "io.mohui666.Groundrise.responses";
    const ACCOUNT: &str = "current";
    #[derive(Serialize, Deserialize)]
    struct Record {
        endpoint: String,
        model: String,
        key: String,
    }
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecKeychainSetUserInteractionAllowed(state: u8) -> i32;
    }
    pub fn read(access: Access) -> Result<Secret> {
        if access == Access::Quiet {
            // SAFETY: Disables optional dialogs in this helper process only.
            let status = unsafe { SecKeychainSetUserInteractionAllowed(0) };
            ensure!(status == 0, "钥匙串未连接。");
        }
        let raw = Zeroizing::new(passwords::get_generic_password(SERVICE, ACCOUNT).map_err(
            |error| match error.code() {
                -25300 => anyhow::anyhow!(MISSING),
                _ => anyhow::anyhow!("钥匙串未连接，请在设置中连接。"),
            },
        )?);
        let config: Record = serde_json::from_slice(&raw)
            .map_err(|_| anyhow::anyhow!("配置不可用，请在设置里重新保存。"))?;
        let key = Zeroizing::new(config.key);
        ensure!(
            matches!(
                config.endpoint.as_str(),
                ENDPOINT | "https://api.openai.com/v1/responses"
            ),
            "请重新配置 Realtime。"
        );
        Ok(key)
    }
    pub fn write(key: &str) -> Result<()> {
        #[derive(Serialize)]
        struct Saved<'a> {
            endpoint: &'a str,
            model: &'a str,
            key: &'a str,
        }
        let data = Zeroizing::new(serde_json::to_vec(&Saved {
            endpoint: ENDPOINT,
            model: MODEL,
            key,
        })?);
        passwords::set_generic_password(SERVICE, ACCOUNT, &data).context("无法保存到登录钥匙串。")
    }
    pub fn clear() -> Result<()> {
        match passwords::delete_generic_password(SERVICE, ACCOUNT) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == -25300 => Ok(()),
            Err(_) => anyhow::bail!("无法移除钥匙串配置。"),
        }
    }
    pub fn verify(expected: &Path, install: Install) -> Result<()> {
        // SAFETY: getppid has no arguments or pointers.
        let pid = unsafe { libc::getppid() };
        ensure!(pid > 1, "连接组件缺少主程序。");
        let mut attrs = GuestAttributes::new();
        attrs.set_pid(pid);
        let code = SecCode::copy_guest_with_attribues(None, &attrs, Flags::default())
            .context("无法验证主程序。")?;
        let path = code
            .path(Flags::default())?
            .to_path()
            .context("无法定位主程序。")?;
        let executable = if path.extension().is_some_and(|s| s == "app") {
            path.join("Contents/MacOS/Groundrise")
        } else {
            path
        };
        ensure!(
            executable.canonicalize()? == expected,
            "请从 Groundrise 打开连接。"
        );
        if install == Install::Bundle {
            let req = SecRequirement::from_str("identifier \"io.mohui666.Groundrise\"")?;
            code.check_validity(Flags::default(), &req)
                .context("主程序签名无效。")?;
        }
        Ok(())
    }
}
#[cfg(target_os = "linux")]
mod store {
    use super::*;
    use std::{
        io::Write,
        path::Path,
        process::{Command, Stdio},
    };
    fn command(verb: &str) -> Command {
        let mut command = Command::new("/usr/bin/secret-tool");
        command.arg(verb);
        if verb == "store" {
            command.arg("--label=Groundrise Realtime API");
        }
        command
            .args([
                "application",
                "io.mohui666.Groundrise",
                "account",
                "current",
            ])
            .stderr(Stdio::null())
            .stdin(Stdio::null());
        command
    }
    const HELP: &str = "需要 libsecret-tools 和已解锁的系统密钥环。";
    pub fn read(_: Access) -> Result<Secret> {
        let out = command("lookup").output().context(HELP)?;
        ensure!(out.status.success(), MISSING);
        let data = Zeroizing::new(out.stdout);
        Ok(Zeroizing::new(
            std::str::from_utf8(&data)?.trim_end().to_owned(),
        ))
    }
    pub fn write(key: &str) -> Result<()> {
        let mut child = command("store")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .context(HELP)?;
        child
            .stdin
            .take()
            .context(HELP)?
            .write_all(key.as_bytes())?;
        ensure!(child.wait()?.success(), HELP);
        Ok(())
    }
    pub fn clear() -> Result<()> {
        ensure!(
            command("clear")
                .stdout(Stdio::null())
                .status()
                .context(HELP)?
                .success(),
            "系统密钥环中没有可移除的配置。"
        );
        Ok(())
    }
    pub fn verify(expected: &Path, _: Install) -> Result<()> {
        // SAFETY: getppid has no arguments or pointers.
        let pid = unsafe { libc::getppid() };
        ensure!(
            pid > 1 && std::fs::read_link(format!("/proc/{pid}/exe"))? == expected,
            "请从 Groundrise 打开连接。"
        );
        Ok(())
    }
}
#[cfg(target_os = "windows")]
mod store {
    use super::*;
    use std::{path::Path, ptr};
    use windows_sys::Win32::{
        Foundation::*,
        Security::Credentials::*,
        System::{Diagnostics::ToolHelp::*, Threading::*},
    };
    use zeroize::Zeroize;
    fn target() -> Vec<u16> {
        "io.mohui666.Groundrise.Realtime\0".encode_utf16().collect()
    }
    pub fn read(_: Access) -> Result<Secret> {
        let mut entry = ptr::null_mut();
        // SAFETY: null-terminated name; on success Windows allocates one
        // credential and its blob. Copy out and free the single allocation.
        unsafe {
            ensure!(
                CredReadW(target().as_ptr(), CRED_TYPE_GENERIC, 0, &mut entry) != 0,
                MISSING
            );
            let blob = (*entry).CredentialBlob;
            let size = (*entry).CredentialBlobSize as usize;
            let mut data = Zeroizing::new(Vec::new());
            if !blob.is_null() && size > 0 {
                let bytes = std::slice::from_raw_parts_mut(blob, size);
                data.extend_from_slice(bytes);
                bytes.zeroize();
            }
            CredFree(entry.cast());
            Ok(Zeroizing::new(std::str::from_utf8(&data)?.to_owned()))
        }
    }
    pub fn write(key: &str) -> Result<()> {
        let mut name = target();
        let mut user = "Groundrise\0".encode_utf16().collect::<Vec<_>>();
        let mut bytes = Zeroizing::new(key.as_bytes().to_vec());
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            UserName: user.as_mut_ptr(),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: entry borrows buffers which are alive until this synchronous call returns.
        let written = unsafe { CredWriteW(&entry, 0) };
        ensure!(written != 0, "无法保存到 Windows 凭据管理器。");
        Ok(())
    }
    pub fn clear() -> Result<()> {
        // SAFETY: the pointer to the terminated UTF-16 name is valid for the call.
        let ok = unsafe { CredDeleteW(target().as_ptr(), CRED_TYPE_GENERIC, 0) };
        ensure!(
            ok != 0
                || std::io::Error::last_os_error().raw_os_error() == Some(ERROR_NOT_FOUND as i32),
            "无法移除凭据。"
        );
        Ok(())
    }
    pub fn verify(expected: &Path, _: Install) -> Result<()> {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        // SAFETY: enumerate the current process snapshot using the documented
        // structure size and close both handles before inspecting their results.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            ensure!(snapshot != INVALID_HANDLE_VALUE, "无法验证主程序。");
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut ok = Process32FirstW(snapshot, &mut entry);
            while ok != 0 && entry.th32ProcessID != std::process::id() {
                ok = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
            ensure!(ok != 0, "主程序未运行。");
            let h = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                entry.th32ParentProcessID,
            );
            ensure!(!h.is_null(), "无法验证主程序。");
            let mut buf = vec![0u16; 32768];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(h);
            ensure!(ok != 0, "无法定位主程序。");
            ensure!(
                Path::new(&OsString::from_wide(&buf[..size as usize])).canonicalize()? == expected,
                "请从 Groundrise 打开连接。"
            );
            Ok(())
        }
    }
}
