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
        Err(io::Error::other("Windows did not approve administrator launch"))
    }
}