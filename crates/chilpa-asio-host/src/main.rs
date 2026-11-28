//! The ASIO host process. Chilpa starts one per stream, built for the width
//! of the driver it holds, and talks to it over standard input and output.

#[cfg(windows)]
mod host;

fn main() {
    #[cfg(windows)]
    std::process::exit(host::run());
    #[cfg(not(windows))]
    {
        eprintln!("chilpa-asio-host holds Windows ASIO drivers and runs on Windows only");
        std::process::exit(2);
    }
}
