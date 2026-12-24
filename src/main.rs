#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod health; mod platform; mod rules; mod scan; mod thumbs; mod ui;
fn main() -> eframe::Result { ui::run() }
