# Rapiin

Aplikasi Windows untuk merapikan isi laptop: pindai, kategorikan, dan hapus file dengan aman. Dibuat dengan Rust dan egui.

## Fitur

- Memindai semua drive begitu dibuka, atau folder pilihan saja
- Tampilan detail atau thumbnail (kecil, sedang, besar), dengan pilihan urutan
- Jelajah lewat folder utama, atau langsung ke folder tempat filenya
- Tema terang, gelap, atau ikut Windows
- Kategori yang bisa diatur sendiri lewat jenis file atau kata di nama file
- Saran bersih-bersih dan pencarian file duplikat berdasarkan isi
- Pemantau CPU, RAM, SSD, baterai, dan aplikasi yang paling banyak memakai
- Halaman Recycle Bin: kembalikan file ke tempat asal atau hapus permanen
- Menu kiri berisi folder yang bisa disematkan, pohon folder, ukuran tiap folder, dan drive
- Membuka ZIP, RAR, 7Z, PDF, Word, Excel, PowerPoint, dan teks di dalam aplikasi, plus ekstrak arsip
- Mode bersihkan: hapus atau simpan foto dan video satu per satu dengan satu tombol
- Ganti nama, salin, dan urungkan penghapusan
- Tab: tiap tab punya folder, kategori, pencarian, dan urutannya sendiri
- Memutar video dan lagu serta melihat foto langsung di dalam aplikasi, termasuk layar penuh
- Pratinjau cepat dengan spasi, dan memindahkan file ke folder atau drive lain dengan pemilih folder sendiri
- Foto dan video yang mirip, bukan cuma yang sama persis
- Pembersih `node_modules`, `build`, dan folder proyek lain yang bisa dibuat ulang
- Cek isi sama per folder: file yang identik ditandai per kelompok walaupun namanya beda, lalu salinannya bisa dipilih sekaligus
- Daftar mengikuti perubahan di laptop tanpa pindai ulang
- Seret dan lepas ke folder atau ke aplikasi lain, Ctrl+C, Ctrl+X, Ctrl+V, folder baru, dan buat ZIP
- Peta ruang, dan Rapikan Downloads dengan rencana yang bisa dilihat dulu
- Pencarian sampai ke isi dokumen, dan label warna
- Layar penuh dengan F11
- HP dan flashdisk muncul sendiri saat dicolok. HP dibuka di tab dan langsung menampilkan galeri foto, video, dan dokumennya; bisa diputar, disalin, dipindah, diganti nama, dan dihapus. Ctrl+C dan Ctrl+V jalan antara tab HP dan tab laptop
- HP mulai dibaca begitu dicolok, dengan persen kemajuannya. Isinya dicatat di laptop (`AppData/Local/Rapiin/hp`), jadi colokan berikutnya langsung tampil dan hanya folder yang berubah yang dibaca ulang
- Isi HP dibaca langsung lewat USB, satu folder sekali tanya. Gambar kecil foto dan video diambil dari potongan filenya saja, bukan file utuh. HP yang tidak mendukung dibaca lewat cara Windows
- Di mode Folder, pilih jenis seperti Video untuk menampilkan hanya folder yang ada videonya, lengkap dengan jumlah dan ukurannya
- Tiap tab berdiri sendiri: tab baru mulai dari Beranda, lalu bebas diisi folder laptop atau HP
- Dua tab berdampingan (tombol di ujung baris tab, atau Ctrl+\) dengan pasangan bebas: laptop dan laptop, laptop dan HP, atau dua folder di HP yang sama. File bisa diseret antar panel
- Daftar aplikasi terpasang, kapan terakhir dibuka, dan tombol copot
- Pengingat kalau ruang disk hampir penuh
- Riwayat penghapusan

## Aturan penghapusan

- File yang dipilih hanya dipindahkan ke Recycle Bin. Kalau tidak bisa, file dibiarkan.
- Cache dan file sementara di tab Saran dihapus permanen, terbatas pada daftar lokasi tetap di `src/junk.rs`.
- Yang terkunci hanya file yang kalau hilang mengganggu laptop: Windows, Program Files, AppData, driver, dan file sistem. File bertanda Dipakai juga terkunci.
- Bagian aplikasi, proyek kode, dan dokumen penting bisa dihapus, dengan peringatan. Di tab Aturan, ketiganya bisa dikunci penuh.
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
| `src/ui/dua.rs` | Dua tab berdampingan |
| `src/mtp.rs`, `src/wpd.rs`, `src/mini.rs` | Baca cepat isi HP dan gambar kecil dari potongan file |
| `src/hp.rs` | HP lewat USB dan pemantau flashdisk |
| `src/dup.rs` | Pencari file yang isinya sama |
| `src/live.rs`, `src/isi.rs`, `src/shift.rs`, `src/archive.rs` | Pemantau perubahan, isi dokumen, pindah dan salin, arsip |
| `src/scan.rs` | Pemindaian dan pemeriksaan sebelum menghapus |
| `src/platform.rs` | Recycle Bin, pemasangan, dan fungsi Windows lain |
| `src/health.rs` | Pemantau kondisi laptop |
| `src/junk.rs` | Pembersih cache dan file sementara |
| `src/trash.rs` | Isi Recycle Bin |
| `src/thumbs.rs` | Pemuat thumbnail |
| `src/mover.rs`, `src/similar.rs`, `src/projects.rs`, `src/apps.rs` | Pindah file, file mirip, proyek kode, aplikasi terpasang |
| `src/folders.rs` | Penentuan folder utama |
| `src/why.rs` | Alasan kalau sesuatu tidak bisa dihapus |
| `src/index.rs` | Simpanan hasil pindai terakhir |
| `src/ui.rs`, `src/ui/more.rs` | Tampilan |

Font: Inter (SIL Open Font License, lihat `assets/OFL.txt`). Ikon: Phosphor (MIT).
