//! Seret dan lepas, Ctrl+C/X/V, pindah, salin, folder baru, ZIP, dan daftar yang mengikuti isi laptop.

use super::more::Toast;
use super::*;
use crate::live::{self, Change, Live};
use crate::{archive, shift};
use egui::DragAndDrop;
use std::collections::HashSet;
use std::path::Path;

/// Yang sedang diseret.
pub struct Haul(pub Vec<PathBuf>);

pub struct Shift {
    cut: bool,
    back: bool,
    done: Vec<(PathBuf, PathBuf)>,
    bad: Vec<(PathBuf, String)>,
    fresh: Vec<Entry>,
    /// Folder tujuan yang baru dibuat; dibuang lagi kalau diurungkan
    made: Vec<PathBuf>,
}

/// Tandai tempat ini sebagai tujuan. true saat barangnya dilepas di sini.
pub fn landing(ui: &Ui, r: egui::Rect) -> bool {
    if !DragAndDrop::has_payload_of_type::<Haul>(ui.ctx()) || !ui.rect_contains_pointer(r) { return false; }
    ui.painter().rect_stroke(r, 10.0, egui::Stroke::new(2.0_f32, accent()), egui::StrokeKind::Inside);
    let a = accent();
    ui.painter().rect_filled(r, 10.0, Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 40));
    ui.input(|i| i.pointer.any_released())
}

fn short(p: &Path) -> String {
    let t = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
    if t.chars().count() > 32 { t.chars().take(30).collect::<String>() + "..." } else { t }
}

impl App {
    /// Yang dipilih. Folder yang tercentang penuh dibawa sebagai folder utuh, bukan file satu per satu.
    pub fn units(&self) -> Vec<PathBuf> {
        let plain = !self.sifted();
        let mut out: Vec<PathBuf> = vec![];
        let mut inside: HashSet<usize> = HashSet::new();
        if plain && self.cfg.by_folder && !self.cfg.flat {
            for a in &self.albums {
                if a.files.iter().all(|&i| self.files[i].sel) && shift::fixed(&a.path, &self.sys).is_none() { out.push(a.path.to_path_buf()); inside.extend(&a.files); }
            }
        }
        out.extend(self.files.iter().enumerate().filter(|(i, e)| e.sel && !inside.contains(i)).map(|(_, e)| e.path()));
        out
    }

    /// Kena klik kanan pada yang terpilih: semua yang terpilih; selain itu cuma yang ini.
    pub fn these(&self, i: usize) -> Vec<PathBuf> {
        if self.files[i].sel { self.units() } else { vec![self.files[i].path()] }
    }

    /// Isi satu kartu folder: foldernya utuh, atau hanya file yang tampil kalau daftarnya sedang disaring.
    pub fn album_units(&self, k: usize) -> Vec<PathBuf> {
        let a = &self.albums[k];
        if a.files.iter().all(|&i| self.files[i].sel) { return self.units(); }
        if self.sifted() { a.files.iter().map(|&i| self.files[i].path()).collect() } else { vec![a.path.to_path_buf()] }
    }

    fn sifted(&self) -> bool {
        self.cat.is_some() || self.tip.is_some() || self.label.is_some() || !self.search.trim().is_empty() || self.show != Show::All || self.min_mb > 0.0 || self.min_age > 0
    }

    /// Mulai menyeret begitu mouse digerakkan dengan tombol ditahan.
    pub fn haul(&self, r: &egui::Response, what: impl FnOnce() -> Vec<PathBuf>) {
        if r.drag_started_by(egui::PointerButton::Primary) && !self.deleting { DragAndDrop::set_payload(&r.ctx, Haul(what())); }
    }

    pub fn here(&self) -> Option<PathBuf> {
        (self.tab == Tab::Files && self.cfg.by_folder && !self.cfg.flat).then(|| self.inside.last().map(|p| p.to_path_buf())).flatten()
    }

    fn say(&mut self, t: impl Into<String>) { self.more.toast = Toast::new(t.into(), vec![]); }

