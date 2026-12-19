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
