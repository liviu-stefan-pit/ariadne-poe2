// Embeds the app icon into the Windows exe (Explorer, taskbar, shortcuts). No-op elsewhere.
fn main() {
    #[cfg(windows)]
    {
        let icon = "../../installer/ariadne.ico";
        println!("cargo:rerun-if-changed={icon}");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon);
        res.set("ProductName", "Ariadne");
        res.set(
            "FileDescription",
            "Ariadne - Path of Exile 2 passive tree planner",
        );
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed icon: {e}");
        }
    }
}
