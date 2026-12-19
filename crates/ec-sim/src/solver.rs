//! Modified Nodal Analysis solver: DC operating point and transient
//! (backward Euler) with Newton-Raphson for diodes and BJTs.

use crate::linalg::Lu;
use crate::netlist::*;
use crate::{SimError, SimOptions};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterKind {
    Voltage,
    Current,
}

#[derive(Debug, Clone)]
pub struct MeterReading {
    pub element: usize,
    pub ref_id: String,
    pub kind: MeterKind,
    pub value: f64,
}

#[derive(Debug, Clone)]
pub struct DcResult {
    /// Node voltages indexed by node number (index 0 is ground, 0 V).
    pub node_voltages: Vec<f64>,
    pub meters: Vec<MeterReading>,
    pub warnings: Vec<String>,
    pub iterations: usize,
}

#[derive(Debug, Clone)]
pub struct TranMeter {
    pub element: usize,
    pub ref_id: String,
    pub kind: MeterKind,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct TranResult {
    pub time: Vec<f64>,
    /// Node voltages per node: `node_voltages[node][step]`.
    pub node_voltages: Vec<Vec<f64>>,
    pub meters: Vec<TranMeter>,
    pub warnings: Vec<String>,
    pub steps: usize,
    pub iterations: usize,
}

#[derive(Clone)]
struct TranState {
    cap_v: Vec<f64>,
    ind_i: Vec<f64>,
}

fn node_v(x: &[f64], node: usize) -> f64 {
    if node == 0 {
        0.0
    } else {
        x[node - 1]
    }
}

struct System {
    nv: usize,
    size: usize,
    a: Vec<f64>,
    b: Vec<f64>,
}

impl System {
    fn new(circuit: &Circuit) -> Self {
        let nv = circuit.nodes.saturating_sub(1);
        let size = nv + circuit.branches;
        Self {
            nv,
            size,
            a: vec![0.0; size * size],
            b: vec![0.0; size],
        }
    }

    fn stamp_g(&mut self, a: usize, b: usize, g: f64) {
        if g == 0.0 {
            return;
        }
        if a > 0 {
            self.a[(a - 1) * self.size + (a - 1)] += g;
        }
        if b > 0 {
            self.a[(b - 1) * self.size + (b - 1)] += g;
        }
        if a > 0 && b > 0 {
            self.a[(a - 1) * self.size + (b - 1)] -= g;
            self.a[(b - 1) * self.size + (a - 1)] -= g;
        }
    }

    fn stamp_i(&mut self, a: usize, b: usize, i: f64) {
        if i == 0.0 {
            return;
        }
        if a > 0 {
            self.b[a - 1] -= i;
        }
        if b > 0 {
            self.b[b - 1] += i;
        }
    }

