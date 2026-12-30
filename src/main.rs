use std::process;

fn main() {
    let code = tasks_cli::presentation::cli::run_from_env();
    process::exit(code);
}
