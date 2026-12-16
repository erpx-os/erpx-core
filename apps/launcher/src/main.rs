#[cfg(all(feature = "blitz", target_arch = "wasm32"))]
fn main() {
    let font = include_bytes!("../../../public/fonts/NotoSansThai.ttf");
    let config = dioxus::native::Config::default()
        .with_font_ctx(dioxus::native::build_single_font_ctx(font));
    dioxus::native::launch_cfg(erpx_ui::FoundationScreen, vec![], vec![Box::new(config)]);
}

#[cfg(all(feature = "blitz", not(target_arch = "wasm32")))]
fn main() {
    let window = dioxus::native::WindowAttributes::default()
        .with_title("ERPX · My inbox")
        .with_surface_size(dioxus::native::LogicalSize::new(1180.0, 840.0));
    let config = dioxus::native::Config::default().with_window_attributes(window);
    dioxus::native::launch_cfg(erpx_ui::FoundationScreen, vec![], vec![Box::new(config)]);
}

#[cfg(not(feature = "blitz"))]
fn main() {
    dioxus::launch(erpx_ui::FoundationScreen);
}
