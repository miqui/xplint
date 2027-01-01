//! Performance tests: linting time must grow in line with the input, not faster.
//!
//! The workload is `examples/clean/aws/platform.yaml`, scaled up in different
//! directions. Comparing two sizes on the same machine makes the result independent
//! of how fast that machine is. To see the timings of an optimized build:
//!
//! ```text
//! cargo test --release --test performance -- --nocapture
//! ```

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use xplint::loader::load_tree;
use xplint::rules::Engine;
use xplint::run::{lint_corpus, render_text};

const EXAMPLE: &str = "examples/clean/aws/platform.yaml";

/// Copies of the example in the smaller workload.
const SIZE: usize = 2;
/// The larger workload is this many times the smaller one.
const FACTOR: usize = 4;
/// Allowed growth in time. Linear growth is 4 and quadratic growth 16.
const MAX_GROWTH: f64 = 5.0;
/// Growth above the limit counts only if it shows this many times in a row, so that
/// a busy machine does not fail the test.
const ATTEMPTS: usize = 3;
/// Time allowed for the example itself, far above what even a debug build needs.
const BUDGET: Duration = Duration::from_secs(1);
/// The fastest of this many runs counts, which filters out other load on the machine.
const RUNS: usize = 3;

/// What the command does with `path`: load, lint (with inline ignores) and render.
/// Returns the number of findings and the time taken.
fn lint(path: &Path) -> (usize, Duration) {
    let start = Instant::now();
    let corpus = load_tree(path).unwrap();
    let findings = lint_corpus(Engine::with_core(), None, &corpus).unwrap();
    std::hint::black_box(render_text(&findings));
    (findings.len(), start.elapsed())
}

/// The fastest times for two files. Runs alternate, so that a pause of the machine
/// does not slow down only one of them.
fn fastest(small: &Path, large: &Path) -> (Duration, Duration) {
    (0..RUNS)
        .map(|_| (lint(small).1, lint(large).1))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
        .unwrap()
}

/// One Composition with the example's pipeline steps repeated `n` times.
fn long_pipeline(example: &str, n: usize) -> String {
    let (head, steps) = example.split_once("  pipeline:\n").unwrap();
    let steps: String = (0..n)
        .map(|i| steps.replace("- step: ", &format!("- step: copy{i}-")))
        .collect();
    format!("{head}  pipeline:\n{steps}")
}

/// `n` platforms, each with its own XRD and Composition, in one file.
fn many_platforms(example: &str, n: usize) -> String {
    let copies: Vec<String> = (0..n)
        .map(|i| {
            example
                .replace("XPlatform", &format!("XPlatform{i}"))
                .replace("xplatforms", &format!("xplatform{i}s"))
                .replace("name: aws-platform", &format!("name: aws-platform-{i}"))
        })
        .collect();
    copies.join("---\n")
}

/// Misspell every `spec` path read from the composite, so that there is much to report.
fn with_typos(text: &str) -> String {
    text.replace("fromFieldPath: spec.", "fromFieldPath: specs.")
}

/// The same with every finding suppressed in its document's header.
fn with_ignored_typos(text: &str) -> String {
    with_typos(text).replace("---\n", "---\n# xplint-ignore: patch-path-not-in-xrd\n")
}

// One test, because tests in the same binary run in parallel and would disturb
// each other's timings.
#[test]
fn linting_time_grows_in_line_with_the_input() {
    let example_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(EXAMPLE);
    let example = std::fs::read_to_string(&example_path).unwrap();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("performance");
    std::fs::create_dir_all(&dir).unwrap();

    let findings = lint(&example_path).0;
    let time = (0..RUNS).map(|_| lint(&example_path).1).min().unwrap();
    println!("{:<28} {:>8.1?}", "the example", time);
    assert_eq!(findings, 0);
    assert!(time < BUDGET, "the example took {time:?}");

    let typos = with_typos(&example)
        .matches("fromFieldPath: specs.")
        .count();
    assert!(typos > 10, "the example no longer has enough to misspell");

    type Workload<'a> = (&'a str, &'a dyn Fn(usize) -> String, usize);
    let workloads: [Workload; 4] = [
        // name, text for a size, findings per unit of size
        ("long pipeline", &|n| long_pipeline(&example, n), 0),
        ("many platforms", &|n| many_platforms(&example, n), 0),
        (
            "many findings",
            &|n| with_typos(&long_pipeline(&example, n)),
            typos,
        ),
        (
            "many ignored findings",
            &|n| with_ignored_typos(&many_platforms(&example, n)),
            0,
        ),
    ];
    let mut too_slow = Vec::new();
    for (name, text, findings_per_unit) in workloads {
        let [small, large] = [SIZE, SIZE * FACTOR].map(|n| {
            let file = dir.join(format!("{}-{n}.yaml", name.replace(' ', "-")));
            std::fs::write(&file, text(n)).unwrap();
            // The rules must really have seen all of it.
            assert_eq!(lint(&file).0, findings_per_unit * n, "{name}, size {n}");
            file
        });
        let mut line = String::new();
        let grows_too_fast = (0..ATTEMPTS).all(|_| {
            let (a, b) = fastest(&small, &large);
            let growth = b.as_secs_f64() / a.as_secs_f64();
            line = format!("{name:<28} {a:>8.1?} -> {b:>8.1?}  x{growth:.1}");
            println!("{line}");
            growth > MAX_GROWTH
        });
        if grows_too_fast {
            too_slow.push(line);
        }
    }
    assert!(
        too_slow.is_empty(),
        "{FACTOR} times the input may take at most {MAX_GROWTH} times as long:\n{}",
        too_slow.join("\n")
    );
}
