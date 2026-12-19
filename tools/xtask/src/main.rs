fn main() {
    xtask::process::install_signal_handlers();
    let code = xtask::cli::run_from_args(std::env::args_os());
    if let Some(sig) = xtask::process::interrupted_signal() {
        std::process::exit(128 + sig);
    }
    std::process::exit(code.as_i32());
}
