//! Locations an elevated PacketBoss can trust on Windows.
//!
//! A saved administrator task starts PacketBoss without a UAC prompt, so everything it runs
//! while elevated must be as hard to replace as PacketBoss.exe itself.

#[cfg(windows)]
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::null_mut,
};

#[cfg(windows)]
fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

/// True when `path` is under Program Files, where standard users cannot replace files.
#[cfg(windows)]
pub fn protected_location(path: &Path) -> bool {
    let path = path.to_string_lossy();
    protected_roots().iter().any(|root| path_under(&path, root))
}

/// Elevated and running from a protected install: the case a saved admin task can start silently.
#[cfg(windows)]
pub fn elevated_protected_install() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| {
        crate::packet_monitor::elevated()
            && std::env::current_exe().is_ok_and(|exe| protected_location(&exe))
    })
}

#[cfg(any(windows, test))]
fn path_under(path: &str, root: &str) -> bool {
    let normalize = |value: &str| {
        let value = value.strip_prefix(r"\\?\").unwrap_or(value);
        value
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    let (path, root) = (normalize(path), normalize(root));
    !root.is_empty()
        && !path.split('\\').any(|part| part == "..")
        && path
            .strip_prefix(&root)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// Program Files roots from HKLM. Environment variables are user-controllable, so they are not used.
#[cfg(windows)]
fn protected_roots() -> Vec<String> {
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
    };

    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion");
    [
        "ProgramFilesDir",
        "ProgramFilesDir (x86)",
        "ProgramW6432Dir",
    ]
    .into_iter()
    .filter_map(|value| {
        let value = wide(value);
        let mut buffer = [0u16; 512];
        let mut bytes = std::mem::size_of_val(&buffer) as u32;
        let code = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if code != ERROR_SUCCESS {
            return None;
        }
        let text = buffer.split(|unit| *unit == 0).next().unwrap_or_default();
        (!text.is_empty()).then(|| String::from_utf16_lossy(text))
    })
    .collect()
}

/// A file under the Windows system directory, resolved without the environment.
#[cfg(windows)]
pub fn system_path(relative: &str) -> io::Result<PathBuf> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = [0u16; 260];
    let size = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if size == 0 || size >= buffer.len() {
        return Err(io::Error::other("Windows system directory is unavailable"));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..size])).join(relative))
}

/// Windows' bundled OpenSSH tool (`ssh`, `ssh-keygen`, `ssh-keyscan`).
/// A user-writable PATH entry must never supply these to a silently elevated PacketBoss.
#[cfg(windows)]
pub fn openssh_tool(name: &str) -> PathBuf {
    match system_path(&format!(r"OpenSSH\{name}.exe")) {
        Ok(path) if path.is_file() || elevated_protected_install() => path,
        _ => PathBuf::from(name),
    }
}

/// Creates a new directory that only SYSTEM and Administrators can open or change.
/// Fails when the path already exists so a pre-planted folder or link is never reused.
#[cfg(windows)]
pub fn create_private_dir(path: &Path) -> io::Result<()> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::CreateDirectoryW,
    };

    let sddl = wide("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let created = CreateDirectoryW(wide(path).as_ptr(), &attributes);
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if created == 0 {
            Err(error)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_inside_a_protected_root_count() {
        let root = r"C:\Program Files";
        assert!(path_under(
            r"C:\Program Files\PacketBoss\PacketBoss.exe",
            root
        ));
        assert!(path_under(
            r"\\?\c:\program files\PacketBoss\PacketBoss.exe",
            root
        ));
        assert!(path_under(
            "C:/Program Files/PacketBoss/PacketBoss.exe",
            root
        ));
        assert!(!path_under(r"C:\Program Files Evil\PacketBoss.exe", root));
        assert!(!path_under(r"C:\Program Files", root));
        assert!(!path_under(
            r"C:\Program Files\..\Users\me\PacketBoss.exe",
            root
        ));
        assert!(!path_under(
            r"C:\Users\me\AppData\Local\Programs\PacketBoss\PacketBoss.exe",
            root
        ));
        assert!(!path_under(r"C:\Program Files\PacketBoss.exe", ""));
    }

    #[cfg(windows)]
    #[test]
    fn windows_reports_program_files_as_protected_and_temp_as_not() {
        assert!(!protected_roots().is_empty());
        assert!(protected_roots()
            .iter()
            .any(|root| protected_location(&Path::new(root).join("PacketBoss").join("x.exe"))));
        assert!(!protected_location(&std::env::temp_dir().join("x.exe")));
        assert!(system_path("schtasks.exe").unwrap().is_file());
    }

    #[cfg(windows)]
    #[test]
    fn private_dir_is_new_only() {
        let path = std::env::temp_dir().join(format!(
            "packetboss-private-{}-{}",
            std::process::id(),
            crate::monitor::now()
                .timestamp_nanos_opt()
                .unwrap_or_default()
        ));
        create_private_dir(&path).unwrap();
        assert!(path.is_dir());
        assert!(create_private_dir(&path).is_err());
        let _ = std::fs::remove_dir(&path);
    }
}
