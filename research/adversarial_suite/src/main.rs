use upigz_adversarial_suite::suite::{self, Outcome};
use upigz_adversarial_suite::zcat_probe;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("run");
    match cmd {
        "run" => {
            let results = suite::run_all();
            let (mut pass, mut fail, mut panic, mut gap) = (0usize, 0usize, 0usize, 0usize);
            for r in &results {
                match r.outcome {
                    Outcome::Pass => pass += 1,
                    Outcome::Fail => fail += 1,
                    Outcome::Panic => panic += 1,
                    Outcome::KnownGap => gap += 1,
                }
            }
            println!(
                "SUMMARY total={} pass={} fail={} panic={} known_gap={}",
                results.len(),
                pass,
                fail,
                panic,
                gap
            );
            println!("id\tcategory\ttarget\toutcome\tdetail");
            for r in &results {
                println!(
                    "{}\t{}\t{}\t{}\t{}",
                    r.id,
                    r.category,
                    r.target,
                    r.outcome.as_str(),
                    r.detail
                );
            }
        }
        "zcat-probe" => {
            let path = &args[2];
            let variant = &args[3];
            zcat_probe::run_zcat_variant(path, variant, true);
        }
        "par-probe" => {
            let path = &args[2];
            let arm = &args[3];
            let chunk_kib: usize = args.get(4).map_or(1024, |s| s.parse().unwrap());
            zcat_probe::run_par_probe(path, arm, chunk_kib);
        }
        other => {
            eprintln!("usage: upigz-adversarial-suite [run | zcat-probe <file.gz> <variant> | par-probe <file.gz> <arm> [chunk_kib]]");
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
