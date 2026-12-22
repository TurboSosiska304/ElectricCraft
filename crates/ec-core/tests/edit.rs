use ec_core::edit::{
    make_component, move_polyline_segment, rotate_offsets, snap_delta, snap_point,
};
use ec_core::{project, Endpoint, Point, Schematic};

#[test]
fn snapping_and_default_values() {
    assert_eq!(snap_point(Point::new(13, 27)), Point::new(10, 30));
    assert_eq!(snap_point(Point::new(-13, -27)), Point::new(-10, -30));
    assert_eq!(snap_delta(4, -6), (0, -10));

    let r = make_component(1, 0, Point::new(100, 100), 0);
    assert_eq!(r.pins.as_ref().unwrap().len(), 2);
    assert_eq!(r.values[0], 1.0);
    // resistor base pins from catalog: (-20,-10) and (40,-10)
    assert_eq!(r.pin_position(0), Some(Point::new(80, 90)));
    assert_eq!(r.pin_position(1), Some(Point::new(140, 90)));

    // Rotating offsets four times returns to the original geometry.
    let mut pins = r.pins.clone().unwrap();
    for _ in 0..4 {
        pins = rotate_offsets(&pins);
    }
    assert_eq!(pins, r.pins.clone().unwrap());

    // Unknown part geometry (DC current source has no catalog entry in corpus).
    let i = make_component(10, 0, Point::new(0, 0), 0);
    assert_eq!(i.pins.as_ref().unwrap().len(), 2);
    assert_eq!(i.pin_position(0), Some(Point::new(0, 40)));
}

#[test]
fn numbering_moving_rotating_and_deleting() {
    let mut sch = Schematic::default();
    let r1 = sch.add_builtin(1, Point::new(100, 100), 0);
    let r2 = sch.add_builtin(1, Point::new(200, 100), 0);
    let c1 = sch.add_builtin(3, Point::new(300, 100), 0);
    let g1 = sch.add_builtin(8, Point::new(100, 300), 0);
    let g2 = sch.add_builtin(8, Point::new(300, 300), 0);
    let node = sch.add_builtin(39, Point::new(150, 100), 0);
    assert_eq!(sch.components[r1].ref_id, "R1");
    assert_eq!(sch.components[r2].ref_id, "R2");
    assert_eq!(sch.components[c1].ref_id, "C1");
    assert_eq!(sch.components[g1].ref_id, "0");
    assert_eq!(sch.components[g2].ref_id, "0");
    assert_eq!(sch.components[node].ref_id, "1");

    // Delete R1, add another resistor: R2 still exists, so the next designator is R3.
    sch.remove_component(r1);
    assert_eq!(sch.components.len(), 5);
    let r_new = sch.add_builtin(1, Point::new(100, 150), 0);
    assert_eq!(sch.components[r_new].id, 5);
    assert_eq!(sch.components[r_new].ref_id, "R3");

    // Wire, move and rotate.
    let c = sch.components[r_new].pins.clone().unwrap();
    let cap = sch.components[c1 - 1].pins.clone().unwrap();
    let w = sch.add_wire(
        Endpoint { element: r_new, pin: c[0].0 },
        Endpoint { element: c1 - 1, pin: cap[0].0 },
    );
    assert!(sch.wires[w].segments.is_some());
    let pts0 = sch.wire_points(&sch.wires[w]);
    sch.translate_component(r_new, 20, 30);
    let pts1 = sch.wire_points(&sch.wires[w]);
    assert_ne!(pts0, pts1);
    assert_eq!(pts1.first().unwrap().x, pts0.first().unwrap().x + 20);
    assert_eq!(pts1.first().unwrap().y, pts0.first().unwrap().y + 30);

    let before_pin = sch.component_pins(r_new);
    sch.rotate_component(r_new);
    let after_pin = sch.component_pins(r_new);
    assert_ne!(before_pin, after_pin);
    // The wire now ends at the moved/rotated pin of R1.
    let wpts = sch.wire_points(&sch.wires[w]);
    assert_eq!(*wpts.first().unwrap(), after_pin[0].1);

    // Deleting a component removes attached wires and remaps element indices.
    let nw = sch.wires.len();
    sch.remove_component(r_new);
    assert_eq!(sch.wires.len(), nw - 1);
    for (i, comp) in sch.components.iter().enumerate() {
        assert_eq!(comp.id, i);
    }
    for wire in &sch.wires {
        assert!(wire.from.element < sch.components.len());
        assert!(wire.to.element < sch.components.len());
    }
}

#[test]
fn project_json_and_file_roundtrip() {
    let mut sch = Schematic::default();
    let a = sch.add_builtin(2, Point::new(100, 100), 0);
    let b = sch.add_builtin(1, Point::new(200, 140), 1);
    let pa = sch.component_pins(a);
    let pb = sch.component_pins(b);
    sch.add_wire(
        Endpoint { element: a, pin: pa[0].0 },
        Endpoint { element: b, pin: pb[0].0 },
    );
    let json = project::to_json(&sch, "unit test").unwrap();
    assert!(!json.contains("derived_pins"));
    let (sch2, desc) = project::from_json(&json).unwrap();
    assert_eq!(desc, "unit test");
    assert_eq!(sch2.components.len(), 2);
    assert_eq!(sch2.components[1].pins, sch.components[1].pins);
    assert_eq!(sch2.components[1].rotation, 1);
    assert_eq!(sch2.wires.len(), 1);

    let path = std::env::temp_dir().join(format!("ec_edit_test_{}.ecsch", std::process::id()));
    project::save_project(&path, &sch, "file test").unwrap();
    let (sch3, desc3) = project::load_project(&path).unwrap();
    assert_eq!(desc3, "file test");
    assert_eq!(sch3.components.len(), 2);
    assert_eq!(sch3.wires.len(), 1);
    assert_eq!(sch3.components[0].ref_id, "V1");
    let _ = std::fs::remove_file(&path);

    // Bad format is rejected gracefully.
    assert!(project::from_json("{\"format\":\"other\"}").is_err());
    assert!(project::from_json("not json").is_err());
}

