#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod firewall;
#[cfg(windows)]
mod front;
#[cfg(windows)]
mod house;
#[cfg(windows)]
mod service;
#[cfg(windows)]
mod sessions;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    use omniget_link::fullcontrol::order;
    win::only_system_libraries();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some(order::RUN) => service::start(),
        Some(order::DESK) => args.get(1).map_or(1, |pipe| front::serve(pipe)),
        Some(order::INSTALL) => setup::install(&args[1..]),
        Some(order::REMOVE) => setup::remove(),
        _ => 1,
    };
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("omniget-fullcontrol works on Windows");
    std::process::exit(1);
}
