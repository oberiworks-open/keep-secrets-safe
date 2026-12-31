//! The Tauri commands, as typed functions. A command's `Err` arrives as an
//! `Err(String)` here, not a thrown exception.

use kssui_model::{
    Changed, GenerateOptions, Generated, KeepFor, PastValue, SecretView, Shown, Status, Stores,
};
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], catch)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

async fn call<A: Serialize, R: DeserializeOwned>(cmd: &str, args: &A) -> Result<R, String> {
    let args = serde_wasm_bindgen::to_value(args).map_err(|e| e.to_string())?;
    let out = invoke(cmd, args)
        .await
        .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))?;
    serde_wasm_bindgen::from_value(out).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct NoArgs;

#[derive(Serialize)]
struct Unlock<'a> {
    store: &'a str,
    passphrase: &'a str,
    keep: KeepFor,
}

#[derive(Serialize)]
struct Store<'a> {
    store: &'a str,
}

#[derive(Serialize)]
struct Name<'a> {
    store: &'a str,
    name: &'a str,
}

#[derive(Serialize)]
struct Put<'a> {
    store: &'a str,
    name: &'a str,
    text: &'a str,
}

#[derive(Serialize)]
struct Rename<'a> {
    store: &'a str,
    from: &'a str,
    to: &'a str,
}

pub async fn status() -> Result<Status, String> {
    call("status", &NoArgs).await
}

pub async fn unlock(store: &str, passphrase: &str, keep: KeepFor) -> Result<Status, String> {
    let args = Unlock {
        store,
        passphrase,
        keep,
    };
    call("unlock", &args).await
}

pub async fn lock() -> Result<Status, String> {
    call("lock", &NoArgs).await
}

/// The stores to choose from.
pub async fn stores() -> Result<Stores, String> {
    call("stores", &NoArgs).await
}

pub async fn list(store: &str) -> Result<Vec<String>, String> {
    call("list", &Store { store }).await
}

/// Why the store cannot be changed here, if another machine has it unlocked.
pub async fn read_only(store: &str) -> Result<Option<String>, String> {
    call("read_only", &Store { store }).await
}

pub async fn show(store: &str, name: &str) -> Result<Shown, String> {
    call("show", &Name { store, name }).await
}

/// Each of these returns what the store said happened (git's note, say).
pub async fn add(store: &str, name: &str, text: &str) -> Result<Vec<String>, String> {
    call("add", &Put { store, name, text }).await
}

pub async fn remove(store: &str, name: &str) -> Result<Vec<String>, String> {
    call("remove", &Name { store, name }).await
}

pub async fn rename(store: &str, from: &str, to: &str) -> Result<Vec<String>, String> {
    call("rename", &Rename { store, from, to }).await
}

#[derive(Serialize)]
struct Options<'a> {
    options: &'a GenerateOptions,
}

#[derive(Serialize)]
struct Entry<'a> {
    store: &'a str,
    name: &'a str,
    entry: &'a str,
}

#[derive(Serialize)]
struct EntryValue<'a> {
    store: &'a str,
    name: &'a str,
    entry: &'a str,
    value: &'a str,
}

/// A password from the backend's random source, never the window's.
pub async fn generate_password(options: &GenerateOptions) -> Result<Generated, String> {
    call("generate_password", &Options { options }).await
}

/// A secret's password names (never values) and what can be undone.
pub async fn open_secret(store: &str, name: &str) -> Result<SecretView, String> {
    call("open_secret", &Name { store, name }).await
}

/// Forgets what could be undone for a secret that is no longer open.
pub async fn close_secret(store: &str, name: &str) -> Result<(), String> {
    call("close_secret", &Name { store, name }).await
}

pub async fn secret_notes(store: &str, name: &str) -> Result<String, String> {
    call("secret_notes", &Name { store, name }).await
}

pub async fn update_notes(store: &str, name: &str, text: &str) -> Result<Changed, String> {
    call("update_notes", &Put { store, name, text }).await
}

pub async fn entry_value(store: &str, name: &str, entry: &str) -> Result<String, String> {
    call("entry_value", &Entry { store, name, entry }).await
}

pub async fn entry_add(
    store: &str,
    name: &str,
    entry: &str,
    value: &str,
) -> Result<Changed, String> {
    call(
        "entry_add",
        &EntryValue {
            store,
            name,
            entry,
            value,
        },
    )
    .await
}

pub async fn entry_set(
    store: &str,
    name: &str,
    entry: &str,
    value: &str,
) -> Result<Changed, String> {
    call(
        "entry_set",
        &EntryValue {
            store,
            name,
            entry,
            value,
        },
    )
    .await
}

pub async fn entry_delete(store: &str, name: &str, entry: &str) -> Result<Changed, String> {
    call("entry_delete", &Entry { store, name, entry }).await
}

pub async fn entry_undo(store: &str, name: &str) -> Result<Changed, String> {
    call("entry_undo", &Name { store, name }).await
}

pub async fn entry_history(store: &str, name: &str, entry: &str) -> Result<Vec<PastValue>, String> {
    call("entry_history", &Entry { store, name, entry }).await
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["navigator", "clipboard"], js_name = writeText, catch)]
    async fn clipboard_write(text: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = ["navigator", "clipboard"], js_name = readText, catch)]
    async fn clipboard_read() -> Result<JsValue, JsValue>;
}

/// Puts `text` on the clipboard, from a click.
pub async fn copy_to_clipboard(text: &str) -> Result<(), String> {
    clipboard_write(text).await.map(|_| ()).map_err(|e| {
        e.as_string()
            .unwrap_or_else(|| "the clipboard refused it".to_string())
    })
}

/// What the clipboard holds now, if the window is allowed to read it.
pub async fn clipboard_text() -> Option<String> {
    clipboard_read().await.ok().and_then(|v| v.as_string())
}

/// Whether kssui was started with `--panel`.
pub async fn is_panel() -> Result<bool, String> {
    call("is_panel", &NoArgs).await
}

/// Hides the panel window. It does not lock the store.
pub async fn hide_panel() -> Result<(), String> {
    call("hide_panel", &NoArgs).await
}