#[test]
fn digital_library_cells_have_standard_pin_geometry() {
    let mut sch = Schematic::default();
    let u1 = sch.add_external("DIGITAL", "And4", Point::new(100, 100));
    assert_eq!(sch.components[u1].ref_id, "U1");
    let c = &sch.components[u1];
    assert!(c.pins.is_none(), "external digital geometry is computed from name+rotation");
    assert_eq!(c.known_pins().unwrap().len(), 5);
    assert_eq!(c.pin_position(0), Some(Point::new(80, 120)));
    assert_eq!(c.pin_position(1), Some(Point::new(80, 110)));
    assert_eq!(c.pin_position(2), Some(Point::new(80, 90)));
    assert_eq!(c.pin_position(3), Some(Point::new(80, 80)));
    assert_eq!(c.pin_position(4), Some(Point::new(140, 100)));

    let u2 = sch.add_external("DIGITAL", "Nand3", Point::new(300, 100));
    assert_eq!(sch.components[u2].ref_id, "U2");
    assert_eq!(sch.components[u2].pin_position(0), Some(Point::new(280, 110)));
    assert_eq!(sch.components[u2].pin_position(1), Some(Point::new(280, 100)));
    assert_eq!(sch.components[u2].pin_position(2), Some(Point::new(280, 90)));
    assert_eq!(sch.components[u2].pin_position(3), Some(Point::new(340, 100)));

    let u3 = sch.add_external("DIGITAL", "Not", Point::new(400, 100));
    assert_eq!(sch.components[u3].pin_position(0), Some(Point::new(380, 100)));
    assert_eq!(sch.components[u3].pin_position(1), Some(Point::new(420, 100)));

    let u4 = sch.add_external("DIGITAL", "ProbeR", Point::new(500, 100));
    assert_eq!(sch.components[u4].pin_position(0), Some(Point::new(520, 100)));
}

#[test]
fn imported_format_instrument_pins_are_resolved() {
    // Word Generator pin 0 and Logic Analyzer pin 0 geometries.
    let wg = ec_core::Component {
        id: 0,
        kind: ec_core::ElementKind::Instrument(6),
        ref_id: String::new(),
        position: Point::new(578, 1144),
        rotation: 0,
        pins: None,
        values: vec![],
        model_units: vec![],
        model_name: String::new(),
        label: None,
        status: 0,
        extra: vec![],
    };
    assert_eq!(wg.pin_position(0), Some(Point::new(728, 1129)));
    assert_eq!(wg.pin_position(1), Some(Point::new(718, 1129)));
    let la = ec_core::Component {
        kind: ec_core::ElementKind::Instrument(7),
        position: Point::new(1338, 884),
        ..wg
    };
    assert_eq!(la.pin_position(0), Some(Point::new(1328, 1029)));
    assert_eq!(la.pin_position(3), Some(Point::new(1328, 999)));
}


#[test]
fn wire_segments_can_be_moved_apart() {
    let mut sch = Schematic::default();
    let r1 = sch.add_builtin(1, Point::new(100, 100), 0);
    let r2 = sch.add_builtin(1, Point::new(200, 100), 0);
    let p1 = sch.component_pins(r1)[1].1; // right pin (140, 90)
    let p2 = sch.component_pins(r2)[0].1; // left pin (180, 90)
    let w = sch.add_wire(Endpoint { element: r1, pin: 1 }, Endpoint { element: r2, pin: 0 });
    let pts = sch.wire_points(&sch.wires[w]);
    assert_eq!(pts, vec![p1, p2]);
    // Drag the straight horizontal wire down by 20 world units: it detours
    // around the moved segment while both pin endpoints stay fixed.
    assert!(sch.shift_wire_segment(w, 0, -20));
    let pts2 = sch.wire_points(&sch.wires[w]);
    assert_eq!(pts2.first(), Some(&p1));
    assert_eq!(pts2.last(), Some(&p2));
    assert!(pts2.iter().any(|p| p.y == p1.y - 20), "segment moved down: {pts2:?}");
    assert!(pts2.len() >= 4);

    // A multi-segment route can shift an interior segment perpendicularly.
    let moved = move_polyline_segment(
        &[
            Point::new(0, 0),
            Point::new(40, 0),
            Point::new(40, 30),
            Point::new(80, 30),
        ],
        1,
        10,
    );
    assert_eq!(moved.first(), Some(&Point::new(0, 0)));
    assert_eq!(moved.last(), Some(&Point::new(80, 30)));
    assert!(moved.iter().any(|p| p.x == 50), "vertical segment shifted to x=50: {moved:?}");

    // The custom route is saved/restored and guarantees orthogonal segments.
    let json = project::to_json(&sch, "routed").unwrap();
    let (sch2, _) = project::from_json(&json).unwrap();
    assert_eq!(sch2.wire_points(&sch2.wires[w]).first(), Some(&p1));
    assert_eq!(sch2.wire_points(&sch2.wires[w]).last(), Some(&p2));
}


