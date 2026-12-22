use glance::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Mutex;
const CHANNEL: &str = "https://www.youtube.com/channel/UC_x5XG1OV2P6uZZ5FSM9Ttw";
#[derive(Default)]
struct Server(Mutex<String>);
impl Fetch for Server {
    fn get(&self, _: &str) -> anyhow::Result<Response> {
        Ok(Response::ok(self.0.lock().unwrap().clone()))
    }
}
fn feed(end: i64) -> String {
    let mut xml = String::from(
        r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015"><title>Testing</title>"#,
    );
    for i in end - 14..=end {
        xml += &format!(
            r#"<entry><yt:videoId>video{i:06}</yt:videoId><title>{i} edited {end}</title><published>2025-01-01T00:00:{i:02}Z</published><link rel="alternate" href="https://www.youtube.com/watch?v=video{i:06}"/></entry>"#
        )
    }
    xml + "</feed>"
}
#[test]
fn only_new_videos_survive_replay_and_restart() -> anyhow::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let server = Server(Mutex::new(feed(15)));
    let now = 1735689615;
    let app = Glance::new(file.path())?;
    let s = app.preview(CHANNEL, &server)?;
    app.add(&s, &["video".into()])?;
    app.refresh(s.id.as_str(), now, &server, true)?;
    assert_eq!(app.count()?, 0);
    *server.0.lock().unwrap() = feed(17);
    app.refresh(&s.id, now + 10, &server, true)?;
    assert_eq!(app.count()?, 2);
    drop(app);
    let app = Glance::new(file.path())?;
    app.refresh(&s.id, now + 20, &server, true)?;
    let videos = app.list("youtube", true, 0, 100)?;
    assert_eq!(videos.len(), 2);
    assert_eq!(videos[0]["title"], "17 edited 17");
    Ok(())
}
const REPO: &str = "https://github.com/test/repo";
struct Github(i32);
impl Fetch for Github {
    fn get(&self, url: &str) -> anyhow::Result<Response> {
        let sha = "a".repeat(40);
        let data = if url.ends_with("/test/repo") {
            json!({"id":42,"full_name":"test/repo","default_branch":"dev"})
        } else if url.contains("/pulls") {
            if self.0 < 2 {
                json!([])
            } else {
                json!([{"number":1,"merged_at":"2025-01-01T00:01:00Z","title":"fix","base":{"ref":"dev"},"merge_commit_sha":sha}])
            }
        } else if url.contains("/releases") {
            json!([{"id":1,"tag_name":"alpha-app-v1.0.0","published_at":"2025-01-01T00:01:00Z","draft":false,"prerelease":self.0==0},{"id":2,"tag_name":"v1.2.3-rc.1","published_at":"2025-01-01T00:01:00Z","draft":false,"prerelease":false}])
        } else if url.contains("sha=dev") {
            let mut list = vec![
                json!({"sha":"b".repeat(40),"commit":{"message":"old","committer":{"date":"2024-01-01T00:00:00Z"}}}),
            ];
            if self.0 > 0 {
                list.insert(0,json!({"sha":sha,"commit":{"message":"merged","committer":{"date":"2024-12-31T00:00:00Z"}}}));
            }
            Value::Array(list)
        } else {
            anyhow::bail!("unexpected {url}")
        };
        Ok(Response::ok(data.to_string()))
    }
}
#[test]
fn late_pr_keeps_read_state_and_release_is_independent() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let s = app.preview(REPO, &Github(0))?;
    app.add(&s, &["release".into(), "merged_pr".into(), "commit".into()])?;
    app.refresh(&s.id, 1735689600, &Github(0), true)?;
    app.refresh(&s.id, 1735689670, &Github(1), true)?;
    assert_eq!(app.count()?, 2);
    let rows = app.list("", true, 0, 20)?;
    assert_eq!(rows[1]["kind"], "commit");
    let id = rows[1]["id"].as_i64().unwrap();
    app.mark(id, true, 1735689671)?;
    app.refresh(&s.id, 1735690670, &Github(2), true)?;
    assert_eq!(app.count()?, 1);
    let rows = app.list("", false, 0, 20)?;
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .any(|r| r["kind"] == "merged_pr" && r["id"] == id && r["unread"] == false));
    Ok(())
}
#[test]
fn two_independent_schedules_and_migration() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let server = Server(Mutex::new(feed(15)));
    let now = 1735689615;
    for (url, f, kind) in [
        (CHANNEL, &server as &dyn Fetch, "video"),
        (REPO, &Github(0) as &dyn Fetch, "commit"),
    ] {
        let s = app.preview(url, f)?;
        app.add(&s, &[kind.into()])?;
        app.refresh(&s.id, now, f, true)?;
    }
    assert!(app.due(now + 1199)?.is_empty());
    assert_eq!(app.due(now + 1200)?, vec!["yt:UC_x5XG1OV2P6uZZ5FSM9Ttw"]);
    assert_eq!(app.due(now + 3600)?.len(), 2);
    app.intervals(1440, 360)?;
    for hour in [6, 12, 18] {
        let t = now + hour * 3600;
        let ids = app.due(t)?;
        assert_eq!(ids.len(), 1);
        assert!(ids[0].starts_with("yt:"));
        app.refresh(&ids[0], t, &server, false)?;
    }
    assert_eq!(app.due(now + 86400)?.len(), 2);
    assert!(app.intervals(0, 10).is_err());
    let cfg = app.export()?;
    let new = Glance::new(Path::new(":memory:"))?;
    assert_eq!(new.import(cfg.clone(), &Router)?.len(), 2);
    new.import(cfg.clone(), &Router)?;
    assert_eq!(new.export()?, cfg);
    Ok(())
}
struct Router;
impl Fetch for Router {
    fn get(&self, url: &str) -> anyhow::Result<Response> {
        if url.contains("youtube") {
            Ok(Response::ok(feed(15)))
        } else {
            Github(0).get(url)
        }
    }
}

