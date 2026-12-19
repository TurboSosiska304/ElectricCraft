use ec_core::{Component, ElementKind, Endpoint, Point, Schematic};
use ec_sim::{build_circuit, simulate_digital, SimOptions};
use std::collections::HashMap;

fn ext(id: usize, ref_id: &str, name: &str) -> Component {
    Component {
        id,
        kind: ElementKind::External {
            library: "DIGITAL".into(),
            name: name.into(),
        },
        ref_id: ref_id.into(),
        position: Point::new(0, 0),
        rotation: 0,
        pins: None,
        values: Vec::new(),
        model_units: Vec::new(),
        model_name: String::new(),
        label: None,
        status: 0,
        extra: Vec::new(),
    }
}

fn wire(sch: &mut Schematic, a: (usize, u32), b: (usize, u32)) {
    sch.add_wire(
        Endpoint { element: a.0, pin: a.1 },
        Endpoint { element: b.0, pin: b.1 },
    );
}

#[test]
fn digital_and4_with_wordgen_and_probe() {
    let mut sch = Schematic::default();
    // element 0: Word Generator instrument
    sch.add_instrument(6, Point::new(0, 0));
    // element 1: And4, pins 0..3 inputs, 4 output
    sch.components.push(ext(1, "U1", "And4"));
    // element 2: ProbeR
    sch.components.push(ext(2, "U2", "ProbeR"));
    wire(&mut sch, (0, 0), (1, 0));
    wire(&mut sch, (0, 1), (1, 1));
    wire(&mut sch, (0, 2), (1, 2));
    wire(&mut sch, (0, 3), (1, 3));
    wire(&mut sch, (1, 4), (2, 0));

    let mut opts = SimOptions::default();
    let res = simulate_digital(&sch, &opts).unwrap();
    assert_eq!(res.inputs.len(), 4);
    assert!(res.settled);
    assert_eq!(res.probes.len(), 1);
    assert!(!res.probes[0].value);

    // Drive all inputs high -> AND output high.
    for pin in 0..4 {
        opts.digital_inputs.insert((0, pin), true);
    }
    let res = simulate_digital(&sch, &opts).unwrap();
    assert!(res.probes[0].value, "AND4 output should be high");

    // One input low -> output low.
    opts.digital_inputs.remove(&(0, 2));
    let res = simulate_digital(&sch, &opts).unwrap();
    assert!(!res.probes[0].value);
}

#[test]
fn digital_not_nand_nor_xor_chain() {
    // WordGen pin0 -> Not -> Nand2 input0; WordGen pin1 -> Nand2 input1
    // Nand2 output -> ProbeR ; Nor2 / Xor2 driven by same inputs -> probes.
    let mut sch = Schematic::default();
    sch.add_instrument(6, Point::new(0, 0)); // 0
    sch.components.push(ext(1, "U1", "Not")); // 1: in0 out1
    sch.components.push(ext(2, "U2", "Nand2")); // 2: in0,1 out2
    sch.components.push(ext(3, "U3", "Nor2")); // 3
    sch.components.push(ext(4, "U4", "Xor2")); // 4
    sch.components.push(ext(5, "P1", "ProbeR")); // 5
    sch.components.push(ext(6, "P2", "ProbeR")); // 6
    sch.components.push(ext(7, "P3", "ProbeR")); // 7
    sch.components.push(ext(8, "P4", "ProbeR")); // 8
    wire(&mut sch, (0, 0), (1, 0));
    wire(&mut sch, (1, 1), (2, 0)); // not(a) -> nand
    wire(&mut sch, (0, 1), (2, 1)); // b -> nand
    wire(&mut sch, (0, 0), (3, 0));
    wire(&mut sch, (0, 1), (3, 1));
    wire(&mut sch, (0, 0), (4, 0));
    wire(&mut sch, (0, 1), (4, 1));
    wire(&mut sch, (2, 2), (5, 0));
    wire(&mut sch, (3, 2), (6, 0));
    wire(&mut sch, (4, 2), (7, 0));
    wire(&mut sch, (1, 1), (8, 0));

    for (a, b) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut opts = SimOptions::default();
        let mut map = HashMap::new();
        map.insert((0, 0), a);
        map.insert((0, 1), b);
        opts.digital_inputs = map;
        let res = simulate_digital(&sch, &opts).unwrap();
        assert!(res.settled, "a={a} b={b} warnings={:?}", res.warnings);
        let get = |el: usize| {
            res.probes
                .iter()
                .find(|p| p.element == el)
                .map(|p| p.value)
                .unwrap()
        };
        assert_eq!(get(5), !(!a && b), "nand(!a,b) for a={a} b={b}");
        assert_eq!(get(6), !(a || b), "nor(a,b)");
        assert_eq!(get(7), a ^ b, "xor(a,b)");
        assert_eq!(get(8), !a, "not(a)");
    }
}

