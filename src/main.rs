#![warn(clippy::pedantic)]
#![allow(
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use clap::Parser;
use rand::{SeedableRng, rngs::SmallRng};
use rayon::prelude::*;
use std::{
    io::Write,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};

use faithful::FaithfulSimulator;
#[allow(unused_imports)]
use parking_lot::{ArrayParkingLot, VecParkingLot};
use simulator::{Simulator, StandardSimulator};

use crate::{
    event_simulator::EventSimulator, heap_simulator::HeapSimulator,
    triangular_distribution::StaySampler,
};

mod cli;
mod event_simulator;
mod faithful;
mod heap_simulator;
mod parking_lot;
mod random_generator;
mod simulator;
mod triangular_distribution;

pub const MAX_CAPACITY: usize = 512;

/// An iterator that simply returns the results of the iterator it wraps,
/// until its `done` flag is set to `true`.
/// This is used to test multiple potential lot sizes at once.
///
/// Once a lot capacity that works is found, no larger capacities will be tested.
/// Any ongoing iterations will be allowed to continue
/// in case they find a smaller capacity that also works,
/// in which case that smaller capacity will be the one returned as a final answer.
struct IterUntilDone<'a, I: Iterator<Item = usize>> {
    done: &'a AtomicBool,
    iterator: I,
}

impl<'a, I: Iterator<Item = usize>> IterUntilDone<'a, I> {
    fn new(iterator: I, done: &'a AtomicBool) -> Self {
        Self { done, iterator }
    }
}

impl<I: Iterator<Item = usize>> Iterator for IterUntilDone<'_, I> {
    type Item = usize;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done.load(Ordering::Relaxed) {
            return None;
        }

        self.iterator.next()
    }
}

/// Creates a fast, non-cryptographic RNG seeded from the thread-local RNG.
fn new_rng() -> SmallRng {
    SmallRng::from_rng(&mut rand::rng())
}

fn par_simulate_inner(
    cli: &cli::Cli,
    stay_sampler: &StaySampler,
    smallest: &AtomicUsize,
    done: &AtomicBool,
    capacity: usize,
) {
    // The outer iterator already keeps every thread busy, so the runs for one capacity are done
    // sequentially, which lets them stop as soon as the capacity is known to fail
    let average = simulate_capacity(capacity, cli, stay_sampler, false);
    if average <= cli.threshold {
        // Make the iterator stop producing new values
        done.store(true, Ordering::Relaxed);
        // Update the smallest lot size
        smallest.fetch_min(capacity, Ordering::Relaxed);
    }
}

fn simulate(cli: &cli::Cli, stay_sampler: &StaySampler) -> usize {
    let smallest = AtomicUsize::new(usize::MAX);
    let done = AtomicBool::new(false);
    let iter = IterUntilDone::new(1.., &done);

    iter.par_bridge().for_each(|capacity| {
        par_simulate_inner(cli, stay_sampler, &smallest, &done, capacity);
    });

    smallest.load(Ordering::Relaxed)
}

/// Returns the average number of cars left in the queue across all runs for a capacity.
///
/// Runs stop early once the capacity is guaranteed to fail (i.e. the queue lengths so far
/// already exceed the threshold, since queue lengths can't be negative).
/// In that case the returned value is the partial average, which is still above the threshold.
///
/// `stay_sampler` is only used by the heap-based and event-based simulators.
fn simulate_capacity(
    capacity: usize,
    cli: &cli::Cli,
    stay_sampler: &StaySampler,
    parallel: bool,
) -> f32 {
    let runs = cli.runs as f32;
    let has_failed = |sum: usize| (sum as f32) / runs > cli.threshold;

    let inner_loop = |rng: &mut SmallRng, i: u32| {
        let (start, end, cars_left) = if cli.event_based {
            let mut sim =
                EventSimulator::new(capacity, cli.duration, cli.cars_per_hour, stay_sampler, rng);
            let start = Instant::now();
            sim.simulate(rng);
            let end = Instant::now();
            (start, end, sim.cars_left())
        } else if cli.heap {
            let mut sim =
                HeapSimulator::new(capacity, cli.duration, cli.cars_per_hour, stay_sampler);
            let start = Instant::now();
            sim.simulate(rng);
            let end = Instant::now();
            (start, end, sim.cars_left())
        } else {
            let mut sim = StandardSimulator::new(
                VecParkingLot::new(capacity),
                // ArrayParkingLot::new(capacity),
                cli.max_stay,
                cli.duration,
                cli.cars_per_hour,
                cli.continuous,
                cli.skew,
            );
            let start = Instant::now();
            sim.simulate(rng);
            let end = Instant::now();
            (start, end, sim.cars_left())
        };

        let runtime = end - start;

        if cli.verbose {
            eprintln!(
                "Capacity {capacity}, simulation run {i} ({} ms): Queue length at the end of simulation run: {cars_left}",
                runtime.as_millis(),
            );
        }

        cars_left
    };

    let final_size_sum = if parallel {
        let sum = AtomicUsize::new(0);
        (1..=cli.runs)
            .into_par_iter()
            .for_each_init(new_rng, |rng, i| {
                // Skip runs that haven't started yet if the capacity has already failed
                if !has_failed(sum.load(Ordering::Relaxed)) {
                    sum.fetch_add(inner_loop(rng, i), Ordering::Relaxed);
                }
            });
        sum.into_inner()
    } else {
        let mut rng = new_rng();
        let mut sum = 0;
        for i in 1..=cli.runs {
            sum += inner_loop(&mut rng, i);
            if has_failed(sum) {
                break;
            }
        }
        sum
    };

    (final_size_sum as f32) / runs
}