struct Pages(u8);
impl Fetch for Pages {
    fn get(&self, url: &str) -> anyhow::Result<Response> {
        if !url.contains("/commits?") {
            return Github(1).get(url);
        }
        let mut first = Github(1).get("sha=dev")?;
        let mut rows: Vec<Value> = serde_json::from_str(&first.body)?;
        if url.contains("&page=2") {
            if self.0 == 0 {
                anyhow::bail!("断网")
            }
            rows.remove(0);
            if self.0 == 1 {
                rows[0]["sha"] = json!("c".repeat(40));
            }
        } else {
            rows.pop();
            first.more = true;
        }
        first.body = json!(rows).to_string();
        Ok(first)
    }
}
#[test]
fn broken_history_cannot_publish_unverified_commits() -> anyhow::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let app = Glance::new(file.path())?;
    let s = app.preview(REPO, &Github(0))?;
    app.add(&s, &["commit".into(), "release".into()])?;
    app.refresh(&s.id, 1735689600, &Github(0), true)?;
    assert!(app.refresh(&s.id, 1735689700, &Pages(0), true).is_err());
    assert!(app
        .list("", true, 0, 10)?
        .iter()
        .all(|r| r["kind"] == "release"));
    drop(app);
    let app = Glance::new(file.path())?;
    assert!(app.refresh(&s.id, 1735689900, &Pages(1), true).is_err());
    assert!(app.status(1735689900)?[0].gap.is_some());
    assert_eq!(app.count()?, 1);
    app.refresh(&s.id, 1735690200, &Pages(2), true)?;
    assert_eq!(app.count()?, 2);
    Ok(())
}
struct Limited;
impl Fetch for Limited {
    fn get(&self, _: &str) -> anyhow::Result<Response> {
        Ok(Response {
            status: 429,
            remaining: Some(2),
            reset: 1735693200,
            ..Response::ok(String::new())
        })
    }
}
#[test]
fn quota_retries_do_not_shift_platform_preferences() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let s = app.preview(REPO, &Github(0))?;
    app.add(&s, &["commit".into()])?;
    assert!(app.refresh(&s.id, 1735689600, &Limited, true).is_err());
    assert_eq!(app.status(1735692000)?[0].next, 1735693200);
    assert!(!app.status(1735692000)?[0].failed);
    app.refresh(&s.id, 1735693200, &Github(0), false)?;
    assert_eq!(app.status(1735693200)?[0].next, 1735693200 + 3600);
    Ok(())
}
#[test]
fn legacy_partial_preferences_preserve_other_platform() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    app.intervals(180, 360)?;
    app.import(
        json!({"version":1,"subscriptions":[],"preferences":{"syncIntervalMinutes":{"github":30}}}),
        &Router,
    )?;
    assert_eq!(
        app.export()?["preferences"]["syncIntervalMinutes"],
        json!({"github":30,"youtube":360})
    );
    assert!(app
        .import(json!({"version":2,"subscriptions":[]}), &Router)
        .is_err());
    Ok(())
}

