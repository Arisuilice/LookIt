use super::{env, fs, metadata, Path, PathBuf, Read, Value};
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Connection {
    Available,
    Connected,
    Custom,
    Disabled,
}

fn read_settings(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("无法检查 CLI 设置文件（{e}）")),
        Ok(_) if !metadata(path).is_some_and(|m| m.is_file()) => {
            return Err("CLI 设置路径不是普通文件".into())
        }
        Ok(_) => (),
    }
    const LIMIT: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("无法读取 CLI 设置（{e}）"))?;
    if bytes.len() as u64 > LIMIT {
        return Err("CLI 设置超过 1 MB，无法自动合并".into());
    }
    Ok(Some(bytes))
}

const FLAG: &str = " --antigravity-statusline";
#[cfg(windows)]
const PS_INVOKE: &str = r"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -NonInteractive -Command ^& '";

fn line_command(exe: &Path) -> Result<String, String> {
    let path = exe.to_str().ok_or("程序路径无法用于状态栏命令")?;
    #[cfg(windows)]
    {
        if path.contains(['%', '!', '"', '\r', '\n']) {
            return Err("程序路径包含命令行展开字符，无法接入".into());
        }
        // agy passes a single command argument to cmd /C. Go escapes embedded
        // double quotes for the Windows CRT, but cmd reads those backslashes literally.
        if path
            .chars()
            .all(|c| c.is_alphanumeric() || r":\/-_.".contains(c))
        {
            return Ok(format!("{path}{FLAG}"));
        }
        // A PowerShell single-quoted literal survives that boundary. Protect the
        // outer cmd metacharacters as well, including carets in a real filename.
        let mut literal = String::new();
        for c in path.chars() {
            if "&|()<>^".contains(c) {
                literal.push('^');
            }
            if c == '\'' {
                literal.push('\'');
            }
            literal.push(c);
        }
        Ok(format!("{PS_INVOKE}{literal}'{FLAG}"))
    }
    #[cfg(not(windows))]
    {
        Ok(format!(
            "'{}' --antigravity-statusline",
            path.replace('\'', "'\\''")
        ))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Action {
    Inspect,
    Connect,
    Disconnect,
    Repair,
}

fn previous_lookit_line(line: &Value) -> bool {
    let Some(fields) = line.as_object() else {
        return false;
    };
    if fields.len() != 3 || line["type"] != "command" || line["stack_with_default"] != true {
        return false;
    }
    let Some(command) = line["command"].as_str() else {
        return false;
    };
    let Some(target) = command.strip_suffix(FLAG) else {
        return false;
    };
    let legacy = target.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    #[cfg(windows)]
    let decoded = target
        .strip_prefix(PS_INVOKE)
        .and_then(|s| s.strip_suffix('\''))
        .and_then(|s| {
            let mut chars = s.chars();
            let mut path = String::new();
            while let Some(c) = chars.next() {
                path.push(if c == '^' { chars.next()? } else { c });
            }
            Some(path.replace("''", "'"))
        });
    #[cfg(not(windows))]
    let decoded: Option<String> = None;
    let path = Path::new(legacy.or(decoded.as_deref()).unwrap_or(target));
    path.is_absolute()
        && path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("lookit.exe"))
        && line_command(path).is_ok_and(|current| legacy.is_some() || current == command)
}

fn configure(home: &Path, exe: &Path, action: Action) -> Result<Connection, String> {
    let mut dir = home.to_owned();
    if !metadata(&dir).is_some_and(|m| m.is_dir()) {
        return Err("无法访问用户主目录".into());
    }
    for part in [".gemini", "antigravity-cli"] {
        dir.push(part);
        match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if action != Action::Connect {
                    return Ok(Connection::Available);
                }
                match fs::create_dir(&dir) {
                    Ok(()) => (),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(format!("无法创建 CLI 设置目录（{e}）")),
                }
            }
            Err(e) => return Err(format!("无法检查 CLI 设置目录（{e}）")),
            Ok(_) => (),
        }
        if !metadata(&dir).is_some_and(|m| m.is_dir()) {
            return Err("CLI 设置目录不可用或指向其他路径".into());
        }
    }
    let path = dir.join("settings.json");
    let original = read_settings(&path)?;
    let bytes = original.as_deref().unwrap_or(b"{}");
    let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let settings: BTreeMap<String, &RawValue> =
        serde_json::from_slice(json).map_err(|_| "CLI 设置不是有效的 JSON 对象，已保留原文件")?;
    let command = line_command(exe)?;
    let line = serde_json::json!({"type":"command","command":command,"stack_with_default":true});
    // Splice only the owned member. RawValue borrows its range from the original byte buffer.
    let offset = |raw: &RawValue| raw.get().as_ptr() as usize - bytes.as_ptr() as usize;
    let (range, replacement) = if let Some(raw) = settings.get("statusLine") {
        let existing: Value = serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
        let exact = existing["command"].as_str() == Some(&command);
        let legacy_here = cfg!(windows)
            && existing["type"] == "command"
            && existing["command"].as_str() == Some(&format!("\"{}\"{FLAG}", exe.display()));
        let ours = exact || legacy_here;
        if !ours && !previous_lookit_line(&existing) {
            return Ok(Connection::Custom);
        }
        let start = offset(raw);
        let end = start + raw.get().len();
        if ours && action == Action::Disconnect {
            let previous_end = settings
                .values()
                .filter(|v| offset(v) < start)
                .map(|v| offset(v) + v.get().len())
                .max();
            if let Some(previous_end) = previous_end {
                (previous_end..end, String::new())
            } else {
                let open = bytes
                    .iter()
                    .position(|b| *b == b'{')
                    .ok_or("CLI 设置缺少开始符")?;
                let next = bytes[end..]
                    .iter()
                    .position(|b| !b.is_ascii_whitespace())
                    .unwrap_or(0)
                    + end;
                (
                    open + 1..if bytes.get(next) == Some(&b',') {
                        next + 1
                    } else {
                        end
                    },
                    String::new(),
                )
            }
        } else if (legacy_here
            && existing["enabled"] != false
            && matches!(action, Action::Repair | Action::Connect))
            || (!ours && action == Action::Connect)
        {
            // Preserve any other user settings on this status line.
            let members: BTreeMap<String, &RawValue> =
                serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
            let old = members.get("command").ok_or("状态栏命令缺失")?;
            let start = offset(old);
            (
                start..start + old.get().len(),
                serde_json::to_string(&command).map_err(|e| e.to_string())?,
            )
        } else if ours {
            return Ok(if existing["enabled"] == false {
                Connection::Disabled
            } else if legacy_here {
                Connection::Available
            } else {
                Connection::Connected
            });
        } else {
            return Ok(Connection::Available);
        }
    } else {
        if action != Action::Connect {
            return Ok(Connection::Available);
        }
        let close = bytes
            .iter()
            .rposition(|b| *b == b'}')
            .ok_or("CLI 设置缺少结束符")?;
        let end = bytes[..close]
            .iter()
            .rposition(|b| !b.is_ascii_whitespace())
            .unwrap_or(0)
            + 1;
        let newline = if bytes.windows(2).any(|s| s == b"\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let comma = if settings.is_empty() { "" } else { "," };
        let tail = if end == close { newline } else { "" };
        (
            end..end,
            format!("{comma}{newline}  \"statusLine\": {line}{tail}"),
        )
    };
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    if let Some(m) = metadata(&path) {
        if m.permissions().readonly() {
            return Err("CLI 设置文件为只读".into());
        }
        tmp.as_file()
            .set_permissions(m.permissions())
            .map_err(|e| e.to_string())?;
    }
    tmp.write_all(&bytes[..range.start])
        .and_then(|_| tmp.write_all(replacement.as_bytes()))
        .and_then(|_| tmp.write_all(&bytes[range.end..]))
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| format!("无法保存 CLI 设置（{e}）"))?;
    if original.is_some() {
        if read_settings(&path)? != original {
            return Err("CLI 设置刚刚发生变化，请重试".into());
        }
        // ReplaceFile retains an existing Windows file's access control list.
        #[cfg(windows)]
        {
            use windows::core::{HSTRING, PCWSTR};
            use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
            let temp_path = tmp.into_temp_path();
            unsafe {
                ReplaceFileW(
                    &HSTRING::from(path.as_os_str()),
                    &HSTRING::from(temp_path.as_os_str()),
                    PCWSTR::null(),
                    REPLACE_FILE_FLAGS(0),
                    None,
                    None,
                )
            }
            .map_err(|e| format!("无法更新 CLI 设置（{e}）"))?;
        }
        #[cfg(not(windows))]
        tmp.persist(&path)
            .map_err(|e| format!("无法更新 CLI 设置（{e}）"))?;
    } else {
        tmp.persist_noclobber(&path)
            .map_err(|e| format!("无法创建 CLI 设置（{e}）"))?;
    }
    Ok(if action == Action::Disconnect {
        Connection::Available
    } else {
        Connection::Connected
    })
}

