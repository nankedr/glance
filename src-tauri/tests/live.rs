// Explicit opt-in only. No platform traffic during normal test runs.
use glance::{Glance, Http};
use std::path::Path;
#[test]
#[ignore]
fn public_channels_and_repository() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let http = Http::new()?;
    let mut failures = 0;
    for url in [
        "https://www.youtube.com/channel/UC_x5XG1OV2P6uZZ5FSM9Ttw",
        "https://www.youtube.com/@GoogleDevelopers",
        "https://github.com/tauri-apps/tauri",
    ] {
        match app.preview(url, &http) {
            Ok(s) => println!("{url} -> {} {}", s.id, s.name),
            Err(e) => {
                failures += 1;
                eprintln!("{url} -> {e:#}");
            }
        }
    }
    anyhow::ensure!(failures == 0, "{failures} 个公开来源解析失败");
    Ok(())
}
