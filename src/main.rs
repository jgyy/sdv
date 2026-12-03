//! The `sdvbot` program: reads its command line and runs [`sdvbot::cli::main`].

#![deny(warnings)]
#![deny(missing_docs)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::missing_docs_in_private_items)]

/// Runs the command line and exits with its code.
fn main() {
    // Output cut short by `| head` ends the program quietly.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    std::process::exit(sdvbot::cli::main(std::env::args().skip(1).collect()));
}