#[test]
fn rotated_external_digital_pins_and_dynamic_gate_expansion() {
    use ec_core::orientation_transform;
    // EWB orientation transform matrix on ProbeR pin offset (20, 0):
    // code 0 right, 2 left, 3 up, 5 down.
    assert_eq!(orientation_transform(0, 20, 0), (20, 0));
    assert_eq!(orientation_transform(2, 20, 0), (-20, 0));
    assert_eq!(orientation_transform(3, 20, 0), (0, 20));
    assert_eq!(orientation_transform(5, 20, 0), (0, -20));
    // And2 rot=1 (CCW 90) and rot=3 (mirrored vertical) pin offsets.
    assert_eq!(orientation_transform(1, -20, 10), (-10, -20));
    assert_eq!(orientation_transform(1, 40, 0), (0, 40));
    assert_eq!(orientation_transform(3, -20, 10), (10, -20));
    assert_eq!(orientation_transform(7, 0, -20), (-20, 0));

    let mut sch = Schematic::default();
    let probe = sch.add_external("DIGITAL", "ProbeR", Point::new(1258, 1017));
    sch.components[probe].rotation = 5;
    assert_eq!(sch.components[probe].pin_position(0), Some(Point::new(1258, 997)));

    // Dynamic gate: palette chip "AND" is a 2-input gate whose inputs can grow.
    let gate = sch.add_external("DIGITAL", "AND", Point::new(400, 300));
    assert_eq!(Schematic::gate_input_count(&sch.components[gate]), Some(2));
    assert_eq!(sch.components[gate].pin_position(0), Some(Point::new(380, 310)));
    assert_eq!(sch.components[gate].pin_position(1), Some(Point::new(380, 290)));
    assert_eq!(sch.components[gate].pin_position(2), Some(Point::new(440, 300)));
    let r = sch.add_builtin(1, Point::new(520, 300), 0);
    let rp = sch.component_pins(r)[0].1;
    let w_out = sch.add_wire(Endpoint { element: gate, pin: 2 }, Endpoint { element: r, pin: 0 });
    let w_in = sch.add_wire(Endpoint { element: gate, pin: 0 }, Endpoint { element: r, pin: 1 });
    // Expanding adds input pin #2, moves the old output wire from pin 2 to pin 3.
    let new_input = sch.expand_gate_inputs(gate).unwrap();
    assert_eq!(new_input, 2);
    match &sch.components[gate].kind {
        ec_core::ElementKind::External { name, .. } => assert_eq!(name, "AND3"),
        _ => panic!("expected external gate"),
    }
    assert_eq!(sch.wires[w_out].from, Endpoint { element: gate, pin: 3 });
    assert_eq!(sch.wires[w_in].from, Endpoint { element: gate, pin: 0 });
    assert_eq!(sch.components[gate].pin_position(new_input), Some(Point::new(380, 290)));
    // Existing wires are rerouted to the new geometry and still end on pins.
    let wp = sch.wire_points(&sch.wires[w_out]);
    assert_eq!(*wp.first().unwrap(), sch.components[gate].pin_position(3).unwrap());
    assert_eq!(*wp.last().unwrap(), sch.components[r].pin_position(0).unwrap());
    // Expanding a second time grows to 4 inputs and reuses the old output pin.
    assert_eq!(sch.expand_gate_inputs(gate), Some(3));
    assert_eq!(sch.wires[w_out].from.pin, 4);
    assert_eq!(Schematic::gate_input_count(&sch.components[gate]), Some(4));
    let _ = rp;
}


#[test]
fn external_block_geometry_switch_or6_and_instrument_trigger_pin() {
    use ec_core::edit::{digital_pin_offsets, external_pin_offsets, instrument_pin_offsets};
    // Adder blocks recovered from lr3.
    assert_eq!(
        digital_pin_offsets("HA"),
        Some(vec![(0, -20, 20), (1, -20, 0), (2, 40, 20), (3, 40, 0)])
    );
    assert_eq!(
        digital_pin_offsets("FA"),
        Some(vec![
            (0, -20, 20),
            (1, -20, 0),
            (2, 10, 40),
            (3, 40, 10),
            (4, 10, -20)
        ])
    );
    // Six-input OR gate anchor is shifted 10 units upward in EWB.
    let or6 = digital_pin_offsets("Or6").unwrap();
    assert_eq!(or6[0], (0, -20, 40));
    assert_eq!(or6[2], (2, -20, 20));
    assert_eq!(or6[3], (3, -20, 0));
    assert_eq!(or6[5], (5, -20, -20));
    assert_eq!(or6[6], (6, 30, 10));
    // Analog 555 / op-amp / instrument pins.
    assert_eq!(external_pin_offsets("ANALOG", "555", 0).map(|p| p.len()), Some(8));
    assert_eq!(external_pin_offsets("ANALOG", "opamp", 0).map(|p| p.len()), Some(5));
    assert_eq!(instrument_pin_offsets(6, 16), Some((160, -5)));
    assert_eq!(instrument_pin_offsets(2, 2), Some((30, -14)));

    let mut sch = Schematic::default();
    let wg = sch.add_instrument(6, Point::new(100, 200));
    assert_eq!(
        sch.components[wg].pin_position(16),
        Some(Point::new(260, 195))
    );
    // 3-terminal SPDT switch rotation 6.
    let sw = sch.add_builtin(38, Point::new(400, 300), 0);
    // Imported switch geometry is selected by rotation from the catalog.
    sch.components[sw].pins = None;
    sch.components[sw].rotation = 6;
    assert_eq!(sch.components[sw].pin_position(0), Some(Point::new(430, 300)));
    assert_eq!(sch.components[sw].pin_position(1), Some(Point::new(380, 310)));
    assert_eq!(sch.components[sw].pin_position(2), Some(Point::new(380, 290)));
    // Wire from FA carry-in (pin 2) to HA carry-out (pin 3): both endpoints resolved
    // from static geometry and the route terminates on both pins.
    let fa = sch.add_external("DIGITAL", "FA", Point::new(300, 200));
    let ha = sch.add_external("DIGITAL", "HA", Point::new(300, 300));
    let w = sch.add_wire(
        Endpoint { element: fa, pin: 2 },
        Endpoint { element: ha, pin: 3 },
    );
    let pts = sch.wire_points(&sch.wires[w]);
    assert_eq!(pts.first().copied(), sch.components[fa].pin_position(2));
    assert_eq!(pts.last().copied(), sch.components[ha].pin_position(3));
    // Or6 instance pins.
    let or6c = sch.add_external("DIGITAL", "Or6", Point::new(700, 300));
    assert_eq!(sch.components[or6c].pin_position(0), Some(Point::new(680, 340)));
    assert_eq!(sch.components[or6c].pin_position(6), Some(Point::new(730, 310)));
}


