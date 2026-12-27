fn main() -> std::process::ExitCode {
    match chilpa_cover_film::play() {
        Some(()) => std::process::ExitCode::SUCCESS,
        None => std::process::ExitCode::FAILURE,
    }
}
