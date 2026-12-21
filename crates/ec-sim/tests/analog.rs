use ec_core::{Endpoint, Point, Schematic};
use ec_sim::{build_circuit, solve_dc, solve_transient, SimOptions};

fn wire(sch: &mut Schematic, a: (usize, u32), b: (usize, u32)) {
    sch.add_wire(
        Endpoint {
            element: a.0,
            pin: a.1,
        },
        Endpoint {
            element: b.0,
            pin: b.1,
        },
    );
}

fn node_of(sch: &Schematic, opts: &SimOptions, el: usize, pin: u32) -> usize {
    let c = build_circuit(sch, opts);
    *c.pin_node.get(&(el, pin)).expect("pin in netlist")
}

fn voltage_divider() -> (Schematic, usize, usize) {
    let mut sch = Schematic::default();
    let bat = sch.add_builtin(2, Point::new(100, 100), 0);
    sch.components[bat].values[0] = 10.0; // 10 V
    let r1 = sch.add_builtin(1, Point::new(200, 100), 0);
    let r2 = sch.add_builtin(1, Point::new(300, 100), 0);
    let gnd = sch.add_builtin(8, Point::new(100, 300), 0);
    wire(&mut sch, (bat, 0), (r1, 0));
    wire(&mut sch, (r1, 1), (r2, 0));
    wire(&mut sch, (r2, 1), (bat, 1));
    wire(&mut sch, (bat, 1), (gnd, 0));
    (sch, r1, r2)
}

#[test]
fn dc_voltage_divider() {
    let (sch, r1, r2) = voltage_divider();
    let opts = SimOptions::default();
    let circuit = build_circuit(&sch, &opts);
    let res = solve_dc(&circuit, &opts).unwrap();
    let top = node_of(&sch, &opts, r1, 0);
    let mid = node_of(&sch, &opts, r1, 1);
    assert!((res.node_voltages[top] - 10.0).abs() < 1e-6);
    assert!((res.node_voltages[mid] - 5.0).abs() < 1e-4);
    let _ = r2;
}

#[test]
fn dc_half_wave_diode() {
    for (flip, expect_min, expect_max) in [(false, 4.30, 4.48), (true, -1e-6, 1e-5)] {
        let mut sch = Schematic::default();
        let bat = sch.add_builtin(2, Point::new(100, 100), 0);
        sch.components[bat].values[0] = 5.0;
        let d = sch.add_builtin(4, Point::new(200, 100), 0);
        let r = sch.add_builtin(1, Point::new(300, 100), 0);
        let gnd = sch.add_builtin(8, Point::new(100, 300), 0);
        if !flip {
            wire(&mut sch, (bat, 0), (d, 0));
            wire(&mut sch, (d, 1), (r, 0));
            wire(&mut sch, (r, 1), (bat, 1));
            wire(&mut sch, (bat, 1), (gnd, 0));
        } else {
            // Reverse battery: anode at ground side.
            wire(&mut sch, (bat, 1), (d, 0));
            wire(&mut sch, (d, 1), (r, 0));
            wire(&mut sch, (r, 1), (bat, 0));
            wire(&mut sch, (bat, 0), (gnd, 0));
        }
        let opts = SimOptions::default();
        let circuit = build_circuit(&sch, &opts);
        let res = solve_dc(&circuit, &opts).unwrap();
        let out = node_of(&sch, &opts, r, 0);
        let v = res.node_voltages[out];
        assert!(
            v >= expect_min && v <= expect_max,
            "flip={flip} Vout={v}"
        );
    }
}

