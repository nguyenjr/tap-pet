#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("Unhandled panic: {info}");
        default_hook(info);
    }));

    tap_pet_lib::run();
}
