use ec_core::ElementKind;
use ec_ewb::{decode, encode_document, import_bytes, import_file, Header};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn collect_ewb(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_ewb(&p, out);
        } else if p
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ewb"))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
}

#[test]
fn decode_full_ewb_corpus() {
    let root = repo_root();
    let ewb_dir = root.join("EWB512");
    if !ewb_dir.is_dir() {
        eprintln!("skipping: {} not found", ewb_dir.display());
        return;
    }
    let mut files = Vec::new();
    collect_ewb(&ewb_dir, &mut files);
    files.sort();
    assert!(files.len() >= 100, "expected the full EWB512 corpus, got {}", files.len());

    let mut ok = 0usize;
    let mut type1 = 0usize;
    let mut type2 = 0usize;
    let mut type0 = 0usize;
    let mut components = 0usize;
    let mut wires = 0usize;
    for f in &files {
        let raw = std::fs::read(f).unwrap();
        let imp = import_bytes(&raw, "test").unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        assert!(
            imp.document_roundtrip_exact,
            "document parse/serialize is not byte exact for {}",
            f.display()
        );
        match imp.decoded.header.encryption_type {
            0 => type0 += 1,
            1 => {
                type1 += 1;
                assert!(imp.decoded.checksum.is_none());
            }
            2 => {
                type2 += 1;
                assert_eq!(
                    imp.decoded.checksum_valid,
                    Some(true),
                    "checksum mismatch in {}",
                    f.display()
                );
            }
            other => panic!("unexpected encryption type {other}"),
        }
        components += imp.schematic.components.len();
        wires += imp.schematic.wires.len();
        ok += 1;
    }
    assert_eq!(ok, files.len());
    assert!(type1 >= 4, "expected EncryptionType 1 files, got {type1}");
    assert!(type2 >= 90, "expected EncryptionType 2 files, got {type2}");
    let _ = type0;
    assert!(components > 4000, "too few components parsed: {components}");
    assert!(wires > 4000, "too few wires parsed: {wires}");
}

#[test]
fn decode_course_labs() {
    let root = repo_root();
    let labs_dir = root.join("labs_for_tests");
    if !labs_dir.is_dir() {
        eprintln!("skipping: {} not found", labs_dir.display());
        return;
    }
    let mut files = Vec::new();
    collect_ewb(&labs_dir, &mut files);
    assert!(!files.is_empty());
    for f in &files {
        let imp = import_file(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        assert!(imp.document_roundtrip_exact, "{}", f.display());
        if imp.decoded.header.encryption_type == 2 {
            assert_eq!(imp.decoded.checksum_valid, Some(true), "{}", f.display());
        }
        let sch = &imp.schematic;
        // Every wire with segments must produce a drawable polyline.
        for (i, w) in sch.wires.iter().enumerate() {
            if w.segments.is_some() {
                let pts = sch.wire_points(w);
                assert!(pts.len() >= 2, "{}: wire {i} has no points", f.display());
            }
        }
    }
}

#[test]
fn encryption_type_1_decodes() {
    let root = repo_root();
    let f = root.join("EWB512/CIRCUITS/555VAR.EWB");
    if !f.is_file() {
        return;
    }
    let raw = std::fs::read(&f).unwrap();
    let dec = decode(&raw).unwrap();
    assert_eq!(dec.header.encryption_type, 1);
    let text = dec.text();
    // EncryptionType 1 files in the EWB512 corpus use the older `Project` root.
    assert!(text.starts_with("Project"), "unexpected body: {:?}", &text[..40.min(text.len())]);
}

#[test]
fn encode_decode_roundtrip_type_2_and_0() {
    let root = repo_root();
    let f = root.join("EWB512/Лаба2.ewb");
    if !f.is_file() {
        return;
    }
    let imp = import_file(&f).unwrap();
    let doc_bytes = imp.decoded.document.clone();

    for enc_type in [2u8, 0u8] {
        let header = Header::canonical("ElectricCraft roundtrip test", enc_type);
        let encoded = encode_document(&doc_bytes, &header, enc_type).unwrap();
        let dec = decode(&encoded).unwrap();
        assert_eq!(dec.header.encryption_type, enc_type);
        assert_eq!(dec.header.description, "ElectricCraft roundtrip test");
        assert_eq!(dec.document, doc_bytes);
        if enc_type == 2 {
            assert_eq!(dec.checksum_valid, Some(true));
        }
    }

    // Preserve the original header (including a Latin-1 description) when re-encoding.
    let header = imp.decoded.header.with_encryption_type(2);
    let encoded = encode_document(&doc_bytes, &header, 2).unwrap();
    let imp2 = import_bytes(&encoded, "laba2").unwrap();
    assert_eq!(imp2.decoded.document, doc_bytes);
    assert_eq!(imp2.schematic.components.len(), imp.schematic.components.len());
    assert_eq!(imp2.schematic.wires.len(), imp.schematic.wires.len());
    assert!(imp2.document_roundtrip_exact);
}

#[test]
fn schematic_geometry_and_nets() {
    let root = repo_root();
    let f = root.join("EWB512/CIRCUITS/555-1.ewb");
    if !f.is_file() {
        return;
    }
    let imp = import_file(&f).unwrap();
    let sch = &imp.schematic;
    assert!(sch.components.len() > 20);
    assert_eq!(sch.wires.len(), 20);

    // Element 5 is ground at (2238, 549), pin 0 = (2238, 569).
    let g = &sch.components[5];
    assert!(matches!(g.kind, ElementKind::Builtin(8)));
    assert_eq!(g.pin_position(0), Some(ec_core::Point::new(2238, 569)));

    // First wire goes from that ground up to battery pin 1 at (2238, 729).
    let w = &sch.wires[0];
    assert_eq!((w.from.element, w.from.pin, w.to.element, w.to.pin), (5, 0, 8, 1));
    let pts = sch.wire_points(w);
    assert_eq!(pts.first(), Some(&ec_core::Point::new(2238, 569)));
    assert_eq!(pts.last(), Some(&ec_core::Point::new(2238, 729)));

    // R1 = 3.3 kΩ, C1 = 0.01 µF, V1 = 5 V as displayed by EWB.
    let r1 = sch.components.iter().find(|c| c.ref_id == "R1").unwrap();
    assert_eq!(r1.value_label().as_deref(), Some("3.3 kΩ"));
    let c1 = sch.components.iter().find(|c| c.ref_id == "C1").unwrap();
    assert_eq!(c1.value_label().as_deref(), Some("0.01 µF"));
    let v1 = sch.components.iter().find(|c| c.ref_id == "V1").unwrap();
    assert_eq!(v1.value_label().as_deref(), Some("5 V"));

    // Nets are built and every pin appears in at most one net.
    let nets = sch.nets();
    assert!(!nets.is_empty());
    let mut seen = std::collections::HashSet::new();
    for n in &nets {
        for ep in &n.pins {
            assert!(seen.insert(*ep), "pin {ep:?} appears in two nets");
        }
    }
}
