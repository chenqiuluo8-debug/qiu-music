fn main() {
    // 为应用自定义命令生成 allow-<command> 权限，再由 capabilities/default.json 引用。
    // Tauri 2 的 ACL 默认拒绝未声明的命令（会报 "Command ... not allowed by ACL"）。
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "get_lyrics_state",
                "lyrics_window_cmd",
                "lyrics_font_data",
                "set_app_orientation",
            ]),
        ),
    )
    .expect("failed to run tauri-build");
}
