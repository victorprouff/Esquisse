use clap::Parser;

fn main() -> std::process::ExitCode {
    let cli = esquisse::cli::Cli::parse();
    match esquisse::cli::run(cli) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Erreur : {err:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