#[test]
fn transient_rc_step() {
    let mut sch = Schematic::default();
    let bat = sch.add_builtin(2, Point::new(100, 100), 0);
    sch.components[bat].values[0] = 5.0;
    let r = sch.add_builtin(1, Point::new(200, 100), 0); // 1 kΩ
    let c = sch.add_builtin(3, Point::new(300, 100), 0); // 1 µF
    let gnd = sch.add_builtin(8, Point::new(100, 300), 0);
    wire(&mut sch, (bat, 0), (r, 0));
    wire(&mut sch, (r, 1), (c, 0));
    wire(&mut sch, (c, 1), (bat, 1));
    wire(&mut sch, (bat, 1), (gnd, 0));

    let opts = SimOptions {
        dt: 1e-5,
        tstop: 5e-3,
        uic: true,
        ..SimOptions::default()
    };
    let circuit = build_circuit(&sch, &opts);
    let res = solve_transient(&circuit, &opts).unwrap();
    assert_eq!(res.steps, 500);
    let out = node_of(&sch, &opts, c, 0);
    let trace = &res.node_voltages[out];
    assert!((trace[0] - 0.0).abs() < 1e-6);
    // At t = tau = 1 ms: 5*(1 - e^-1) = 3.1606 V
    let v_tau = trace[100];
    assert!((v_tau - 3.16).abs() < 0.08, "v(tau) = {v_tau}");
    // At t = 5 tau: ~4.966 V
    let v_end = *trace.last().unwrap();
    assert!((v_end - 4.966).abs() < 0.05, "v(5tau) = {v_end}");
    assert!(res.time.len() == 501);
}

#[test]
fn transient_rl_step() {
    let mut sch = Schematic::default();
    let bat = sch.add_builtin(2, Point::new(100, 100), 0);
    sch.components[bat].values[0] = 5.0;
    let r = sch.add_builtin(1, Point::new(200, 100), 0);
    sch.components[r].values[0] = 100.0;
    sch.components[r].model_units[0] = 0; // 100 Ω
    let l = sch.add_builtin(6, Point::new(300, 100), 0);
    sch.components[l].values[0] = 10.0;
    sch.components[l].model_units[0] = 1; // 10 mH
    let gnd = sch.add_builtin(8, Point::new(100, 300), 0);
    wire(&mut sch, (bat, 0), (r, 0));
    wire(&mut sch, (r, 1), (l, 0));
    wire(&mut sch, (l, 1), (bat, 1));
    wire(&mut sch, (bat, 1), (gnd, 0));

    let opts = SimOptions {
        dt: 1e-5,
        tstop: 5e-4,
        uic: true,
        ..SimOptions::default()
    };
    let circuit = build_circuit(&sch, &opts);
    let res = solve_transient(&circuit, &opts).unwrap();
    let n_rl = node_of(&sch, &opts, r, 1);
    let v_end = *res.node_voltages[n_rl].last().unwrap();
    // Final inductor is a short, current = 5/100 = 50 mA => V(node) = 0
    assert!(v_end.abs() < 0.05, "V_rl end = {v_end}");
    // Node between R and L sits at V_L = 5 - i*R. At t = tau = L/R = 1e-4 s
    // exact i = 31.6 mA => 1.84 V; backward Euler with dt = 0.1*tau gives ~1.93 V.
    let v_tau = res.node_voltages[n_rl][10];
    assert!((v_tau - 1.93).abs() < 0.15, "V_L(tau) = {v_tau}");
}

#[test]
fn dc_opamp_inverting_amplifier() {
    let mut sch = Schematic::default();
    let src = sch.add_builtin(2, Point::new(50, 100), 0);
    sch.components[src].values[0] = 1.0;
    let rin = sch.add_builtin(1, Point::new(150, 100), 0); // 1 kΩ
    let rf = sch.add_builtin(1, Point::new(250, 100), 0); // 1 kΩ -> change to 2 kΩ
    sch.components[rf].values[0] = 2.0;
    let op = sch.add_builtin(15, Point::new(350, 100), 0);
    let rl = sch.add_builtin(1, Point::new(450, 100), 0);
    sch.components[rl].values[0] = 10.0;
    let gnd = sch.add_builtin(8, Point::new(50, 300), 0);
    let gnd2 = sch.add_builtin(8, Point::new(350, 300), 0);
    // source + -> Rin pin0; Rin pin1 -> op pin0 (EWB inverting input)
    wire(&mut sch, (src, 0), (rin, 0));
    wire(&mut sch, (rin, 1), (op, 0));
    // feedback Rf from inverting input to output
    wire(&mut sch, (rin, 1), (rf, 0));
    wire(&mut sch, (rf, 1), (op, 2));
    // non-inverting input (pin 1) to ground
    wire(&mut sch, (op, 1), (gnd2, 0));
    // load from output to ground
    wire(&mut sch, (op, 2), (rl, 0));
    wire(&mut sch, (rl, 1), (gnd2, 0));
    // source and grounds negative to common ground
    wire(&mut sch, (src, 1), (gnd, 0));
    wire(&mut sch, (gnd, 0), (gnd2, 0));

    let opts = SimOptions::default();
    let circuit = build_circuit(&sch, &opts);
    let res = solve_dc(&circuit, &opts).unwrap();
    let out = node_of(&sch, &opts, op, 2);
    let vout = res.node_voltages[out];
    assert!((vout + 2.0).abs() < 0.01, "Vout = {vout}");
}

