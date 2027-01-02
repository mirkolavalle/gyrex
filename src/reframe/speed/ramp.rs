//! How a change goes from its start to its end: at its rate all along or, if it is gradual, getting there
//! little by little and coming back in the same way, all within the change.

use super::Speed;

/// Seconds, for who watches, to go from normal speed to that of the change, and as many to come back.
const SECONDS: f64 = 0.5;

/// Seconds from the start of the change: of the recording, or of who watches.
pub(super) struct Course {
    length: f64,
    rate: f64,
    /// How much of the recording goes by while the speed changes, on each side.
    ramp: f64,
    /// There the speed grows e^growth times every second, for who watches: as steady for the eye from 1× to
    /// 2× as from 8× to 16×, and the same for who slows down.
    growth: f64,
}

impl Course {
    /// Of a change `length` seconds long. In a short one the two sides meet in the middle, and are shorter.
    pub fn new(length: f64, speed: Speed) -> Self {
        let rate = speed.rate.times();
        let whole = SECONDS * (rate - 1.0) / rate.ln();
        let ramp = if speed.gradual { whole.min(length / 2.0) } else { 0.0 };
        let growth = if ramp > 0.0 { (rate - 1.0) / ramp } else { 0.0 };
        Self { length, rate, ramp, growth }
    }

    /// How long a side lasts for who watches.
    fn side(&self) -> f64 {
        if self.ramp > 0.0 { self.rate.ln() / self.growth } else { 0.0 }
    }

    /// How long all of it lasts for who watches.
    pub fn lasting(&self) -> f64 {
        2.0 * self.side() + (self.length - 2.0 * self.ramp) / self.rate
    }

    /// How many times faster than recorded it goes at second `x` of the recording.
    pub fn speed(&self, x: f64) -> f64 {
        let from_the_side = x.min(self.length - x).max(0.0);
        if from_the_side < self.ramp { 1.0 + self.growth * from_the_side } else { self.rate }
    }

    /// When second `x` of the recording is seen.
    pub fn seen_at(&self, x: f64) -> f64 {
        if x < self.ramp {
            (self.growth * x).ln_1p() / self.growth
        } else if x <= self.length - self.ramp {
            self.side() + (x - self.ramp) / self.rate
        } else {
            self.lasting() - (self.growth * (self.length - x)).ln_1p() / self.growth
        }
    }

    /// Second of the recording that is seen at second `t`.
    pub fn reached_at(&self, t: f64) -> f64 {
        let (side, all) = (self.side(), self.lasting());
        if t < side {
            (self.growth * t).exp_m1() / self.growth
        } else if t <= all - side {
            self.ramp + (t - side) * self.rate
        } else {
            self.length - (self.growth * (all - t)).exp_m1() / self.growth
        }
    }
}

#[cfg(test)]
mod test {
    use super::super::Rate;
    use super::*;

    fn course(length: f64, rate: f64, gradual: bool) -> Course {
        Course::new(length, Speed { rate: Rate::try_from(rate).unwrap(), gradual })
    }

    /// From one time to the other and back, and the speed is really that.
    #[test]
    fn there_and_back() {
        for rate in Rate::ALL.map(Rate::times) {
            for (length, gradual) in [(20.0, true), (1.0, true), (0.01, true), (20.0, false), (0.01, false)] {
                let c = course(length, rate, gradual);
                let (mut before, steps) = (0.0, 10_000);
                for i in 0..=steps {
                    let x = length * f64::from(i) / f64::from(steps);
                    let t = c.seen_at(x);
                    assert!((c.reached_at(t) - x).abs() < 1e-9, "{rate}x, {length} s: {x} seen at {t}, where {} is", c.reached_at(t));
                    if i > 0 {
                        let (step, middle) = (length / f64::from(steps), x - length / f64::from(steps) / 2.0);
                        assert!(t > before);
                        let (measured, said) = (step / (t - before), c.speed(middle));
                        assert!((measured / said - 1.0).abs() < 0.02, "{rate}x, {length} s, at {middle}: {measured} instead of {said}");
                    }
                    before = t;
                }
                assert!((c.seen_at(0.0)).abs() < 1e-12 && (c.seen_at(length) - c.lasting()).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn half_a_second_on_each_side() {
        for rate in Rate::ALL.map(Rate::times) {
            let c = course(100.0, rate, true);
            assert!((c.side() - 0.5).abs() < 1e-12 && (c.speed(c.ramp) - rate).abs() < 1e-9);
            assert_eq!([c.speed(0.0), c.speed(50.0), c.speed(100.0)], [1.0, rate, 1.0]);
            // it gets to the middle and comes back at once
            let c = course(0.2, rate, true);
            assert!((c.ramp - 0.1).abs() < 1e-12 && c.side() < 0.5 && (c.speed(0.1) - rate).abs() < 1e-9);
            let sharp = course(100.0, rate, false);
            assert_eq!([sharp.speed(0.0), sharp.lasting()], [rate, 100.0 / rate]);
        }
    }
}