#[test]
fn ewb_instrument_part_number_names_match_original_ewb() {
    use ec_core::catalog::instrument_name;
    assert_eq!(instrument_name(2), "Function Generator");
    assert_eq!(instrument_name(3), "MultiMeter");
    assert_eq!(instrument_name(4), "Oscilloscope");
    assert_eq!(instrument_name(5), "Bode Plotter");
    assert_eq!(instrument_name(6), "Word Generator");
    assert_eq!(instrument_name(7), "Logic Analyzer");
}


#[test]
fn analog_library_labels_and_mult_pin_geometry() {
    use ec_core::edit::external_pin_offsets;
    use ec_core::{Component, ElementKind};

    let ext = |name: &str, values: Vec<f64>, units: Vec<i64>| Component {
        id: 0,
        kind: ElementKind::External {
            library: "ANALOG".into(),
            name: name.into(),
        },
        ref_id: "R1".into(),
        position: Point::new(0, 0),
        rotation: 0,
        pins: None,
        values,
        model_units: units,
        model_name: String::new(),
        label: None,
        status: 0,
        extra: Vec::new(),
    };

    assert_eq!(
        ext("pot", vec![67.0, 100.0, 40.0, 5.0], vec![0, -1, 0, 0]).value_label().as_deref(),
        Some("[C]/100 Ohm /40%")
    );
    assert_eq!(
        ext("pot", vec![86.0, 200.0, 60.0, 5.0], vec![0, -1, 0, 0]).value_label().as_deref(),
        Some("[V]/200 Ohm /60%")
    );
    assert_eq!(
        ext("pot", vec![82.0, 1.0, 50.0, 1.0], vec![0, 1, 0, 0]).value_label().as_deref(),
        Some("[R]/1 M Ohm /50%")
    );
    assert_eq!(
        ext("pot", vec![80.0, 40.0, 10.0, 1.0], vec![0]).value_label().as_deref(),
        Some("[P]/40 k Ohm /10%")
    );
    assert_eq!(
        ext("pot", vec![75.0, 1.0, 75.0, 1.0], vec![0]).value_label().as_deref(),
        Some("[K]/1 k Ohm /75%")
    );
    let mut legacy = ext("pot", vec![82.0, 1.0, 50.0, 1.0], vec![0, 1, 0, 0]);
    legacy.ref_id = "R0".into();
    legacy.extra.push(("legacy_top_ref".into(), "1".into()));
    assert!(legacy.has_legacy_top_ref());

    // Polynomial source expression: V1 + V3, V1^2, V1V2, V1V3.
    let poly = |terms: &[(usize, f64)]| {
        let mut v = vec![0.0; 11];
        for &(i, x) in terms {
            v[i] = x;
        }
        ext("poly", v, vec![0]).value_label()
    };
    assert_eq!(poly(&[(1, 1.0), (3, 1.0)]).as_deref(), Some("V1+V3"));
    assert_eq!(poly(&[(4, 1.0)]).as_deref(), Some("V1^2"));
    assert_eq!(poly(&[(5, 1.0)]).as_deref(), Some("V1V2"));
    assert_eq!(poly(&[(6, 1.0)]).as_deref(), Some("V1V3"));
    assert_eq!(poly(&[]), None);

    assert_eq!(
        ext("mult", vec![1.0, 0.0, 0.0, 1.0, 0.0, 1.0], vec![0]).value_label().as_deref(),
        Some("1 V/V/0 V")
    );
    assert_eq!(
        ext("beeper", vec![200.0, 9.0, 0.05], vec![0]).value_label().as_deref(),
        Some("200 Hz")
    );
    assert_eq!(ext("fwb", vec![], vec![]).value_label(), None);

    // MULT rotation 6: pin 1 was at the wrong world endpoint in older tables.
    let mut pins6 = external_pin_offsets("ANALOG", "mult", 6).unwrap();
    pins6.sort_by_key(|(p, _, _)| *p);
    assert_eq!(pins6, vec![(0, 60, -10), (1, 60, 20), (2, -20, 20)]);
}


#[test]
fn builtin_next_wave_geometry_labels_and_switch_pins() {
    use ec_core::catalog;
    use ec_core::edit::external_pin_offsets;
    use ec_core::{Component, ElementKind};

    // VDA output sits at the pentagon tip (100, 10), not (100, 20).
    let vda = external_pin_offsets("DIGITAL", "VDA", 0).unwrap();
    assert!(vda.contains(&(10, 100, 10)));
    // Monostable has the low-going W output on pin 3 at (60, 10).
    let mono = external_pin_offsets("DIGITAL", "MONO", 0).unwrap();
    assert!(mono.contains(&(3, 60, 10)));

    // Transformer rot0 has four pins; SPDT switch rot0 has three contacts.
    let tr = catalog::pin_offsets(14, 0).unwrap();
    assert_eq!(tr, &[(0, -20, 20), (1, -20, -20), (2, 20, 20), (3, 20, -20)]);
    let sw = catalog::pin_offsets(38, 0).unwrap();
    assert_eq!(sw, &[(0, -20, 0), (1, 30, -10), (2, 30, 10)]);

    let builtin = |pn: u32, values: Vec<f64>| Component {
        id: 0,
        kind: ElementKind::Builtin(pn),
        ref_id: String::new(),
        position: Point::new(0, 0),
        rotation: 0,
        pins: None,
        values,
        model_units: vec![0],
        model_name: String::new(),
        label: None,
        status: 0,
        extra: Vec::new(),
    };
    // EWB bulb stores power first (W), rated voltage second (V).
    assert_eq!(
        builtin(18, vec![10.0, 25.0]).value_label().as_deref(),
        Some("10 W/25 V")
    );
    assert_eq!(
        builtin(18, vec![200.0, 170.0]).value_label().as_deref(),
        Some("200 W/170 V")
    );
    // Relay displays values[1] in A; time-delay switch displays values[2] in s.
    assert_eq!(
        builtin(20, vec![0.001, 0.01, 0.005, 1e-6]).value_label().as_deref(),
        Some("0.01 A")
    );
    assert_eq!(
        builtin(21, vec![0.0, 1.0, 0.1, 0.0]).value_label().as_deref(),
        Some("0.1 s")
    );
    assert_eq!(
        builtin(21, vec![0.0, 1.0, 0.001, 0.0]).value_label().as_deref(),
        Some("0.001 s")
    );
}


