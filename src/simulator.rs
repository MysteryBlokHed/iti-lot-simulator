use crate::{
    parking_lot::ParkingLot,
    random_generator,
    triangular_distribution::{TriangularPdf, TriangularPdfSampler},
};

enum Pdf {
    Discrete(TriangularPdf),
    Continuous(TriangularPdfSampler),
}

pub trait Simulator {
    fn simulate<T: rand::Rng>(&mut self, rng: &mut T);
    fn cars_left(&self) -> usize;
}

pub struct StandardSimulator<P: ParkingLot> {
    lot: P,
    clock: u32,
    steps: u32,
    max_time: u32,
    incoming: usize,
    pdf: Pdf,
    cars_per_second: f32,
}

impl<P: ParkingLot> StandardSimulator<P> {
    pub fn new(
        lot: P,
        max_time: u32,
        steps: u32,
        cars_per_hour: f32,
        continuous: bool,
        skew: bool,
    ) -> Self {
        Self {
            lot,
            steps,
            max_time,
            clock: 0,
            incoming: 0,
            pdf: if continuous {
                Pdf::Continuous(TriangularPdfSampler::new(
                    0.0,
                    (max_time / 2) as f32,
                    max_time as f32,
                    skew,
                ))
            } else {
                Pdf::Discrete(TriangularPdf::new(0, max_time / 2, max_time))
            },
            cars_per_second: cars_per_hour / 3600.0,
        }
    }
}

impl<P: ParkingLot> Simulator for StandardSimulator<P> {
    fn simulate<T: rand::Rng>(&mut self, rng: &mut T) {
        while self.clock < self.steps {
            // Determine whether car likely arrives
            let car_arrived = random_generator::event_occurred(rng, self.cars_per_second);
            if car_arrived {
                self.incoming += 1;
            }

            // Remove any cars that leave on this tick
            let clock = self.clock;
            match &self.pdf {
                // Discrete probability mode (assignment): each car stores when it parked
                Pdf::Discrete(pdf) => {
                    let max_time = self.max_time;
                    self.lot.retain(|&park_time| {
                        let duration = clock - park_time;
                        let car_leaves = duration == max_time
                            || random_generator::event_occurred(rng, pdf.pdf(duration));
                        !car_leaves
                    });
                }
                // Continuous probability mode: each car stores when it leaves
                Pdf::Continuous(_) => self.lot.retain(|&leave_time| leave_time != clock),
            }

            // Try to park car in queue
            if self.incoming != 0 && self.lot.can_park() {
                // Continuous probability mode
                if let Pdf::Continuous(pdf) = &self.pdf {
                    // Randomly determine the leave time for this car
                    let leave_time = pdf.sample(rng) + self.clock;
                    let _ = self.lot.try_park(leave_time);
                }
                // Discrete probability mode (assignment)
                else {
                    let _ = self.lot.try_park(self.clock);
                }
                self.incoming -= 1;
            }

            // Tick
            self.clock += 1;
        }
    }

    fn cars_left(&self) -> usize {
        self.incoming
    }
}