#[test]
fn digital_real_lab_runs() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../labs_for_tests");
    let f = root.join("lr1/varik1_ne_inversiya.ewb");
    if !f.is_file() {
        return;
    }
    let imp = ec_ewb::import_file(&f).unwrap();
    let opts = SimOptions::default();
    let res = simulate_digital(&imp.schematic, &opts).unwrap();
    assert!(!res.inputs.is_empty(), "WordGen inputs should be discovered");
    assert!(!res.probes.is_empty(), "Probe/Logic Analyzer outputs should be discovered");
    assert!(res.warnings.iter().all(|w| !w.contains("not settled")));
}

#[test]
fn connector_ties_pins_in_netlist() {
    let mut sch = Schematic::default();
    let c = sch.add_builtin(9, Point::new(100, 100), 0);
    let r1 = sch.add_builtin(1, Point::new(200, 100), 0);
    let r2 = sch.add_builtin(1, Point::new(200, 200), 0);
    let bat = sch.add_builtin(2, Point::new(0, 100), 0);
    let gnd = sch.add_builtin(8, Point::new(0, 300), 0);
    wire(&mut sch, (bat, 0), (c, 0));
    wire(&mut sch, (c, 1), (r1, 0));
    wire(&mut sch, (c, 2), (r2, 0));
    wire(&mut sch, (r1, 1), (r2, 1));
    wire(&mut sch, (r2, 1), (gnd, 0));
    wire(&mut sch, (bat, 1), (gnd, 0));
    let opts = SimOptions::default();
    let circuit = build_circuit(&sch, &opts);
    let n0 = circuit.pin_node[&(c, 0)];
    let n1 = circuit.pin_node[&(c, 1)];
    let n2 = circuit.pin_node[&(c, 2)];
    assert_eq!(n0, n1);
    assert_eq!(n1, n2);
}


#[test]
fn digital_ha_fa_truth_tables_and_la_only_wired_channels() {
    let mut sch = Schematic::default();
    sch.add_instrument(6, Point::new(0, 0)); // 0: Word Generator
    sch.components.push(ext(1, "HA1", "HA")); // 1: A,B -> Sum(pin2), Carry(pin3)
    sch.components.push(ext(2, "FA1", "FA")); // 2: A,B,Ci -> Sum(pin3), Co(pin4)
    sch.components.push(ext(3, "P1", "ProbeR")); // 3: HA sum
    sch.components.push(ext(4, "P2", "ProbeR")); // 4: HA carry
    sch.components.push(ext(5, "P3", "ProbeR")); // 5: FA sum
    sch.components.push(ext(6, "P4", "ProbeR")); // 6: FA carry
    sch.add_instrument(7, Point::new(200, 0)); // 7: Logic Analyzer (some pins unwired)
    for (wg_pin, ha_pin) in [(0u32, 0u32), (1, 1)] {
        wire(&mut sch, (0, wg_pin), (1, ha_pin));
        wire(&mut sch, (0, wg_pin), (2, ha_pin));
    }
    wire(&mut sch, (0, 2), (2, 2)); // Cin
    wire(&mut sch, (1, 2), (3, 0));
    wire(&mut sch, (1, 3), (4, 0));
    wire(&mut sch, (2, 3), (5, 0));
    wire(&mut sch, (2, 4), (6, 0));
    // Only LA channels 0 and 2 are attached.
    wire(&mut sch, (1, 2), (7, 0));
    wire(&mut sch, (2, 4), (7, 2));

    let mut opts = SimOptions::default();
    for a in [false, true] {
        for b in [false, true] {
            for c in [false, true] {
                opts.digital_inputs.clear();
                opts.digital_inputs.insert((0, 0), a);
                opts.digital_inputs.insert((0, 1), b);
                opts.digital_inputs.insert((0, 2), c);
                let res = simulate_digital(&sch, &opts).unwrap();
                assert!(res.settled, "a={a} b={b} c={c}");
                assert!(
                    res.warnings.iter().all(|w| !w.contains("HA") && !w.contains("FA")),
                    "adders must be simulated, warnings={:?}",
                    res.warnings
                );
                let pv = |el: usize| {
                    res.probes
                        .iter()
                        .find(|p| p.element == el)
                        .map(|p| p.value)
                        .unwrap()
                };
                let ha_sum = pv(3);
                let ha_carry = pv(4);
                let fa_sum = pv(5);
                let fa_carry = pv(6);
                assert_eq!((ha_sum, ha_carry), (a ^ b, a & b), "HA for a={a} b={b}");
                let s = a ^ b ^ c;
                let co = (a & b) | (c & (a ^ b));
                assert_eq!((fa_sum, fa_carry), (s, co), "FA for {a}{b}{c}");
                let la: Vec<u32> = res
                    .probes
                    .iter()
                    .filter(|p| p.element == 7)
                    .map(|p| p.pin)
                    .collect();
                assert_eq!(la, vec![0, 2], "only wired LA channels are probed");
                let la0 = res.probes.iter().find(|p| p.element == 7 && p.pin == 0).unwrap().value;
                let la2 = res.probes.iter().find(|p| p.element == 7 && p.pin == 2).unwrap().value;
                assert_eq!((la0, la2), (a ^ b, co));
            }
        }
    }
}