#[test]
fn wire_detach_reattach_preserves_wire_and_json() {
    let mut sch = Schematic::default();
    let a = sch.add_builtin(1, Point::new(100, 100), 0);
    let b = sch.add_builtin(1, Point::new(200, 100), 0);
    let pa1 = sch.pin_position(a, 1).unwrap();
    let pb0 = sch.pin_position(b, 0).unwrap();
    let wi = sch.add_wire(
        Endpoint { element: a, pin: 1 },
        Endpoint { element: b, pin: 0 },
    );
    assert!(!sch.wires[wi].is_detached());
    assert!(!sch.nets().is_empty());

    // Detach the start end somewhere else: wire survives and becomes dangling.
    let free = Point::new(90, 170);
    assert!(sch.set_wire_end_free(wi, true, free));
    assert_eq!(sch.wires.len(), 1);
    assert!(sch.wires[wi].is_detached());
    assert_eq!(sch.wires[wi].free_from, Some(free));
    let pts = sch.wire_points(&sch.wires[wi]);
    assert_eq!(pts.first().copied(), Some(free));
    assert_eq!(pts.last().copied(), Some(pb0));
    assert!(sch.nets().is_empty(), "detached wire joins no pins");

    // The free endpoint survives .ecsch JSON roundtrip.
    let json = ec_core::project::to_json(&sch, "detached").unwrap();
    let (sch2, _) = ec_core::project::from_json(&json).unwrap();
    assert_eq!(sch2.wires.len(), 1);
    assert_eq!(sch2.wires[0].free_from, Some(free));
    assert_eq!(sch2.wire_points(&sch2.wires[0]).first().copied(), Some(free));

    // Attach the free end to another pin: connectivity returns.
    assert!(sch.set_wire_end_pin(wi, true, Endpoint { element: a, pin: 1 }));
    assert!(!sch.wires[wi].is_detached());
    let pts = sch.wire_points(&sch.wires[wi]);
    assert_eq!(pts.first().copied(), Some(pa1));
    assert_eq!(pts.last().copied(), Some(pb0));
    assert!(!sch.nets().is_empty());

    // Detach both ends: still one wire, no nets.
    assert!(sch.set_wire_end_free(wi, true, pa1));
    assert!(sch.set_wire_end_free(wi, false, pb0));
    assert_eq!(sch.wires.len(), 1);
    assert_eq!(sch.wires[wi].free_from, Some(pa1));
    assert_eq!(sch.wires[wi].free_to, Some(pb0));
    assert!(sch.nets().is_empty());
}

#[test]
fn deleting_component_can_keep_detached_wires() {
    let mut sch = Schematic::default();
    let a = sch.add_builtin(1, Point::new(100, 100), 0);
    let b = sch.add_builtin(1, Point::new(200, 100), 0);
    let old_a_pin = sch.pin_position(a, 1).unwrap();
    let old_b_pin = sch.pin_position(b, 0).unwrap();
    sch.add_wire(
        Endpoint { element: a, pin: 1 },
        Endpoint { element: b, pin: 0 },
    );
    let detached = sch.remove_component_detach_wires(a);
    assert_eq!(detached, 1);
    assert_eq!(sch.components.len(), 1);
    assert_eq!(sch.components[0].id, 0);
    assert_eq!(sch.wires.len(), 1, "wire kept after component deletion");
    assert!(sch.wires[0].is_detached());
    assert_eq!(sch.wires[0].free_from, Some(old_a_pin));
    assert_eq!(sch.wires[0].free_to, None);
    assert_eq!(sch.wires[0].to, Endpoint { element: 0, pin: 0 });
    let pts = sch.wire_points(&sch.wires[0]);
    assert_eq!(pts.first().copied(), Some(old_a_pin));
    assert_eq!(pts.last().copied(), Some(old_b_pin));
    assert!(sch.nets().is_empty());
}


