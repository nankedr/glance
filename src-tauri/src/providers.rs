use super::*;
use regex::Regex;
use reqwest::{blocking::Client, Url};
use std::{io::Read, time::Duration};
mod youtube;
pub trait Fetch: Sync {
    fn youtube_enabled(&self) -> bool {
        false
    }
    fn youtube_get(&self, _resource: &str, _params: &[(&str, &str)]) -> Result<Value> {
        bail!("未配置 YouTube API")
    }
    fn now(&self) -> i64 {
        chrono::Utc::now().timestamp()
    }
    fn get(&self, url: &str) -> Result<Response>;
}
pub struct Response {
    pub body: String,
    pub status: u16,
    pub wait: i64,
    pub reset: i64,
    pub remaining: Option<u32>,
    pub more: bool,
}
impl Response {
    pub fn ok(body: String) -> Self {
        Self {
            body,
            status: 200,
            wait: 0,
            reset: 0,
            remaining: None,
            more: false,
        }
    }
}
pub struct Http(Client, Mutex<youtube::Credential>);
impl Http {
    pub fn new() -> Result<Self> {
        Ok(Self(
            Client::builder()
                .user_agent("Glance/0.1")
                .timeout(Duration::from_secs(18))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            Mutex::default(),
        ))
    }
}
impl Fetch for Http {
    fn youtube_enabled(&self) -> bool {
        self.youtube_status() == "api"
    }
    fn youtube_get(&self, resource: &str, params: &[(&str, &str)]) -> Result<Value> {
        self.api_request(resource, params)
    }
    fn get(&self, url: &str) -> Result<Response> {
        let r = self.0.get(url).send().context("网络请求失败")?;
        let header = |name: &str| {
            r.headers()
                .get(name)
                .and_then(|h| h.to_str().ok())
                .unwrap_or("")
        };
        let mut response = Response {
            body: String::new(),
            status: r.status().as_u16(),
            wait: header("retry-after").parse().unwrap_or(0),
            reset: header("x-ratelimit-reset").parse().unwrap_or(0),
            remaining: header("x-ratelimit-remaining").parse().ok(),
            more: header("link").contains("rel=\"next\""),
        };
        r.take(12_000_001).read_to_string(&mut response.body)?;
        ensure!(response.body.len() <= 12_000_000, "响应过大");
        Ok(response)
    }
}
pub(super) fn parse(raw: &str) -> Result<(&'static str, String)> {
    let u = Url::parse(raw.trim()).context("请粘贴 HTTPS 链接")?;
    ensure!(
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none(),
        "请使用公开 HTTPS 链接"
    );
    let p = u.path().trim_end_matches('/');
    match u.host_str() {
        Some("github.com") if Regex::new(r"^/[a-zA-Z0-9-]+/[a-zA-Z0-9_.-]+$")?.is_match(p) => {
            Ok(("github", p[1..].to_string()))
        }
        Some("youtube.com" | "www.youtube.com") => {
            if p.starts_with("/@") && p.len() > 2 && !p[2..].contains('/') {
                return Ok(("youtube", p.to_string()));
            }
            let id = if p == "/feeds/videos.xml" {
                u.query_pairs()
                    .find(|(k, _)| k == "channel_id")
                    .map(|x| x.1.into_owned())
                    .unwrap_or_default()
            } else {
                p.strip_prefix("/channel/").unwrap_or("").into()
            };
            ensure!(
                Regex::new("^UC[-_a-zA-Z0-9]{22}$")?.is_match(&id),
                "请粘贴频道 ID 链接"
            );
            Ok(("youtube", id))
        }
        _ => bail!("不支持此链接"),
    }
}
pub(super) fn validate_events(platform: &str, events: &[String]) -> Result<()> {
    let valid = if platform == "youtube" {
        events == ["video"]
    } else {
        !events.is_empty()
            && events
                .iter()
                .all(|e| matches!(e.as_str(), "release" | "commit" | "merged_pr"))
    };
    ensure!(valid, "请选择有效事件");
    Ok(())
}
pub(super) fn validate(s: &Source, events: &[String]) -> Result<()> {
    let (platform, key) = parse(&s.url)?;
    validate_events(platform, events)?;
    ensure!(platform == s.platform, "平台无效");
    if platform == "youtube" {
        ensure!(
            s.id == format!("yt:{key}")
                && s.url == format!("https://www.youtube.com/channel/{key}"),
            "频道无效"
        )
    } else {
        ensure!(
            s.id.strip_prefix("gh:")
                .and_then(|n| n.parse::<u64>().ok())
                .is_some()
                && s.url == format!("https://github.com/{key}"),
            "仓库配置无效"
        )
    }
    Ok(())
}
#[derive(Deserialize)]
struct Feed {
    title: String,
    #[serde(default)]
    entry: Vec<Video>,
}
#[derive(Deserialize)]
struct Video {
    #[serde(rename = "videoId")]
    id: String,
    title: String,
    published: String,
    #[serde(default)]
    link: Vec<Link>,
    #[serde(rename = "liveBroadcastContent")]
    live: Option<String>,
    #[serde(rename = "liveStreamingDetails")]
    stream: Option<Value>,
}
#[derive(Deserialize)]
struct Link {
    #[serde(rename = "@href")]
    href: String,
}
fn date(t: &str) -> Result<i64> {
    Ok(chrono::DateTime::parse_from_rfc3339(t)?.timestamp())
}
impl Video {
    fn event(&self, valid: &Regex) -> Result<(Event, bool)> {
        ensure!(valid.is_match(&self.id), "视频 ID 无效");
        let at = date(&self.published)?;
        let skip = self
            .link
            .iter()
            .any(|l| l.href.contains("/shorts/") || l.href.contains("/live/"))
            || self.stream.is_some()
            || matches!(self.live.as_deref(), Some("live" | "upcoming" | "replay"));
        let event = Event {
            key: format!("v:{}", self.id),
            kind: "video".into(),
            title: format!("{} · 类型未确认", self.title),
            url: format!("https://www.youtube.com/watch?v={}", self.id),
            at,
            sha: String::new(),
        };
        Ok((event, skip))
    }
}
fn feed_url(key: &str) -> String {
    format!("https://www.youtube.com/feeds/videos.xml?channel_id={key}")
}
impl Glance {
    fn request(&self, f: &dyn Fetch, url: &str, now: i64) -> Result<Response> {
        let gh = url.starts_with("https://api.github.com/");
        let _permit = gh.then(|| self.github_request.lock().unwrap());
        if gh {
            ensure!(self.quota()? <= now, "GitHub 已降频")
        }
        let r = f.get(url)?;
        if gh && (r.remaining == Some(0) || r.wait > 0 || matches!(r.status, 403 | 429)) {
            let until = if r.remaining == Some(0) || r.wait <= 0 {
                r.reset
                    .max(now + r.wait.max(1))
                    .max(if r.reset <= now { now + 60 } else { 0 })
            } else {
                now + r.wait
            };
            self.db().execute(
                "UPDATE settings SET value=max(value,?) WHERE key='quota'",
                [until],
            )?;
        }
        ensure!(r.status == 200, "请求失败 HTTP {}", r.status);
        Ok(r)
    }
    pub fn preview(&self, url: &str, f: &dyn Fetch) -> Result<Source> {
        let (platform, key) = parse(url)?;
        let now = f.now();
        let s = if platform == "youtube" {
            let rss = || -> Result<Source> {
                let mut key = key.clone();
                if key.starts_with('/') {
                    let hint = "无法解析别名，请粘贴频道 ID 链接";
                    let page = self
                        .request(f, &format!("https://www.youtube.com{key}"), now)
                        .context(hint)?;
                    key=Regex::new(r#"(?:feeds/videos\.xml\?channel_id=|"externalId":"|itemprop="channelId" content=")(UC[\w-]{22})"#)?.captures(&page.body).context(hint)?[1].into();
                }
                let feed: Feed =
                    quick_xml::de::from_str(&self.request(f, &feed_url(&key), now)?.body)?;
                Ok(Source {
                    id: format!("yt:{key}"),
                    name: feed.title,
                    url: format!("https://www.youtube.com/channel/{key}"),
                    platform: platform.into(),
                })
            };
            if f.youtube_enabled() {
                youtube::channel(f, &key)
                    .map(|(source, _)| source)
                    .or_else(|_| rss())?
            } else {
                rss()?
            }
        } else {
            let meta = self.metadata(f, &key, now)?;
            Source {
                id: format!("gh:{}", meta.id),
                name: meta.full_name.clone(),
                url: format!("https://github.com/{}", meta.full_name),
                platform: platform.into(),
            }
        };
        ensure!(
            !self.db().query_row(
                "SELECT EXISTS(SELECT 1 FROM subscriptions WHERE enabled AND id=?)",
                [&s.id],
                |r| r.get::<_, bool>(0)
            )?,
            "已关注"
        );
        Ok(s)
    }
    fn rss(&self, key: &str, now: i64, f: &dyn Fetch) -> Result<Feed> {
        Ok(quick_xml::de::from_str(
            &self.request(f, &feed_url(key), now)?.body,
        )?)
    }

    pub fn backfill(&self, id: &str, days: u32, f: &dyn Fetch) -> Result<(usize, Option<String>)> {
        ensure!(matches!(days, 1 | 3 | 7 | 14), "请选择 1、3、7 或 14 天");
        let now = f.now();
        let since = now - i64::from(days) * 86400;
        let job = self
            .status(now)?
            .into_iter()
            .find(|job| job.source.id == id && job.source.platform == "youtube")
            .context("找不到已关注的 YouTube 频道")?;
        let key = id.strip_prefix("yt:").context("频道 ID 无效")?;
        let (feed, warning) = if f.youtube_enabled() {
            match youtube::history(f, key, since) {
                Ok((feed, truncated)) => (
                    feed,
                    truncated.then(|| "已达 250 条上限，可能有遗漏".to_owned()),
                ),
                Err(api) => (
                    self.rss(key, now, f)
                        .map_err(|rss| anyhow::anyhow!("API：{api}，RSS：{rss}"))?,
                    Some("API 请求失败，仅补拉 RSS 可见内容".into()),
                ),
            }
        } else {
            (self.rss(key, now, f)?, Some("仅补拉 RSS 可见内容".into()))
        };
        let valid = Regex::new("^[a-zA-Z0-9_-]{11}$")?;
        let mut added = 0;
        self.commit_page(&job.source, job.generation, |tx| {
            for video in feed.entry {
                let (event, skip) = video.event(&valid)?;
                if skip || !(since..=now).contains(&event.at) {
                    continue;
                }
                // A baseline key can exist without an inbox row. Only claim
                // unlinked keys, leaving all existing read states untouched.
                let claimed = tx.execute(
                    "INSERT INTO event_keys(source,key) VALUES(?,?)
                     ON CONFLICT(source,key) DO UPDATE SET entry=NULL
                     WHERE event_keys.entry IS NULL",
                    params![id, event.key],
                )?;
                if claimed > 0 {
                    publish_event(tx, id, "", &event)?;
                    added += 1;
                }
            }
            Ok(())
        })?;
        Ok((added, warning))
    }
    pub(super) fn videos(
        &self,
        s: &Source,
        generation: i64,
        now: i64,
        f: &dyn Fetch,
    ) -> Result<()> {
        let key = s.id.strip_prefix("yt:").context("频道 ID 无效")?;
        let rss = || self.rss(key, now, f);
        let (feed, transport) = if f.youtube_enabled() {
            let previous = stream(&self.db(), &s.id, "video")?;
            let anchor = if previous.api_window.is_empty() {
                &previous.window
            } else {
                &previous.api_window
            };
            match youtube::videos(f, key, anchor) {
                Ok(feed) => (feed, "YouTube API"),
                Err(api) => (
                    rss().map_err(|err| anyhow::anyhow!("API：{api}，RSS：{err}"))?,
                    "RSS（API 请求失败）",
                ),
            }
        } else {
            (rss()?, "RSS")
        };
        self.commit_page(s, generation, |tx| {
            let mut state = stream(tx, &s.id, "video")?;
            let window: Vec<_> = feed.entry.iter().map(|v| v.id.clone()).collect();
            if !state.window.is_empty()
                && !window.is_empty()
                && !window.iter().any(|i| state.window.contains(i))
            {
                let hint = "部分更新可能缺失，建议缩短 YouTube 同步间隔";
                tx.execute("UPDATE subscriptions SET gap=? WHERE id=?", [hint, &s.id])?;
            }
            let valid = Regex::new("^[a-zA-Z0-9_-]{11}$")?;
            for v in feed.entry {
                let (event, skip) = v.event(&valid)?;
                record(
                    tx,
                    &s.id,
                    "",
                    &event,
                    !skip && state.baseline.is_some_and(|b| event.at > b),
                )?;
            }
            state.transport = Some(transport.into());
            if !window.is_empty() {
                if transport == "YouTube API" {
                    state.api_window = window.clone();
                } else if transport == "RSS" {
                    state.api_window.clear();
                } else if state.api_window.is_empty() {
                    state.api_window = state.window.clone();
                }
                state.window = window
            }
            state.baseline.get_or_insert(now);
            save(tx, &s.id, "video", &state)?;
            Ok(())
        })
    }
}

#[derive(Deserialize)]
struct Repo {
    id: u64,
    full_name: String,
    default_branch: String,
}
#[derive(Deserialize)]
struct Release {
    id: u64,
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
}
#[derive(Deserialize)]
struct Pull {
    number: u64,
    title: String,
    merged_at: Option<String>,
    base: Base,
    merge_commit_sha: Option<String>,
}
#[derive(Deserialize)]
struct Base {
    r#ref: String,
}
#[derive(Deserialize)]
struct Commit {
    sha: String,
    commit: Message,
}
#[derive(Deserialize)]
struct Message {
    message: String,
    committer: Time,
}
#[derive(Deserialize)]
struct Time {
    date: String,
}
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn api(s: &Source) -> String {
    format!(
        "https://api.github.com/repos/{}",
        s.url.trim_start_matches("https://github.com/")
    )
}
impl Glance {
    fn metadata(&self, f: &dyn Fetch, key: &str, now: i64) -> Result<Repo> {
        Ok(serde_json::from_str(
            &self
                .request(f, &format!("https://api.github.com/repos/{key}"), now)?
                .body,
        )?)
    }
    pub(super) fn github(
        &self,
        s: &Source,
        generation: i64,
        events: &[String],
        now: i64,
        f: &dyn Fetch,
    ) -> Result<()> {
        let meta = self.metadata(f, s.url.trim_start_matches("https://github.com/"), now)?;
        ensure!(s.id == format!("gh:{}", meta.id), "仓库 ID 已变更");
        let branch = if events.iter().any(|x| x != "release") {
            self.commits(s, generation, &meta.default_branch, events, now, f)
        } else {
            Ok(())
        };
        if events.iter().any(|x| x == "release") {
            self.releases(s, generation, now, f)?;
        }
        branch
    }
    fn releases(&self, s: &Source, generation: i64, now: i64, f: &dyn Fetch) -> Result<()> {
        let mut state = stream(&self.db(), &s.id, "release")?;
        let pre = Regex::new(r"(?i)\d[._-]?(alpha|beta|rc)(?:\d|[._+-]|$)")?;
        // Yield after three pages so that other repositories get a turn.
        let start_page = state.page.max(1);
        loop {
            if state.page >= start_page + 3 {
                return Err(YieldPage.into());
            }
            let page = state.page.max(1);
            let r = self.request(
                f,
                &format!("{}/releases?per_page=100&page={page}", api(s)),
                now,
            )?;
            let releases: Vec<Release> = serde_json::from_str(&r.body)?;
            self.commit_page(s, generation, |tx| {
                for rel in releases {
                    let Some(t) = rel.published_at else { continue };
                    if rel.draft || rel.prerelease || pre.is_match(&rel.tag_name) {
                        continue;
                    }
                    let event = Event {
                        key: format!("r:{}", rel.id),
                        kind: "release".into(),
                        title: format!("发布 {}", rel.tag_name),
                        url: format!("{}/releases/tag/{}", s.url, encode(&rel.tag_name)),
                        at: date(&t)?,
                        sha: String::new(),
                    };
                    record(tx, &s.id, "", &event, state.baseline.is_some())?;
                }
                state.page = if r.more { page + 1 } else { 0 };
                if !r.more {
                    state.baseline.get_or_insert(now);
                }
                save(tx, &s.id, "release", &state)?;
                Ok(())
            })?;
            if !r.more {
                return Ok(());
            }
        }
    }
    fn commits(
        &self,
        s: &Source,
        generation: i64,
        branch: &str,
        events: &[String],
        now: i64,
        f: &dyn Fetch,
    ) -> Result<()> {
        let mut state = stream(&self.db(), &s.id, "branch")?;
        let changed = state.branch != branch;
        if changed {
            state = Stream {
                branch: branch.into(),
                ..Default::default()
            };
        }
        let valid = Regex::new("^[0-9a-f]{40}$")?;
        // Yield after three pages so that other repositories get a turn.
        let start_page = state.page.max(1);
        loop {
            if state.page >= start_page + 3 {
                return Err(YieldPage.into());
            }
            let page = state.page.max(1);
            let mut url = Url::parse(&format!("{}/commits", api(s)))?;
            url.query_pairs_mut()
                .append_pair("sha", if page == 1 { branch } else { &state.anchor })
                .append_pair("per_page", "100")
                .append_pair("page", &page.to_string());
            let r = self.request(f, url.as_str(), now)?;
            let rows: Vec<Commit> = serde_json::from_str(&r.body)?;
            if page == 1 {
                state.anchor = rows.first().map(|c| c.sha.clone()).unwrap_or_default();
            }
            let initial = state.baseline.is_none();
            let mut done = initial || state.head.is_empty() && !r.more;
            for c in rows {
                ensure!(valid.is_match(&c.sha), "提交 SHA 无效");
                if c.sha == state.head {
                    done = true;
                    break;
                }
                let event = Event {
                    key: format!("c:{}", c.sha),
                    kind: "commit".into(),
                    title: c.commit.message.lines().next().unwrap_or("").into(),
                    url: format!("{}/commit/{}", s.url, c.sha),
                    at: date(&c.commit.committer.date)?,
                    sha: c.sha,
                };
                state.staged.push(event);
            }
            self.commit_page(s, generation, |db| {
                if changed && page == 1 {
                    db.execute("DELETE FROM pending WHERE source=?", [&s.id])?;
                }
                if done {
                    publish_commits(db, s, &mut state, events, now)?;
                } else if r.more {
                    state.page = page + 1;
                } else {
                    state.page = 0;
                    state.staged.clear();
                    let hint = "部分更新可能缺失，无法接续默认分支历史";
                    db.execute("UPDATE subscriptions SET gap=? WHERE id=?", [hint, &s.id])?;
                }
                save(db, &s.id, "branch", &state)
            })?;
            if done {
                return Ok(());
            }
            ensure!(r.more, "提交历史无法接续");
        }
    }
    pub(super) fn pulls(&self, s: &Source, generation: i64, now: i64, f: &dyn Fetch) -> Result<()> {
        let branch = stream(&self.db(), &s.id, "branch")?.branch;
        let baseline = stream(&self.db(), &s.id, "merged_pr")?
            .baseline
            .unwrap_or(now);
        for _ in 0..5 {
            let next: Option<(String, i64, i64)> = self
                .db()
                .query_row(
                    "SELECT sha,attempts,page FROM pending WHERE source=? AND retry<=?
             ORDER BY retry,rowid LIMIT 1",
                    params![s.id, now],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((sha, attempts, page)) = next else {
                break;
            };
            let r = self.request(
                f,
                &format!("{}/commits/{sha}/pulls?per_page=100&page={page}", api(s)),
                now,
            )?;
            let rows: Vec<Pull> = serde_json::from_str(&r.body)?;
            self.commit_page(s, generation, |tx| {
                let mut matched = false;
                for p in rows {
                    let Some(t) = p.merged_at else { continue };
                    if p.base.r#ref != branch || date(&t)? < baseline {
                        continue;
                    }
                    let merge = p.merge_commit_sha.unwrap_or_default();
                    matched |= merge == sha;
                    let event = Event {
                        key: format!("p:{}", p.number),
                        kind: "merged_pr".into(),
                        title: format!("合入 PR #{} · {}", p.number, p.title),
                        url: format!("{}/pull/{}", s.url, p.number),
                        at: date(&t)?,
                        sha: merge,
                    };
                    record(tx, &s.id, &branch, &event, true)?;
                }
                if r.more {
                    tx.execute(
                        "UPDATE pending SET page=page+1 WHERE source=? AND sha=?",
                        [&s.id, &sha],
                    )?;
                } else if matched || attempts >= 2 {
                    tx.execute(
                        "DELETE FROM pending WHERE source=? AND sha=?",
                        [&s.id, &sha],
                    )?;
                } else {
                    tx.execute(
                        "UPDATE pending SET page=1,attempts=attempts+1,retry=? WHERE
             source=? AND sha=?",
                        params![now + if attempts == 0 { 600 } else { 86400 }, s.id, sha],
                    )?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
