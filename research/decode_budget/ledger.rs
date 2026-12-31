// Compile in a temporary copy of resource_model/src via the helper in this directory.
// Use only data-dependent counts from the old model. Its schedule and storage caps
// predate the published 0.1.4 pipeline.
fn exact_ledger() {
    let args: Vec<_> = std::env::args().collect();
    let gz = fs::read(&args[1]).unwrap();
    let reference = fs::read(&args[2]).unwrap();
    let (r, out) = analyze_published_0_1_0(&gz, 20, None, true).unwrap();
    assert_eq!(out.len(), reference.len());
    assert!(out == reference);
    println!("{}", to_json("exact", "ledger", &r));
}