#[test]
fn analog_wave3_components_pins_and_labels() {
    use ec_core::edit::external_pin_offsets;
    use ec_core::{Component, ElementKind};

    // POLCAP rotations (EWB library transform: rot2 swaps horizontally, rot7 vertical).
    let pc0 = external_pin_offsets("ANALOG", "polcap", 0).unwrap();
    assert_eq!(pc0, vec![(0, -20, 0), (1, 20, 0)]);
    let pc2 = external_pin_offsets("ANALOG", "polcap", 2).unwrap();
    assert_eq!(pc2, vec![(0, 20, 0), (1, -20, 0)]);
    let pc7 = external_pin_offsets("ANALOG", "polcap", 7).unwrap();
    assert_eq!(pc7, vec![(0, 0, 20), (1, 0, -20)]);

    // DIAC/TRIAC/SCR now rotate-aware; TRIAC and SCR expose gate pin 2.
    let diac0 = external_pin_offsets("ANALOG", "diac", 0).unwrap();
    assert_eq!(diac0, vec![(0, -20, 10), (1, 20, 10)]);
    let diac7 = external_pin_offsets("ANALOG", "diac", 7).unwrap();
    assert_eq!(diac7, vec![(0, 10, 20), (1, 10, -20)]);
    let triac7 = external_pin_offsets("ANALOG", "triac", 7).unwrap();
    assert_eq!(triac7, vec![(0, 10, 20), (1, 10, -20), (2, -10, -20)]);
    let triac0 = external_pin_offsets("ANALOG", "triac", 0).unwrap();
    assert_eq!(triac0, vec![(0, -20, 10), (1, 20, 10), (2, 20, -10)]);
    let scr7 = external_pin_offsets("ANALOG", "scr", 7).unwrap();
    assert_eq!(scr7, vec![(0, 0, 20), (1, 0, -20), (2, -10, -20)]);
    let scr0 = external_pin_offsets("ANALOG", "scr", 0).unwrap();
    assert_eq!(scr0, vec![(0, -20, 0), (1, 20, 0), (2, 20, -10)]);

    // BAR has 20 segment pins; DBAR genuinely has only two bottom pins.
    let bar = external_pin_offsets("ANALOG", "bar", 0).unwrap();
    assert_eq!(bar.len(), 20);
    assert_eq!(bar[0], (0, -20, 80));
    assert_eq!(bar[9], (9, -20, -10));
    assert_eq!(bar[10], (10, 40, 80));
    assert_eq!(bar[19], (19, 40, -10));
    let dbar = external_pin_offsets("ANALOG", "dbar", 0).unwrap();
    assert_eq!(dbar, vec![(0, -20, -10), (1, 40, -10)]);

    let ext = |name: &str, values: Vec<f64>, units: Vec<i64>| Component {
        id: 0,
        kind: ElementKind::External {
            library: "ANALOG".into(),
            name: name.into(),
        },
        ref_id: "U1".into(),
        position: Point::new(0, 0),
        rotation: 0,
        pins: None,
        values,
        model_units: units,
        model_name: String::new(),
        label: None,
        status: 0,
        extra: Vec::new(),
    };
    assert_eq!(
        ext("polcap", vec![1.0], vec![0]).value_label().as_deref(),
        Some("1 uF")
    );
    assert_eq!(
        ext("polcap", vec![1.0], vec![-1]).value_label().as_deref(),
        Some("1 nF")
    );
    assert_eq!(
        ext("polcap", vec![1.5], vec![2]).value_label().as_deref(),
        Some("1.5 F")
    );
    assert_eq!(
        ext("am", vec![2.0, 500.0, 0.8, 5.0], vec![0, 1, 0, 1])
            .value_label()
            .as_deref(),
        Some("2 V/500 kHz/5 kHz")
    );
    assert_eq!(
        ext("bar", vec![2.0, 0.03, 0.01], vec![0]).value_label().as_deref(),
        Some("2 V")
    );
    assert_eq!(
        ext("dbar", vec![11.0, 19.0], vec![0]).value_label().as_deref(),
        Some("11 V")
    );
    assert_eq!(ext("diac", vec![], vec![0]).value_label(), None);
    assert_eq!(ext("triac", vec![], vec![0]).value_label(), None);
    assert_eq!(ext("scr", vec![], vec![0]).value_label(), None);
}


#[test]
fn builtin_jfet_mosfet_and_ccvs_pins_and_labels() {
    use ec_core::catalog;
    use ec_core::edit::{default_rot, make_component, part_defaults};
    use ec_core::{Component, ElementKind};

    // All JFET / 3-terminal MOSFET variants share the EWB pin table.
    for pn in [22u32, 23, 24, 25, 28, 29] {
        let r0 = catalog::pin_offsets(pn, 0).unwrap();
        assert_eq!(r0, &[(0, -20, -10), (1, 20, 40), (2, 20, -20)]);
        let r3 = catalog::pin_offsets(pn, 3).unwrap();
        assert_eq!(r3, &[(0, -10, -20), (1, 40, 20), (2, -20, 20)]);
        assert_eq!(default_rot(pn), 3);
        // Palette placement uses the real EWB rot3 geometry (not synthetic pins).
        let c = make_component(pn, 0, Point::new(100, 100), 0);
        assert_eq!(c.rotation, 3);
        assert_eq!(c.pins.as_ref().unwrap(), &r3.to_vec());
    }

    // CCVS has four pins including the + output at rot0; all rotations exist.
    let ccvs0 = catalog::pin_offsets(35, 0).unwrap();
    assert_eq!(
        ccvs0,
        &[(0, -10, 40), (1, -10, -20), (2, 30, -20), (3, 30, 40)]
    );
    assert_eq!(catalog::pin_offsets(35, 3).unwrap().len(), 4);
    assert_eq!(default_rot(35), 0);
    let (v, u, m) = part_defaults(35);
    assert_eq!(v, vec![1.0]);
    assert_eq!(u, vec![0]);
    assert_eq!(m, "");

    let builtin = |pn: u32, values: Vec<f64>, model: &str| Component {
        id: 0,
        kind: ElementKind::Builtin(pn),
        ref_id: "Q1".into(),
        position: Point::new(0, 0),
        rotation: 0,
        pins: None,
        values,
        model_units: vec![0],
        model_name: model.into(),
        label: None,
        status: 0,
        extra: Vec::new(),
    };
    assert_eq!(
        builtin(35, vec![1.0], "").value_label().as_deref(),
        Some("1 Ohm")
    );
    assert_eq!(
        builtin(35, vec![1000.0], "").value_label().as_deref(),
        Some("1000 Ohm")
    );
    assert_eq!(builtin(22, vec![], "njfet:2N5457").value_label(), None);
    assert_eq!(builtin(28, vec![], "ideal").value_label(), None);
}


