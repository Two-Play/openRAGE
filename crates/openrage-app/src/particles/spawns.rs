//! When an emitter makes its particles.

use rage_formats::particles::Keyframes;

/// A particle: its number, when it was born and when in the emitter's run that was, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Spawn {
    pub number: u32,
    pub born: f32,
    pub run_t: f32,
}

/// Steps the rate of a run is added up in.
const STEPS: usize = 64;
/// Most particles of one burst.
const MAX_BURST: f32 = 200.0;

/// The particles an emitter makes over its runs.
pub(super) struct Rate {
    start: f32,
    duration: f32,
    /// From the start of a run to the next.
    period: f32,
    runs: u32,
    /// How many particles a run has made by each step.
    made: [f32; STEPS + 1],
}

impl Rate {
    pub fn new(rate: &Keyframes, start: f32, duration: f32, period: f32, runs: u32) -> Self {
        let mut made = [0.0; STEPS + 1];
        for i in 0..STEPS {
            let [min, max, ..] = rate.at((i as f32 + 0.5) / STEPS as f32);
            made[i + 1] = made[i] + ((min + max) / 2.0).max(0.0) * duration / STEPS as f32;
        }
        Self { start, duration, period, runs, made }
    }

    /// Particles made up to `time`.
    fn count(&self, time: f32) -> f32 {
        let run = ((time - self.start) / self.period).floor();
        if run < 0.0 {
            return 0.0;
        }
        if run >= self.runs as f32 {
            return self.runs as f32 * self.made[STEPS];
        }
        let at = ((time - self.start - run * self.period) / self.duration).min(1.0) * STEPS as f32;
        let step = (at as usize).min(STEPS - 1);
        run * self.made[STEPS] + self.made[step] + (self.made[step + 1] - self.made[step]) * (at - step as f32)
    }

    /// When the particle of this number is made.
    fn spawn(&self, number: u32) -> Spawn {
        let all = self.made[STEPS];
        let run = (number as f32 / all).floor();
        let rest = number as f32 - run * all;
        let step = self.made.partition_point(|m| *m <= rest).clamp(1, STEPS) - 1;
        let within = (rest - self.made[step]) / (self.made[step + 1] - self.made[step]).max(1e-9);
        let run_t = ((step as f32 + within) / STEPS as f32).clamp(0.0, 1.0);
        Spawn { number, born: self.start + run * self.period + run_t * self.duration, run_t }
    }

    /// Those made one by one that can be alive at `time` when they live up to `life` seconds; the last `most`.
    pub fn steady(&self, time: f32, life: f32, most: u32) -> Vec<Spawn> {
        let all = (self.runs as f32 * self.made[STEPS]).round() as u32;
        if all == 0 || time < self.start {
            return Vec::new();
        }
        let from = self.count(time - life).floor() as u32;
        let to = (self.count(time).ceil() as u32 + 1).min(all);
        (from.max(to.saturating_sub(most))..to).map(|k| self.spawn(k)).collect()
    }

    /// Those made all at once at the start of every run, `count` of them, that can be alive at `time`.
    pub fn bursts(&self, time: f32, life: f32, count: impl Fn(u32) -> f32) -> Vec<Spawn> {
        let run_at = |time: f32| ((time - self.start) / self.period).floor();
        if time < self.start {
            return Vec::new();
        }
        let last = (run_at(time) as u32).min(self.runs - 1);
        let first = run_at(time - life).max(0.0) as u32;
        let burst = |run: u32| {
            let born = self.start + run as f32 * self.period;
            let count = count(run).round().clamp(0.0, MAX_BURST) as u32;
            let number = move |i: u32| run.wrapping_mul(MAX_BURST as u32).wrapping_add(i);
            (0..count).map(move |i| Spawn { number: number(i), born, run_t: 0.0 })
        };
        (first..=last).flat_map(burst).collect()
    }
}
