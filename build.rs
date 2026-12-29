// SPDX-License-Identifier: GPL-3.0-or-later
fn main() -> std::io::Result<()> {
    println!("cargo:rustc-check-cfg=cfg(terra_perf)");
    if std::env::var_os("CARGO_FEATURE_PERF_COUNTERS").is_some()
        || env!("CARGO_PKG_VERSION_PRE").starts_with("beta.")
    {
        println!("cargo:rustc-cfg=terra_perf");
    }
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let built = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        });
    println!("cargo:rustc-env=TERRATERM_BUILD_UNIX={built}");

    let icon = "assets/terraterm.ico";
    println!("cargo:rerun-if-changed={icon}");

    // Reuse the small PNG already in the application icon instead of
    // decoding and keeping the 1024px artwork in memory for Settings.
    let ico = std::fs::read(icon)?;
    let count = u16::from_le_bytes(ico[4..6].try_into().unwrap()) as usize;
    let entry = ico[6..]
        .chunks_exact(16)
        .take(count)
        .find(|entry| entry[0] == 96 && entry[1] == 96)
        .expect("TerraTerm icon must contain a 96px PNG");
    let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
    let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("about.png"), &ico[offset..offset + len])?;
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set("ProductName", "TerraTerm")
            .set("FileDescription", "TerraTerm")
            // TaskDialogIndirect (interactive setup review) requires common controls v6.
            .set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
              <dependency><dependentAssembly>
                <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
              </dependentAssembly></dependency>
            </assembly>"#)
            .set_icon(icon)
            .compile()?;
    }
    Ok(())
}
