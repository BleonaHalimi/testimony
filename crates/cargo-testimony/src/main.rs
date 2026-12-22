//! `cargo testimony build` and `cargo testimony check`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let outcome = cargo_testimony::run(std::env::args().skip(1));
    if !outcome.output.is_empty() {
        if outcome.code == 0 {
            print!("{}", outcome.output);
        } else {
            eprint!("{}", outcome.output);
        }
    }
    ExitCode::from(outcome.code)
}
