use super::*;
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

const SERVICE: &str = "local.glance.inbox";
const ACCOUNT: &str = "youtube-data-api";
#[derive(Default)]
pub(super) enum Credential {
    #[default]
    Missing,
    Unavailable,
    Key(String),
}

impl Http {
    pub fn load_youtube_key(&self) {
        *self.1.lock().unwrap() = match get_generic_password(SERVICE, ACCOUNT) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Credential::Key)
                .unwrap_or(Credential::Unavailable),
            Err(e) if e.code() == -25300 => Credential::Missing,
            Err(_) => Credential::Unavailable,
        };
    }
    pub fn youtube_status(&self) -> &'static str {
        match *self.1.lock().unwrap() {
            Credential::Missing => "rss",
            Credential::Unavailable => "locked",
            Credential::Key(_) => "api",
        }
    }
    pub fn set_youtube_key(&self, key: Option<String>) -> Result<()> {
        if let Some(key) = key {
            let key = key.trim();
            ensure!(
                !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
                "请检查 API Key 格式"
            );
            let probe = Http(self.0.clone(), Mutex::new(Credential::Key(key.into())));
            videos(&probe, "UC_x5XG1OV2P6uZZ5FSM9Ttw", &[])?;
            let mut current = self.1.lock().unwrap();
            set_generic_password(SERVICE, ACCOUNT, key.as_bytes()).context("无法写入钥匙串")?;
            *current = Credential::Key(key.into());
        } else {
            let mut current = self.1.lock().unwrap();
            if let Err(e) = delete_generic_password(SERVICE, ACCOUNT) {
                ensure!(e.code() == -25300, "无法从钥匙串移除密钥");
            }
            *current = Credential::Missing;
        }
        Ok(())
    }
    pub(super) fn api_request(&self, resource: &str, params: &[(&str, &str)]) -> Result<Value> {
        ensure!(
            matches!(resource, "channels" | "playlistItems"),
            "无效的 API 请求"
        );
        let mut header = {
            let guard = self.1.lock().unwrap();
            let Credential::Key(key) = &*guard else {
                bail!("未配置密钥")
            };
            reqwest::header::HeaderValue::from_str(key).context("密钥格式错误")?
        };
        header.set_sensitive(true);
        let r = self
            .0
            .get(format!(
                "https://youtube.googleapis.com/youtube/v3/{resource}"
            ))
            .query(params)
            .header("x-goog-api-key", header)
            .send()
            .context("无法连接 YouTube API")?;
        ensure!(
            r.status().is_success(),
            "YouTube API HTTP {}，请检查密钥、API 权限及配额",
            r.status().as_u16()
        );
        serde_json::from_reader(r.take(2_000_000)).context("YouTube API 响应无效")
    }
}

pub(super) fn channel(f: &dyn Fetch, key: &str) -> Result<(Source, String)> {
    let filter = if let Some(handle) = key.strip_prefix("/@") {
        ("forHandle", handle)
    } else {
        ("id", key)
    };
    let data = f.youtube_get("channels", &[("part", "snippet,contentDetails"), filter])?;
    let item = &data["items"][0];
    let id = item["id"].as_str().context("找不到频道")?;
    ensure!(
        Regex::new("^UC[-_a-zA-Z0-9]{22}$")?.is_match(id) && (key.starts_with("/@") || key == id),
        "频道 ID 无效"
    );
    let uploads = item
        .pointer("/contentDetails/relatedPlaylists/uploads")
        .and_then(Value::as_str)
        .context("找不到上传列表")?;
    Ok((
        Source {
            id: format!("yt:{id}"),
            name: item["snippet"]["title"]
                .as_str()
                .context("缺少频道名称")?
                .into(),
            url: format!("https://www.youtube.com/channel/{id}"),
            platform: "youtube".into(),
        },
        uploads.into(),
    ))
}

pub(super) fn videos(f: &dyn Fetch, key: &str, previous: &[String]) -> Result<Feed> {
    Ok(fetch_pages(f, key, Scan::Sync(previous))?.0)
}

enum Scan<'a> {
    Sync(&'a [String]),
    History(i64),
}

pub(super) fn history(f: &dyn Fetch, key: &str, since: i64) -> Result<(Feed, bool)> {
    fetch_pages(f, key, Scan::History(since))
}

// The flag is true when the page limit was reached before the requested boundary.
fn fetch_pages(f: &dyn Fetch, key: &str, scan: Scan<'_>) -> Result<(Feed, bool)> {
    let (source, uploads) = channel(f, key)?;
    let mut feed = Feed {
        title: source.name,
        entry: vec![],
    };
    let mut token = String::new();
    let valid = Regex::new("^[a-zA-Z0-9_-]{11}$")?;
    // Bound catch-up work even if the old videos have all been removed.
    for _ in 0..5 {
        let mut params = vec![
            ("part", "snippet,contentDetails"),
            ("playlistId", uploads.as_str()),
            ("maxResults", "50"),
        ];
        if !token.is_empty() {
            params.push(("pageToken", &token));
        }
        let data = f.youtube_get("playlistItems", &params)?;
        let mut newest = None;
        for item in data["items"].as_array().context("上传列表无效")? {
            let details = &item["contentDetails"];
            let id = details["videoId"].as_str().context("缺少视频 ID")?;
            ensure!(valid.is_match(id), "视频 ID 无效");
            let Some(published) = details["videoPublishedAt"].as_str() else {
                continue;
            };
            let at = date(published).context("视频发布时间无效")?;
            newest = Some(at.max(newest.unwrap_or(i64::MIN)));
            feed.entry.push(Video {
                id: id.into(),
                title: item["snippet"]["title"]
                    .as_str()
                    .context("缺少视频标题")?
                    .into(),
                published: published.into(),
                link: vec![],
                live: None,
                stream: None,
            });
        }
        let done = match scan {
            Scan::Sync(previous) => {
                previous.is_empty() || feed.entry.iter().any(|v| previous.contains(&v.id))
            }
            // Scan past overlapping IDs. A whole older page is a better
            // stopping point than a single out-of-order publication.
            Scan::History(since) => newest.is_some_and(|at| at < since),
        };
        let Some(next) = data["nextPageToken"].as_str().filter(|_| !done) else {
            return Ok((feed, false));
        };
        token = next.into();
    }
    Ok((feed, true))
}
