//! Sessions and automation of 1.0.4-Beta must keep working: every parameter it had is still at
//! the same index, with the same id, name and default, and a range at least as wide.

#[test]
fn every_parameter_of_1_0_4_is_where_it_was() {
    let old: Vec<Vec<&str>> = include_str!("params-1.0.4.tsv").lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(old.len(), 1981);
    let now = openlimiter::INFO.params;
    assert!(now.len() >= old.len());
    for (i, o) in old.iter().enumerate() {
        let p = &now[i];
        let num = |s: &str| s.parse::<f32>().unwrap();
        assert_eq!(p.id, o[0], "id at index {i}");
        assert_eq!(p.name, o[1], "name of {}", p.id);
        assert!(p.min <= num(o[2]) && p.max >= num(o[3]), "range of {} was {}..{}, is {}..{}", p.id, o[2], o[3], p.min, p.max);
        assert_eq!(p.default, num(o[4]), "default of {}", p.id);
    }
}

#[test]
fn every_parameter_id_fits_aax_31_chars() {
    let mut seen = std::collections::HashSet::new();
    for p in openlimiter::INFO.params {
        assert!(p.id.len() <= 31, "AAX truncates parameter id > 31 bytes: {} ({})", p.id, p.id.len());
        assert!(seen.insert(p.id), "duplicate parameter id: {}", p.id);
    }
}

#[test]
fn plugin_prepares_within_512kb_thread_stack() {
    use openplugin::prelude::Plugin;
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let mut p = openlimiter::OpenLimiter::default();
            p.prepare(48_000.0, 512, 2);
        })
        .unwrap()
        .join()
        .unwrap();
}
