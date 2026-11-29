//! Compiles the Windows resources (the program icon) into the executable.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../assets/icon/OmniVolume.ico");
    println!("cargo:rerun-if-changed=OmniVolume.manifest");
    embed_resource::compile("OmniVolume.rc", embed_resource::NONE).manifest_optional()?;
    Ok(())
}