pub(crate) fn statusline_connection(action: Action) -> Result<Connection, String> {
    static SETUP: Mutex<()> = Mutex::new(());
    let _guard = SETUP.lock().map_err(|_| "状态栏配置暂不可用")?;
    let home = PathBuf::from(
        env::var_os("USERPROFILE")
            .or_else(|| env::var_os("HOME"))
            .ok_or("找不到用户主目录")?,
    );
    configure(
        &home,
        &env::current_exe().map_err(|e| e.to_string())?,
        action,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preconfiguration_is_idempotent_and_status_checks_are_read_only() {
        let home = tempfile::tempdir().unwrap();
        let exe = home.path().join("Look It").join("lookit.exe");
        let settings = home.path().join(".gemini/antigravity-cli/settings.json");
        assert_eq!(
            configure(home.path(), &exe, Action::Inspect).unwrap(),
            Connection::Available
        );
        assert!(!settings.parent().unwrap().exists());
        assert_eq!(
            configure(home.path(), &exe, Action::Connect).unwrap(),
            Connection::Connected
        );
        let bytes = fs::read(&settings).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["statusLine"]["command"], line_command(&exe).unwrap());
        assert_eq!(value["statusLine"]["stack_with_default"], true);
        assert_eq!(
            configure(home.path(), &exe, Action::Connect).unwrap(),
            Connection::Connected
        );
        assert_eq!(fs::read(settings).unwrap(), bytes);
    }

    #[test]
    fn merges_existing_json_and_leaves_custom_disabled_and_invalid_settings_alone() {
        let home = tempfile::tempdir().unwrap();
        let exe = home.path().join("lookit.exe");
        let dir = home.path().join(".gemini/antigravity-cli");
        fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.json");
        let original = b"\xef\xbb\xbf{\r\n  \"keep\":12345678901234567890\r\n}\r\n";
        fs::write(&settings, original).unwrap();
        assert_eq!(
            configure(home.path(), &exe, Action::Connect).unwrap(),
            Connection::Connected
        );
        let bytes = fs::read(&settings).unwrap();
        assert!(bytes.starts_with(b"\xef\xbb\xbf{\r\n  \"keep\":12345678901234567890,\r\n"));
        assert_eq!(
            configure(home.path(), &exe, Action::Inspect).unwrap(),
            Connection::Connected
        );
        for (line, status) in [
            (
                serde_json::json!({"command":"my-renderer"}),
                Connection::Custom,
            ),
            (
                serde_json::json!({"command":line_command(&exe).unwrap(),"enabled":false}),
                Connection::Disabled,
            ),
        ] {
            let bytes = serde_json::to_vec(&serde_json::json!({"statusLine":line})).unwrap();
            fs::write(&settings, &bytes).unwrap();
            assert_eq!(
                configure(home.path(), &exe, Action::Connect).unwrap(),
                status
            );
            assert_eq!(fs::read(&settings).unwrap(), bytes);
        }
        fs::write(&settings, b"{").unwrap();
        assert!(configure(home.path(), &exe, Action::Connect).is_err());
        assert_eq!(fs::read(&settings).unwrap(), b"{");
    }

    #[test]
    fn disconnect_preserves_neighboring_settings_and_is_idempotent() {
        let home = tempfile::tempdir().unwrap();
        let exe = home.path().join("lookit.exe");
        assert_eq!(
            configure(home.path(), &exe, Action::Disconnect).unwrap(),
            Connection::Available
        );
        assert!(!home.path().join(".gemini").exists());
        let dir = home.path().join(".gemini/antigravity-cli");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let line = format!(
            r#""statusLine":{{"command":{}}}"#,
            serde_json::json!(line_command(&exe).unwrap())
        );
        let keep = r#""keep":123456789012345678901234567890"#;
        for (members, expected) in [
            (line.clone(), String::new()),
            (format!("{line},{keep}"), keep.to_string()),
            (format!("{keep},{line}"), keep.to_string()),
            (
                format!("{keep},{line},\"last\":[1]"),
                format!("{keep},\"last\":[1]"),
            ),
        ] {
            fs::write(&file, format!("{{{members}}}")).unwrap();
            for _ in 0..2 {
                assert_eq!(
                    configure(home.path(), &exe, Action::Disconnect).unwrap(),
                    Connection::Available
                );
                assert_eq!(
                    fs::read_to_string(&file).unwrap(),
                    format!("{{{expected}}}")
                );
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn repairs_only_this_legacy_command_and_preserves_custom_options() {
        let home = tempfile::tempdir().unwrap();
        let exe = home.path().join("Look It/lookit.exe");
        let file = home.path().join(".gemini/antigravity-cli/settings.json");
        configure(home.path(), &exe, Action::Repair).unwrap();
        assert!(!file.exists());
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let old = format!("\"{}\"{FLAG}", exe.display());
        let mut settings = serde_json::json!({"statusLine":{"type":"command","command":old,"timeout":4,"enabled":false},"other":7});
        fs::write(&file, settings.to_string()).unwrap();
        assert_eq!(
            configure(home.path(), &exe, Action::Repair).unwrap(),
            Connection::Disabled
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), settings.to_string());
        settings["statusLine"]["enabled"] = true.into();
        fs::write(&file, settings.to_string()).unwrap();
        assert_eq!(
            configure(home.path(), &exe, Action::Repair).unwrap(),
            Connection::Connected
        );
        settings["statusLine"]["command"] = line_command(&exe).unwrap().into();
        assert_eq!(fs::read_to_string(&file).unwrap(), settings.to_string());
    }

    #[cfg(windows)]
    #[test]
    fn windows_cli_shell_preserves_stdin_with_both_simple_and_special_paths() {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        let home = tempfile::tempdir().unwrap();
        let system = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32");
        for folder in ["simple", "灵动岛 & (Look It's)^"] {
            let dir = home.path().join(folder);
            fs::create_dir(&dir).unwrap();
            let exe = dir.join("lookit.exe");
            fs::copy(system.join("findstr.exe"), &exe).unwrap();
            let command = line_command(&exe).unwrap();
            assert!(!command.contains('"'));
            // Go's Windows exec.Command wraps this space-containing argument in quotes.
            let launcher = command.strip_suffix(FLAG).unwrap();
            let mut child = Command::new(system.join("cmd.exe"))
                .arg("/C")
                .raw_arg(format!("\"{launcher} needle\""))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(b"input needle\r\n")
                .unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            assert!(String::from_utf8(output.stdout)
                .unwrap()
                .contains("input needle"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn reconnects_moved_lookit_only_on_opt_in() {
        let home = tempfile::tempdir().unwrap();
        let previous = home.path().join("old/lookit.exe");
        let current = home.path().join("new/lookit.exe");
        let file = home.path().join(".gemini/antigravity-cli/settings.json");
        configure(home.path(), &previous, Action::Connect).unwrap();
        let before = fs::read(&file).unwrap();
        for action in [Action::Inspect, Action::Disconnect] {
            assert_eq!(
                configure(home.path(), &current, action).unwrap(),
                Connection::Available
            );
            assert_eq!(fs::read(&file).unwrap(), before);
        }
        assert_eq!(
            configure(home.path(), &current, Action::Connect).unwrap(),
            Connection::Connected
        );
        assert_eq!(
            configure(home.path(), &previous, Action::Disconnect).unwrap(),
            Connection::Available
        );
        assert_eq!(
            configure(home.path(), &current, Action::Inspect).unwrap(),
            Connection::Connected
        );
    }
}