    fn stamp_branch(&mut self, br: usize, a: usize, b: usize, value: f64, diag: f64) {
        let bi = self.nv + br;
        if a > 0 {
            self.a[(a - 1) * self.size + bi] += 1.0;
            self.a[bi * self.size + (a - 1)] += 1.0;
        }
        if b > 0 {
            self.a[(b - 1) * self.size + bi] -= 1.0;
            self.a[bi * self.size + (b - 1)] -= 1.0;
        }
        if diag != 0.0 {
            self.a[bi * self.size + bi] += diag;
        }
        self.b[bi] += value;
    }
}

fn diode_eval(m: &DiodeModel, vd: f64) -> (f64, f64) {
    let nvt = m.n * VT;
    let x = (vd / nvt).clamp(-80.0, 80.0);
    let ex = x.exp();
    let mut i = m.is * (ex - 1.0);
    let mut g = m.is * ex / nvt;
    if let Some(vz) = m.zener {
        let arg = (-(vd + vz) / nvt).clamp(-80.0, 40.0);
        let eb = arg.exp();
        i -= m.zener_is * eb;
        g += m.zener_is * eb / nvt;
    }
    (i, g)
}

struct BjtEval {
    currents: [f64; 3],
    jac: [[f64; 3]; 3],
}

/// Ebers-Moll NPN evaluation for terminal voltages (vb, vc, ve).
/// Currents enter the device at each terminal; jac is wrt node voltages.
fn bjt_eval(pnp: bool, vb_in: f64, vc_in: f64, ve_in: f64) -> BjtEval {
    let sign = if pnp { -1.0 } else { 1.0 };
    let vb = sign * vb_in;
    let vc = sign * vc_in;
    let ve = sign * ve_in;
    let is = 1e-14;
    let bf = 100.0;
    let br = 1.0;
    let vt = VT;
    let vbe = (vb - ve).clamp(-80.0 * vt, 80.0 * vt);
    let vbc = (vb - vc).clamp(-80.0 * vt, 80.0 * vt);
    let eb = (vbe / vt).exp();
    let ec = (vbc / vt).exp();
    let ib = is / bf * (eb - 1.0) + is / br * (ec - 1.0);
    let ic = is * (eb - ec) - is / br * (ec - 1.0);
    let ie = -(ib + ic);

    let d_ib_be = is / bf * eb / vt;
    let d_ib_bc = is / br * ec / vt;
    let d_ic_be = is * eb / vt;
    let d_ic_bc = -is * (1.0 + 1.0 / br) * ec / vt;
    let d_ie_be = -(d_ib_be + d_ic_be);
    let d_ie_bc = -(d_ib_bc + d_ic_bc);

    // Variables: B, C, E. vbe = Vb - Ve, vbc = Vb - Vc.
    let rows = [
        (d_ib_be, d_ib_bc),
        (d_ic_be, d_ic_bc),
        (d_ie_be, d_ie_bc),
    ];
    let mut jac = [[0.0; 3]; 3];
    for (i, (dbe_i, dbc_i)) in rows.iter().enumerate() {
        jac[i][0] = dbe_i + dbc_i; // base
        jac[i][1] = -dbc_i; // collector
        jac[i][2] = -dbe_i; // emitter
    }
    let currents = if pnp {
        [-ib, -ic, -ie]
    } else {
        [ib, ic, ie]
    };
    BjtEval { currents, jac }
}

fn assemble(
    circuit: &Circuit,
    opts: &SimOptions,
    guess: &[f64],
    time: Option<f64>,
    state: Option<&TranState>,
) -> Result<(Vec<f64>, Vec<f64>), SimError> {
    let mut st = System::new(circuit);
    // gmin to ground from every non-ground node.
    for i in 0..st.nv {
        st.a[i * st.size + i] += opts.gmin;
    }

    for (ei, e) in circuit.elements.iter().enumerate() {
        match &e.kind {
            Kind::Resistor { r } => {
                if e.nodes.len() >= 2 {
                    st.stamp_g(e.nodes[0], e.nodes[1], 1.0 / r);
                }
            }
            Kind::Capacitor { c } => {
                if let (Some(t), Some(state)) = (time, state) {
                    let _ = t;
                    let dt = opts.dt;
                    let g = c / dt;
                    let a = e.nodes[0];
                    let b = e.nodes[1];
                    st.stamp_g(a, b, g);
                    let v_prev = state.cap_v[ei];
                    // i = g*(v - v_prev): move constant to RHS as -g*v_prev source.
                    st.stamp_i(a, b, -g * v_prev);
                }
            }
            Kind::Inductor { l } => {
                if let Some(br) = e.branch {
                    let a = e.nodes[0];
                    let b = e.nodes[1];
                    if let (Some(_t), Some(state)) = (time, state) {
                        let dt = opts.dt;
                        let gl = l / dt;
                        let i_prev = state.ind_i[ei];
                        st.stamp_branch(br, a, b, -gl * i_prev, -gl);
                    } else {
                        // DC: ideal short.
                        st.stamp_branch(br, a, b, 0.0, 0.0);
                    }
                }
            }
            Kind::VSource { v } => {
                if let Some(br) = e.branch {
                    let value = match time {
                        Some(t) => v.at(t),
                        None => v.dc(),
                    };
                    st.stamp_branch(br, e.nodes[0], e.nodes[1], value, 0.0);
                }
            }
            Kind::ISource { i: waveform } => {
                let value = match time {
                    Some(t) => waveform.at(t),
                    None => waveform.dc(),
                };
                st.stamp_i(e.nodes[0], e.nodes[1], value);
            }
            Kind::Diode(m) => {
                let a = e.nodes[0];
                let b = e.nodes[1];
                let vd0 = node_v(guess, a) - node_v(guess, b);
                let (i0, g) = diode_eval(m, vd0);
                st.stamp_g(a, b, g);
                let i_eq = i0 - g * vd0;
                st.stamp_i(a, b, i_eq);
            }
            Kind::Bjt { pnp } => {
                let [nb, nc, ne] = [e.nodes[0], e.nodes[1], e.nodes[2]];
                let vb = node_v(guess, nb);
                let vc = node_v(guess, nc);
                let ve = node_v(guess, ne);
                let ev = bjt_eval(*pnp, vb, vc, ve);
                let nodes = [nb, nc, ne];
                for i in 0..3 {
                    let ni = nodes[i];
                    if ni == 0 {
                        continue;
                    }
                    let row = ni - 1;
                    let mut jv = 0.0;
                    for j in 0..3 {
                        let nj = nodes[j];
                        let vj = if nj == 0 { 0.0 } else { guess[nj - 1] };
                        jv += ev.jac[i][j] * vj;
                        if nj > 0 {
                            st.a[row * st.size + (nj - 1)] += ev.jac[i][j];
                        }
                    }
                    st.b[row] -= ev.currents[i] - jv;
                }
            }
            Kind::Opamp { gain } => {
                if let Some(br) = e.branch {
                    let p = e.nodes[0];
                    let m = e.nodes[1];
                    let out = e.nodes[2];
                    let bi = st.nv + br;
                    if out > 0 {
                        st.a[(out - 1) * st.size + bi] += 1.0;
                        st.a[bi * st.size + (out - 1)] += 1.0;
                    }
                    if p > 0 {
                        st.a[bi * st.size + (p - 1)] -= gain;
                    }
                    if m > 0 {
                        st.a[bi * st.size + (m - 1)] += gain;
                    }
                }
            }
            Kind::Voltmeter => {}
            Kind::Ammeter => {
                if let Some(br) = e.branch {
                    st.stamp_branch(br, e.nodes[0], e.nodes[1], 0.0, 0.0);
                }
            }
        }
    }
    Ok((st.a, st.b))
}

/// SPICE-style junction voltage limiting.
fn pnjlim(vnew: f64, vold: f64, vt: f64, vcrit: f64) -> f64 {
    if vnew > vcrit && (vnew - vold).abs() > 2.0 * vt {
        if vold > 0.0 {
            let arg = 1.0 + (vnew - vold) / vt;
            if arg > 0.0 {
                vold + vt * arg.ln()
            } else {
                vcrit
            }
        } else {
            vt * (vnew / vt).ln()
        }
    } else {
        vnew
    }
}

fn solve_raw(
    circuit: &Circuit,
    opts: &SimOptions,
    guess: &mut Vec<f64>,
    time: Option<f64>,
    state: Option<&TranState>,
) -> Result<(Vec<f64>, usize), SimError> {
    let nv = circuit.nodes.saturating_sub(1);
    let size = nv + circuit.branches;
    if guess.len() != size {
        guess.resize(size, 0.0);
    }
    let nonlinear = circuit
        .elements
        .iter()
        .any(|e| matches!(e.kind, Kind::Diode(_) | Kind::Bjt { .. }));
    let max_iter = if nonlinear { opts.max_iter } else { 1 };
    let mut iterations = 0usize;
    loop {
        iterations += 1;
        let (a, b) = assemble(circuit, opts, guess, time, state)?;
        let lu = Lu::factor(&a, size).map_err(SimError::Linear)?;
        let x_new = lu.solve(&b);
        if x_new.iter().any(|v| !v.is_finite()) {
            return Err(SimError::Linear("non-finite solution".into()));
        }
        if !nonlinear {
            return Ok((x_new, iterations));
        }
        let mut max_err = 0.0f64;
        for i in 0..size {
            let d = (x_new[i] - guess[i]).abs();
            let tol = opts.abstol + opts.reltol * x_new[i].abs().max(guess[i].abs());
            max_err = max_err.max(d / tol.max(1e-30));
        }
        if max_err <= 1.0 {
            return Ok((x_new, iterations));
        }
        if iterations >= max_iter {
            return Err(SimError::NotConverged(iterations));
        }
        // Limit junction voltages for the next Newton guess.
        let mut x_next = x_new.clone();
        for e in &circuit.elements {
            match &e.kind {
                Kind::Diode(m) => {
                    let a = e.nodes[0];
                    let b = e.nodes[1];
                    let vt = m.n * VT;
                    let is = m.is + 1e-30;
                    let vcrit = vt * (vt / (std::f64::consts::SQRT_2 * is)).ln();
                    let v_old = node_v(guess, a) - node_v(guess, b);
                    let v_new = node_v(&x_new, a) - node_v(&x_new, b);
                    let v_lim = pnjlim(v_new, v_old, vt, vcrit);
                    if (v_lim - v_new).abs() > 1e-12 {
                        let delta = v_new - v_lim;
                        if b > 0 {
                            x_next[b - 1] += delta;
                        } else if a > 0 {
                            x_next[a - 1] -= delta;
                        }
                    }
                }
                Kind::Bjt { .. } => {
                    let nb = e.nodes[0];
                    let nc = e.nodes[1];
                    let ne = e.nodes[2];
                    let vt = VT;
                    let vcrit = vt * (vt / (std::f64::consts::SQRT_2 * 1e-14)).ln();
                    // Base-emitter junction (anode = base, cathode = emitter).
                    let vbe_old = node_v(guess, nb) - node_v(guess, ne);
                    let vbe_new = node_v(&x_new, nb) - node_v(&x_new, ne);
                    let vbe_lim = pnjlim(vbe_new, vbe_old, vt, vcrit);
                    if (vbe_lim - vbe_new).abs() > 1e-12 {
                        let delta = vbe_new - vbe_lim;
                        if nb > 0 {
                            x_next[nb - 1] -= delta;
                        } else if ne > 0 {
                            x_next[ne - 1] += delta;
                        }
                    }
                    // Base-collector junction (anode = base, cathode = collector).
                    let vbc_old = node_v(guess, nb) - node_v(guess, nc);
                    let vbc_new = node_v(&x_new, nb) - node_v(&x_new, nc);
                    let vbc_lim = pnjlim(vbc_new, vbc_old, vt, vcrit);
                    if (vbc_lim - vbc_new).abs() > 1e-12 {
                        let delta = vbc_new - vbc_lim;
                        if nc > 0 {
                            x_next[nc - 1] += delta;
                        } else if nb > 0 {
                            x_next[nb - 1] -= delta;
                        }
                    }
                }
                _ => {}
            }
        }
        *guess = x_next;
    }
}

fn readings(circuit: &Circuit, x: &[f64]) -> Vec<MeterReading> {
    let nv = circuit.nodes.saturating_sub(1);
    let mut out = Vec::new();
    for e in &circuit.elements {
        match e.kind {
            Kind::Voltmeter => out.push(MeterReading {
                element: e.comp_id,
                ref_id: e.ref_id.clone(),
                kind: MeterKind::Voltage,
                value: node_v(x, e.nodes[0]) - node_v(x, e.nodes[1]),
            }),
            Kind::Ammeter => {
                if let Some(br) = e.branch {
                    out.push(MeterReading {
                        element: e.comp_id,
                        ref_id: e.ref_id.clone(),
                        kind: MeterKind::Current,
                        value: x[nv + br],
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// Solve the DC operating point (capacitors open, inductors shorted,
/// sinusoidal sources at zero).
pub fn solve_dc(circuit: &Circuit, opts: &SimOptions) -> Result<DcResult, SimError> {
    let nv = circuit.nodes.saturating_sub(1);
    let size = nv + circuit.branches;
    let mut guess = vec![0.0; size];
    let (x, iterations) = solve_raw(circuit, opts, &mut guess, None, None)?;
    let mut node_voltages = vec![0.0; circuit.nodes];
    for n in 1..circuit.nodes {
        node_voltages[n] = x[n - 1];
    }
    Ok(DcResult {
        node_voltages,
        meters: readings(circuit, &x),
        warnings: circuit.warnings.clone(),
        iterations,
    })
}

/// Transient analysis with backward Euler. Initial state is the DC operating point.
pub fn solve_transient(circuit: &Circuit, opts: &SimOptions) -> Result<TranResult, SimError> {
    if !(opts.dt > 0.0 && opts.dt.is_finite()) {
        return Err(SimError::Options("dt must be positive".into()));
    }
    if !(opts.tstop >= 0.0 && opts.tstop.is_finite()) {
        return Err(SimError::Options("tstop must be non-negative".into()));
    }
    let nv = circuit.nodes.saturating_sub(1);
    let size = nv + circuit.branches;
    let steps_f = (opts.tstop / opts.dt).ceil();
    if steps_f > 200_000.0 {
        return Err(SimError::Options(format!(
            "too many time steps ({steps_f}); increase dt"
        )));
    }
    let steps = steps_f.max(0.0) as usize;
    let dt = if steps > 0 {
        opts.tstop / steps as f64
    } else {
        opts.dt
    };
    let mut topts = opts.clone();
    topts.dt = dt;

    // DC operating point initial state (or zero initial conditions with uic).
    let mut state = TranState {
        cap_v: vec![0.0; circuit.elements.len()],
        ind_i: vec![0.0; circuit.elements.len()],
    };
    let (x0, mut iterations) = if opts.uic {
        (vec![0.0; size], 0usize)
    } else {
        let mut guess = vec![0.0; size];
        let (x0, iters) = solve_raw(circuit, opts, &mut guess, None, None)?;
        for (ei, e) in circuit.elements.iter().enumerate() {
            match e.kind {
                Kind::Capacitor { .. } => {
                    state.cap_v[ei] = node_v(&x0, e.nodes[0]) - node_v(&x0, e.nodes[1]);
                }
                Kind::Inductor { .. } => {
                    if let Some(br) = e.branch {
                        state.ind_i[ei] = x0[nv + br];
                    }
                }
                _ => {}
            }
        }
        (x0, iters)
    };

    let mut time = Vec::with_capacity(steps + 1);
    let mut node_voltages: Vec<Vec<f64>> = vec![Vec::with_capacity(steps + 1); circuit.nodes];
    let time_sample = |t: f64,
                           x: &[f64],
                           time: &mut Vec<f64>,
                           nv_out: &mut Vec<Vec<f64>>| {
        time.push(t);
        for n in 0..circuit.nodes {
            nv_out[n].push(node_v(x, n));
        }
    };
    time_sample(0.0, &x0, &mut time, &mut node_voltages);
    let mut meter_meta = readings(circuit, &x0);
    let mut meter_values: Vec<Vec<f64>> = meter_meta
        .iter()
        .map(|m| vec![m.value])
        .collect();

    let mut x_prev = x0;
    for step in 1..=steps {
        let t = step as f64 * dt;
        let mut x_guess = x_prev.clone();
        let (x_new, it) =
            solve_raw(circuit, &topts, &mut x_guess, Some(t), Some(&state))?;
        iterations = iterations.max(it);
        for (ei, e) in circuit.elements.iter().enumerate() {
            match e.kind {
                Kind::Capacitor { .. } => {
                    state.cap_v[ei] = node_v(&x_new, e.nodes[0]) - node_v(&x_new, e.nodes[1]);
                }
                Kind::Inductor { .. } => {
                    if let Some(br) = e.branch {
                        state.ind_i[ei] = x_new[nv + br];
                    }
                }
                _ => {}
            }
        }
        time_sample(t, &x_new, &mut time, &mut node_voltages);
        let rd = readings(circuit, &x_new);
        for (i, m) in rd.iter().enumerate() {
            if let Some(v) = meter_values.get_mut(i) {
                v.push(m.value);
            } else {
                meter_values.push(vec![m.value]);
            }
        }
        // keep metadata in sync (same elements each step)
        meter_meta = rd;
        x_prev = x_new;
    }

    let meters: Vec<TranMeter> = meter_meta
        .into_iter()
        .zip(meter_values.into_iter())
        .map(|(m, values)| TranMeter {
            element: m.element,
            ref_id: m.ref_id,
            kind: m.kind,
            values,
        })
        .collect();

    Ok(TranResult {
        time,
        node_voltages,
        meters,
        warnings: circuit.warnings.clone(),
        steps,
        iterations,
    })
}
