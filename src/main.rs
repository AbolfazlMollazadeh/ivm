use clap::Parser;

fn main() -> std::process::ExitCode {
    let cli = ivm::cli::Cli::parse();
    std::process::ExitCode::from(ivm::cli::main_with(cli))
}
