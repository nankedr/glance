use super::*;
#[derive(Deserialize)]
struct Config {
    version: u32,
    subscriptions: Vec<Subscription>,
    #[serde(default)]
    preferences: Preferences,
}
#[derive(Deserialize)]
struct Subscription {
    url: String,
    events: Vec<String>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    unread_only: Option<bool>,
    sync_interval_minutes: Option<Intervals>,
}
#[derive(Deserialize)]
struct Intervals {
    github: Option<u32>,
    youtube: Option<u32>,
}

impl Glance {
    pub fn change(&self, id: &str, events: Option<Vec<String>>) -> Result<()> {
        let job = self
            .status(0)?
            .into_iter()
            .find(|s| s.source.id == id)
            .context("订阅不存在")?;
        if let Some(ref e) = events {
            providers::validate(&job.source, e)?;
        }
        let mut db = self.db();
        let tx = db.transaction()?;
        check(&tx, &job.source, job.generation)?;
        let next = events.as_deref().unwrap_or_default();
        for stream in ["release", "merged_pr", "commit", "branch", "video"] {
            if !next
                .iter()
                .any(|x| x == stream || stream == "branch" && x != "release")
            {
                tx.execute(
                    "DELETE FROM sync_state WHERE source=? AND stream=?",
                    [id, stream],
                )?;
            }
        }
        if !next.iter().any(|x| x == "merged_pr") {
            tx.execute("DELETE FROM pending WHERE source=?", [id])?;
        }
        tx.execute("UPDATE subscriptions SET
             generation=generation+1,enabled=?,events=?,last_ok=NULL,first_error=NULL,retry=0,error=NULL,failures=0,gap=CASE
             WHEN ? THEN gap END WHERE id=?",params![events.is_some(),serde_json::to_string(next)?,events.is_some(),id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn set_unread_only(&self, enabled: bool) -> Result<()> {
        self.db()
            .execute("UPDATE settings SET value=? WHERE key='unread'", [enabled])?;
        Ok(())
    }
    pub fn intervals(&self, github: u32, youtube: u32) -> Result<()> {
        ensure!(github > 0 && youtube > 0, "间隔必须为正整数");
        let mut db = self.db();
        let tx = db.transaction()?;
        for (key, value) in [("github", github), ("youtube", youtube)] {
            tx.execute(
                "UPDATE settings SET value=? WHERE key=?",
                params![value, key],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn export(&self) -> Result<Value> {
        let mut subscriptions = self.status(0)?;
        subscriptions.sort_by(|a, b| a.source.id.cmp(&b.source.id));
        let rows: Vec<_> = subscriptions
            .iter()
            .map(|s| json!({"url":s.source.url,"events":s.events}))
            .collect();
        let db = self.db();
        Ok(
            json!({"version":1,"subscriptions":rows,"preferences":{"unreadOnly":setting(&db,"unread")?!=0,"syncIntervalMinutes":{"github":setting(&db,"github")?,"youtube":setting(&db,"youtube")?}}}),
        )
    }
    pub fn import(&self, value: Value, f: &dyn Fetch) -> Result<Vec<String>> {
        let cfg: Config = serde_json::from_value(value).context("配置格式错误")?;
        ensure!(cfg.version == 1, "不支持的配置版本");
        for row in &cfg.subscriptions {
            let (platform, _) = providers::parse(&row.url)?;
            providers::validate_events(platform, &row.events)?;
        }
        if let Some(i) = cfg.preferences.sync_interval_minutes {
            let github = setting(&self.db(), "github")? as u32;
            let youtube = setting(&self.db(), "youtube")? as u32;
            self.intervals(i.github.unwrap_or(github), i.youtube.unwrap_or(youtube))?;
        }
        if let Some(u) = cfg.preferences.unread_only {
            self.set_unread_only(u)?;
        }
        Ok(cfg
            .subscriptions
            .into_iter()
            .map(|row| {
                let result = self
                    .preview(&row.url, f)
                    .and_then(|s| self.add(&s, &row.events));
                format!(
                    "{} · {}",
                    row.url,
                    result
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "正在建立基线".into())
                )
            })
            .collect())
    }
}