struct Associations;
impl Fetch for Associations {
    fn get(&self, url: &str) -> anyhow::Result<Response> {
        if !url.contains("/pulls") {
            return Github(2).get(url);
        }
        let merged = "2025-01-01T00:01:00Z";
        let pr = |number: u32, branch: &str, sha: &str, time: Option<&str>| json!({"number":number,"title":"patch","base":{"ref":branch},"merge_commit_sha":sha.repeat(40),"merged_at":time});
        Ok(Response::ok(
            json!([
                pr(1, "dev", "a", Some(merged)),
                pr(2, "dev", "c", Some(merged)),
                pr(3, "dev", "a", None),
                pr(4, "other", "a", Some(merged)),
                pr(1, "dev", "a", Some(merged))
            ])
            .to_string(),
        ))
    }
}
#[test]
fn rebase_and_multiple_associations_only_merge_exact_sha() -> anyhow::Result<()> {
    for (events, count) in [
        (vec!["merged_pr", "commit"], 2),
        (vec!["merged_pr"], 2),
        (vec!["commit"], 1),
    ] {
        let app = Glance::new(Path::new(":memory:"))?;
        let s = app.preview(REPO, &Github(0))?;
        app.add(
            &s,
            &events.into_iter().map(String::from).collect::<Vec<_>>(),
        )?;
        app.refresh(&s.id, 1735689600, &Github(0), true)?;
        app.refresh(&s.id, 1735689670, &Associations, true)?;
        assert_eq!(app.count()?, count);
        let rows = app.list("", true, 0, 10)?;
        if count == 2 {
            let row = rows
                .iter()
                .find(|row| row["title"] == "合入 PR #1 · patch")
                .unwrap();
            let id = row["id"].as_i64().unwrap();
            app.open(id, true, 1735689680, |url| {
                assert_eq!(url, format!("{REPO}/commit/{}", "a".repeat(40)));
                Ok(())
            })?;
            assert_eq!(app.count()?, 1);
            assert_eq!(app.list("", true, 0, 10)?[0]["title"], "合入 PR #2 · patch");
        } else {
            assert_eq!(rows[0]["kind"], "commit");
        }
    }
    Ok(())
}

#[test]
fn open_failure_platform_scope_cleanup_and_replay() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let server = Server(Mutex::new(feed(15)));
    let yt = app.preview(CHANNEL, &server)?;
    let gh = app.preview(REPO, &Github(0))?;
    let now = 1735689615;
    app.add(&yt, &["video".into()])?;
    app.add(
        &gh,
        &["commit".into(), "release".into(), "merged_pr".into()],
    )?;
    app.refresh(&yt.id, now, &server, true)?;
    app.refresh(&gh.id, now, &Github(0), true)?;
    *server.0.lock().unwrap() = feed(17);
    app.refresh(&yt.id, now + 100, &server, true)?;
    app.refresh(&gh.id, now + 100, &Associations, true)?;
    assert_eq!(app.count()?, 5);
    app.all_read("github", now + 101)?;
    let id = app.list("youtube", true, 0, 10)?[0]["id"].as_i64().unwrap();
    assert!(app
        .open(id, false, now + 102, |_| anyhow::bail!("offline"))
        .is_err());
    assert_eq!(app.count()?, 2);
    app.open(id, false, now + 103, |url| {
        assert_eq!(url, "https://www.youtube.com/watch?v=video000017");
        Ok(())
    })?;
    let later = now + 31 * 86400;
    app.clean(later)?;
    app.refresh(&yt.id, later, &server, true)?;
    app.refresh(&gh.id, later, &Associations, true)?;
    assert_eq!(app.list("", false, 0, 20)?.len(), 1);
    assert_eq!(app.count()?, 1);
    Ok(())
}
#[test]
fn rollback_gap_and_long_failure_recovery() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let server = Server(Mutex::new(feed(15)));
    let s = app.preview(CHANNEL, &server)?;
    app.add(&s, &["video".into()])?;
    let now = 1735689615;
    app.refresh(&s.id, now, &server, true)?;
    *server.0.lock().unwrap() = feed(17).replace("video000017", "bad");
    assert!(app.refresh(&s.id, now + 10, &server, true).is_err());
    assert_eq!(app.count()?, 0);
    assert!(app.status(now + 1900)?[0].failed);
    *server.0.lock().unwrap() = feed(35)
        .replace("/watch?v=video000035", "/shorts/video000035")
        .replace("/watch?v=video000034", "/live/video000034");
    app.refresh(&s.id, now + 1900, &server, true)?;
    assert!(!app.status(now + 1900)?[0].failed);
    assert!(app.status(now + 1900)?[0].gap.is_some());
    assert_eq!(app.count()?, 13);
    app.change(&s.id, None)?;
    assert!(app.due(now + 999999)?.is_empty());
    app.add(&s, &["video".into()])?;
    *server.0.lock().unwrap() = feed(40);
    app.refresh(&s.id, now + 2000, &server, true)?;
    assert_eq!(app.count()?, 13);
    Ok(())
}

