use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
    System::Registry::{
        RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
        HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
    },
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_VALUE: &str = "PacketBoss";

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

fn result(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

pub fn enabled() -> io::Result<bool> {
    let mut bytes = 0;
    // Only query this app's entry. No registry state is modified here.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(APP_VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut bytes,
        )
    };
    if code == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        result(code).map(|_| true)
    }
}

fn launch_command(executable: &Path) -> Vec<u16> {
    ['"' as u16]
        .into_iter()
        .chain(executable.as_os_str().encode_wide())
        .chain(['"' as u16, 0])
        .collect()
}

pub fn set_enabled(enable: bool) -> io::Result<()> {
    let command = if enable {
        Some(launch_command(&std::env::current_exe()?))
    } else {
        None
    };
    let mut key = null_mut();
    let code = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if code == ERROR_FILE_NOT_FOUND && !enable {
        return Ok(());
    }
    result(code)?;
    let name = wide(APP_VALUE);
    // The command always quotes the executable path so spaces stay inside the path.
    let code = unsafe {
        let code = if let Some(command) = &command {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                command.as_ptr().cast(),
                std::mem::size_of_val(command.as_slice()) as u32,
            )
        } else {
            RegDeleteValueW(key, name.as_ptr())
        };
        RegCloseKey(key);
        code
    };
    if code == ERROR_FILE_NOT_FOUND && !enable {
        Ok(())
    } else {
        result(code)
    }
}

#[cfg(test)]
#[test]
fn startup_command_quotes_path_and_preserves_unicode() {
    let command = launch_command(Path::new(r"C:\Test Games\日本語\PacketBoss.exe"));
    assert_eq!(
        String::from_utf16(&command).unwrap(),
        "\"C:\\Test Games\\日本語\\PacketBoss.exe\"\0"
    );
}

#[cfg(test)]
#[test]
fn admin_task_xml_escapes_the_executable_path() {
    let xml = task_xml_utf16(Path::new(r"C:\Games\PacketBoss & Co\PacketBoss.exe"));
    let text = String::from_utf16(
        &xml[2..]
            .chunks(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(text.contains(r"<Command>C:\Games\PacketBoss &amp; Co\PacketBoss.exe</Command>"));
    assert!(text.contains("<RunLevel>HighestAvailable</RunLevel>"));
}

const ADMIN_TASK: &str = "PacketBoss";

/// Start the saved elevated task when it already points at this executable.
/// Windows does not show a UAC prompt for a task the user approved earlier.
pub fn run_saved_admin_task() -> io::Result<()> {
    let current = std::env::current_exe()?;
    if !crate::elevation::protected_location(&current) {
        return Err(io::Error::other(UNPROTECTED_INSTALL));
    }
    let saved = admin_task_target()?;
    if !paths_equal(&saved, &current) {
        return Err(io::Error::other(
            "Saved administrator launch does not match this PacketBoss.exe",
        ));
    }
    let output = schtasks(&["/Run", "/TN", ADMIN_TASK])?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(task_error(&output)))
    }
}

pub const UNPROTECTED_INSTALL: &str = "PacketBoss asks for administrator rights at each launch because it is not installed in Program Files. Reinstall for all users to skip the prompt.";

/// Remember an elevated launch for this exe. Call only from an elevated process.
/// Only a Program Files install qualifies: the task starts the exe without a UAC prompt,
/// so a standard process must not be able to replace it.
pub fn install_admin_task() -> io::Result<()> {
    let current = std::env::current_exe()?;
    if !crate::elevation::protected_location(&current) {
        let _ = remove_admin_task();
        return Err(io::Error::other(UNPROTECTED_INSTALL));
    }
    if admin_task_target()
        .ok()
        .is_some_and(|saved| paths_equal(&saved, &current))
    {
        return Ok(());
    }
    let folder = std::env::temp_dir().join(format!(
        "PacketBoss-Task-{}-{}",
        std::process::id(),
        crate::monitor::now()
            .timestamp_nanos_opt()
            .unwrap_or_default()
    ));
    crate::elevation::create_private_dir(&folder)?;
    let xml_path = folder.join("task.xml");
    let output = std::fs::write(&xml_path, task_xml_utf16(&current)).and_then(|()| {
        let xml = xml_path.to_string_lossy().to_string();
        schtasks(&["/Create", "/TN", ADMIN_TASK, "/XML", &xml, "/F"])
    });
    let _ = std::fs::remove_dir_all(&folder);
    let output = output?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(task_error(&output)))
    }
}

pub fn remove_admin_task() -> io::Result<()> {
    let output = schtasks(&["/Delete", "/TN", ADMIN_TASK, "/F"])?;
    if output.status.success()
        || task_error(&output)
            .to_ascii_lowercase()
            .contains("cannot find")
    {
        Ok(())
    } else {
        Err(io::Error::other(task_error(&output)))
    }
}

fn schtasks(args: &[&str]) -> io::Result<std::process::Output> {
    let program = crate::elevation::system_path("schtasks.exe")?;
    crate::monitor::quiet(
        program
            .to_str()
            .ok_or_else(|| io::Error::other("Invalid Windows system directory"))?,
    )
    .args(args)
    .output()
}

fn admin_task_target() -> io::Result<std::path::PathBuf> {
    let output = schtasks(&["/Query", "/TN", ADMIN_TASK, "/FO", "LIST", "/V"])?;
    if !output.status.success() {
        return Err(io::Error::other(task_error(&output)));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let target = text.lines().find_map(|line| {
        let rest = line
            .split_once(':')
            .filter(|(key, _)| key.trim().eq_ignore_ascii_case("Task To Run"))
            .map(|(_, value)| value.trim())?;
        let path = rest.trim_matches('"');
        Some(std::path::PathBuf::from(path))
    });
    target.ok_or_else(|| io::Error::other("Administrator launch task has no program"))
}

fn task_error(output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let message = format!("{stderr} {stdout}").trim().to_string();
    if message.is_empty() {
        "Windows could not update the administrator launch task".into()
    } else {
        message
    }
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    left.as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(&right.as_os_str().to_string_lossy())
}

fn task_xml_utf16(executable: &Path) -> Vec<u8> {
    let command = xml_escape(&executable.as_os_str().to_string_lossy());
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Start PacketBoss with administrator rights</Description>
  </RegistrationInfo>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
    </Exec>
  </Actions>
</Task>"#
    );
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn request_admin() -> io::Result<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let executable = wide(std::env::current_exe()?.as_os_str());
    let verb = wide("runas");
    let arguments = wide("--admin-launch");
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            executable.as_ptr(),
            arguments.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as usize > 32 {
        Ok(())
    } else {
        Err(io::Error::other(
            "Windows did not approve administrator launch",
        ))
    }
}