#[test]
fn dc_bjt_common_emitter_bias() {
    let mut sch = Schematic::default();
    let vcc = sch.add_builtin(2, Point::new(100, 50), 0);
    sch.components[vcc].values[0] = 5.0;
    let vbb = sch.add_builtin(2, Point::new(400, 50), 0);
    sch.components[vbb].values[0] = 5.0;
    let rb = sch.add_builtin(1, Point::new(400, 150), 0);
    sch.components[rb].values[0] = 430.0; // 430 kΩ
    let rc = sch.add_builtin(1, Point::new(100, 150), 0);
    sch.components[rc].values[0] = 1.0; // 1 kΩ
    let q = sch.add_builtin(5, Point::new(250, 250), 0); // NPN
    let gnd = sch.add_builtin(8, Point::new(250, 450), 0);
    // Vcc+ -> Rc -> collector (pin1)
    wire(&mut sch, (vcc, 0), (rc, 0));
    wire(&mut sch, (rc, 1), (q, 1));
    // Vbb+ -> Rb -> base (pin0)
    wire(&mut sch, (vbb, 0), (rb, 0));
    wire(&mut sch, (rb, 1), (q, 0));
    // emitter (pin2) and all negatives to ground
    wire(&mut sch, (q, 2), (gnd, 0));
    wire(&mut sch, (vcc, 1), (gnd, 0));
    wire(&mut sch, (vbb, 1), (gnd, 0));

    let opts = SimOptions {
        max_iter: 200,
        ..SimOptions::default()
    };
    let circuit = build_circuit(&sch, &opts);
    let res = solve_dc(&circuit, &opts).unwrap();
    let col = node_of(&sch, &opts, rc, 1);
    let base = node_of(&sch, &opts, rb, 1);
    let vc = res.node_voltages[col];
    let vb = res.node_voltages[base];
    assert!(vb > 0.55 && vb < 0.8, "Vb = {vb}");
    // Expect Ic ~ 1 mA -> Vc ~ 4 V (allow beta/Is spread).
    assert!(vc > 2.5 && vc < 4.6, "Vc = {vc}");
}

#[test]
fn dc_voltmeter_and_ammeter() {
    let (mut sch, r1, r2) = voltage_divider();
    let vm = sch.add_builtin(13, Point::new(500, 100), 0); // voltmeter default rot0
    let am = sch.add_builtin(12, Point::new(600, 100), 0); // ammeter default rot0
    // place ammeter in series between battery+ and R1 (replace wire)
    // easier: build a fresh divider with ammeter in series
    let _ = (r1, r2);
    let mut sch2 = Schematic::default();
    let bat = sch2.add_builtin(2, Point::new(100, 100), 0);
    sch2.components[bat].values[0] = 10.0;
    let a = sch2.add_builtin(12, Point::new(180, 100), 0);
    let rr = sch2.add_builtin(1, Point::new(300, 100), 0);
    sch2.components[rr].values[0] = 2.0; // 2 kΩ -> 5 mA
    let gnd = sch2.add_builtin(8, Point::new(100, 300), 0);
    let v = sch2.add_builtin(13, Point::new(300, 300), 0);
    wire(&mut sch2, (bat, 0), (a, 0));
    wire(&mut sch2, (a, 1), (rr, 0));
    wire(&mut sch2, (rr, 1), (bat, 1));
    wire(&mut sch2, (bat, 1), (gnd, 0));
    // voltmeter across resistor (rr pin0 to gnd)
    wire(&mut sch2, (rr, 0), (v, 0));
    wire(&mut sch2, (rr, 1), (v, 1));
    let opts = SimOptions::default();
    let circuit = build_circuit(&sch2, &opts);
    let res = solve_dc(&circuit, &opts).unwrap();
    assert!(res.meters.len() >= 2);
    let vread = res
        .meters
        .iter()
        .find(|m| m.element == v)
        .unwrap()
        .value;
    let aread = res
        .meters
        .iter()
        .find(|m| m.element == a)
        .unwrap()
        .value;
    assert!((vread - 10.0).abs() < 1e-4, "V = {vread}");
    assert!((aread - 0.005).abs() < 1e-7, "I = {aread}");
    let _ = (vm, am, sch);
}