struct Repositories {
    phase: u32,
    requests: std::sync::atomic::AtomicU32,
}
impl Fetch for Repositories {
    fn get(&self, url: &str) -> anyhow::Result<Response> {
        let repo = url
            .split("/repos/")
            .nth(1)
            .unwrap()
            .split('/')
            .nth(1)
            .unwrap();
        let id = repo[1..].parse::<u64>()?;
        let mut r = if url.ends_with(repo) {
            Response::ok(
                json!({"id":id,"full_name":format!("test/{repo}"),"default_branch":"dev"})
                    .to_string(),
            )
        } else if url.contains("/commits?") && self.phase > 0 {
            let page2 = url.contains("&page=2");
            let shas = if page2 {
                vec!["b"]
            } else {
                vec!["a", "c", "d", "e"]
            };
            let rows:Vec<_>=shas.into_iter().map(|sha|json!({"sha":sha.repeat(40),"commit":{"message":"new","committer":{"date":"2025-01-01T00:00:01Z"}}})).collect();
            Response {
                more: !page2,
                ..Response::ok(json!(rows).to_string())
            }
        } else if url.contains("/pulls") {
            let sha = url
                .split("/commits/")
                .nth(1)
                .unwrap()
                .split('/')
                .next()
                .unwrap();
            Response::ok(json!([{"number":sha.as_bytes()[0],"merged_at":"2025-01-01T00:01:00Z","title":"merge","base":{"ref":"dev"},"merge_commit_sha":sha}]).to_string())
        } else {
            Github(self.phase as i32).get(url)?
        };
        let n = self
            .requests
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        if self.phase > 0 {
            r.remaining = Some(60 - n);
            r.reset = 1735776000 + 3600 * self.phase as i64;
        }
        Ok(r)
    }
}
#[test]
fn ten_repositories_share_two_hourly_budgets() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let mut pool = Repositories {
        phase: 0,
        requests: Default::default(),
    };
    for i in 1..=10 {
        let s = app.preview(&format!("https://github.com/test/r{i}"), &pool)?;
        app.add(&s, &["release".into(), "commit".into(), "merged_pr".into()])?;
        app.refresh(&s.id, 1735689600, &pool, true)?;
    }
    for hour in 0..2 {
        pool.phase = hour + 1;
        pool.requests = Default::default();
        let now = 1735776000 + hour as i64 * 3600;
        for id in app.due(now)? {
            let _ = app.refresh(&id, now, &pool, false);
        }
        println!(
            "hour {}: {} requests",
            hour + 1,
            pool.requests.load(std::sync::atomic::Ordering::Relaxed)
        );
    }
    assert_eq!(app.count()?, 50);
    assert!(app
        .status(1735779600)?
        .iter()
        .all(|s| s.last.unwrap() >= 1735776000 && s.next > 1735779600));
    Ok(())
}

