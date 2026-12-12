use std::process::Command;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/packetboss.ico");
    println!("cargo:rerun-if-changed=../.git/HEAD");
    println!("cargo:rerun-if-changed=../.git/refs/heads/main");
    let hash = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=PACKETBOSS_GIT_HASH={hash}");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/packetboss.ico")
            .set("ProductName", "PacketBoss")
            .set("FileDescription", "PacketBoss online-game network monitor")
            .compile()?;
    }
    Ok(())
}
