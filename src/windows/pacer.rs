//! Paces animation with the desktop compositor.

use std::time::Instant;

use windows_sys::Win32::Graphics::{
    Dwm::DwmFlush,
    Gdi::{GetDC, GetDeviceCaps, ReleaseDC, VREFRESH},
};

/// Seconds between screen refreshes, as reported for the primary display.
pub fn refresh_period() -> f32 {
    // SAFETY: a null window means the whole screen, and the context is released again.
    let hz = unsafe {
        let dc = GetDC(std::ptr::null_mut());
        if dc.is_null() {
            return 1. / 60.;
        }
        let hz = GetDeviceCaps(dc, VREFRESH as i32);
        ReleaseDC(std::ptr::null_mut(), dc);
        hz
    };
    if hz > 1 {
        1. / hz as f32
    } else {
        1. / 60.
    }
}

/// Picks how many screen refreshes each frame lasts, so motion is evenly paced on any display.
/// It measures the compositor because the reported rate can be wrong: monitors may differ,
/// and laptops change their refresh rate on the fly.
pub struct Pacer {
    samples: [f32; 15],
    next: usize,
    last: Option<Instant>,
}
impl Pacer {
    pub fn new(period: f32) -> Self {
        Self {
            samples: [period; 15],
            next: 0,
            last: None,
        }
    }

    /// Forget the last refresh, because the next one comes after a pause.
    pub fn pause(&mut self) {
        self.last = None;
    }

    fn record(&mut self, period: f32) {
        self.samples[self.next] = period;
        self.next = (self.next + 1) % self.samples.len();
    }
    /// The slowest even pace that stays at about 50 fps or more, or every refresh below that.
    fn refreshes(&self) -> u32 {
        // The median ignores the odd late or missed refresh.
        let mut sorted = self.samples;
        sorted.sort_by(f32::total_cmp);
        (0.0204 / sorted[sorted.len() / 2]).clamp(1., 20.) as u32
    }
    /// Waits for the next frame. False when the compositor is not pacing us.
    pub fn wait(&mut self, full_rate: bool) -> bool {
        let start = Instant::now();
        for _ in 0..if full_rate { 1 } else { self.refreshes() } {
            // SAFETY: the function takes no arguments and has no preconditions.
            if unsafe { DwmFlush() } < 0 {
                return false;
            }
            let now = Instant::now();
            if let Some(last) = self.last.replace(now) {
                self.record(now.duration_since(last).as_secs_f32());
            }
        }
        start.elapsed().as_micros() > 200
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fps(pacer: &Pacer, hz: f32) -> f32 {
        hz / pacer.refreshes() as f32
    }

    #[test]
    fn common_refresh_rates_get_a_steady_smooth_pace() {
        for hz in [
            50., 59.94, 60., 75., 85., 90., 100., 120., 144., 155., 160., 165., 170., 175., 180.,
            185., 200., 240., 280., 300., 360., 480., 500., 540.,
        ] {
            let mut pacer = Pacer::new(1. / hz);
            let expected = pacer.refreshes();
            assert!((48. ..=101.).contains(&fps(&pacer, hz)), "{hz} Hz");
            // Timer noise and an occasional missed refresh must not change the pace.
            for i in 0..500 {
                let noise = [0., 0.00008, -0.00006, 0.00003, -0.00008][i % 5];
                let missed = if i % 11 == 0 { 2. } else { 1. };
                pacer.record(missed / hz + noise);
                // Above 300 Hz one refresh more or less is under 3.4 ms.
                let slack = (hz > 300.) as u32;
                let drift = pacer.refreshes().abs_diff(expected);
                assert!(drift <= slack, "{hz} Hz, refresh {i}");
            }
        }
        assert_eq!(Pacer::new(1. / 185.).refreshes(), 3);
        assert_eq!(Pacer::new(1. / 30.).refreshes(), 1);
    }

    #[test]
    fn pace_follows_the_measured_rate_not_the_reported_one() {
        // Reported as 185 Hz while the compositor really runs at 60, then the reverse.
        let mut pacer = Pacer::new(1. / 185.);
        (0..8).for_each(|_| pacer.record(1. / 60.));
        assert_eq!(pacer.refreshes(), 1);
        (0..8).for_each(|_| pacer.record(1. / 185.));
        assert_eq!(pacer.refreshes(), 3);
    }

    /// Run on a real display: cargo test --bin meodesk -- --ignored --nocapture
    #[test]
    #[ignore]
    fn measure_this_display() {
        let mut pacer = Pacer::new(refresh_period());
        let start = Instant::now();
        let blocked = (0..150).filter(|_| pacer.wait(false)).count();
        let fps = 150. / start.elapsed().as_secs_f32();
        let hz = 1. / refresh_period();
        println!(
            "reported {hz:.0} Hz, {} refreshes per frame, {fps:.1} fps, blocked {blocked}/150",
            pacer.refreshes()
        );
    }
}
