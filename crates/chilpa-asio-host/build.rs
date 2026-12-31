//! The product and version of the .exe, as Windows resources.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set("ProductName", "Chilpa")
        .set("FileDescription", "Chilpa ASIO host")
        .set("CompanyName", "Chilpa")
        .compile()
        .expect("the Windows resources compile");
}
