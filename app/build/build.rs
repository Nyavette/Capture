fn main() {
    #[cfg(windows)]
    {
        // Embed the application icon and DPI manifest only in the shipping executable.
        println!("cargo:rerun-if-changed=build/capture.manifest");
        println!("cargo:rerun-if-changed=assets/capture.ico");
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            embed_resource::compile("build/capture.rc", embed_resource::NONE)
                .manifest_required()
                .unwrap();
        }
    }
}
