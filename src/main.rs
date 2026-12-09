fn main() {
    if let Err(e) = ichos::standalone::run::<hydraulis::Hydraulis>() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
