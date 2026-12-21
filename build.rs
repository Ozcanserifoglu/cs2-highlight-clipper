//! Puts the CS Clipper logo into the Windows program, so Explorer, the
//! taskbar and shortcuts show it.

fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/icon.ico");
        res.set("ProductName", "CS Clipper");
        res.set("FileDescription", "CS Clipper");
        res.compile().expect("embedding the icon in the program");
    }
}