#[test]
fn function_generator_waveforms_and_multimeter_current_mode() {
    let mut sch = Schematic::default();
    let fg = sch.add_instrument(2, Point::new(100, 100));
    // Default values: sine 1 V, 1 kHz, 0 V offset. Connect + (pin 2) to COM (pin 1) via 1 kΩ.
    sch.components[fg].values = vec![0.0, 2.0, 1000.0, 0.5];
    let r = sch.add_builtin(1, Point::new(250, 100), 0);
    let gnd = sch.add_builtin(8, Point::new(100, 300), 0);
    wire(&mut sch, (fg, 2), (r, 0));
    wire(&mut sch, (r, 1), (fg, 1));
    wire(&mut sch, (fg, 1), (gnd, 0));
    let opts = SimOptions {
        dt: 1e-5,
        tstop: 1e-3,
        ..SimOptions::default()
    };
    let circuit = build_circuit(&sch, &opts);
    assert!(circuit.warnings.is_empty(), "FG netlist warnings: {:?}", circuit.warnings);
    // DC operating point uses the configured offset.
    let dc = solve_dc(&circuit, &opts).unwrap();
    let n_r = *circuit.pin_node.get(&(r, 0)).unwrap();
    assert!((dc.node_voltages[n_r] - 0.5).abs() < 1e-5);
    // Transient sine has peaks around 0.5 +/- 2 V.
    let tr = solve_transient(&circuit, &opts).unwrap();
    let trace = &tr.node_voltages[n_r];
    let min = trace.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = trace.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    assert!(min < -1.4 && max > 2.4, "sine range {min}..{max}");
    // Square wave at 1 kHz.
    sch.components[fg].values[0] = 1.0;
    let circuit = build_circuit(&sch, &opts);
    let tr = solve_transient(&circuit, &opts).unwrap();
    let n_r = *circuit.pin_node.get(&(r, 0)).unwrap();
    let trace = &tr.node_voltages[n_r];
    assert!(
        trace.iter().any(|&v| (v - 2.5).abs() < 1e-4)
            && trace.iter().any(|&v| (v + 1.5).abs() < 1e-4),
        "square wave reaches both levels"
    );
    // Triangle wave.
    sch.components[fg].values[0] = 2.0;
    let circuit = build_circuit(&sch, &opts);
    let tr = solve_transient(&circuit, &opts).unwrap();
    let n_r = *circuit.pin_node.get(&(r, 0)).unwrap();
    let trace = &tr.node_voltages[n_r];
    assert!(trace.iter().any(|&v| v > 1.5) && trace.iter().any(|&v| v < -0.5));

    // MultiMeter in current mode inserts an ammeter branch and reports current.
    let mut sch2 = Schematic::default();
    let bat = sch2.add_builtin(2, Point::new(100, 100), 0);
    sch2.components[bat].values[0] = 10.0;
    let mm = sch2.add_instrument(3, Point::new(200, 100));
    sch2.components[mm].values = vec![1.0]; // current mode
    let rr = sch2.add_builtin(1, Point::new(300, 100), 0);
    sch2.components[rr].values[0] = 2.0; // 2 kOhm -> 5 mA
    let gnd = sch2.add_builtin(8, Point::new(100, 300), 0);
    wire(&mut sch2, (bat, 0), (mm, 0));
    wire(&mut sch2, (mm, 1), (rr, 0));
    wire(&mut sch2, (rr, 1), (bat, 1));
    wire(&mut sch2, (bat, 1), (gnd, 0));
    let opts = SimOptions::default();
    let c2 = build_circuit(&sch2, &opts);
    let dc = solve_dc(&c2, &opts).unwrap();
    let reading = dc.meters.iter().find(|m| m.element == mm).expect("ammeter reading");
    assert!((reading.value - 0.005).abs() < 1e-7, "I = {}", reading.value);
}
