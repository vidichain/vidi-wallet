// Copyright 2026 The VIDI Project Authors
// SPDX-License-Identifier: Apache-2.0
// The tauri shell: settings + keystore dir resolution and thin command
// wrappers over `vidi_wallet_gui` (every judgment lives in the lib, which
// is what the e2e drives).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Mutex;
use tauri::Manager;
use vidi_wallet_gui as core;

struct AppState {
    dir: std::path::PathBuf,
    settings: Mutex<core::GuiSettings>,
}

impl AppState {
    fn cfg(&self) -> (String, bool, Vec<String>) {
        let s = self.settings.lock().unwrap().clone();
        let pins: Vec<String> = s
            .pin
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        (s.node, s.tls, pins)
    }
}

#[tauri::command]
fn settings_get(state: tauri::State<AppState>) -> core::GuiSettings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn settings_save(
    state: tauri::State<AppState>,
    node: String,
    pin: String,
    tls: bool,
) -> Result<(), String> {
    let s = core::GuiSettings { node, pin, tls };
    core::save_settings(&state.dir, &s)?;
    *state.settings.lock().unwrap() = s;
    Ok(())
}

#[tauri::command]
fn keys_list(state: tauri::State<AppState>) -> Vec<String> {
    core::list_keys(&state.dir)
}

#[tauri::command]
fn key_create(state: tauri::State<AppState>, name: String) -> Result<String, String> {
    core::create_key(&state.dir, &name)
}

#[tauri::command]
fn net_ping(state: tauri::State<AppState>) -> Result<String, String> {
    let (node, tls, pins) = state.cfg();
    core::ping(&node, tls, &pins)
}

#[tauri::command]
fn key_balance(state: tauri::State<AppState>, name: String) -> Result<serde_json::Value, String> {
    let (node, tls, pins) = state.cfg();
    core::balance(&node, tls, &pins, &state.dir, &name)
}

#[tauri::command]
fn key_send(
    state: tauri::State<AppState>,
    name: String,
    to: String,
    amount: String,
) -> Result<serde_json::Value, String> {
    let (node, tls, pins) = state.cfg();
    core::send(&node, tls, &pins, &state.dir, &name, &to, &amount)
}

#[tauri::command]
fn htlc_create(
    state: tauri::State<AppState>,
    name: String,
    to: String,
    amount: String,
    hash: String,
    timeout: u64,
) -> Result<serde_json::Value, String> {
    let (node, tls, pins) = state.cfg();
    core::htlc_create(&node, tls, &pins, &state.dir, &name, &to, &amount, &hash, timeout)
}

#[tauri::command]
fn htlc_claim(
    state: tauri::State<AppState>,
    name: String,
    hash: String,
    secret: String,
) -> Result<serde_json::Value, String> {
    let (node, tls, pins) = state.cfg();
    core::htlc_claim(&node, tls, &pins, &state.dir, &name, &hash, &secret)
}

#[tauri::command]
fn htlc_refund(state: tauri::State<AppState>, name: String, hash: String) -> Result<serde_json::Value, String> {
    let (node, tls, pins) = state.cfg();
    core::htlc_refund(&node, tls, &pins, &state.dir, &name, &hash)
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?.join("keystore");
            std::fs::create_dir_all(dir.join("keys")).map_err(|e| e.to_string())?;
            let settings = Mutex::new(core::load_settings(&dir));
            app.manage(AppState { dir, settings });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            settings_get,
            settings_save,
            keys_list,
            key_create,
            net_ping,
            key_balance,
            key_send,
            htlc_create,
            htlc_claim,
            htlc_refund
        ])
        .run(tauri::generate_context!())
        .expect("error while running vidi-wallet-gui");
}
