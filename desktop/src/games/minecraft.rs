use super::{GameAdapter, MINECRAFT_BEDROCK, MINECRAFT_JAVA};

pub struct MinecraftJava;
pub struct MinecraftBedrock;

impl GameAdapter for MinecraftJava {
    fn id(&self) -> &'static str {
        MINECRAFT_JAVA
    }

    fn name(&self) -> &'static str {
        "Minecraft Java"
    }

    fn process_names(&self) -> &'static [&'static str] {
        &["java", "javaw", "Minecraft"]
    }

    fn transport(&self) -> &'static str {
        "tcp"
    }

    fn local_port(&self) -> Option<u16> {
        None
    }

    fn remote_port(&self) -> Option<u16> {
        Some(25565)
    }

    fn matches_socket(
        &self,
        proto: &str,
        _local_port: u16,
        remote_port: u16,
        custom_port: u16,
    ) -> bool {
        let expected = if custom_port == 0 {
            25565
        } else {
            custom_port
        };
        proto == "tcp" && remote_port == expected
    }
}

impl GameAdapter for MinecraftBedrock {
    fn id(&self) -> &'static str {
        MINECRAFT_BEDROCK
    }

    fn name(&self) -> &'static str {
        "Minecraft Bedrock"
    }

    fn process_names(&self) -> &'static [&'static str] {
        &["bedrock_server", "Minecraft.Windows", "Minecraft"]
    }

    fn transport(&self) -> &'static str {
        "udp"
    }

    fn local_port(&self) -> Option<u16> {
        None
    }

    fn remote_port(&self) -> Option<u16> {
        Some(19132)
    }

    fn matches_socket(
        &self,
        proto: &str,
        _local_port: u16,
        remote_port: u16,
        custom_port: u16,
    ) -> bool {
        let expected = if custom_port == 0 {
            19132
        } else {
            custom_port
        };
        proto == "udp" && remote_port == expected
    }
}
