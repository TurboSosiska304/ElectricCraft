//! ElectricCraft circuit simulator.

pub mod digital;
pub mod linalg;
pub mod netlist;
pub mod solver;

pub use digital::{digital_input_pins, simulate_digital, DigitalInputPin, DigitalResult, DigitalSignal};
pub use netlist::{build_circuit, Circuit, Element, Kind, SwitchInfo, Waveform};
pub use solver::{
    solve_dc, solve_transient, DcResult, MeterKind, MeterReading, TranMeter, TranResult,
};

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, thiserror::Error)]
pub enum SimError {
    #[error("linear solver failed: {0}")]
    Linear(String),
    #[error("simulation did not converge after {0} iterations")]
    NotConverged(usize),
    #[error("invalid simulation options: {0}")]
    Options(String),
    #[error("circuit error: {0}")]
    Circuit(String),
}

#[derive(Debug, Clone)]
pub struct SimOptions {
    /// Minimum conductance from every node to ground.
    pub gmin: f64,
    pub max_iter: usize,
    pub abstol: f64,
    pub reltol: f64,
    /// Transient time step (seconds).
    pub dt: f64,
    /// Transient stop time (seconds).
    pub tstop: f64,
    /// Use zero initial conditions (capacitor voltages and inductor currents = 0)
    /// instead of the DC operating point.
    pub uic: bool,
    /// Switches (component ids) that are closed. Others are open.
    pub closed_switches: HashSet<usize>,
    /// Digital input values for Word Generator pins `(element, pin)`. Default 0.
    pub digital_inputs: HashMap<(usize, u32), bool>,
}

impl Default for SimOptions {
    fn default() -> Self {
        Self {
            gmin: 1e-12,
            max_iter: 100,
            abstol: 1e-9,
            reltol: 1e-6,
            dt: 1e-4,
            tstop: 0.01,
            uic: false,
            closed_switches: HashSet::new(),
            digital_inputs: HashMap::new(),
        }
    }
}
