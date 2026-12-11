#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use orvethium_wallet::{vault, Account, Node, Quote};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use zeroize::Zeroizing;

fn vault_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("testnet.orvw"))
}

#[tauri::command]
fn has_wallet(app: AppHandle) -> Result<bool, String> {
    vault_path(&app)?.try_exists().map_err(|e| e.to_string())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn wallet_file(
    app: AppHandle,
    action: String,
    password: String,
    backup: Option<String>,
) -> Result<String, String> {
    let password = Zeroizing::new(password);
    let wallet = vault_path(&app)?;
    blocking(move || {
        let external = || {
            backup
                .as_deref()
                .filter(|b| !b.is_empty())
                .map(Path::new)
                .ok_or_else(|| "select a backup file".to_string())
        };
        let result = match action.as_str() {
            "create" => vault::create(&wallet, password.as_bytes()),
            "unlock" => vault::address(&wallet, password.as_bytes()),
            "backup" => vault::copy_verified(&wallet, external()?, password.as_bytes()),
            "restore" => vault::copy_verified(external()?, &wallet, password.as_bytes()),
            _ => return Err("unknown wallet action".into()),
        };
        result.map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn account(node: String, address: String) -> Result<Account, String> {
    blocking(move || {
        Node::new(&node)
            .and_then(|n| n.account(&address))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn estimate(node: String, from: String, to: String, amount: String) -> Result<Quote, String> {
    blocking(move || {
        Node::new(&node)
            .and_then(|n| n.estimate(&from, &to, &amount))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn send(
    app: AppHandle,
    node: String,
    to: String,
    amount: String,
    max_fee: u64,
    password: String,
) -> Result<String, String> {
    let password = Zeroizing::new(password);
    let path = vault_path(&app)?;
    blocking(move || {
        Node::new(&node)
            .and_then(|n| n.send(&path, password.as_bytes(), &to, &amount, Some(max_fee)))
            .map_err(|e| e.to_string())
    })
    .await
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            has_wallet,
            wallet_file,
            account,
            estimate,
            send
        ])
        .run(tauri::generate_context!())
        .expect("start Orvethium Wallet");
}
