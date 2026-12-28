// ใส่ไอคอนและข้อมูลเวอร์ชันลงใน Jupiter.exe
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon.ico");
        resource.set("ProductName", "Jupiter");
        resource.set("FileDescription", "Jupiter - Warcraft III model viewer");
        resource.compile().expect("cannot add the program icon");
    }
}
