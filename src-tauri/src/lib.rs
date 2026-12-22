mod config;
mod schedule;
#[derive(Debug)]
struct YieldPage;
impl std::fmt::Display for YieldPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("正在分页同步")
    }
}
impl std::error::Error for YieldPage {}
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};
mod providers;
pub use providers::{Fetch, Http, Response};
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub url: String,
    pub platform: String,
}
pub struct Glance {
    db: Mutex<Connection>,
    github_request: Mutex<()>,
    active: Mutex<std::collections::HashSet<String>>,
}
#[derive(Default, Serialize, Deserialize)]
struct Stream {
    baseline: Option<i64>,
    window: Vec<String>,
    branch: String,
    head: String,
    page: u32,
    anchor: String,
    #[serde(default)]
    staged: Vec<Event>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    api_window: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transport: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Event {
    key: String,
    kind: String,
    title: String,
    url: String,
    at: i64,
    sha: String,
}
impl Glance {
    pub fn new(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")?;
        match db.query_row("pragma user_version", [], |r| r.get::<_, i32>(0))? {
            0 => db.execute_batch(include_str!("schema.sql"))?,
            1 => (),
            _ => bail!("不支持的数据库版本"),
        }
        db.execute_batch(
            "BEGIN IMMEDIATE;
            UPDATE settings SET value=20 WHERE key='youtube' AND value=60
                AND NOT EXISTS(SELECT 1 FROM settings WHERE key='youtube_default_20');
            INSERT OR IGNORE INTO settings VALUES('youtube_default_20',1);
            UPDATE entries SET title=substr(title,1,length(title)-length(' · 类型未确认'))
            WHERE kind='video' AND title LIKE '% · 类型未确认'
                AND NOT EXISTS(SELECT 1 FROM settings WHERE key='youtube_plain_titles');
            INSERT OR IGNORE INTO settings VALUES('youtube_plain_titles',1);
            COMMIT;",
        )?;
        Ok(Self {
            db: Mutex::new(db),
            github_request: Mutex::default(),
            active: Mutex::default(),
        })
    }
    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap()
    }
    pub fn count(&self) -> Result<i64> {
        Ok(self.db().query_row(
            "SELECT count(*) FROM entries WHERE read_at IS NULL",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn list(
        &self,
        platform: &str,
        unread: bool,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<Value>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT
             e.id,s.name,s.platform,kind,title,e.url,at,branch,sha,read_at IS
             NULL,s.url FROM entries e JOIN subscriptions s ON e.source=s.id
             WHERE (?1='' OR platform=?1) AND (NOT ?2 OR read_at IS NULL) ORDER
             BY at DESC,e.id DESC LIMIT ?3 OFFSET ?4",
        )?;
        let rows = q.query_map(params![platform, unread, limit.min(1000), offset], |r| {
            let text = |i| r.get::<_, String>(i);
            Ok(json!({
            "id":r.get::<_,i64>(0)?, "name":text(1)?, "platform":text(2)?,
            "kind":text(3)?, "title":text(4)?, "url":text(5)?,
            "at":r.get::<_,i64>(6)?, "branch":text(7)?, "sha":text(8)?,
            "unread":r.get::<_,bool>(9)?, "repo":text(10)?
            }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn add(&self, s: &Source, events: &[String]) -> Result<()> {
        providers::validate(s, events)?;
        let db = self.db();
        let changed=db.execute("INSERT INTO subscriptions(id,url,name,platform,events)
             VALUES(?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET
             enabled=1,url=excluded.url,name=excluded.name,events=excluded.events,generation=generation+1
             WHERE enabled=0",params![s.id,s.url,s.name,s.platform,serde_json::to_string(events)?])?;
        ensure!(changed > 0, "已关注");
        Ok(())
    }
}
fn stream(db: &Connection, id: &str, kind: &str) -> Result<Stream> {
    let data: Option<String> = db
        .query_row(
            "SELECT data FROM sync_state WHERE source=? AND stream=?",
            [id, kind],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match data {
        Some(x) => serde_json::from_str(&x)?,
        None => Stream::default(),
    })
}
fn save(db: &Connection, id: &str, kind: &str, state: &Stream) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO sync_state VALUES(?,?,?)",
        params![id, kind, serde_json::to_string(state)?],
    )?;
    Ok(())
}
fn record(db: &Connection, id: &str, branch: &str, event: &Event, show: bool) -> Result<()> {
    if db.execute(
        "INSERT OR IGNORE INTO event_keys(source,key) VALUES(?,?)",
        params![id, event.key],
    )? == 0
        || !show
    {
        return Ok(());
    }
    publish_event(db, id, branch, event)
}

fn publish_event(db: &Connection, id: &str, branch: &str, event: &Event) -> Result<()> {
    let mut entry = None;
    if event.kind == "merged_pr" && !event.sha.is_empty() {
        entry = db
            .query_row(
                "SELECT id FROM entries WHERE source=? AND sha=? AND kind='commit'",
                params![id, event.sha],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if let Some(row) = entry {
            db.execute(
                "UPDATE entries SET kind='merged_pr',title=?,url=?,at=? WHERE id=?",
                params![event.title, event.url, event.at, row],
            )?;
        }
    }
    let row = match entry {
        Some(row) => row,
        None => {
            db.execute(
                "INSERT INTO entries(source,kind,title,url,at,branch,sha)
             VALUES(?,?,?,?,?,?,?)",
                params![
                    id,
                    event.kind,
                    event.title,
                    event.url,
                    event.at,
                    branch,
                    event.sha
                ],
            )?;
            db.last_insert_rowid()
        }
    };
    db.execute(
        "UPDATE event_keys SET entry=? WHERE source=? AND key=?",
        params![row, id, event.key],
    )?;
    Ok(())
}
fn check(db: &Connection, s: &Source, generation: i64) -> Result<()> {
    ensure!(
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM subscriptions WHERE id=? AND enabled
             AND generation=?)",
            params![s.id, generation],
            |r| r.get::<_, bool>(0)
        )?,
        "订阅已变更"
    );
    Ok(())
}
impl Glance {
    pub fn mark(&self, id: i64, read: bool, now: i64) -> Result<()> {
        self.db().execute(
            "UPDATE entries SET read_at=? WHERE id=?",
            params![read.then_some(now), id],
        )?;
        Ok(())
    }
    pub fn all_read(&self, platform: &str, now: i64) -> Result<()> {
        self.db().execute(
            "UPDATE entries SET read_at=?1 WHERE read_at IS NULL AND source IN
             (SELECT id FROM subscriptions WHERE ?2='' OR platform=?2)",
            params![now, platform],
        )?;
        Ok(())
    }
    pub fn clean(&self, now: i64) -> Result<()> {
        self.db().execute(
            "DELETE FROM entries WHERE read_at IS NOT NULL AND at<?",
            [now - 30 * 86400],
        )?;
        Ok(())
    }
    pub fn open(
        &self,
        id: i64,
        commit: bool,
        now: i64,
        launch: impl FnOnce(&str) -> Result<()>,
    ) -> Result<()> {
        let (mut url, repo, sha, kind): (String, String, String, String) = self.db().query_row(
            "SELECT e.url,s.url,sha,kind FROM entries e JOIN subscriptions s ON
             e.source=s.id WHERE e.id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let (platform, _) = providers::parse(&repo)?;
        if commit && !sha.is_empty() {
            url = format!("{repo}/commit/{sha}")
        }
        if platform == "youtube" {
            ensure!(
                regex::Regex::new(r"^https://www\.youtube\.com/watch\?v=[\w-]{11}$")?
                    .is_match(&url),
                "视频链接无效"
            )
        } else {
            let path = url.strip_prefix(&repo).context("仓库链接无效")?;
            ensure!(
                regex::Regex::new(
                    r"^/(commit/[0-9a-f]{40}|pull/[0-9]+|releases/tag/[a-zA-Z0-9_.%+~-]+)$"
                )?
                .is_match(path)
                    && !path.ends_with("/..")
                    && !path.ends_with("/.")
                    && kind != "video",
                "原文链接无效"
            );
        }
        launch(&url).context("无法打开原文，请重试")?;
        self.mark(id, true, now)
    }
    fn quota(&self) -> Result<i64> {
        setting(&self.db(), "quota")
    }
}
fn setting(db: &Connection, key: &str) -> Result<i64> {
    Ok(
        db.query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
            r.get(0)
        })?,
    )
}

impl Glance {
    fn commit_page(
        &self,
        source: &Source,
        generation: i64,
        apply: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        check(&tx, source, generation)?;
        apply(&tx)?;
        tx.commit()?;
        Ok(())
    }
}
fn publish_commits(
    db: &Connection,
    s: &Source,
    state: &mut Stream,
    events: &[String],
    now: i64,
) -> Result<()> {
    let initial = state.baseline.is_none();
    let commit = events.iter().any(|x| x == "commit");
    let show_commit = !initial && stream(db, &s.id, "commit")?.baseline.is_some();
    let query_pr = !initial
        && events.iter().any(|x| x == "merged_pr")
        && stream(db, &s.id, "merged_pr")?.baseline.is_some();
    for event in state.staged.drain(..) {
        if commit {
            record(db, &s.id, &state.branch, &event, show_commit)?;
        }
        if query_pr {
            db.execute(
                "INSERT OR IGNORE INTO pending(source,sha,retry) VALUES(?,?,?)",
                params![s.id, event.sha, now],
            )?;
        }
    }
    state.head = std::mem::take(&mut state.anchor);
    state.page = 0;
    state.baseline.get_or_insert(now);
    for k in events.iter().filter(|e| *e != "release") {
        let mut enabled = stream(db, &s.id, k)?;
        if initial || enabled.baseline.is_none() {
            enabled.baseline = Some(now);
            save(db, &s.id, k, &enabled)?;
        }
    }
    Ok(())
}
