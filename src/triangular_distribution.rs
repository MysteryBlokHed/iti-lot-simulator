pub struct TriangularPdf {
    a: u32,
    c: u32,
    b: u32,
    /// `2 / (b - a)`, the value of the PDF at its peak
    peak: f32,
    /// `(b - a)(c - a)`, computed as a float to avoid overflows
    rising_denom: f32,
    /// `(b - a)(b - c)`, computed as a float to avoid overflows
    falling_denom: f32,
}

impl TriangularPdf {
    pub fn new(a: u32, c: u32, b: u32) -> Self {
        Self {
            a,
            c,
            b,
            peak: 2.0 / (b - a) as f32,
            rising_denom: (b - a) as f32 * (c - a) as f32,
            falling_denom: (b - a) as f32 * (b - c) as f32,
        }
    }

    pub fn pdf(&self, x: u32) -> f32 {
        if x < self.a {
            return 0.0;
        }
        if x < self.c {
            return 2.0 * (x - self.a) as f32 / self.rising_denom;
        }
        if x == self.c {
            return self.peak;
        }
        if x <= self.b {
            return 2.0 * (self.b - x) as f32 / self.falling_denom;
        }

        0.0
    }
}

pub struct TriangularPdfSampler {
    a: f32,
    b: f32,
    fc: f32, // (c - a) / (b - a)
    ba: f32, // (b - a)
    ca: f32, // (c - a)
    bc: f32, // (b - c)
    skew: bool,
}

impl TriangularPdfSampler {
    pub fn new(a: f32, c: f32, b: f32, skew: bool) -> Self {
        // assert!(a < c && c < b, "Parameters must satisfy a < c < b.");
        let ba = b - a;
        let ca = c - a;
        let bc = b - c;
        let fc = ca / ba;
        Self {
            a,
            b,
            fc,
            ba,
            ca,
            bc,
            skew,
        }
    }

    pub fn sample<T: rand::Rng>(&self, rng: &mut T) -> u32 {
        let rand = {
            let rand: f32 = rng.random();
            // Try to match the incorrect distribution of the assignment.
            // Taking the cube root of the random number seems to decently approximate it.
            if self.skew { rand.cbrt() } else { rand }
        };

        let result = if rand < self.fc {
            // Invert the CDF for the rising edge:
            //   u = ((x - a)^2) / ((b - a)(c - a))
            //   x = a + sqrt(u * (b - a)(c - a))
            self.a + (rand * self.ba * self.ca).sqrt()
        } else {
            // Invert the CDF for the falling edge:
            //   u = 1 - ((b - x)^2) / ((b - a)(b - c))
            //   x = b - sqrt((1 - u) * (b - a)(b - c))
            self.b - ((1.0 - rand) * self.ba * self.bc).sqrt()
        };

        // Convert the continuous sample to an integer.
        // A car must stay for at least one tick: the departure for the tick it parks on
        // has already been handled, so a stay of 0 would never be processed.
        // (`rng.random::<f32>()` can return exactly 0.0, which would otherwise round to 0)
        (result.round() as u32).max(1)
    }
}

/// Samples how long a car stays, using the assignment's per-tick departure rule.
///
/// In the assignment, a car that has been parked for `d` seconds leaves on that tick
/// with probability `pdf(d)`, or always leaves once `d` reaches the max stay.
/// Since each tick's check is independent, the probability of staying exactly `d` seconds is
/// `p(d) * (1 - p(1)) * ... * (1 - p(d - 1))`.
/// This precomputes the cumulative distribution of that, so that each car only needs one random
/// number instead of one per tick.
pub struct DiscreteStaySampler {
    /// `cdf[i]` is the probability that a car stays for at most `i + 1` seconds
    cdf: Vec<f64>,
}

impl DiscreteStaySampler {
    pub fn new(max_time: u32) -> Self {
        let pdf = TriangularPdf::new(0, max_time / 2, max_time);
        let mut cdf = Vec::with_capacity(max_time as usize);
        let mut stays = 1.0;

        for duration in 1..max_time {
            stays *= 1.0 - Self::leave_probability(pdf.pdf(duration));
            cdf.push(1.0 - stays);
        }
        // Cars always leave at the max stay
        cdf.push(1.0);

        Self { cdf }
    }

