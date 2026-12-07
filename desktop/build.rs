fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/packetboss.ico");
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
