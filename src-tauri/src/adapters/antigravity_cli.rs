use super::antigravity_setup::{statusline_connection, Action, Connection};
use std::{env, path::PathBuf};

fn cli_path() -> Option<PathBuf> {
    let default = if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("agy/bin/agy.exe"))
    } else {
        env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/bin/agy"))
    };
    let path = env::var_os("PATH").unwrap_or_default();
    default
        .into_iter()
        .chain(
            env::split_paths(&path)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(if cfg!(windows) { "agy.exe" } else { "agy" })),
        )
        .find(|path| path.is_absolute() && path.is_file())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    installed: bool,
    windows: bool,
    connection: Connection,
}

pub(crate) fn status() -> Result<Status, String> {
    Ok(Status {
        installed: cli_path().is_some(),
        windows: cfg!(windows),
        connection: statusline_connection(Action::Inspect)?,
    })
}

pub(crate) fn setup() -> Result<Connection, String> {
    #[cfg(windows)]
    let _lock = windows_cli::setup_lock()?;
    let current = statusline_connection(Action::Inspect)?;
    if matches!(current, Connection::Custom | Connection::Disabled) {
        return Ok(current);
    }
    if cli_path().is_none() {
        #[cfg(windows)]
        {
            windows_cli::install()?;
            if cli_path().is_none() {
                return Err("Google 安装程序已退出，但未找到 agy.exe。请重试。".into());
            }
        }
        #[cfg(not(windows))]
        return Err("请先安装 Google 官方 Antigravity CLI。".into());
    }
    statusline_connection(Action::Connect)
}

pub(crate) fn launch() -> Result<(), String> {
    #[cfg(windows)]
    {
        let cli = cli_path().ok_or("未检测到 Antigravity CLI，请先安装并接入。")?;
        windows_cli::launch(&cli)
    }
    #[cfg(not(windows))]
    Err("请在终端运行 agy。".into())
}

#[cfg(windows)]
mod windows_cli {
    use std::os::windows::process::CommandExt;
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    fn data_dir() -> Result<PathBuf, String> {
        let dir =
            PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("找不到本地应用目录")?).join("LookIt");
        fs::create_dir_all(&dir).map_err(|e| format!("无法创建 LookIt 数据目录（{e}）"))?;
        Ok(dir)
    }

    pub(super) fn setup_lock() -> Result<fs::File, String> {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(data_dir()?.join("antigravity-setup.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "另一个接入操作正在进行，请稍后重试。")?;
        Ok(lock)
    }

    pub(super) fn install() -> Result<(), String> {
        let powershell = PathBuf::from(env::var_os("SystemRoot").ok_or("找不到 Windows 系统目录")?)
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        // Google's bootstrap checks the release manifest SHA-512 before installing agy.
        // Pass its native setup flag to preserve existing shell aliases.
        const INSTALL: &str = r#"$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$ProgressPreference = 'SilentlyContinue'
$PSDefaultParameterValues['Invoke-WebRequest:UseBasicParsing'] = $true
$script = Invoke-RestMethod -Uri 'https://antigravity.google/cli/install.ps1' -TimeoutSec 30
if ($script -is [byte[]]) { $script = [Text.Encoding]::UTF8.GetString($script) }
& ([ScriptBlock]::Create($script)) --skip-aliases"#;
        let mut child = Command::new(powershell)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                INSTALL,
            ])
            .current_dir(data_dir()?)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .spawn()
            .map_err(|e| format!("无法启动 Google 安装程序（{e}）"))?;
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return if status.success() {
                    Ok(())
                } else {
                    Err("Google CLI 安装失败，请检查网络或系统策略后重试。".into())
                };
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Google CLI 下载超时，请检查网络后重试。".into());
            }
            thread::sleep(Duration::from_millis(250));
        }
    }

    pub(super) fn launch(cli: &Path) -> Result<(), String> {
        let dir = data_dir()?.join("Antigravity");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        // The interactive client gets its own console and an empty, dedicated workspace.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(cli.as_os_str()),
                PCWSTR::null(),
                &HSTRING::from(dir.as_os_str()),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            return Err(format!(
                "无法打开官方 CLI（Windows 错误 {}）",
                result.0 as isize
            ));
        }
        Ok(())
    }
}
