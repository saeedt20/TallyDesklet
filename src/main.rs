fn main() -> std::process::ExitCode {
    let args = std::env::args_os()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    std::process::ExitCode::from(tallydesklet::app::run(args))
}
