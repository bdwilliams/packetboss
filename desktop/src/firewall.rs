use crate::server::LatencyTarget;
use std::{
    ffi::OsString,
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::PathBuf,
    process::Command,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
    },
    UI::{
        Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
        WindowsAndMessaging::SW_HIDE,
    },
};

#[derive(Clone, Copy)]
pub enum Action {
    Block,
    Unblock,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Unblock => "unblock",
        }
    }
}

fn protocol(target: LatencyTarget) -> &'static str {
    if target.tcp {
        "TCP"
    } else {
        "UDP"
    }
}

fn rule(target: LatencyTarget) -> String {
    format!(
        "name=Connection Monitor - {} {} {}",
        target.address,
        protocol(target),
        target.port
    )
}

pub fn change(action: Action, target: LatencyTarget) -> io::Result<()> {
    run_elevated(&format!(
        "--firewall {} {} {}:{}",
        action.label(),
        protocol(target).to_ascii_lowercase(),
        target.address,
        target.port
    ))
}

pub(crate) fn run_elevated(args: &str) -> io::Result<()> {
    let executable: Vec<_> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let verb: Vec<_> = "runas".encode_utf16().chain([0]).collect();
    let arguments: Vec<_> = args.encode_utf16().chain([0]).collect();

    // Keep the strings alive until ShellExecuteExW has consumed them and close its process handle.
    unsafe {
        let mut execution: SHELLEXECUTEINFOW = std::mem::zeroed();
        execution.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        execution.fMask = SEE_MASK_NOCLOSEPROCESS;
        execution.lpVerb = verb.as_ptr();
        execution.lpFile = executable.as_ptr();
        execution.lpParameters = arguments.as_ptr();
        execution.nShow = SW_HIDE;
        if ShellExecuteExW(&mut execution) == 0 || execution.hProcess.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut code = 1;
        let waited = WaitForSingleObject(execution.hProcess, INFINITE);
        let got_code = GetExitCodeProcess(execution.hProcess, &mut code);
        CloseHandle(execution.hProcess);
        if waited != WAIT_OBJECT_0 || got_code == 0 || code != 0 {
            return Err(io::Error::other(
                "The elevated PacketBoss operation failed.",
            ));
        }
    }
    Ok(())
}

pub fn helper(args: &[String]) -> Option<i32> {
    if args.first().map(String::as_str) != Some("--firewall") {
        return None;
    }
    let [_, action, transport, endpoint] = args else {
        return Some(2);
    };
    let Some(target) = LatencyTarget::from_key(endpoint, transport)
        .filter(|_| matches!(transport.as_str(), "tcp" | "udp"))
    else {
        return Some(2);
    };
    let name = rule(target);
    let proto = format!("protocol={}", protocol(target));
    let address = format!("remoteip={}", target.address);
    let port = format!("remoteport={}", target.port);
    let mut system = [0u16; 260];
    // Use the system binary explicitly so an elevated helper cannot resolve a PATH override.
    let size = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if size == 0 || size >= system.len() {
        return Some(1);
    }
    let netsh = PathBuf::from(OsString::from_wide(&system[..size])).join("netsh.exe");
    let run = |command: &str, arguments: &[&str]| {
        Command::new(&netsh)
            .creation_flags(0x08000000)
            .args(["advfirewall", "firewall", command])
            .args(arguments)
            .output()
            .is_ok_and(|result| result.status.success())
    };
    let result = match action.as_str() {
        "block" => {
            run(
                "set",
                &[
                    "rule",
                    &name,
                    "dir=out",
                    &proto,
                    &address,
                    &port,
                    "new",
                    "enable=yes",
                    "action=block",
                ],
            ) || run(
                "add",
                &[
                    "rule",
                    &name,
                    "dir=out",
                    "action=block",
                    &proto,
                    &address,
                    &port,
                ],
            )
        }
        "unblock" => run(
            "delete",
            &["rule", &name, "dir=out", &proto, &address, &port],
        ),
        _ => return Some(2),
    };
    Some(if result { 0 } else { 1 })
}

#[cfg(test)]
#[test]
fn preserves_the_earlier_udp_rule_name_and_validates_helper_arguments() {
    let target = LatencyTarget::from_key("203.0.113.42:3074", "udp").unwrap();
    assert_eq!(
        rule(target),
        "name=Connection Monitor - 203.0.113.42 UDP 3074"
    );
    let invalid = ["--firewall", "block", "udp", "any:3074"].map(str::to_owned);
    assert_eq!(helper(&invalid), Some(2));
}
