//! Dev-only: renders the dashboard to a PPM using Slint's software renderer so the UI can be
//! checked without a display.  `cargo run --example preview -- <page 0|1|2> out.ppm`
#[path = "../src/gfx.rs"]
mod gfx;
#[path = "../src/theme.rs"]
mod theme;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PlatformError, Rgb8Pixel};
use std::rc::Rc;

slint::include_modules!();

struct P(Rc<MinimalSoftwareWindow>);
impl Platform for P {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let page: i32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let out = args.get(2).cloned().unwrap_or_else(|| "preview.ppm".into());
    let ready = args.get(3).map(|s| s != "missing").unwrap_or(true);
    let dark = args.get(4).map(|s| s != "light").unwrap_or(true);
    let accent: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(0);

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(P(window.clone()))).unwrap();
    let (w, h) = (1200u32, 700u32);
    window.set_size(slint::PhysicalSize::new(w, h));

    let ui = MainWindow::new().unwrap();
    theme::apply(&ui, dark, accent);
    ui.set_page(page);
    ui.set_app_version("1.0.0".into());
    ui.set_user_name("CodeXR".into());
    ui.set_user_initial("C".into());
    ui.set_greeting("Good afternoon, CodeXR".into());
    ui.set_subtitle("Saturday, November 28  ·  everything is in place".into());
    ui.set_date_day("28".into());
    ui.set_date_weekday("Saturday".into());
    ui.set_date_month_year("November 2026".into());
    ui.set_roblox_ok(ready);
    ui.set_roblox_detail("Detected  ·  C:\\Users\\CodeXR\\AppData\\Local\\Roblox\\Versions\\version-abc\\RobloxPlayerBeta.exe".into());
    ui.set_lunar_ok(ready);
    ui.set_lunar_detail("C:\\Program Files\\HyperShade\\assets\\Original\\HyperShade.exe".into());
    ui.set_reshade_ok(false);
    ui.set_reshade_detail("Not downloaded yet".into());
    ui.set_target_detail("No application selected".into());
    ui.set_reshade_version("6.8.0".into());
    ui.set_launch_ready(ready);
    let pct = if ready { 67 } else { 0 };
    ui.set_ready_pct(pct);
    ui.set_ring_image(gfx::ring(pct as f32 / 100.0, 352));
    ui.set_ram_text("14.2 MB".into());
    ui.set_spark_image(gfx::sparkline(&[13.0, 13.4, 13.2, 14.0, 14.8, 14.1, 14.6, 14.2, 15.0, 14.2], 240, 68));
    ui.set_status_text(if page == 0 { "Roblox + HyperShade launched".into() } else { "".into() });
    ui.set_install_status("Ready.".into());
    let names: Vec<slint::SharedString> = args.get(6).map(|s| s.split(',').map(|x| x.into()).collect()).unwrap_or_else(|| vec!["Lunarshade".into()]);
    ui.set_backend_names(slint::ModelRc::new(slint::VecModel::from(names)));
    ui.set_backend_current("Lunarshade".into());
    ui.set_backend_open(args.get(7).map(|s| s == "open").unwrap_or(false));
    ui.show().unwrap();

    slint::platform::update_timers_and_animations();
    let mut buf = vec![Rgb8Pixel::default(); (w * h) as usize];
    window.draw_if_needed(|r| {
        r.render(&mut buf, w as usize);
    });
    let mut data = format!("P6\n{} {}\n255\n", w, h).into_bytes();
    for p in &buf {
        data.extend_from_slice(&[p.r, p.g, p.b]);
    }
    std::fs::write(out, data).unwrap();
}
