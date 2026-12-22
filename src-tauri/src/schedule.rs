use super::*;
#[derive(Serialize)]
pub struct Status {
    #[serde(flatten)]
    pub source: Source,
    pub events: Vec<String>,
    pub last: Option<i64>,
    pub next: i64,
    pub transport: Option<String>,
    pub error: Option<String>,
    pub gap: Option<String>,
    pub failed: bool,
    pub quota: i64,
    pub busy: bool,
    #[serde(skip)]
    regular: i64,
    #[serde(skip)]
    pub(crate) generation: i64,
}
impl Glance {
    pub fn schedule_youtube(&self) -> Result<()> {
        self.db().execute(
            "UPDATE subscriptions SET retry=1 WHERE enabled AND platform='youtube'",
            [],
        )?;
        Ok(())
    }
    pub fn status(&self, now: i64) -> Result<Vec<Status>> {
        let db = self.db();
        let mut stmt = db.prepare(
            "SELECT
             id,name,url,platform,events,last_ok,retry,first_error,error,gap,generation,(SELECT
             min(retry) FROM pending WHERE source=id),
             (SELECT json_extract(data,'$.transport') FROM sync_state WHERE source=id AND stream='video')
             FROM subscriptions WHERE
             enabled ORDER BY attempted,id",
        )?;
        let mut rows = stmt.query([])?;
        let mut result = vec![];
        while let Some(r) = rows.next()? {
            let source = Source {
                id: r.get(0)?,
                name: r.get(1)?,
                url: r.get(2)?,
                platform: r.get(3)?,
            };
            let last: Option<i64> = r.get(5)?;
            let retry: i64 = r.get(6)?;
            let quota = if source.platform == "github" {
                setting(&db, "quota")?
            } else {
                0
            };
            let pending: Option<i64> = r.get(11)?;
            let interval = setting(&db, &source.platform)?;
            let regular = last.map_or(0, |t| t + interval * 60);
            let next = if retry > 0 {
                retry
            } else {
                regular.min(pending.unwrap_or(i64::MAX))
            }
            .max(quota);
            let busy = self.active.lock().unwrap().contains(&source.id);
            result.push(Status {
                source,
                events: serde_json::from_str(&r.get::<_, String>(4)?)?,
                last,
                next,
                transport: r.get(12)?,
                error: r.get(8)?,
                gap: r.get(9)?,
                failed: r.get::<_, Option<i64>>(7)?.is_some_and(|t| now - t > 1800) && quota <= now,
                quota,
                busy,
                regular,
                generation: r.get(10)?,
            });
        }
        Ok(result)
    }
    pub fn due(&self, now: i64) -> Result<Vec<String>> {
        Ok(self
            .status(now)?
            .into_iter()
            .filter(|s| s.next <= now && !s.busy)
            .map(|s| s.source.id)
            .collect())
    }
    pub fn refresh(&self, id: &str, now: i64, f: &dyn Fetch, manual: bool) -> Result<()> {
        if !self.active.lock().unwrap().insert(id.into()) {
            return Ok(());
        }
        let result = self.sync(id, now, f, manual);
        self.active.lock().unwrap().remove(id);
        result
    }
    fn sync(&self, id: &str, now: i64, f: &dyn Fetch, manual: bool) -> Result<()> {
        let Some(job) = self.status(now)?.into_iter().find(|s| s.source.id == id) else {
            return Ok(());
        };
        if job.quota > now || !manual && job.next > now {
            return Ok(());
        }
        let generation = job.generation;
        let s = &job.source;
        let retry_regular = stream(&self.db(), id, "retry")?.baseline.is_some();
        let regular = manual || s.platform == "youtube" || job.regular <= now || retry_regular;
        self.db().execute(
            "UPDATE subscriptions SET attempted=(SELECT max(attempted)+1 FROM
             subscriptions) WHERE id=?",
            [id],
        )?;
        let primary = if !regular {
            Ok(())
        } else if s.platform == "youtube" {
            self.videos(s, generation, now, f)
        } else {
            self.github(s, generation, &job.events, now, f)
        };
        let completed = regular && primary.is_ok();
        let pending = if s.platform == "github" {
            self.pulls(s, generation, now, f)
        } else {
            Ok(())
        };
        let result = primary.and(pending);
        let quota = if s.platform == "github" {
            self.quota()?
        } else {
            0
        };
        let deferred = result.as_ref().is_err_and(|e| e.is::<YieldPage>());
        self.commit_page(s, generation, |db| {
            if completed {
                db.execute(
                    "UPDATE subscriptions SET last_ok=? WHERE id=?",
                    params![now, id],
                )?;
            }
            save(
                db,
                id,
                "retry",
                &Stream {
                    baseline: (regular && !completed).then_some(now),
                    ..Default::default()
                },
            )?;
            match &result {
                Ok(()) => {
                    db.execute(
                        "UPDATE subscriptions SET
             retry=0,error=NULL,failures=0,first_error=NULL WHERE id=?",
                        [id],
                    )?;
                }
                Err(_) if quota > now || deferred => {
                    db.execute(
                        "UPDATE subscriptions SET
             retry=?,first_error=NULL,failures=0,error=NULL WHERE id=?",
                        params![quota.max(now + 1), id],
                    )?;
                }
                Err(err) => {
                    db.execute(
                        "UPDATE subscriptions SET retry=?1 + min(CASE WHEN platform='youtube' THEN 1200 ELSE 3600 END,60 << min(failures,6))
             +
             abs(random()%30),first_error=coalesce(first_error,?1),failures=failures+1,error=?2
             WHERE id=?3",
                        params![now, err.to_string(), id],
                    )?;
                }
            }
            Ok(())
        })?;
        if deferred {
            return Ok(());
        }
        result
    }
}