#[test]
fn enabling_streams_does_not_import_old_events() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let s = app.preview(REPO, &Github(0))?;
    app.add(&s, &["commit".into()])?;
    app.refresh(&s.id, 1735689600, &Github(0), false)?;
    app.change(
        &s.id,
        Some(vec!["commit".into(), "merged_pr".into(), "release".into()]),
    )?;
    app.refresh(&s.id, 1735689700, &Github(2), false)?;
    assert_eq!(app.count()?, 1);
    assert_eq!(app.list("", true, 0, 1)?[0]["kind"], "commit");
    assert!(app.change(&s.id, Some(vec![])).is_err());
    assert!(app.preview(REPO, &Github(2)).is_err());
    for url in [
        "http://github.com/a/b",
        "https://github.com.evil.example/a/b",
        "https://user:token@github.com/a/b",
        "https://github.com/a/b/issues",
    ] {
        assert!(app.preview(url, &Github(0)).is_err());
    }
    Ok(())
}
#[test]
fn shorter_longer_manual_and_sleep_use_last_success() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let server = Server(Mutex::new(feed(15)));
    let s = app.preview(CHANNEL, &server)?;
    app.add(&s, &["video".into()])?;
    let t = 1735689615;
    app.refresh(&s.id, t, &server, false)?;
    app.intervals(1440, 1)?;
    assert_eq!(app.due(t + 70)?.len(), 1);
    app.intervals(1440, 1440)?;
    assert!(app.due(t + 70)?.is_empty());
    app.refresh(&s.id, t + 70, &server, true)?;
    assert_eq!(app.status(t + 70)?[0].next, t + 70 + 86400);
    let wake = t + 72 * 3600;
    assert_eq!(app.due(wake)?.len(), 1);
    app.refresh(&s.id, wake, &server, false)?;
    assert!(app.due(wake)?.is_empty());
    Ok(())
}

#[test]
fn unread_filter_persists_and_round_trips() -> anyhow::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let app = Glance::new(file.path())?;
    assert_eq!(app.export()?["preferences"]["unreadOnly"], true);
    app.set_unread_only(false)?;
    drop(app);
    let app = Glance::new(file.path())?;
    let cfg = app.export()?;
    assert_eq!(cfg["preferences"]["unreadOnly"], false);
    app.set_unread_only(true)?;
    app.import(cfg, &Router)?;
    assert_eq!(app.export()?["preferences"]["unreadOnly"], false);
    Ok(())
}

#[test]
fn youtube_interval_migrates_only_once() -> anyhow::Result<()> {
    for old in [60, 35] {
        let file = tempfile::NamedTempFile::new()?;
        let db = rusqlite::Connection::open(file.path())?;
        db.execute_batch(include_str!("../src/schema.sql"))?;
        db.execute("UPDATE settings SET value=? WHERE key='youtube'", [old])?;
        drop(db);
        let app = Glance::new(file.path())?;
        assert_eq!(
            app.export()?["preferences"]["syncIntervalMinutes"]["youtube"],
            if old == 60 { 20 } else { old }
        );
        app.intervals(45, 60)?;
        drop(app);
        assert_eq!(
            Glance::new(file.path())?.export()?["preferences"]["syncIntervalMinutes"],
            json!({"github":45,"youtube":60})
        );
    }
    Ok(())
}

