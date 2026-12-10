//! Windows: put the CalcpadEng icon and version information into the program file.
fn main() {
    println!("cargo:rerun-if-changed=assets/calcpadeng.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/calcpadeng.ico");
        res.set("ProductName", "CalcpadEng");
        res.set("FileDescription", "CalcpadEng - engineering calculations");
        res.set("OriginalFilename", "calcpad-eng.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no Windows icon resource: {e}");
        }
    }
}
