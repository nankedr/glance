use anyhow::{ensure, Result};
use glance::{Glance, Http, Source};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::{
    tray::{MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_positioner::{Position, WindowExt};

struct Desktop {
    core: Glance,
    http: Http,
    dialog: AtomicBool,
}
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
fn changed(app: &AppHandle) {
    let core = &app.state::<Desktop>().core;
    if let (Some(tray), Ok(n)) = (app.tray_by_id("glance"), core.count()) {
        let title = match n {
            0 => String::new(),
            1..=99 => n.to_string(),
            _ => "99+".into(),
        };
        let _ = tray.set_title(Some(title));
    }
    let _ = app.emit("changed", ());
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Action {
    Status,
    YoutubeKey {
        key: Option<String>,
    },
    UnreadOnly {
        enabled: bool,
    },
    List {
        platform: String,
        unread: bool,
        offset: u32,
    },
    Preview {
        url: String,
    },
    Add {
        source: Source,
        events: Vec<String>,
    },
    Change {
        id: String,
        events: Option<Vec<String>>,
    },
    Intervals {
        github: u32,
        youtube: u32,
    },
    Backfill {
        id: String,
        days: u32,
    },
    Refresh {
        id: Option<String>,
    },
    Mark {
        id: i64,
        read: bool,
    },
    All {
        platform: String,
    },
    Open {
        id: i64,
        commit: bool,
    },
    Login {
        enabled: bool,
    },
    Import,
    Export,
    Hide,
    Quit,
}
#[tauri::command]
async fn run(app: AppHandle, action: Action) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || dispatch(app, action).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}
fn dispatch(app: AppHandle, action: Action) -> Result<Value> {
    let state = app.state::<Desktop>();
    let core = &state.core;
    let window = app.get_webview_window("main").unwrap();
    let mut output = Value::Null;
    match action {
        Action::Status => {
            return Ok(
                json!({"youtubeKey":state.http.youtube_status(),"sources":core.status(now())?,"preferences":core.export()?["preferences"],"login":app.autolaunch().is_enabled().unwrap_or(false),"count":core.count()?}),
            )
        }
        Action::YoutubeKey { key } => {
            state.http.set_youtube_key(key)?;
            core.schedule_youtube()?;
        }
        Action::UnreadOnly { enabled } => core.set_unread_only(enabled)?,
        Action::List {
            platform,
            unread,
            offset,
        } => return Ok(json!(core.list(&platform, unread, offset, 100)?)),
        Action::Preview { url } => return Ok(json!(core.preview(&url, &state.http)?)),
        Action::Add { source, events } => core.add(&source, &events)?,
        Action::Change { id, events } => core.change(&id, events)?,
        Action::Intervals { github, youtube } => core.intervals(github, youtube)?,
        Action::Mark { id, read } => core.mark(id, read, now())?,
        Action::All { platform } => core.all_read(&platform, now())?,
        Action::Open { id, commit } => core.open(id, commit, now(), |url| {
            ensure!(
                std::process::Command::new("/usr/bin/open")
                    .arg(url)
                    .status()?
                    .success(),
                "打开失败"
            );
            Ok(())
        })?,
        Action::Backfill { id, days } => {
            let (added, warning) = core.backfill(&id, days, &state.http)?;
            output = json!({"added":added,"warning":warning});
        }
        Action::Refresh { id } => {
            let mut errors = vec![];
            for s in core.status(now())? {
                if id.as_ref().is_none_or(|x| x == &s.source.id) {
                    if let Err(e) = core.refresh(&s.source.id, now(), &state.http, true) {
                        errors.push(format!("{} · {e}", s.source.name));
                    }
                    changed(&app);
                }
            }
            output = json!(errors);
        }
        Action::Login { enabled } => {
            if enabled {
                app.autolaunch().enable()?
            } else {
                app.autolaunch().disable()?
            }
        }
        Action::Import | Action::Export => {
            let export = matches!(action, Action::Export);
            state.dialog.store(true, Ordering::SeqCst);
            let picker = rfd::FileDialog::new().add_filter("JSON", &["json"]);
            let file = if export {
                picker.set_file_name("Glance.json").save_file()
            } else {
                picker.pick_file()
            };
            let _ = window.set_focus();
            state.dialog.store(false, Ordering::SeqCst);
            if let Some(path) = file {
                if export {
                    fs::write(path, serde_json::to_vec_pretty(&core.export()?)?)?;
                    output = json!(["已导出配置"]);
                } else {
                    output =
                        json!(core.import(serde_json::from_slice(&fs::read(path)?)?, &state.http)?);
                }
            }
        }
        Action::Hide => return Ok(json!(window.hide()?)),
        Action::Quit => app.exit(0),
    }
    changed(&app);
    Ok(output)
}
fn scheduler(app: AppHandle, prefix: &'static str) {
    tauri::async_runtime::spawn(async move {
        let mut cleaned = 0;
        loop {
            let handle = app.clone();
            let cleanup = prefix == "yt:" && now() - cleaned >= 3600;
            if cleanup {
                cleaned = now();
            }
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let state = handle.state::<Desktop>();
                if cleanup {
                    let _ = state.core.clean(now());
                }
                if let Ok(ids) = state.core.due(now()) {
                    for id in ids.iter().filter(|id| id.starts_with(prefix)) {
                        let _ = state.core.refresh(id, now(), &state.http, false);
                        changed(&handle);
                    }
                }
            })
            .await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_positioner::init())
        .invoke_handler(tauri::generate_handler![run])
        .setup(|app| {
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let dir = app.path().app_data_dir()?;
            fs::create_dir_all(&dir)?;
            let http = Http::new()?;
            http.load_youtube_key();
            app.manage(Desktop {
                core: Glance::new(&dir.join("inbox.sqlite"))?,
                http,
                dialog: AtomicBool::new(false),
            });
            TrayIconBuilder::with_id("glance")
                .icon_templated(tauri::include_image!("icons/tray.png"))
                .tooltip("Glance")
                .on_tray_icon_event(|tray, event| {
                    let app = tray.app_handle();
                    tauri_plugin_positioner::on_tray_event(app, &event);
                    if let TrayIconEvent::Click {
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let w = app.get_webview_window("main").unwrap();
                        if w.is_visible().unwrap_or(false) {
                            let _ = w.hide();
                        } else {
                            let _ = w.move_window_constrained(Position::TrayBottomCenter);
                            let _ = w.show();
                            let _ = w.set_focus();
                            let _ = w.emit("opened", ());
                        }
                    }
                })
                .build(app)?;
            changed(app.handle());
            for prefix in ["yt:", "gh:"] {
                scheduler(app.handle().clone(), prefix);
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if matches!(e, tauri::WindowEvent::Focused(false))
                && !w.state::<Desktop>().dialog.load(Ordering::SeqCst)
            {
                let _ = w.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("无法启动 Glance");
}