struct YoutubeApi(bool);
impl Fetch for YoutubeApi {
    fn now(&self) -> i64 {
        1735689618
    }
    fn youtube_enabled(&self) -> bool {
        true
    }
    fn get(&self, url: &str) -> anyhow::Result<Response> {
        assert!(self.0 && url.contains("feeds/videos.xml"));
        Ok(Response::ok(feed(17)))
    }
    fn youtube_get(&self, resource: &str, params: &[(&str, &str)]) -> anyhow::Result<Value> {
        if resource == "channels" {
            return Ok(
                json!({"items":[{"id":"UC_x5XG1OV2P6uZZ5FSM9Ttw","snippet":{"title":"Testing"},"contentDetails":{"relatedPlaylists":{"uploads":"uploads"}}}]}),
            );
        }
        assert_eq!(resource, "playlistItems");
        assert!(params.contains(&("playlistId", "uploads")));
        anyhow::ensure!(!self.0, "HTTP 403");
        let item = |i| json!({"snippet":{"title":"Test"},"contentDetails":{"videoId":format!("video{i:06}"),"videoPublishedAt":format!("2025-01-01T00:00:{i:02}Z")}});
        Ok(if params.contains(&("pageToken", "more")) {
            json!({"items":[item(16),item(15)]})
        } else {
            json!({"items":[item(18),item(17)],"nextPageToken":"more"})
        })
    }
}
#[test]
fn api_fallback_and_recovery_share_video_ids() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let now = 1735689615;
    let s = app.preview(
        "https://www.youtube.com/@GoogleDevelopers",
        &YoutubeApi(false),
    )?;
    app.add(&s, &["video".into()])?;
    app.refresh(&s.id, now, &Server(Mutex::new(feed(15))), true)?;
    app.schedule_youtube()?;
    app.refresh(&s.id, now + 5, &YoutubeApi(true), false)?;
    assert_eq!(app.count()?, 2);
    assert_eq!(
        app.status(now)?[0].transport.as_deref(),
        Some("RSS（API 请求失败）")
    );
    app.refresh(&s.id, now + 10, &YoutubeApi(false), true)?;
    assert_eq!(app.count()?, 3);
    assert_eq!(
        app.status(now)?[0].transport.as_deref(),
        Some("YouTube API")
    );
    app.refresh(&s.id, now + 20, &YoutubeApi(true), true)?;
    assert_eq!(app.count()?, 3);
    Ok(())
}

#[test]
fn backfill_paginates_past_baseline_and_preserves_read_and_schedule() -> anyhow::Result<()> {
    let app = Glance::new(Path::new(":memory:"))?;
    let api = YoutubeApi(false);
    let s = app.preview(CHANNEL, &api)?;
    app.add(&s, &["video".into()])?;
    app.refresh(&s.id, api.now(), &api, true)?;
    let before = app.status(api.now())?.remove(0);
    assert_eq!(app.count()?, 0);
    // First page (17,18) already has baseline keys, second page (15,16) does not.
    assert_eq!(app.backfill(&s.id, 3, &api)?, (4, None));
    let id = app.list("youtube", true, 0, 10)?[0]["id"].as_i64().unwrap();
    app.mark(id, true, api.now())?;
    assert_eq!(app.backfill(&s.id, 7, &api)?, (0, None));
    assert_eq!(app.count()?, 3);
    assert_eq!(app.list("youtube", false, 0, 10)?.len(), 4);
    let after = app.status(api.now())?.remove(0);
    assert_eq!(
        (before.last, before.next, before.transport),
        (after.last, after.next, after.transport)
    );
    app.refresh(&s.id, api.now() + 1200, &api, false)?;
    assert_eq!(app.count()?, 3);
    assert!(app.backfill(&s.id, 30, &api).is_err());
    app.change(&s.id, None)?;
    assert!(app.backfill(&s.id, 3, &api).is_err());
    Ok(())
}

#[test]
fn backfill_limits_time_and_scope_and_reports_fallback() -> anyhow::Result<()> {
    struct Timed(i64);
    impl Fetch for Timed {
        fn now(&self) -> i64 {
            self.0
        }
        fn get(&self, _: &str) -> anyhow::Result<Response> {
            Ok(Response::ok(feed(15)))
        }
    }
    let app = Glance::new(Path::new(":memory:"))?;
    let api = YoutubeApi(true);
    let s = app.preview(CHANNEL, &api)?;
    app.add(&s, &["video".into()])?;
    let other = app.preview(
        "https://www.youtube.com/channel/UC_x5XG1OV2P6uZZ5FSM9TtA",
        &Timed(0),
    )?;
    app.add(&other, &["video".into()])?;
    let (added, warning) = app.backfill(&s.id, 1, &Timed(1735689613 + 86400))?;
    assert_eq!(added, 3);
    assert!(warning.is_some());
    assert_eq!(app.backfill(&s.id, 1, &Timed(1735689603))?.0, 3);
    assert_eq!(app.count()?, 6);
    let (added, warning) = app.backfill(&s.id, 14, &api)?;
    assert_eq!(added, 11);
    assert!(warning.unwrap().contains("API"));
    assert_eq!(app.backfill(&other.id, 3, &Timed(1735689615))?.0, 15);
    Ok(())
}
