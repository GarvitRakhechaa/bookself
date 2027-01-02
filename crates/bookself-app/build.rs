fn main() {
    // Windows only: embed the Bookself icon (logo A) inside the exe itself, so
    // Explorer, desktop shortcuts and the installer's uninstall entry all show
    // it instead of the generic application icon. Other platforms skip this.
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/bookself.ico");
        resource
            .compile()
            .expect("the Bookself icon resource should compile");
    }
    println!("cargo:rerun-if-changed=../../assets/bookself.ico");
}