#[test]
fn builtin_mosfet4_varl_and_transmission_line_pins_and_labels() {
    use ec_core::catalog;
    use ec_core::edit::{default_rot, external_pin_offsets, make_component};
    use ec_core::{Component, ElementKind};

    for pn in [26u32, 27, 30, 31] {
        assert_eq!(
            catalog::pin_offsets(pn, 0).unwrap(),
            &[(0, -20, -10), (1, 20, 40), (2, 20, -20), (3, 20, 10)]
        );
        assert_eq!(
            catalog::pin_offsets(pn, 3).unwrap(),
            &[(0, -10, -20), (1, 40, 20), (2, -20, 20), (3, 10, 20)]
        );
        assert_eq!(default_rot(pn), 3);
        let c = make_component(pn, 0, Point::new(0, 0), 0);
        assert_eq!(c.rotation, 3);
        assert_eq!(c.pins.as_ref().unwrap().len(), 4);
    }

    // Variable inductor rotations and exact label formatting.
    assert_eq!(
        external_pin_offsets("ANALOG", "varl", 0).unwrap(),
        vec![(0, -20, -10), (1, 40, -10)]
    );
    assert_eq!(
        external_pin_offsets("ANALOG", "varl", 1).unwrap(),
        vec![(0, -2, -20), (1, -2, 40)]
    );
    assert_eq!(
        external_pin_offsets("ANALOG", "varl", 3).unwrap(),
        vec![(0, -12, -20), (1, -12, 40)]
    );
    assert_eq!(
        external_pin_offsets("ANALOG", "varl", 7).unwrap(),
        vec![(0, -12, 40), (1, -12, -20)]
    );
    // Lossy / lossless transmission lines use macro translation with rotation.
    assert_eq!(
        external_pin_offsets("ANALOG", "lotra", 0).unwrap(),
        vec![(0, -20, 30), (1, -20, 0), (2, 100, 30), (3, 100, 0)]
    );
    assert_eq!(
        external_pin_offsets("ANALOG", "lotra", 1).unwrap(),
        vec![(0, -2, -20), (1, 28, -20), (2, -2, 100), (3, 28, 100)]
    );
    assert_eq!(
        external_pin_offsets("ANALOG", "trans", 3).unwrap(),
        vec![(0, 28, -20), (1, -2, -20), (2, 28, 100), (3, -2, 100)]
    );
    assert_eq!(
        external_pin_offsets("ANALOG", "trans", 7).unwrap(),
        vec![(0, 28, 100), (1, -2, 100), (2, 28, -20), (3, -2, -20)]
    );

    let ext = |name: &str, values: Vec<f64>, units: Vec<i64>| Component {
        id: 0,
        kind: ElementKind::External {
            library: "ANALOG".into(),
            name: name.into(),
        },
        ref_id: "L1".into(),
        position: Point::new(0, 0),
        rotation: 0,
        pins: None,
        values,
        model_units: units,
        model_name: String::new(),
        label: None,
        status: 0,
        extra: Vec::new(),
    };
    assert_eq!(
        ext("varl", vec![67.0, 400.0, 100.0, 5.0], vec![0, -1, 0, 0])
            .value_label()
            .as_deref(),
        Some("[C]/400 uH/100%")
    );
    assert_eq!(
        ext("lotra", vec![], vec![0]).value_label(),
        None
    );
    assert_eq!(
        ext("trans", vec![], vec![0]).value_label(),
        None
    );
}

#[test]
fn copy_paste_component_and_wire_fragments() {
    use ec_core::edit::SchematicFragment;
    use ec_core::{Endpoint, Point, Schematic};

    let mut sch = Schematic::default();
    let a = sch.add_builtin(1, Point::new(100, 100), 0);
    let b = sch.add_builtin(1, Point::new(200, 100), 0);
    sch.components[a].ref_id = "R1".into();
    sch.components[b].ref_id = "R2".into();
    sch.add_wire(
        Endpoint { element: a, pin: 1 },
        Endpoint { element: b, pin: 0 },
    );

    // Single-component copy/paste offsets and assigns R3.
    let comp_frag = sch.copy_component_fragment(a).unwrap();
    assert_eq!(comp_frag.components.len(), 1);
    assert!(comp_frag.wires.is_empty());
    let pasted = sch.paste_fragment(&comp_frag, Point::new(40, 40));
    assert_eq!(pasted, vec![2]);
    assert_eq!(sch.components[2].id, 2);
    assert_eq!(sch.components[2].ref_id, "R3");
    assert_eq!(sch.components[2].position, Point::new(140, 140));

    // Wire copy includes both endpoint components and the wire, and remaps ids.
    let wire_frag = sch.copy_wire_fragment(0).unwrap();
    assert_eq!(wire_frag.components.len(), 2);
    assert_eq!(wire_frag.wires.len(), 1);
    let pasted2 = sch.paste_fragment(&wire_frag, Point::new(10, 60));
    assert_eq!(pasted2, vec![3, 4]);
    assert_eq!(sch.components.len(), 5);
    assert_eq!(sch.components[3].ref_id, "R4");
    assert_eq!(sch.components[4].ref_id, "R5");
    assert_eq!(sch.components[3].position, Point::new(110, 160));
    assert_eq!(sch.components[4].position, Point::new(210, 160));
    assert_eq!(sch.wires.len(), 2);
    assert_eq!(sch.wires[1].from, Endpoint { element: 3, pin: 1 });
    assert_eq!(sch.wires[1].to, Endpoint { element: 4, pin: 0 });
    // The copied wire still routes between the shifted pins.
    let pts = sch.wire_points(&sch.wires[1]);
    assert_eq!(pts.first().copied(), sch.pin_position(3, 1));
    assert_eq!(pts.last().copied(), sch.pin_position(4, 0));

    // External cells keep their own prefix and get fresh numbers.
    let lib = ec_core::edit::make_external("DIGITAL", "And2", 0, Point::new(300, 100));
    let frag = SchematicFragment {
        components: vec![lib],
        wires: Vec::new(),
    };
    let ids = sch.paste_fragment(&frag, Point::new(20, 0));
    assert_eq!(ids.len(), 1);
    assert!(sch.components[ids[0]].ref_id.starts_with('U'));
}

