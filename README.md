# Rapiin

Aplikasi Windows untuk merapikan isi laptop: pindai, kategorikan, dan hapus file dengan aman. Dibuat dengan Rust dan egui.

## Fitur

- Memindai semua drive begitu dibuka, atau folder pilihan saja
- Tampilan detail atau thumbnail (kecil, sedang, besar), dengan pilihan urutan
- Kategori yang bisa diatur sendiri lewat jenis file atau kata di nama file
- Saran bersih-bersih dan pencarian file duplikat berdasarkan isi
- Pemantau CPU, RAM, SSD, baterai, dan aplikasi yang paling banyak memakai
- Riwayat penghapusan

## Aturan penghapusan

- File hanya dipindahkan ke Recycle Bin. Kalau tidak bisa, file dibiarkan.
- Folder Windows, Program Files, AppData, dan file sistem selalu terkunci.
- File bertanda Dipakai, dokumen penting, proyek kode, dan isi aplikasi terpasang ikut terkunci. Bagian ini bisa diatur di tab Aturan.
- Setiap file diperiksa ulang tepat sebelum dipindahkan.

Semua pemrosesan terjadi di laptop. Rapiin tidak mengirim data ke internet.

## Menjalankan dari kode sumber

Perlu [Rust](https://rustup.rs) dan, di Windows, Visual Studio Build Tools.

```
cargo run --release
```

Menjalankan tes:

```
cargo test
```

## Susunan kode

| File | Isi |
| --- | --- |
| `src/rules.rs` | Aturan kunci dan kategori |
| `src/scan.rs` | Pemindaian, duplikat, dan pemeriksaan sebelum menghapus |
| `src/platform.rs` | Recycle Bin, pemasangan, dan fungsi Windows lain |
| `src/health.rs` | Pemantau kondisi laptop |
| `src/thumbs.rs` | Pemuat thumbnail |
| `src/ui.rs` | Tampilan |

Font: Plus Jakarta Sans (SIL Open Font License, lihat `assets/OFL.txt`), dengan lebar spasi disesuaikan.
