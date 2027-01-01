mod common;

#[path = "integration/full_control.rs"]
mod full_control;
#[path = "integration/hostile.rs"]
mod hostile;
#[cfg(target_os = "linux")]
#[path = "integration/real_hands.rs"]
mod real_hands;
#[path = "integration/real_screen.rs"]
mod real_screen;
#[cfg(target_os = "linux")]
#[path = "integration/real_sizes.rs"]
mod real_sizes;
#[path = "integration/two_computers.rs"]
mod two_computers;
