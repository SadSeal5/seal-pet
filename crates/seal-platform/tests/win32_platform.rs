use seal_platform::{ambient_snapshot, work_area, SingleInstance};

#[test]
fn work_area_has_positive_dimensions() {
    let wa = work_area();
    assert!(wa.width > 0);
    assert!(wa.height > 0);
}

#[test]
fn ambient_snapshot_returns_valid_ranges() {
    let snap = ambient_snapshot();
    assert!(snap.idle.is_finite() && snap.idle >= 0.0);
    assert!(snap.hour < 24);
}

#[test]
fn single_instance_prevents_second_acquire_until_dropped() {
    let name = format!("Local\\FokTestMutex_{}", std::process::id());
    let first = SingleInstance::acquire(&name).expect("first acquire succeeds");
    assert!(SingleInstance::acquire(&name).is_none());
    drop(first);
    let reacquired = SingleInstance::acquire(&name);
    assert!(reacquired.is_some());
}
