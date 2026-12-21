use w04_day023_layer_composition::layers::{
    run_layer_order_experiment, run_type_erasure_and_clone_boundary,
};

#[test]
fn service_builder_builds_inside_out_and_calls_outside_in() {
    let (res, log) = run_layer_order_experiment();
    assert_eq!(res, "[L1->[L2->[L3->L3(L2(L1(payload)))]]]");
    assert_eq!(
        log,
        vec![
            "build:L3",
            "build:L2",
            "build:L1",
            "ready:L1",
            "ready:L2",
            "ready:L3",
            "ready:core",
            "req:L1",
            "req:L2",
            "req:L3",
            "core:call",
            "res:L3",
            "res:L2",
            "res:L1",
        ]
    );
}

#[test]
fn box_clone_service_unifies_heterogeneous_stacks_and_clone_resets_readiness() {
    let (boxed, clone_err, nc_res) = run_type_erasure_and_clone_boundary();
    assert_eq!(boxed.len(), 2);
    assert_eq!(boxed[0], "[A->A(x)]");
    assert_eq!(boxed[1], "[B1->[B2->B2(B1(x))]]");
    assert!(clone_err.is_err());
    assert_eq!(nc_res, "[NC->non-clone:NC(ok)]");
}
