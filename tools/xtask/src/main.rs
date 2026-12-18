fn main() {
    let code = xtask::cli::run_from_args(std::env::args_os());
    std::process::exit(code.as_i32());
}
