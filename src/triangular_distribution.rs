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
        // (`rng.random::<f32>()` can return exactly 0.0, which would otherwise round to 0.)
        (result.round() as u32).max(1)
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
    fn pdf_does_not_overflow_for_long_stays() {
        // (b - a)(c - a) = 200000 * 100000, which overflows a u32
        let pdf = TriangularPdf::new(0, 100_000, 200_000);
        let expected = 2.0 * 50_000.0 / (200_000.0 * 100_000.0);
        assert!((pdf.pdf(50_000) - expected).abs() < 1e-12);
        assert!((pdf.pdf(100_000) - 1e-5).abs() < 1e-12);
        assert!((pdf.pdf(150_000) - expected).abs() < 1e-12);
    }
}