#[test]
fn copy_multi_selection_fragment_includes_internal_wires() {
    use ec_core::{Endpoint, Point, Schematic};
    let mut sch = Schematic::default();
    let a = sch.add_builtin(1, Point::new(100, 100), 0);
    let b = sch.add_builtin(1, Point::new(200, 100), 0);
    let c = sch.add_builtin(1, Point::new(300, 100), 0);
    sch.add_wire(Endpoint { element: a, pin: 1 }, Endpoint { element: b, pin: 0 });
    sch.add_wire(Endpoint { element: b, pin: 1 }, Endpoint { element: c, pin: 0 });
    // Select only a and b: their connecting wire is included, wire to c is not.
    let frag = sch.copy_selection_fragment(&[a, b], &[]).unwrap();
    assert_eq!(frag.components.len(), 2);
    assert_eq!(frag.wires.len(), 1);
    let ids = sch.paste_fragment(&frag, Point::new(0, 100));
    assert_eq!(ids.len(), 2);
    assert_eq!(sch.wires.len(), 3);
    assert_eq!(sch.wires[2].from.element, ids[0]);
    assert_eq!(sch.wires[2].to.element, ids[1]);
    // Selecting a wire pulls in both endpoints even when no components were selected.
    let frag2 = sch.copy_selection_fragment(&[], &[1]).unwrap();
    assert_eq!(frag2.components.len(), 2);
    assert!(frag2.wires.iter().any(|w| w.from.element == b && w.to.element == c));
    // Empty selection yields no fragment.
    assert!(sch.copy_selection_fragment(&[], &[]).is_none());
}

#[test]
fn project_bom_and_atomic_write_roundtrip() {
    let dir = std::env::temp_dir().join(format!("ec_project_atomic_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("demo.ecsch");
    let mut sch = Schematic::default();
    let r = sch.add_builtin(1, Point::new(100, 100), 0);
    sch.components[r].ref_id = "R1".into();
    ec_core::project::save_project(&path, &sch, "atomic test").unwrap();
    // Overwrite atomically with an updated project.
    sch.components[r].ref_id = "R2".into();
    ec_core::project::save_project(&path, &sch, "atomic test 2").unwrap();
    let (loaded, desc) = ec_core::project::load_project(&path).unwrap();
    assert_eq!(loaded.components[0].ref_id, "R2");
    assert_eq!(desc, "atomic test 2");
    // UTF-8 BOM (e.g. saved by a Windows editor) is accepted.
    let json = ec_core::project::to_json(&sch, "bom").unwrap();
    let (from_bom, desc2) = ec_core::project::from_json(&format!("\u{feff}{json}")).unwrap();
    assert_eq!(from_bom.components[0].ref_id, "R2");
    assert_eq!(desc2, "bom");
    // No temp files left behind.
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
    // Writing into a missing directory fails cleanly.
    let err = ec_core::project::write_atomic(&dir.join("missing/out.ecsch"), b"{}").unwrap_err();
    assert!(err.contains("directory not found"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ecsch_preserves_unknown_schematic_fields_on_roundtrip() {
    use ec_core::project;
    let json = r#"{
      "format": "electriccraft-schematic",
      "version": 1,
      "description": "future",
      "schematic": {
        "name": "future",
        "description": "",
        "components": [],
        "wires": [],
        "future_extension": { "enabled": true, "items": [1, 2, 3] }
      }
    }"#;
    let (sch, desc) = project::from_json(json).unwrap();
    assert_eq!(desc, "future");
    assert_eq!(sch.extra_fields.len(), 1);
    let saved = project::to_json(&sch, &desc).unwrap();
    let v: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(v["schematic"]["future_extension"]["enabled"], true);
    assert_eq!(v["schematic"]["future_extension"]["items"][2], 3);
    // BOM-prefixed files from Windows editors still parse.
    let with_bom = format!("\u{feff}{json}");
    assert!(project::from_json(&with_bom).is_ok());
}


#[test]
fn wave4_components_rotate_and_route_from_fresh_pins() {
    let mut sch = Schematic::default();
    let vcvs = sch.add_builtin(32, Point::new(100, 100), 0);
    assert_eq!(sch.components[vcvs].known_pins().unwrap().len(), 4);
    let before: Vec<_> = (0..4)
        .map(|p| sch.components[vcvs].pin_position(p).unwrap())
        .collect();
    for turn in 1..=4u8 {
        sch.rotate_component(vcvs);
        assert_eq!(sch.components[vcvs].rotation, turn % 8);
        assert_eq!(
            sch.components[vcvs].known_pins().unwrap().len(),
            4,
            "rotation {turn}"
        );
    }
    // Four quarter-turns return the explicit pin geometry to its start.
    let after: Vec<_> = (0..4)
        .map(|p| sch.components[vcvs].pin_position(p).unwrap())
        .collect();
    assert_eq!(before, after);

    // Wave 4 library cells support R rotation (pin table changes, no stale pins).
    for (lib, name) in [
        ("DIGITAL", "Vdd"),
        ("DIGITAL", "Tri"),
        ("DIGITAL", "Seg7"),
        ("ANALOG", "sinewave"),
    ] {
        let id = sch.add_external(lib, name, Point::new(300, 300));
        let start = sch.components[id].pin_position(0).unwrap();
        assert!(ec_core::edit::can_rotate(&sch.components[id]), "{lib}:{name}");
        sch.rotate_component(id);
        assert_eq!(sch.components[id].rotation, 1, "{lib}:{name}");
        assert_ne!(
            sch.components[id].pin_position(0).unwrap(),
            start,
            "{lib}:{name} pin should move after rotation"
        );
    }
    // Fixed anchors remain unrotatable.
    let ground = sch.add_builtin(8, Point::new(0, 0), 0);
    assert!(!ec_core::edit::can_rotate(&sch.components[ground]));
    let unknown = sch.add_external("CHIP", "tpl1", Point::new(0, 0));
    assert!(!ec_core::edit::can_rotate(&sch.components[unknown]));
}
