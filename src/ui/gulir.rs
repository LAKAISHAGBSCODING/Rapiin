//! Guliran yang mulus: tiap putaran roda mouse mulai pelan, mengalir, lalu berhenti halus, bukan melompat.

use eframe::egui::{Context, Event, Modifiers, MouseWheelUnit, RawInput, Vec2};
use std::time::Instant;

/// Jarak satu takik roda mouse
const NOTCH: f32 = 90.0;

#[derive(Default)]
struct Axis { left: f32, speed: f32, rest: f32 }

impl Axis {
    fn add(&mut self, d: f32) {
        // Berbalik arah: sisa guliran yang lama tidak perlu dihabiskan.
        if self.left * d < 0.0 { *self = Axis::default(); }
        self.left += d;
    }
    /// Pegas yang berhenti tanpa memantul. Mengembalikan jarak dalam piksel utuh supaya tulisannya tidak bergetar.
    fn step(&mut self, dt: f32, k: f32, ppp: f32) -> f32 {
        if self.left == 0.0 && self.rest == 0.0 { return 0.0; }
        let b = k * self.left - self.speed;
        let e = (-k * dt).exp();
        let now = (self.left + b * dt) * e;
        let mut go = self.left - now;
        self.speed = k * now - b * e;
        self.left = now;
        if self.left.abs() < 0.4 { go += self.left; (self.left, self.speed) = (0.0, 0.0); }
        let px = (go * ppp + self.rest).round();
        self.rest = if self.left == 0.0 { 0.0 } else { go * ppp + self.rest - px };
        px / ppp
    }
}

pub struct Wheel { x: Axis, y: Axis, k: f32, last: Instant, dt: f32 }

impl Wheel {
    pub fn new() -> Self { Wheel { x: Axis::default(), y: Axis::default(), k: 20.0, last: Instant::now(), dt: 1.0 / 60.0 } }

    /// Dipanggil sebelum egui membaca masukannya: roda mouse diganti gerakan halus.
    pub fn feed(&mut self, ctx: &Context, raw: &mut RawInput) {
        let idle = self.x.left == 0.0 && self.y.left == 0.0;
        let real = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        // Rata-rata waktu antar gambar; selisih kecil jangan ikut terlihat sebagai gerakan tersendat.
        self.dt = if idle { raw.predicted_dt.clamp(0.004, 0.034) } else { self.dt * 0.7 + real.clamp(0.002, 0.05) * 0.3 };
        let mut got: Vec<Vec2> = vec![];
        raw.events.retain(|e| match e {
            Event::MouseWheel { unit: MouseWheelUnit::Line, delta, modifiers } if modifiers.is_none() => { got.push(*delta); false }
            _ => true,
        });
        for d in got {
            // Pecahan berarti touchpad: geraknya sudah halus dari jarinya, jadi cukup diratakan sebentar.
            let pad = d.y.fract() != 0.0 || d.x.fract() != 0.0;
            self.k = if pad { 42.0 } else { 20.0 };
            self.x.add(d.x * NOTCH);
            self.y.add(d.y * NOTCH);
        }
        let ppp = ctx.pixels_per_point();
        let d = Vec2::new(self.x.step(self.dt, self.k, ppp), self.y.step(self.dt, self.k, ppp));
        // egui hanya meneruskan gerakan kecil apa adanya, jadi dipecah.
        let n = (d.length() / 7.0).ceil() as usize;
        for _ in 0..n { raw.events.push(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: d / n as f32, modifiers: Modifiers::NONE }); }
        if self.x.left != 0.0 || self.y.left != 0.0 { ctx.request_repaint(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn halus_dan_pas() {
        for (dt, ppp) in [(1.0 / 60.0, 1.0), (1.0 / 60.0, 1.5), (1.0 / 144.0, 1.25)] {
            let mut a = Axis::default();
            a.add(-90.0);
            let v: Vec<f32> = (0..200).map(|_| a.step(dt, 20.0, ppp)).collect();
            let sum: f32 = v.iter().sum();
            assert!((sum + 90.0).abs() <= 1.0 / ppp + 0.01, "jaraknya pas: {sum}");
            assert!(v.iter().all(|x| *x <= 0.0), "tidak memantul");
            assert!(v.iter().all(|x| ((x * ppp).round() - x * ppp).abs() < 1e-3), "piksel utuh");
            // Gambar pertama lebih pelan dari puncaknya, dan selesai di bawah setengah detik.
            let top = v.iter().fold(0f32, |m, x| m.min(*x));
            assert!(v[0] > top);
            assert!(v[(0.5 / dt) as usize..].iter().all(|x| *x == 0.0));
        }
        let mut a = Axis::default();
        a.add(90.0);
        a.step(0.016, 20.0, 1.0);
        a.add(-90.0);
        assert!(a.left == -90.0 && a.speed == 0.0);
    }
}
