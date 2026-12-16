pub type Spot = u32;

pub trait ParkingLot {
    fn can_park(&self) -> bool;
    #[must_use]
    fn try_park(&mut self, timestamp: u32) -> bool;
    fn remove_index(&mut self, index: usize) -> Spot;
    fn iter(&self) -> impl Iterator<Item = &Spot>;
    /// Keeps only the cars for which `keep` returns `true`, in a single pass.
    fn retain(&mut self, keep: impl FnMut(&Spot) -> bool);
}

/// Parking lot implementation that uses a [`Vec`] for its lot.
pub struct VecParkingLot {
    pub occupancy: Vec<Spot>,
    pub capacity: usize,
}

impl VecParkingLot {
    #[inline]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            occupancy: Vec::with_capacity(capacity),
        }
    }
}

impl ParkingLot for VecParkingLot {
    #[inline]
    fn can_park(&self) -> bool {
        self.occupancy.len() != self.capacity
    }

    fn try_park(&mut self, timestamp: u32) -> bool {
        if !self.can_park() {
            return false;
        }
        self.occupancy.push(timestamp);
        true
    }

    #[inline]
    fn remove_index(&mut self, index: usize) -> Spot {
        self.occupancy.swap_remove(index)
    }

    #[inline]
    fn iter(&self) -> impl Iterator<Item = &Spot> {
        self.occupancy.iter()
    }

    #[inline]
    fn retain(&mut self, keep: impl FnMut(&Spot) -> bool) {
        self.occupancy.retain(keep);
    }
}
