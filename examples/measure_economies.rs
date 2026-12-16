//! End-to-end economy measurements on Linux.
//! Run with: cargo run --release --example measure_economies
//! Each CSV row comes from a fresh child process so VmHWM belongs to one case.
mod economias;

use economias::Economy;
use motor_gestion::RunOptions;
use std::error::Error;
use std::hint::black_box;
use std::process::Command;
use std::time::Instant;

const STEPS: u64 = 12;
const SAMPLES: usize = 21;

fn percentile(sorted: &[f64], percent: usize) -> f64 {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

fn peak_rss_kib() -> Result<u64, Box<dyn Error>> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let line = status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .ok_or("VmHWM missing from /proc/self/status")?;
    let mut fields = line.split_whitespace();
    let _label = fields.next();
    let kib = fields.next().ok_or("VmHWM has no value")?.parse()?;
    if fields.next() != Some("kB") {
        return Err("VmHWM has unexpected units".into());
    }
    Ok(kib)
}

fn measure(economy: Economy, name: &str, lines: usize, trace: bool) -> Result<(), Box<dyn Error>> {
    let orders = economy.orders();
    let options = RunOptions {
        trace,
        workers: 1,
        ..Default::default()
    };
    let mut build_ms = Vec::with_capacity(SAMPLES);
    let mut step_ms = Vec::with_capacity(SAMPLES);
    let mut final_report = None;

    // The first complete build and run warms the same paths used by all 21 samples.
    for sample in 0..=SAMPLES {
        let start = Instant::now();
        let (world, catalog) = black_box(economy.build(lines)?);
        let built_ms = start.elapsed().as_secs_f64() * 1_000.0;

        let start = Instant::now();
        let report = black_box(world.run(STEPS, black_box(&orders), options)?);
        let run_ms_per_step = start.elapsed().as_secs_f64() * 1_000.0 / STEPS as f64;

        if sample > 0 {
            build_ms.push(built_ms);
            step_ms.push(run_ms_per_step);
        }
        if sample == SAMPLES {
            final_report = Some((report, catalog));
        }
    }

    // Read the high-water mark before serialization allocates its output buffer.
    let peak_kib = peak_rss_kib()?;
    let (report, catalog) = final_report.ok_or("no final report")?;
    let events = report.events.len();
    let instances = report.world.instances().len();
    assert_eq!(instances, lines * 3);
    assert_eq!(events, if trace { instances * STEPS as usize } else { 0 });
    let (suffix, expected) = match economy {
        Economy::Industry => (".piezas", 6),
        Economy::Agriculture => (".ingresos", 25),
    };
    let output: u64 = report
        .world
        .state()
        .stocks()
        .filter(|(id, _)| id.ends_with(suffix))
        .map(|(_, n)| n)
        .sum();
    assert_eq!(output, lines as u64 * expected);
    let snapshot_bytes = catalog.save(&report.world)?.len();
    build_ms.sort_by(f64::total_cmp);
    step_ms.sort_by(f64::total_cmp);
    println!(
        "{name},{lines},{},{STEPS},{SAMPLES},{trace},{:.4},{:.4},{:.4},{:.4},{peak_kib},{events},{snapshot_bytes}",
        instances,
        build_ms[SAMPLES / 2],
        percentile(&build_ms, 95),
        step_ms[SAMPLES / 2],
        percentile(&step_ms, 95),
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().collect::<Vec<_>>();
    if args.len() == 5 && args[1] == "--case" {
        let economy = match args[2].as_str() {
            "industry" => Economy::Industry,
            "agriculture" => Economy::Agriculture,
            _ => return Err("unknown economy".into()),
        };
        let lines = args[3].parse::<usize>()?;
        if !(1..=3334).contains(&lines) {
            return Err("use 1 to 3334 lines".into());
        }
        let trace = args[4].parse::<bool>()?;
        return measure(economy, &args[2], lines, trace);
    }
    if args.len() != 1 {
        return Err(
            "usage: measure_economies [--case industry|agriculture LINES true|false]".into(),
        );
    }

    println!(
        "economy,lines,instances,steps,samples,trace,build_median_ms,build_p95_ms,step_median_ms,step_p95_ms,peak_rss_kib,events,snapshot_bytes"
    );
    let exe = std::env::current_exe()?;
    for name in ["industry", "agriculture"] {
        for lines in [100, 3334] {
            for trace in [false, true] {
                let output = Command::new(&exe)
                    .args(["--case", name, &lines.to_string(), &trace.to_string()])
                    .output()?;
                if !output.status.success() {
                    return Err(format!(
                        "{name}/{lines}/{trace} failed: {}",
                        String::from_utf8_lossy(&output.stderr)
                    )
                    .into());
                }
                print!("{}", String::from_utf8(output.stdout)?);
            }
        }
    }
    Ok(())
}
