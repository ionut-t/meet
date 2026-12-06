mod cli;
mod dismissed;
mod meeting;
mod paths;
mod status;
mod store;

use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            for line in err.to_string().lines() {
                eprintln!("meet: {line}");
            }
            ExitCode::FAILURE
        }
    }
}
