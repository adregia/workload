//! The `workload` command-line tool.

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => println!("workload {}", workload::VERSION),
        _ => {
            eprintln!("usage: workload --version");
            std::process::exit(2);
        }
    }
}
