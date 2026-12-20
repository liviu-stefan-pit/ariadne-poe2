use build_codec::{
    Allocation, AttributeOverrides,
    build_file::{Build, WeaponSetScheme},
    idmap::IdMap,
    pob::{PobBuild, PobSpec},
    tree_url::TreeUrlV6,
};

fn real_idmap() -> Option<IdMap> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/upstream/poe2-skilltree-export/data.json"
    );
    let main = "C:/prod/Projects/POE-2-Planner/data/upstream/poe2-skilltree-export/data.json";
    let json = std::fs::read_to_string(p)
        .or_else(|_| std::fs::read_to_string(main))
        .ok()?;
    Some(IdMap::from_data_json(&json).unwrap())
}

#[test]
fn pob_code_roundtrip_keeps_xml_and_passives() {
    let spec = PobSpec {
        title: Some("Main".into()),
        class_id: 3,
        ascend_class_id: 1,
        nodes: vec![101, 202, 303],
        weapon_sets: [vec![404], vec![], vec![505]],
        attributes: AttributeOverrides {
            strength: vec![101],
            dexterity: vec![],
            intelligence: vec![202],
        },
        ..Default::default()
    };
    let b = PobBuild::from_spec(spec.clone());
    let code = b.to_code().unwrap();
    assert!(!code.contains('+') && !code.contains('/'));
    let back = PobBuild::from_code(&format!("{code}\n")).unwrap();
    assert_eq!(back.xml, b.xml);
    assert_eq!(back.active().unwrap().nodes, spec.nodes);
    assert_eq!(back.active().unwrap().weapon_sets, spec.weapon_sets);
    assert_eq!(back.active().unwrap().attributes, spec.attributes);
}

#[test]
fn tree_url_v6_roundtrip() {
    let u = TreeUrlV6 {
        class_id: 2,
        ascend_class_id: 1,
        secondary_ascend_class_id: 0,
        nodes: vec![10, 500, 65535],
        cluster_nodes: vec![],
        masteries: vec![(7, 9)],
    };
    assert_eq!(TreeUrlV6::decode(&u.encode_url().unwrap()).unwrap(), u);
}

#[test]
fn build_file_roundtrip_with_real_ids() {
    let Some(ids) = real_idmap() else {
        return eprintln!("skipped: GGG data.json not present");
    };
    assert!(ids.len() > 1000);
    let h = ids
        .hash("strength89")
        .or_else(|| ids.hash("AscendancyDruid1Small7"))
        .expect("known id");
    let other = ids.hash("AscendancyDruid1Small7").unwrap();
    let alloc = Allocation {
        global: vec![h],
        weapon_sets: [vec![other], vec![], vec![]],
        attributes: AttributeOverrides {
            strength: vec![h],
            ..Default::default()
        },
    };
    let mut b = Build {
        name: "t".into(),
        ascendancy: ids.ascendancy_id(0, 0).map(Into::into),
        ..Default::default()
    };
    for scheme in [WeaponSetScheme::PobAllocMode, WeaponSetScheme::GggZeroBased] {
        assert!(b.set_passives(&alloc, &ids, scheme).is_empty());
        let parsed = Build::from_json(&b.to_json().unwrap()).unwrap();
        assert_eq!(parsed, b);
        let (back, unknown) = parsed.allocation(&ids, scheme);
        assert!(unknown.is_empty());
        assert_eq!(back, alloc);
    }
}