fn binary_search_simulate(cli: &cli::Cli, stay_sampler: &StaySampler) -> usize {
    // Start by doubling the tested capacity until we reach one that works
    let mut upper_bound = 1usize;
    loop {
        let average = simulate_capacity(upper_bound, cli, stay_sampler, true);
        if average <= cli.threshold {
            break;
        }
        upper_bound <<= 1;
    }

    let lower_bound = (upper_bound >> 1) + 1;

    // Binary search
    let mut low = lower_bound;
    let mut high = upper_bound;
    let mut mid;

    while low <= high {
        mid = usize::midpoint(high, low);
        // Run the simulation
        let average = simulate_capacity(mid, cli, stay_sampler, true);
        let too_high = average <= cli.threshold;

        // Try smaller capacities if we overestimated, larger if we underestimated
        if too_high {
            high = mid - 1;
        } else {
            low = mid + 1;
        }
    }

    // Whatever our `low` value is at the end of the loop is the result
    low
}

fn faithful_simulate(cli: &cli::Cli) -> usize {
    let mut rng = rand::rng();

    for capacity in 1.. {
        let mut final_size_sum = 0;

        for i in 1..=cli.runs {
            let mut sim = FaithfulSimulator::new(
                VecParkingLot::new(capacity),
                // ArrayParkingLot::new(capacity),
                cli.max_stay,
                cli.duration,
                cli.cars_per_hour,
            );
            let start = Instant::now();
            sim.simulate(&mut rng);
            let end = Instant::now();
            let runtime = end - start;

            let cars_left = sim.cars_left();
            final_size_sum += cars_left;

            if cli.verbose {
                eprintln!(
                    "Capacity {capacity}, simulation run {i} ({} ms): Queue length at the end of simulation run: {cars_left}",
                    runtime.as_millis(),
                );
            }
        }

        let average = (final_size_sum as f32) / (cli.runs as f32);
        if average <= cli.threshold {
            return capacity;
        }
    }

    unreachable!();
}

fn main() {
    let cli = cli::Cli::parse();
    assert!(
        cli.cars_per_hour > 0.0,
        "There must be a positive number of cars per hour."
    );
    assert!(
        cli.threshold > 0.0,
        "The threshold must be a positive number."
    );

    let start_time = Instant::now();

    // Built once and shared by every simulation, since the discrete sampler precomputes a table
    let stay_sampler = StaySampler::new(cli.max_stay, cli.continuous, cli.skew);

    let capacity = if cli.binary_search {
        binary_search_simulate(&cli, &stay_sampler)
    } else if cli.faithful {
        faithful_simulate(&cli)
    } else {
        simulate(&cli, &stay_sampler)
    };

    let end_time = Instant::now();
    let runtime = end_time - start_time;

    // Send the final capacity to stdout and the rest of the text to stderr.
    // Also flushes buffers to make sure that the text appears in the right order
    std::io::stdout().flush().unwrap();
    eprint!("\nSIMULATION IS COMPLETE!\nThe smallest number of parking spots required: ");
    std::io::stderr().flush().unwrap();
    print!("{capacity}");
    std::io::stdout().flush().unwrap();
    eprintln!(
        "\nTotal execution time: {:.3} seconds",
        runtime.as_secs_f32()
    );
}
