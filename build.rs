// SPDX-License-Identifier: GPL-3.0-or-later
fn main() -> std::io::Result<()> {
    let icon = "assets/terraterm.ico";
    println!("cargo:rerun-if-changed={icon}");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set("ProductName", "TerraTerm")
            .set("FileDescription", "TerraTerm")
            .set_icon(icon)
            .compile()?;
    }
    Ok(())
}