    /// The actual probability that `random::<f32>() < probability`,
    /// as checked by the per-tick simulators.
    ///
    /// `random::<f32>()` returns a multiple of 2^-24, so the comparison is slightly more likely
    /// to succeed than `probability` itself.
    /// Matching that exactly makes this sampler's distribution identical to the per-tick one.
    fn leave_probability(probability: f32) -> f64 {
        const STEPS: f64 = (1u32 << 24) as f64;
        (f64::from(probability) * STEPS).ceil() / STEPS
    }

    pub fn sample<T: rand::Rng>(&self, rng: &mut T) -> u32 {
        let rand: f64 = rng.random();
        // The last entry is 1.0 and `rand` is below 1.0, so the index is always in bounds
        self.cdf.partition_point(|&cumulative| cumulative <= rand) as u32 + 1
    }
}

/// Samples how long a car stays in the lot, in seconds.
pub enum StaySampler {
    /// The assignment's per-tick departure rule
    Discrete(DiscreteStaySampler),
    /// A continuous triangular distribution
    Continuous(TriangularPdfSampler),
}

impl StaySampler {
    pub fn new(max_time: u32, continuous: bool, skew: bool) -> Self {
        if continuous {
            Self::Continuous(TriangularPdfSampler::new(
                0.0,
                (max_time / 2) as f32,
                max_time as f32,
                skew,
            ))
        } else {
            Self::Discrete(DiscreteStaySampler::new(max_time))
        }
    }

    #[inline]
    pub fn sample<T: rand::Rng>(&self, rng: &mut T) -> u32 {
        match self {
            Self::Discrete(sampler) => sampler.sample(rng),
            Self::Continuous(sampler) => sampler.sample(rng),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An RNG that always produces zero bits, so `random::<f32>()` returns exactly 0.0
    struct ZeroRng;

    impl rand::RngCore for ZeroRng {
        fn next_u32(&mut self) -> u32 {
            0
        }
        fn next_u64(&mut self) -> u64 {
            0
        }
        fn fill_bytes(&mut self, dst: &mut [u8]) {
            dst.fill(0);
        }
    }

    #[test]
    fn sampler_never_returns_zero_stay() {
        for skew in [false, true] {
            let sampler = TriangularPdfSampler::new(0.0, 14400.0, 28800.0, skew);
            assert_eq!(sampler.sample(&mut ZeroRng), 1);
        }
    }

    #[test]
    fn discrete_sampler_never_returns_zero_stay() {
        assert_eq!(DiscreteStaySampler::new(28800).sample(&mut ZeroRng), 1);
    }

    /// Compares the discrete sampler against directly simulating the per-tick departure rule
    #[test]
    fn discrete_sampler_matches_per_tick_rule() {
        use rand::{Rng, SeedableRng, rngs::SmallRng};

        // A short max stay keeps the test fast while making each tick's probability large
        const MAX_TIME: u32 = 40;
        const SAMPLES: usize = 200_000;

        let pdf = TriangularPdf::new(0, MAX_TIME / 2, MAX_TIME);
        let sampler = DiscreteStaySampler::new(MAX_TIME);
        let mut rng = SmallRng::seed_from_u64(0);

        let mut per_tick_counts = vec![0usize; MAX_TIME as usize + 1];
        let mut table_counts = vec![0usize; MAX_TIME as usize + 1];
        for _ in 0..SAMPLES {
            let stay = (1..MAX_TIME)
                .find(|&duration| rng.random::<f32>() < pdf.pdf(duration))
                .unwrap_or(MAX_TIME);
            per_tick_counts[stay as usize] += 1;
            table_counts[sampler.sample(&mut rng) as usize] += 1;
        }

        assert_eq!(per_tick_counts[0], 0);
        assert_eq!(table_counts[0], 0);
        for (stay, (&a, &b)) in per_tick_counts.iter().zip(&table_counts).enumerate() {
            let (a, b) = (a as f64 / SAMPLES as f64, b as f64 / SAMPLES as f64);
            assert!(
                (a - b).abs() < 0.005,
                "stay {stay}: per-tick {a}, sampled {b}"
            );
        }
    }

    #[test]
    fn pdf_does_not_overflow_for_long_stays() {
        // (b - a)(c - a) = 200000 * 100000, which overflows a u32
        let pdf = TriangularPdf::new(0, 100_000, 200_000);
        let expected = 2.0 * 50_000.0 / (200_000.0 * 100_000.0);
        assert!((pdf.pdf(50_000) - expected).abs() < 1e-12);
        assert!((pdf.pdf(100_000) - 1e-5).abs() < 1e-12);
        assert!((pdf.pdf(150_000) - expected).abs() < 1e-12);
    }
}
