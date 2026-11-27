//! spotagui: the native egui frontend. The main thread runs the window; the engine runs on a
//! background thread (see `spotatui::run_spotagui`). Requires the `spotagui` cargo feature.

fn main() -> anyhow::Result<()> {
  if std::env::args().any(|arg| arg == "--version" || arg == "-V") {
    println!("spotagui {}", env!("CARGO_PKG_VERSION"));
    return Ok(());
  }
  spotatui::run_spotagui()
}
