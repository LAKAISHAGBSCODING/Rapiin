#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod health; mod junk; #[cfg_attr(not(windows), allow(dead_code))] mod apps; mod index; mod folders; mod mover; mod projects; mod similar; mod platform; mod player; mod archive; mod shift; mod live; mod isi; mod office; mod pdf; mod rules; mod scan; mod dup; mod hp; mod mini; mod mtp; #[cfg(windows)] mod wpd; mod thumbs; mod trash; #[cfg_attr(not(windows), allow(dead_code))] mod why; mod ui;
fn main() -> eframe::Result {
    // Dijalankan Windows saat menyala, kalau pengingatnya dinyalakan: cek sebentar lalu selesai.
    if std::env::args().any(|a| a == "--cek") {
        let low = ui::low_drives();
        if low.is_empty() || !platform::ask(&format!("{}\n\nBuka Rapiin untuk bersih-bersih?", low.join("\n"))) {
            return Ok(());
        }
    }
    ui::run()
}
