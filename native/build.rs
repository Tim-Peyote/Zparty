fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=packaging/icons/icon.ico");
        println!("cargo:rerun-if-changed=packaging/windows.rc");
        embed_resource::compile("packaging/windows.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Windows application resources");
    }
}
