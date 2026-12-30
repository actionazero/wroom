// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().skip(1).any(|a| a == "--connector-worker") {
        wroom_lib::run_connector_worker();
        return;
    }
    wroom_lib::run();
}