    pub fn clip(&mut self, v: Vec<PathBuf>, cut: bool) {
        if v.is_empty() { return; }
        let what = if v.len() == 1 { short(&v[0]) } else { format!("{} item", num(v.len())) };
        if platform::clip_set(&v, cut) { self.say(format!("{what} {}. Buka folder tujuan, lalu Ctrl+V", if cut { "siap dipindah" } else { "disalin" })); } else { self.say("Papan klip sedang dipakai aplikasi lain, coba lagi"); }
    }

    pub fn paste(&mut self, ctx: &egui::Context, dir: Option<PathBuf>) {
        let Some((v, cut)) = platform::clip_get() else { return self.say("Belum ada file yang disalin"); };
        let Some(d) = dir else { return self.say("Buka folder tujuannya dulu, lalu Ctrl+V"); };
        self.shift(ctx, v.into_iter().map(|p| (p, d.clone())).collect(), cut);
        if cut { platform::clip_clear(); }
    }

    /// Pindah (cut) atau salin tiap item ke folder tujuannya masing-masing.
    pub fn shift(&mut self, ctx: &egui::Context, steps: Vec<(PathBuf, PathBuf)>, cut: bool) {
        self.shift_run(ctx, steps, cut, false);
    }

    fn shift_run(&mut self, ctx: &egui::Context, mut steps: Vec<(PathBuf, PathBuf)>, cut: bool, back: bool) {
        if self.rx.is_some() || self.deleting { return self.say("Tunggu pekerjaan yang sedang berjalan selesai dulu"); }
        // Dilepas di tempatnya sendiri: tidak ada yang perlu dilakukan.
        if cut && !back { steps.retain(|(f, d)| f != d && f.parent() != Some(d)); }
        if steps.is_empty() { return; }
        if let Some((_, d)) = steps.iter().find(|(_, d)| !back && system_dir(&norm_path(d), &self.sys).is_some()) { let t = format!("{} itu folder sistem, tidak bisa jadi tujuan", short(d)); return self.say(t); }
        let mut bad = vec![];
        if cut && !back {
            // Folder yang berisi file terkunci tidak dipindah.
            steps.retain(|(f, _)| {
                let k = if f.is_dir() { self.files.iter().filter(|e| e.lock.is_some() && e.folder.starts_with(f)).count() } else { 0 };
                if k > 0 { bad.push((f.clone(), format!("Ada {} file terkunci atau ditandai Dipakai di dalamnya", num(k)))); }
                k == 0
            });
        }
        self.busy = if cut { "Memindahkan..." } else { "Menyalin..." }.into();
        self.deleting = true;
        self.more.toast = None;
        self.more.player = None;
        for e in &mut self.files { e.sel = false; }
        let known: HashSet<PathBuf> = if cut { self.files.iter().map(|e| e.folder.to_path_buf()).collect() } else { HashSet::new() };
        let roots: Vec<String> = self.cfg.folders.iter().map(|f| norm(f)).collect();
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        let old = std::mem::take(&mut self.more.made);
        self.spawn(ctx, move |send, cancel| {
            let _com = platform::Com::new();
            let (all, mut done, mut fresh, mut seen) = (steps.len(), vec![], vec![], HashMap::new());
            // Pindah di drive yang sama tidak butuh ruang tambahan.
            let heavy: Vec<PathBuf> = steps.iter().filter(|s| !cut || !crate::mover::same_drive(&s.0, &s.1)).map(|s| s.0.clone()).collect();
            if !heavy.is_empty() {
                let root = steps[0].1.ancestors().find(|a| a.exists()).unwrap_or(&steps[0].1);
                if let Some((free, _)) = platform::space(root) {
                    let need = shift::weight(&heavy);
                    if need + (200 << 20) > free {
                        send(Msg::Shifted(Shift { cut, back, done, bad: vec![(steps[0].1.clone(), format!("Ruang di tujuan tidak cukup. Butuh {}, sisa {}", human(need), human(free)))], fresh, made: vec![] }));
                        return;
                    }
                }
            }
            let mut made = if back { old } else { vec![] };
            for (i, (from, to)) in steps.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) { bad.push((from, "Dihentikan".into())); continue; }
                send(Msg::Progress(format!("{} {} dari {all}", if cut { "Memindahkan..." } else { "Menyalin..." }, i + 1)));
                crate::player::wait_free(&from);
                let dir = if back { to.parent().map(Path::to_path_buf).unwrap_or_default() } else { to.clone() };
                if !dir.exists() && std::fs::create_dir_all(&dir).is_ok() && !back { made.push(dir.clone()); }
                let r = if !cut { shift::copy_any(&from, &dir, cancel) } else {
                    let ok = match std::fs::symlink_metadata(&from) {
                        Err(_) => Err("Sudah tidak ada di tempatnya".to_string()),
                        Ok(m) if m.is_dir() => Ok(()),
                        Ok(m) => verify_with(&Job { warn: None, path: from.clone(), size: m.len(), mtime: m.modified().ok() }, &cfg, &sys, &mut seen),
                    };
                    ok.and_then(|_| shift::move_any(&from, &dir, &sys))
                };
                match r {
                    Ok(mut t) => {
                        // Urungkan: kembalikan juga nama aslinya.
                        if back && t != to && std::fs::symlink_metadata(&to).is_err() && std::fs::rename(&t, &to).is_ok() { t = to; }
                        let new = !cut || !(known.contains(&from) || from.parent().is_some_and(|p| known.contains(p)));
                        if new && roots.iter().any(|r| inside(&norm_path(&t), r)) {
                            if t.is_dir() { fresh.extend(scan(&[t.to_string_lossy().into_owned()], &cfg, &sys, &AtomicBool::new(false), |_, _| {}).0); }
                            else if let Some(e) = entry(&t, &cfg, &sys) { fresh.push(e); }
                        }
                        done.push((from, t));
                    }
                    Err(e) => bad.push((from, e)),
                }
            }
            // remove_dir hanya membuang folder yang benar-benar kosong.
            if back { for d in made.drain(..) { let _ = std::fs::remove_dir(d); } }
            send(Msg::Shifted(Shift { cut, back, done, bad, fresh, made }));
        });
    }

    pub fn shifted(&mut self, s: Shift) {
        self.deleting = false;
        self.more.made = s.made;
        if s.cut { self.repath(&s.done); }
        self.absorb(s.fresh);
        let verb = if s.back { "dikembalikan" } else if s.cut { "dipindahkan" } else { "disalin" };
        self.log_lines(s.done.iter().map(|(a, b)| format!("{}  {} ke {}", if s.back { "Dikembalikan" } else if s.cut { "Dipindahkan" } else { "Disalin" }, a.display(), b.display()))
            .chain(s.bad.iter().map(|(a, e)| format!("Dilewati ({e})  {}", a.display()))).collect());
        self.read_disks();
        self.save_index();
        self.kids_again(s.done.iter().flat_map(|(a, b)| [a.clone(), b.clone()]));
        if !s.bad.is_empty() {
            self.more.report_moved = true;
            self.report = Some(s.done.iter().map(|(a, _)| (a.clone(), 0, Ok(()))).chain(s.bad.into_iter().map(|(a, e)| (a, 0, Err(e)))).collect());
            if s.done.is_empty() { return; }
        }
        let Some((_, to)) = s.done.first() else { return };
        let dirs: HashSet<&Path> = s.done.iter().filter_map(|d| d.1.parent()).collect();
        let what = if s.done.len() == 1 { short(to) } else { format!("{} item", num(s.done.len())) };
        let place = if dirs.len() == 1 { format!(" ke {}", short(to.parent().unwrap_or(to))) } else { String::new() };
        let go = to.parent().filter(|d| dirs.len() == 1 && self.here().as_deref() != Some(*d)).map(Path::to_path_buf);
        let undo = if s.cut && !s.back { s.done.iter().map(|(a, b)| (b.clone(), a.clone())).collect() } else { vec![] };
        self.more.toast = Toast::new(format!("{what} {verb}{place}"), vec![]).map(|t| t.with(go).back(undo));
    }

    pub fn shift_undo(&mut self, ctx: &egui::Context, v: Vec<(PathBuf, PathBuf)>) { self.shift_run(ctx, v, true, true); }

    /// Tambahkan file baru tanpa dobel.
    pub fn absorb(&mut self, v: Vec<Entry>) {
        if v.is_empty() { return; }
        let new: HashSet<String> = v.iter().map(|e| e.n()).collect();
        self.files.retain(|e| !new.contains(&e.n()));
        self.files.extend(v);
        self.more.last = None;
        (self.stale, self.data) = (true, true);
    }

    /// File atau folder pindah alamat: daftar, label, kategori, sematan, dan folder yang terbuka ikut menyesuaikan.
    pub fn repath(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        if pairs.is_empty() { return; }
        let by: HashMap<&Path, &Path> = pairs.iter().map(|(a, b)| (a.as_path(), b.as_path())).collect();
        let roots: Vec<String> = self.cfg.folders.iter().map(|f| norm(f)).collect();
        let up = |p: &Path| p.ancestors().find_map(|a| by.get(a).map(|t| match p.strip_prefix(a) { Ok(r) if !r.as_os_str().is_empty() => t.join(r), _ => t.to_path_buf() }));
        let parents: HashSet<&Path> = pairs.iter().filter_map(|p| p.0.parent()).collect();
        let mut dirs: HashMap<*const u8, (bool, Option<Arc<Path>>)> = HashMap::new();
        let mut new: HashMap<PathBuf, Arc<Path>> = HashMap::new();
        let (cfg, sys, mut kinds) = (&self.cfg, &self.sys, HashMap::new());
        self.files.retain_mut(|e| {
            let (direct, moved) = dirs.entry(Arc::as_ptr(&e.folder) as *const u8).or_insert_with(|| (parents.contains(&*e.folder), up(&e.folder).map(|p| p.into()))).clone();
            let to = if let Some(d) = moved { Some((d, e.name.clone())) }
                else if direct { by.get(e.path().as_path()).and_then(|t| Some((new.entry(t.parent()?.into()).or_insert_with(|| t.parent().unwrap().into()).clone(), t.file_name()?.to_str()?.into()))) } else { None };
            let Some((d, name)) = to else { return true };
            if !roots.iter().any(|r| inside(&norm_path(&d), r)) { return false; }
            (e.folder, e.name) = (d, name);
            (e.in_project, e.in_app) = folder_kind(&e.folder, sys, &mut kinds);
            classify(e, cfg, sys);
            true
        });
        let keys: Vec<(String, String)> = pairs.iter().map(|(a, b)| (norm_path(a), norm_path(b))).collect();
        let fix = |k: &str| keys.iter().find_map(|(a, b)| if k == a { Some(b.clone()) } else { k.strip_prefix(a.as_str()).filter(|r| r.starts_with('/')).map(|r| format!("{b}{r}")) });
        let c = &mut self.cfg;
        c.overrides = std::mem::take(&mut c.overrides).into_iter().map(|(k, v)| (fix(&k).unwrap_or(k), v)).collect();
        c.tagged = std::mem::take(&mut c.tagged).into_iter().map(|(k, v)| (fix(&k).unwrap_or(k), v)).collect();
        c.in_use_files = std::mem::take(&mut c.in_use_files).into_iter().map(|k| fix(&k).unwrap_or(k)).collect();
        for p in &mut c.pins { if let Some(t) = up(Path::new(&*p)) { *p = t.to_string_lossy().into_owned(); } }
        for p in &mut self.inside { if let Some(t) = up(p) { *p = t.into(); } }
        (self.dups, self.more.similar, self.more.last) = (None, None, None);
        (self.stale, self.data) = (true, true);
        self.save();
    }

    /// Baca ulang pohon folder di menu kiri untuk tempat yang berubah.
    pub fn kids_again(&mut self, v: impl Iterator<Item = PathBuf>) {
        let ctx = self.more.ctx.clone();
        let p: HashSet<PathBuf> = v.filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
        for p in p { self.more.side.again(&ctx, &p); }
    }

    pub fn start_zip(&mut self, ctx: &egui::Context, v: Vec<PathBuf>) {
        let Some(dir) = v.first().and_then(|p| p.parent()).map(Path::to_path_buf) else { return };
        if self.rx.is_some() { return self.say("Tunggu pekerjaan yang sedang berjalan selesai dulu"); }
        self.busy = "Membuat ZIP...".into();
        self.deleting = true;
        self.more.toast = None;
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        self.spawn(ctx, move |send, cancel| {
            let stem = if v.len() > 1 { "Arsip".into() } else if v[0].is_dir() { v[0].file_name().unwrap_or_default().to_string_lossy().into_owned() } else { v[0].file_stem().unwrap_or_default().to_string_lossy().into_owned() };
            let to = crate::mover::free_name(&dir, &format!("{stem}.zip"));
            let mut at = std::time::Instant::now();
            let r = archive::pack(&v, &to, cancel, |a, b| if at.elapsed().as_millis() > 80 { at = std::time::Instant::now(); send(Msg::Progress(format!("Membuat ZIP... {a} dari {b}"))) });
            let new = entry(&to, &cfg, &sys).into_iter().collect();
            send(Msg::Fresh(match r { Ok(_) => format!("{} jadi", short(&to)), Err(e) => format!("ZIP batal dibuat. {e}") }, to.exists().then_some(dir), new));
        });
    }

    /// Folder di sini yang tidak punya file untuk ditampilkan, misalnya yang baru dibuat.
    pub fn empties(&mut self, ui: &mut Ui) {
        if self.sifted() { return; }
        let Some(p) = self.here() else { return };
        let ctx = ui.ctx().clone();
        let Some(kids) = self.more.side.list(&ctx, &p) else { return };
        let have: HashSet<&Path> = self.albums.iter().map(|a| &*a.path).collect();
        let v: Vec<(PathBuf, bool)> = kids.iter().filter(|k| !have.contains(&*k.0) && system_dir(&norm_path(&k.0), &self.sys).is_none()).map(|k| (k.0.clone(), k.2)).collect();
        if v.is_empty() { return; }
        let mut acts = vec![];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let n = if self.more.all_empty { v.len().min(200) } else { v.len().min(8) };
            for (d, empty) in &v[..n] {
                let t = short(d);
                let g = ui.painter().layout_no_wrap(t, egui::FontId::proportional(14.0), ink());
                let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 46.0, 32.0), egui::Sense::click());
                ui.painter().rect_filled(r, 10.0, if resp.hovered() { hover() } else { card_bg() });
                seni::folder(ui, egui::Rect::from_center_size(egui::pos2(r.left() + 19.0, r.center().y), egui::vec2(22.0, 22.0)), side::AMBER);
                ui.painter().galley(egui::pos2(r.left() + 35.0, r.center().y - g.size().y / 2.0), g, ink());
                if landing(ui, r) { acts.push(Act::Land(d.clone())); }
                if resp.clicked() { self.inside.push(d.as_path().into()); self.stale = true; }
                resp.on_hover_text(if *empty { "Folder kosong" } else { "Isinya tidak ditampilkan Rapiin, misalnya folder sistem atau tersembunyi" }).context_menu(|ui| {
                    if ui.button("Ganti nama").clicked() { acts.push(Act::RenameDir(d.clone())); ui.close_menu(); }
                    if ui.button("Sematkan di samping").clicked() { self.pin(d); ui.close_menu(); }
                    if *empty && ui.button(RichText::new("Hapus folder kosong").color(danger())).clicked() { acts.push(Act::DropDir(d.clone())); ui.close_menu(); }
                });
            }
            if v.len() > 8 && ui.add(Button::new(RichText::new(if self.more.all_empty { "Ringkas".into() } else { format!("+{} lagi", v.len() - 8) }).color(accent())).frame(false)).clicked() { self.more.all_empty ^= true; }
        });
        ui.add_space(2.0);
        for a in acts { self.apply(&ctx, a); }
    }

    pub fn drop_dir(&mut self, p: &Path) {
        // remove_dir hanya berhasil kalau foldernya benar-benar kosong.
        match std::fs::remove_dir(p) {
            Ok(()) => { self.say(format!("Folder {} dihapus", short(p))); self.kids_again([p.to_path_buf()].into_iter()); }
            Err(_) => self.say("Folder itu ternyata ada isinya atau sedang dipakai, jadi tidak dihapus"),
        }
    }

    /// Ctrl+C, X, V, A, dan Ctrl+Shift+N.
    pub fn clip_keys(&mut self, ctx: &egui::Context) {
        use egui::{Event, Key, Modifiers};
        let (copy, cut, up, fresh, all) = ctx.input_mut(|i| (
            i.events.iter().any(|e| matches!(e, Event::Copy)), i.events.iter().any(|e| matches!(e, Event::Cut)),
            i.events.iter().any(|e| matches!(e, Event::Paste(_)) || matches!(e, Event::Key { key: Key::V, pressed: false, modifiers, .. } if modifiers.command)),
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::N), i.consume_key(Modifiers::COMMAND, Key::A),
        ));
        let now = ctx.input(|i| i.time);
        let held = ctx.input(|i| i.focused) && platform::paste_held();
        let paste = (up || (held && !self.more.held)) && now - self.more.pasted > 0.6;
        self.more.held = held;
        // Selama masih ditahan, melepas tombolnya tidak dihitung tempel kedua.
        if held && !paste { self.more.pasted = now; }
        if copy || cut { let mut v = self.units(); if v.is_empty() { v.extend(self.more.last.and_then(|i| self.files.get(i)).map(|e| e.path())); } self.clip(v, cut); }
        if paste { self.more.pasted = now; self.paste(ctx, self.here()); }
        if fresh { if let Some(d) = self.here() { self.apply(ctx, Act::NewFolder(d)); } }
        if all { for &i in &self.view { self.files[i].sel = true; } }
    }

    /// Gambar yang diseret di bawah kursor, seretan keluar jendela, dan file yang dijatuhkan dari aplikasi lain.
    pub fn drag_tick(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        let own = !dropped.is_empty() && dropped.iter().all(|p| self.more.flung.contains(p));
        if own { self.more.flung.clear(); }
        if !dropped.is_empty() && !own {
            match self.here() { Some(d) => self.shift(ctx, dropped.into_iter().map(|p| (p, d.clone())).collect(), false), None => self.say("Buka folder tujuannya dulu, baru jatuhkan filenya di sini") }
        }
        let Some(h) = DragAndDrop::payload::<Haul>(ctx) else { return };
        let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return };
        if !ctx.screen_rect().contains(p) {
            DragAndDrop::clear_payload(ctx);
            ctx.stop_dragging();
            self.more.flung = h.0.clone();
            platform::drag_out(&h.0);
            return;
        }
        let copy = ctx.input(|i| i.modifiers.command);
        let t = if h.0.len() == 1 { short(&h.0[0]) } else { format!("{} item", num(h.0.len())) };
        let ui = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "seretan".into()));
        let g = ui.layout_no_wrap(format!("{}{t}", if copy { "Salin " } else { "" }), egui::FontId::proportional(14.0), Color32::WHITE);
        let r = egui::Rect::from_min_size(p + egui::vec2(14.0, 10.0), g.size() + egui::vec2(24.0, 14.0));
        ui.rect_filled(r, 10.0, solid());
        ui.galley(r.min + egui::vec2(12.0, 7.0), g, Color32::WHITE);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    /// Barang dilepas di folder. Tahan Ctrl untuk menyalin.
    pub fn land(&mut self, ctx: &egui::Context, d: PathBuf) {
        let Some(h) = DragAndDrop::take_payload::<Haul>(ctx) else { return };
        let copy = ctx.input(|i| i.modifiers.command);
        self.shift(ctx, h.0.iter().map(|p| (p.clone(), d.clone())).collect(), !copy);
    }

    // ---------- mengikuti isi laptop ----------

    pub fn live_tick(&mut self, ctx: &egui::Context) {
        let m = &mut self.more;
        if m.live.as_ref().is_none_or(|l| l.roots != self.cfg.folders) && !self.cfg.folders.is_empty() && !m.live_off {
            m.live = Live::start(ctx, &self.cfg.folders, &self.sys);
            m.live_off = m.live.is_none();
        }
        if let Some(r) = &m.live_rx {
            match r.try_recv() {
                Ok(v) => { m.live_rx = None; self.live_apply(ctx, v); }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => m.live_rx = None,
                _ => {}
            }
            return;
        }
        let Some(l) = &m.live else { return };
        // Kalau jendelanya tidak sedang dipakai, tunggu saja: tidak perlu bekerja di belakang.
        if !l.waiting() || !ctx.input(|i| i.focused) { return; }
        let now = ctx.input(|i| i.time);
        let busy = self.rx.is_some() || self.deleting || m.busy_window() || m.clean.is_some() || self.confirm.is_some() || self.files.is_empty() || DragAndDrop::has_any_payload(ctx);
        if busy || now - m.live_at < 1.2 { ctx.request_repaint_after(std::time::Duration::from_millis(700)); return; }
        m.live_at = now;
        match l.take() {
            Err(()) => { if now - m.live_full > 90.0 { m.live_full = now; self.start_scan(ctx); } }
            Ok(v) => {
                let (tx, rx) = channel();
                m.live_rx = Some(rx);
                let (cfg, sys, c) = (self.cfg.clone(), self.sys.clone(), ctx.clone());
                std::thread::spawn(move || { let _ = tx.send(live::resolve(v, &cfg, &sys)); c.request_repaint(); });
            }
        }
    }

    fn live_apply(&mut self, ctx: &egui::Context, v: Vec<Change>) {
        if self.rx.is_some() || self.deleting { return; }
        let same = |a: &Entry, b: &Entry| a.size == b.size && a.mtime == b.mtime && a.cloud == b.cloud;
        let mut one: HashMap<String, Option<Entry>> = HashMap::new();
        let mut trees: HashMap<String, HashMap<String, Entry>> = HashMap::new();
        let mut around = vec![];
        for c in v {
            match c {
                Change::File(p, e) => { if e.is_none() { around.push(p.clone()); } one.insert(norm_path(&p), e); }
                Change::Dir(p, l) => { around.push(p.clone()); trees.insert(norm_path(&p), l.into_iter().map(|e| (e.n(), e)).collect()); }
            }
        }
        let gone: HashSet<String> = one.iter().filter(|x| x.1.is_none()).map(|x| x.0.clone()).collect();
        let parents: HashSet<String> = one.keys().filter_map(|k| k.rsplit_once('/').map(|x| x.0.to_string())).collect();
        // Per folder: isinya hilang, ikut pohon yang dibaca ulang, atau ada file di dalamnya yang berubah.
        enum In { Keep, Gone, Tree(String), Some }
        let mut dirs: HashMap<*const u8, In> = HashMap::new();
        let (mut big, mut small) = (false, false);
        self.files.retain_mut(|e| {
            let at = dirs.entry(Arc::as_ptr(&e.folder) as *const u8).or_insert_with(|| {
                let n = norm_path(&e.folder);
                let mut a = Some(n.as_str());
                while let Some(x) = a {
                    if gone.contains(x) { return In::Gone; }
                    if trees.contains_key(x) { return In::Tree(x.into()); }
                    a = x.rsplit_once('/').map(|y| y.0);
                }
                if parents.contains(&n) { In::Some } else { In::Keep }
            });
            let now = match at {
                In::Keep => return true,
                In::Gone => None,
                In::Tree(t) => trees.get_mut(t).and_then(|m| m.remove(&e.n())),
                In::Some => match one.get_mut(&e.n()) { None => return true, Some(x) => x.take() },
            };
            match now {
                None => { big = true; false }
                Some(x) => { if !same(e, &x) { let s = e.sel; *e = x; e.sel = s; small = true; } true }
            }
        });
        let new: Vec<Entry> = one.into_values().flatten().chain(trees.into_values().flat_map(|m| m.into_values())).collect();
        big |= !new.is_empty();
        self.files.extend(new);
        self.kids_again(around.into_iter());
        let now = ctx.input(|i| i.time);
        // Ukuran yang terus berubah, misalnya download yang berjalan, cukup disegarkan sesekali.
        if big || (small && now - self.more.live_small > 8.0) {
            self.more.live_small = now;
            self.more.last = None;
            (self.stale, self.data) = (true, true);
            ctx.request_repaint();
        }
    }
}
