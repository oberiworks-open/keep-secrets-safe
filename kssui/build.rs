//! Lists the commands the window may call, so each needs a permission in
//! `capabilities/` rather than every command being open by default.

const COMMANDS: &[&str] = &[
    "status",
    "unlock",
    "lock",
    "stores",
    "list",
    "read_only",
    "show",
    "add",
    "remove",
    "rename",
    "generate_password",
    "open_secret",
    "close_secret",
    "secret_notes",
    "update_notes",
    "entry_value",
    "entry_add",
    "entry_set",
    "entry_delete",
    "entry_undo",
    "entry_history",
    "removed_passwords",
    "is_panel",
    "hide_panel",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("the Tauri build step failed");
}
