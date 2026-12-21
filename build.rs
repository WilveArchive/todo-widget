fn main() {
    slint_build::compile("ui/app.slint").unwrap();
    // exe icon (File Explorer, taskbar, shortcuts)
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.compile().unwrap();
    }
}
