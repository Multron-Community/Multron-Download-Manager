#[path = "../../src/cli.rs"]
mod cli;
#[path = "../../src/own_exe.rs"]
mod own_exe;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut rest = args[1..].to_vec();
    if !cli::is_invocation(&args) && rest.first().is_some_and(|a| cli::link_kind(a).is_some()) {
        rest.insert(0, "add".into());
    }
    std::process::exit(cli::run(&rest));
}
