pub mod overdue;
mod reschedule;
use chrono::Datelike;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub type Result<T> = std::result::Result<T, String>;
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
pub fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub due: i64,
    pub done: Option<i64>,
    notification_failed: bool,
    pub repeat_days: u32,
    pub hourly: bool,
    pub month_day: Option<u32>,
    centered: bool,
    manual: bool,
}
const FIELDS: &str =
    "id,title,due,done,notification_failed,repeat_days,hourly,month_day,centered,manual";

fn reminder(row: &Row<'_>) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: row.get(0)?,
        title: row.get(1)?,
        due: row.get(2)?,
        done: row.get(3)?,
        notification_failed: row.get(4)?,
        repeat_days: row.get(5)?,
        hourly: row.get(6)?,
        month_day: row.get(7)?,
        centered: row.get(8)?,
        manual: row.get(9)?,
    })
}

#[derive(Serialize)]
pub struct Summary {
    next: Option<Reminder>,
    upcoming: Vec<Reminder>,
    overdue: i64,
    today: DayCounts,
}

#[derive(Serialize)]
struct DayCounts {
    total: i64,
    overdue: i64,
    completed: i64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Change {
    Create {
        id: String,
        title: String,
        due: i64,
        #[serde(default, rename = "repeatDays")]
        repeat_days: u32,
        #[serde(default)]
        hourly: bool,
        #[serde(default)]
        monthly: bool,
        centered: Option<bool>,
        manual: Option<bool>,
    },
    Edit {
        centered: Option<bool>,
        manual: Option<bool>,
        id: String,
        title: String,
        due: i64,
    },
    Reschedule {
        id: String,
        #[serde(rename = "expectedDue")]
        expected_due: i64,
        due: i64,
    },
    Complete {
        id: String,
    },
    Skip {
        id: String,
    },
    EndSeries {
        id: String,
    },
    Snooze {
        id: String,
    },
    Delete {
        id: String,
    },
}

pub fn delivery_preference(conn: &Connection, key: &str, explicit: Option<bool>) -> Result<bool> {
    if let Some(value) = explicit {
        return Ok(value);
    }
    conn.query_row(
        "SELECT coalesce((SELECT value FROM preferences WHERE key=?1),'true') = 'true'",
        [key],
        |r| r.get(0),
    )
    .map_err(error)
}

#[derive(Debug, Serialize)]
pub struct DueGroup {
    pub manual: bool,
    pub count: usize,
    pub first: Reminder,
}
impl DueGroup {
    pub fn message(&self) -> String {
        if self.count > 1 {
            return format!("有 {} 条提醒到时间了", self.count);
        }
        let label = match (
            self.first.hourly,
            self.first.month_day,
            self.first.repeat_days,
        ) {
            (true, _, _) => "每小时",
            (_, Some(_), _) => "每月",
            (_, _, 1) => "每天",
            (_, _, 7) => "每周",
            _ => return self.first.title.clone(),
        };
        format!("{} · {label}", self.first.title)
    }
}
#[derive(Serialize)]
pub struct CenterPage {
    pub batch: i64,
    pub stamp: i64,
    pub group: DueGroup,
    pub extra: usize,
}

#[derive(Default)]
pub struct DueBatch {
    pub center: Option<DueGroup>,
    pub system: Option<String>,
}

const PAGE_SIZE: u32 = 40;

#[derive(Serialize)]
pub struct ReminderPage {
    items: Vec<Reminder>,
    index: u32,
    pages: u32,
}

pub struct Store(pub Connection);
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::initialize(Connection::open(path).map_err(error)?)
    }
    fn initialize(mut conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=3000;")
            .map_err(error)?;
        let version: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(error)?;
        if version > 7 {
            return Err("数据版本较新，请使用更新版本的桌角日历".into());
        }
        if version == 0 {
            let tx = conn.transaction().map_err(error)?;
            tx.execute_batch(
                "CREATE TABLE reminders (
                id TEXT PRIMARY KEY, title TEXT NOT NULL, due INTEGER NOT NULL,
                done INTEGER, notified INTEGER, notification_failed INTEGER NOT NULL DEFAULT 0,
                created INTEGER NOT NULL, updated INTEGER NOT NULL
            );
            CREATE INDEX due_order ON reminders(due,id);
            CREATE INDEX pending_order ON reminders(due,id) WHERE done IS NULL;
            CREATE INDEX alarm_order ON reminders(due) WHERE done IS NULL AND notified IS NULL;
            CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO preferences VALUES ('pinned','true'), ('transparency','20'), ('welcomePending','true');
            PRAGMA user_version=1;",
            )
            .map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if version < 2 {
            let tx = conn.transaction().map_err(error)?;
            tx.execute_batch("ALTER TABLE reminders ADD COLUMN repeat_days INTEGER NOT NULL DEFAULT 0 CHECK(repeat_days IN (0,1,7));
                ALTER TABLE reminders ADD COLUMN series_id TEXT;
                ALTER TABLE reminders ADD COLUMN nominal TEXT;
                CREATE INDEX series_members ON reminders(series_id) WHERE series_id IS NOT NULL;
                CREATE UNIQUE INDEX series_head ON reminders(series_id) WHERE nominal IS NOT NULL;
                CREATE INDEX series_due ON reminders(due) WHERE nominal IS NOT NULL;
                PRAGMA user_version=2;").map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if version < 3 {
            let tx = conn.transaction().map_err(error)?;
            tx.execute_batch(
                "ALTER TABLE reminders ADD COLUMN hourly INTEGER NOT NULL DEFAULT 0
                CHECK(hourly IN (0,1) AND (hourly=0 OR repeat_days=0));
                PRAGMA user_version=3;",
            )
            .map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if version < 4 {
            let tx = conn.transaction().map_err(error)?;
            tx.execute_batch("ALTER TABLE reminders ADD COLUMN month_day INTEGER
                CHECK(month_day IS NULL OR (month_day BETWEEN 1 AND 31 AND hourly=0 AND repeat_days=0));
                PRAGMA user_version=4;").map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if version < 5 {
            let tx = conn.transaction().map_err(error)?;
            tx.execute_batch("ALTER TABLE reminders ADD COLUMN centered INTEGER NOT NULL DEFAULT 0 CHECK(centered IN (0,1));
                PRAGMA user_version=5;").map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if version < 6 {
            let tx = conn.transaction().map_err(error)?;
            tx.execute_batch("ALTER TABLE reminders ADD COLUMN manual INTEGER NOT NULL DEFAULT 0 CHECK(manual IN (0,1));
                PRAGMA user_version=6;").map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if version < 7 {
            let tx = conn.transaction().map_err(error)?;
            tx.execute_batch(
                "ALTER TABLE reminders ADD COLUMN slot TEXT;
                PRAGMA user_version=7;",
            )
            .map_err(error)?;
            tx.commit().map_err(error)?;
        }
        // The popup queue belongs to this running instance. Edits, completion, deletion
        // and restore invalidate queued occurrences in the same transaction.
        conn.execute_batch("CREATE TEMP TABLE center_queue(id TEXT PRIMARY KEY, batch INTEGER NOT NULL, stamp INTEGER NOT NULL);
            CREATE INDEX temp.queue_order ON center_queue(batch);
            CREATE TEMP TRIGGER center_changed AFTER UPDATE OF notified,done,due ON main.reminders
            WHEN NEW.done IS NOT NULL OR NEW.notified IS NULL OR OLD.due != NEW.due
            BEGIN DELETE FROM center_queue WHERE id=OLD.id; END;
            CREATE TEMP TRIGGER center_deleted AFTER DELETE ON main.reminders
            BEGIN DELETE FROM center_queue WHERE id=OLD.id; END;").map_err(error)?;
        overdue::initialize(&conn)?;
        Ok(Self(conn))
    }
    pub fn summary(&self, at: i64, day: [i64; 2]) -> Result<Summary> {
        let next = self
            .0
            .query_row(
                &format!(
                    "SELECT {FIELDS} FROM reminders WHERE done IS NULL ORDER BY due,id LIMIT 1"
                ),
                [],
                reminder,
            )
            .optional()
            .map_err(error)?;
        let overdue = self
            .0
            .query_row(
                "SELECT COUNT(*) FROM reminders WHERE done IS NULL AND due<=?1",
                [at],
                |r| r.get(0),
            )
            .map_err(error)?;
        let upcoming = self
            .0
            .prepare_cached(&format!(
            "SELECT {FIELDS} FROM reminders WHERE done IS NULL AND due>?1 ORDER BY due,id LIMIT 3"
        ))
            .map_err(error)?
            .query_map([at], reminder)
            .map_err(error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(error)?;
        let today = self
            .0
            .query_row(
                "SELECT count(*), count(CASE WHEN done IS NULL AND due<=?3 THEN 1 END), count(done)
             FROM reminders WHERE due>=?1 AND due<?2",
                params![day[0], day[1], at],
                |r| {
                    Ok(DayCounts {
                        total: r.get(0)?,
                        overdue: r.get(1)?,
                        completed: r.get(2)?,
                    })
                },
            )
            .map_err(error)?;
        Ok(Summary {
            next,
            upcoming,
            overdue,
            today,
        })
    }
    pub fn reminder_by_id(&self, id: &str) -> Result<Option<Reminder>> {
        self.0
            .query_row(
                &format!("SELECT {FIELDS} FROM reminders WHERE id=?1"),
                [id],
                reminder,
            )
            .optional()
            .map_err(error)
    }

    pub fn find_pending(
        &self,
        title: &str,
        due: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Reminder>> {
        let mut stmt = self
            .0
            .prepare_cached(&format!(
                "SELECT {FIELDS} FROM reminders WHERE done IS NULL AND instr(title,?1)>0
             AND (?2 IS NULL OR due=?2) ORDER BY due,id LIMIT ?3"
            ))
            .map_err(error)?;
        let rows = stmt
            .query_map(params![title, due, limit], reminder)
            .map_err(error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(error)
    }

    pub fn repeat_rule(&self, id: &str) -> Result<String> {
        // The head retains the intended local time even when this occurrence was moved.
        let (days, hourly, month_day, nominal): (u32, bool, Option<u32>, Option<String>) = self
            .0
            .query_row(
                "SELECT r.repeat_days,r.hourly,r.month_day,coalesce(r.nominal,r.slot,head.nominal) FROM reminders r
             LEFT JOIN reminders head ON head.series_id=r.series_id AND head.nominal IS NOT NULL
             WHERE r.id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(error)?;
        if hourly {
            return Ok("每小时一次".into());
        }
        if days == 0 && month_day.is_none() {
            return Ok("不重复".into());
        }
        let planned: chrono::NaiveDateTime =
            nominal.ok_or("缺少重复计划")?.parse().map_err(error)?;
        let time = planned.format("%H:%M");
        if let Some(day) = month_day {
            let short_month = if day > 28 {
                "，短月在月末提醒"
            } else {
                ""
            };
            return Ok(format!("每月 {day} 日 {time}{short_month}"));
        }
        if days == 7 {
            let weekday = ["一", "二", "三", "四", "五", "六", "日"]
                [planned.weekday().num_days_from_monday() as usize];
            return Ok(format!("每周{weekday} {time}"));
        }
        Ok(format!("每天 {time}"))
    }

    pub fn counts(&self, boundaries: &[i64]) -> Result<Vec<i64>> {
        if boundaries.len() != 43 || boundaries.windows(2).any(|p| p[0] > p[1]) {
            return Err("日期范围无效".into());
        }
        let mut stmt = self
            .0
            .prepare_cached("SELECT COUNT(*) FROM reminders WHERE due>=?1 AND due<?2")
            .map_err(error)?;
        boundaries
            .windows(2)
            .map(|p| {
                stmt.query_row(params![p[0], p[1]], |r| r.get(0))
                    .map_err(error)
            })
            .collect()
    }
    pub fn page(
        &self,
        start: i64,
        end: i64,
        completed: bool,
        requested_page: u32,
    ) -> Result<ReminderPage> {
        let status = if completed {
            "done IS NOT NULL"
        } else {
            "done IS NULL"
        };
        let filter = format!("FROM reminders WHERE due>=?1 AND due<?2 AND {status}");
        let total: u32 = self
            .0
            .prepare_cached(&format!("SELECT COUNT(*) {filter}"))
            .map_err(error)?
            .query_row(params![start, end], |row| row.get(0))
            .map_err(error)?;
        let pages = total.div_ceil(PAGE_SIZE);
        let index = requested_page.min(pages.saturating_sub(1));
        let sql = format!("SELECT {FIELDS} {filter} ORDER BY due,id LIMIT ?3 OFFSET ?4");
        let mut stmt = self.0.prepare_cached(&sql).map_err(error)?;
        let items = stmt
            .query_map(params![start, end, PAGE_SIZE, index * PAGE_SIZE], reminder)
            .map_err(error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(error)?;
        Ok(ReminderPage {
            items,
            index,
            pages,
        })
    }
    // Only the next occurrence carries a nominal date. Once consumed, retries
    // and actions on old occurrences cannot schedule another successor.
    fn advance(tx: &rusqlite::Transaction<'_>, id: &str, at: i64) -> Result<()> {
        let head: Option<(String, String, u32, String, bool, Option<u32>, bool, bool)> = tx.query_row(
            "SELECT nominal,title,repeat_days,series_id,hourly,month_day,centered,manual FROM reminders WHERE id=?1 AND nominal IS NOT NULL",
            [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        ).optional().map_err(error)?;
        if let Some((nominal, title, days, series, hourly, month_day, centered, manual)) = head {
            let (next, due) = crate::recurrence::next(
                nominal.parse().map_err(error)?,
                days,
                hourly,
                month_day,
                at,
            )?;
            tx.execute(
                "UPDATE reminders SET slot=nominal,nominal=NULL WHERE id=?1",
                [id],
            )
            .map_err(error)?;
            tx.execute(
                "INSERT INTO reminders(id,title,due,repeat_days,series_id,nominal,created,updated,hourly,month_day,centered,manual)
                        VALUES(lower(hex(randomblob(16))),?1,?2,?3,?4,?5,?6,?6,?7,?8,?9,?10)",
                params![title, due, days, series, format!("{next:?}"), at, hourly, month_day, centered, manual],
            )
            .map_err(error)?;
        }
        Ok(())
    }
    pub fn change(&mut self, change: Change, at: i64) -> Result<()> {
        if let Change::Create { id, title, due, .. } | Change::Edit { id, title, due, .. } = &change
        {
            let count = title.trim().chars().count();
            if id.is_empty() || !(1..=120).contains(&count) || *due <= at {
                return Err("请输入 1–120 字的提醒内容，并选择未来的时间".into());
            }
        }
        let tx = self.0.transaction().map_err(error)?;
        let result = match change {
            Change::Create {
                id,
                title,
                due,
                repeat_days,
                hourly,
                monthly,
                centered,
                manual,
            } => {
                if !matches!(repeat_days, 0 | 1 | 7)
                    || ((hourly || monthly) && repeat_days != 0)
                    || (hourly && monthly)
                {
                    return Err("不支持的重复周期".into());
                }
                let centered = delivery_preference(&tx, "defaultCentered", centered)?;
                let manual = delivery_preference(&tx, "defaultManual", manual)?;
                let planned = if hourly {
                    Some(crate::recurrence::utc(due)?)
                } else if repeat_days == 0 && !monthly {
                    None
                } else {
                    Some(crate::recurrence::civil(due)?)
                };
                let month_day = planned.filter(|_| monthly).map(|date| date.day());
                let nominal = planned.map(|date| format!("{date:?}"));
                let inserted = tx.execute(
                    "INSERT INTO reminders(id,title,due,created,updated,repeat_days,series_id,nominal,hourly,month_day,centered,manual)
                     VALUES(?1,?2,?3,?4,?4,?5,CASE WHEN ?6 IS NOT NULL THEN ?1 END,?6,?7,?8,?9,?10) ON CONFLICT(id) DO NOTHING",
                    params![id,title.trim(),due,at,repeat_days,nominal,hourly,month_day,centered,centered && manual],
                ).map_err(error)?;
                if inserted == 0 {
                    let matches: bool = tx.query_row(
                        "SELECT title=?2 AND due=?3 AND repeat_days=?4 AND hourly=?5 AND (month_day IS NOT NULL)=?6
                         FROM reminders WHERE id=?1",
                        params![id, title.trim(), due, repeat_days, hourly, monthly],
                        |row| row.get(0),
                    ).map_err(error)?;
                    if !matches {
                        return Err(
                            "该请求编号已用于其他内容或原提醒已有变动，请在 MyTip 核对".into()
                        );
                    }
                }
                Ok(inserted)
            }
            Change::Edit {
                id,
                title,
                due,
                centered,
                manual,
            } => {
                Self::advance(&tx, &id, at)?;
                tx.execute("UPDATE reminders SET title=?2,due=?3,centered=coalesce(?5,centered),manual=coalesce(?5,centered) AND coalesce(?6,manual),notified=NULL,notification_failed=0,updated=?4
                    WHERE id=?1 AND done IS NULL", params![id,title.trim(),due,at,centered,manual])
            }
            Change::Reschedule {
                id,
                expected_due,
                due,
            } => {
                reschedule::from_occurrence(&tx, &id, expected_due, due, at)?;
                Ok(0)
            }
            Change::Complete { id } => {
                Self::advance(&tx, &id, at)?;
                tx.execute(
                    "UPDATE reminders SET done=?2,updated=?2 WHERE id=?1 AND done IS NULL",
                    params![id, at],
                )
            }
            Change::Snooze { id } => {
                Self::advance(&tx, &id, at)?;
                tx.execute(
                    "UPDATE reminders SET due=?2,updated=?3,notified=NULL,notification_failed=0
                    WHERE id=?1 AND done IS NULL",
                    params![id, at + 600_000, at],
                )
            }
            Change::Skip { id } => {
                Self::advance(&tx, &id, at)?;
                tx.execute(
                    "DELETE FROM reminders WHERE id=?1 AND series_id IS NOT NULL AND done IS NULL",
                    [id],
                )
            }
            Change::EndSeries { id } => {
                let series: Option<String> = tx.query_row(
                    "SELECT series_id FROM reminders WHERE id=?1 AND done IS NULL AND series_id IS NOT NULL",
                    [id], |r| r.get(0),
                ).optional().map_err(error)?;
                if let Some(series) = series {
                    tx.execute(
                        "DELETE FROM reminders WHERE series_id=?1 AND done IS NULL",
                        [&series],
                    )
                    .map_err(error)?;
                    tx.execute(
                        "UPDATE reminders SET series_id=NULL,repeat_days=0,hourly=0,month_day=NULL,slot=NULL WHERE series_id=?1",
                        [series],
                    )
                    .map_err(error)?;
                }
                Ok(0)
            }
            Change::Delete { id } => {
                Self::advance(&tx, &id, at)?;
                tx.execute("DELETE FROM reminders WHERE id=?1", [id])
            }
        };
        result.map_err(error)?;
        tx.commit().map_err(error)
    }
    // Recompute only future series heads after a system clock/zone event.
    // One-off edits, snoozes and already-processed occurrences retain their instant.
    pub fn rebase_series(&mut self) -> Result<()> {
        use crate::recurrence::{civil, resolve};
        let tx = self.0.transaction().map_err(error)?;
        {
            let mut heads = tx
                .prepare(
                    "SELECT id, nominal, due FROM reminders
                WHERE nominal IS NOT NULL AND hourly=0 ORDER BY series_id",
                )
                .map_err(error)?;
            let mut rows = heads.query([]).map_err(error)?;
            while let Some(row) = rows.next().map_err(error)? {
                let id: String = row.get(0).map_err(error)?;
                let nominal = row
                    .get::<_, String>(1)
                    .map_err(error)?
                    .parse()
                    .map_err(error)?;
                let due = row.get(2).map_err(error)?;
                if civil(due)? != nominal {
                    let new_due = resolve(nominal)?;
                    if due != new_due {
                        tx.execute(
                            "UPDATE reminders SET due=?2 WHERE id=?1",
                            params![id, new_due],
                        )
                        .map_err(error)?;
                    }
                }
            }
        }
        tx.commit().map_err(error)
    }
    pub fn next_alarm(&self) -> Result<Option<i64>> {
        self.0
            .query_row(
                "SELECT MIN(due) FROM reminders WHERE done IS NULL AND notified IS NULL",
                [],
                |r| r.get(0),
            )
            .map_err(error)
    }
    // Mark the complete batch before submitting one OS notification. Pending items remain
    // visible on the card even if the OS rejects delivery or the process terminates.
    pub fn take_due(&mut self, at: i64) -> Result<DueBatch> {
        self.process_due(at, true)
    }
    pub fn recover_due(&mut self, at: i64) -> Result<DueBatch> {
        self.process_due(at, false)
    }
    fn process_due(&mut self, at: i64, enqueue: bool) -> Result<DueBatch> {
        let tx = self.0.transaction().map_err(error)?;
        let mut batch = DueBatch::default();
        {
            // Only the count is shown for a group. A singleton also carries its item.
            let mut stmt = tx
                .prepare_cached(&format!(
                    "SELECT {FIELDS},count(*),max(manual) FROM reminders
                WHERE done IS NULL AND notified IS NULL AND due<=?1 GROUP BY centered"
                ))
                .map_err(error)?;
            let mut rows = stmt.query([at]).map_err(error)?;
            while let Some(row) = rows.next().map_err(error)? {
                let group = DueGroup {
                    first: reminder(row).map_err(error)?,
                    count: row.get(10).map_err(error)?,
                    manual: row.get(11).map_err(error)?,
                };
                if group.first.centered {
                    batch.center = Some(group);
                } else {
                    batch.system = Some(group.message());
                }
            }
        }
        if batch.center.is_none() && batch.system.is_none() {
            return Ok(batch);
        }
        if enqueue && batch.center.is_some() {
            // Use a process-local sequence: wall-clock corrections must not reuse a window identity.
            static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
            let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            tx.execute(
                "INSERT INTO center_queue SELECT id,?2,?1 FROM reminders
                WHERE centered=1 AND done IS NULL AND notified IS NULL AND due<=?1",
                params![at, seq],
            )
            .map_err(error)?;
        }
        let mut head = tx.prepare_cached("SELECT id FROM reminders WHERE nominal IS NOT NULL AND due<=?1 ORDER BY due LIMIT 1").map_err(error)?;
        while let Some(id) = head
            .query_row([at], |r| r.get::<_, String>(0))
            .optional()
            .map_err(error)?
        {
            Self::advance(&tx, &id, at)?;
        }
        drop(head);
        tx.execute(
            "UPDATE reminders SET notified=?1 WHERE done IS NULL AND notified IS NULL AND due<=?1",
            [at],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(batch)
    }
    pub fn center_page(&self) -> Result<Option<CenterPage>> {
        // Read at most one batch of reminder records; count later arrivals on the queue index.
        self.0
            .query_row(
                &format!(
                    "SELECT {FIELDS},count(*),max(manual),q.batch,q.stamp,
            (SELECT count(*) FROM center_queue WHERE batch>q.batch)
            FROM center_queue q JOIN reminders USING(id)
            WHERE q.batch=(SELECT min(batch) FROM center_queue) GROUP BY q.batch"
                ),
                [],
                |r| {
                    Ok(CenterPage {
                        batch: r.get(12)?,
                        stamp: r.get(13)?,
                        extra: r.get(14)?,
                        group: DueGroup {
                            first: reminder(r)?,
                            count: r.get(10)?,
                            manual: r.get(11)?,
                        },
                    })
                },
            )
            .optional()
            .map_err(error)
    }
    pub fn dismiss_batch(&self, batch: i64) -> Result<()> {
        self.0
            .execute("DELETE FROM center_queue WHERE batch=?1", [batch])
            .map_err(error)?;
        Ok(())
    }
    pub fn popup_pending(&self, id: &str, notified: i64) -> Result<bool> {
        self.0.query_row("SELECT EXISTS(SELECT 1 FROM reminders WHERE id=?1 AND notified=?2 AND done IS NULL AND centered=1)",
          params![id,notified], |r|r.get(0)).map_err(error)
    }
    pub fn clear_welcome(&self) -> Result<()> {
        self.0
            .execute("DELETE FROM preferences WHERE key='welcomePending'", [])
            .map_err(error)?;
        Ok(())
    }
    pub fn pref(&self, key: &str) -> Result<Option<String>> {
        self.0
            .query_row("SELECT value FROM preferences WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(error)
    }
    pub fn set_pref(&self, key: &str, value: &str) -> Result<()> {
        self.0.execute("INSERT INTO preferences(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key,value]).map_err(error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn local(date: &str) -> i64 {
        use chrono::TimeZone;
        chrono::Local
            .from_local_datetime(&date.parse().unwrap())
            .earliest()
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn home_separates_overdue_and_future_across_day_boundaries() {
        let s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        for (id, due, done) in [
            ("yesterday", 9, None),
            ("at", 12, None),
            ("done", 13, Some(12)),
            ("b", 17, None),
            ("a", 17, None),
            ("later", 100, None),
            ("last", 200, None),
        ] {
            s.0.execute(
                "INSERT INTO reminders(id,title,due,done,created,updated) VALUES(?1,?1,?2,?3,0,0)",
                params![id, due, done],
            )
            .unwrap();
        }
        let home = s.summary(12, [10, 20]).unwrap();
        assert_eq!(home.overdue, 2);
        assert_eq!(
            (home.today.total, home.today.overdue, home.today.completed),
            (4, 1, 1)
        );
        assert_eq!(
            home.upcoming
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "later"]
        );
        assert!(s.summary(200, [200, 210]).unwrap().upcoming.is_empty());
    }

    #[test]
    fn delivery_defaults_apply_only_to_new_occurrences_without_overrides() {
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        for (id, extra) in [
            ("original", serde_json::json!({"hourly":true})),
            ("use-default", serde_json::json!({})),
            ("override", serde_json::json!({"centered":true})),
        ] {
            if id == "use-default" {
                s.set_pref("defaultCentered", "false").unwrap();
                s.set_pref("defaultManual", "false").unwrap();
            }
            let mut action = serde_json::json!({"kind":"create", "id":id, "title":id, "due":100});
            action
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            s.change(serde_json::from_value(action).unwrap(), 0)
                .unwrap();
        }
        let batch = s.take_due(100).unwrap();
        assert_eq!(batch.system.as_deref(), Some("use-default"));
        let center = batch.center.unwrap();
        assert_eq!(center.count, 2);
        assert!(center.manual);
        let settings = |id: &str| {
            s.0.query_row(
                "SELECT centered,manual FROM reminders WHERE id=?1",
                [id],
                |r| Ok((r.get::<_, bool>(0)?, r.get::<_, bool>(1)?)),
            )
            .unwrap()
        };
        assert_eq!(settings("override"), (true, false));
        assert_eq!(settings("original"), (true, true));
        assert!(s.take_due(3_600_100).unwrap().center.unwrap().manual);
    }

    #[test]
    fn center_queue_keeps_the_active_batch_and_each_reminders_dwell_choice() {
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        for (id, due, manual) in [
            ("first", 10, None),
            ("auto", 20, Some(false)),
            ("sticky", 20, Some(true)),
            ("last", 30, Some(false)),
        ] {
            let mut input = serde_json::json!({"kind":"create","id":id,"title":id,"due":due});
            if let Some(value) = manual {
                input["manual"] = value.into();
            }
            s.change(serde_json::from_value(input).unwrap(), 0).unwrap();
        }
        s.take_due(10).unwrap();
        s.take_due(20).unwrap();
        s.take_due(30).unwrap();
        let first = s.center_page().unwrap().unwrap();
        assert!(first.group.manual);
        assert_eq!((first.group.first.id.as_str(), first.extra), ("first", 3));
        s.change(Change::Complete { id: "first".into() }, 31)
            .unwrap();
        s.dismiss_batch(first.batch).unwrap();
        let second = s.center_page().unwrap().unwrap();
        assert_eq!(
            (second.group.count, second.group.manual, second.extra),
            (2, true, 1)
        );
        s.change(
            Change::Snooze {
                id: "sticky".into(),
            },
            32,
        )
        .unwrap();
        let second = s.center_page().unwrap().unwrap();
        assert!(!second.group.manual);
        s.dismiss_batch(second.batch).unwrap();
        let last = s.center_page().unwrap().unwrap();
        assert_eq!(
            (last.group.first.id.as_str(), last.group.manual, last.extra),
            ("last", false, 0)
        );
        s.dismiss_batch(last.batch).unwrap();
        assert!(s.center_page().unwrap().is_none());
        assert_eq!(s.summary(32, [0, 0]).unwrap().overdue, 2);
    }

    #[test]
    fn version_five_reminder_keeps_auto_dismiss_on_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calendar.sqlite3");
        {
            let s = Store::open(&path).unwrap();
            s.0.execute_batch("INSERT INTO reminders(id,title,due,created,updated,centered) VALUES('old','旧提醒',10,0,0,1);
                ALTER TABLE reminders DROP COLUMN slot; ALTER TABLE reminders DROP COLUMN manual; PRAGMA user_version=5;").unwrap();
        }
        let mut s = Store::open(&path).unwrap();
        assert!(!s.take_due(10).unwrap().center.unwrap().manual);
    }

    #[test]
    fn delivery_defaults_groups_and_guards_snoozed_occurrences() {
        let mut store = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let at = local("2030-03-05T10:00:00");
        for (id, extra) in [
            ("a", serde_json::json!({ "hourly": true })),
            ("b", serde_json::json!({})),
            ("c", serde_json::json!({"centered":false})),
        ] {
            let mut create = serde_json::json!({"kind":"create","id":id,"title":id,"due":at});
            create
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            store
                .change(serde_json::from_value(create).unwrap(), at - 1)
                .unwrap();
        }
        let batch = store.take_due(at).unwrap();
        assert_eq!(batch.center.unwrap().count, 2);
        assert_eq!(batch.system.as_deref(), Some("c"));
        assert!(store.popup_pending("a", at).unwrap());
        store.change(Change::Snooze { id: "a".into() }, at).unwrap();
        assert!(!store.popup_pending("a", at).unwrap());
        let next = store.take_due(at + 600_000).unwrap().center.unwrap();
        assert_eq!(next.first.id, "a");
        assert_eq!(next.count, 1);
        let next = store.take_due(at + 3_600_000).unwrap().center.unwrap();
        assert!(next.first.hourly && next.first.centered && next.manual);
    }

    #[test]
    fn weekly_recovery_and_repeat_actions_do_not_duplicate_successors() {
        let path = std::env::temp_dir().join(format!("mytip-weekly-{}.db", std::process::id()));
        let due = local("2028-02-25T17:00:00");
        let recovery = local("2028-05-02T11:00:00");
        {
            let mut s = Store::open(&path).unwrap();
            s.change(
                Change::Create {
                    id: "weekly".into(),
                    title: "周报".into(),
                    due,
                    repeat_days: 7,
                    hourly: false,
                    monthly: false,
                    centered: Some(false),
                    manual: Some(false),
                },
                due - 1,
            )
            .unwrap();
        }
        let mut s = Store::open(&path).unwrap();
        assert_eq!(
            s.take_due(recovery).unwrap().system,
            Some("周报 · 每周".into())
        );
        assert_eq!(s.summary(recovery, [0, 0]).unwrap().overdue, 1);
        assert_eq!(s.next_alarm().unwrap(), Some(local("2028-05-05T17:00:00")));
        assert!(s.take_due(recovery).unwrap().system.is_none());
        for _ in 0..2 {
            s.change(
                Change::Complete {
                    id: "weekly".into(),
                },
                recovery,
            )
            .unwrap();
        }
        let next = s.summary(recovery, [0, 0]).unwrap().next.unwrap();
        s.change(
            Change::Skip {
                id: next.id.clone(),
            },
            recovery,
        )
        .unwrap();
        s.change(Change::Skip { id: next.id }, recovery).unwrap();
        let next = s.summary(recovery, [0, 0]).unwrap().next.unwrap();
        assert_eq!(next.due, local("2028-05-12T17:00:00"));
        s.change(Change::EndSeries { id: next.id }, recovery)
            .unwrap();
        assert!(s.next_alarm().unwrap().is_none());
        assert_eq!(s.page(0, recovery, true, 0).unwrap().items.len(), 1);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn snooze_and_edit_affect_only_one_daily_occurrence() {
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let due = local("2028-02-29T23:55:00");
        s.change(
            Change::Create {
                id: "daily".into(),
                title: "原题".into(),
                due,
                repeat_days: 1,
                hourly: false,
                monthly: false,
                centered: Some(false),
                manual: Some(false),
            },
            due - 1000,
        )
        .unwrap();
        s.change(Change::Snooze { id: "daily".into() }, due)
            .unwrap();
        s.change(
            Change::Edit {
                centered: None,
                manual: None,
                id: "daily".into(),
                title: "仅本次".into(),
                due: due + 700000,
            },
            due,
        )
        .unwrap();
        assert_eq!(s.repeat_rule("daily").unwrap(), "每天 23:55");
        assert_eq!(
            s.take_due(due + 700000).unwrap().system,
            Some("仅本次 · 每天".into())
        );
        assert_eq!(s.next_alarm().unwrap(), Some(local("2028-03-01T23:55:00")));
        assert_eq!(
            s.take_due(local("2028-03-01T23:55:00")).unwrap().system,
            Some("原题 · 每天".into())
        );
    }

    #[test]
    fn hourly_snooze_midnight_and_missed_intervals_preserve_phase() {
        const HOUR: i64 = 3_600_000;
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let due = local("2028-02-29T23:15:00");
        s.change(
            Change::Create {
                id: "hourly".into(),
                title: "喝水".into(),
                due,
                repeat_days: 0,
                hourly: true,
                monthly: false,
                centered: Some(false),
                manual: Some(false),
            },
            due - 1000,
        )
        .unwrap();
        s.change(
            Change::Snooze {
                id: "hourly".into(),
            },
            due,
        )
        .unwrap();
        assert_eq!(
            s.take_due(due + 600_000).unwrap().system,
            Some("喝水 · 每小时".into())
        );
        s.rebase_series().unwrap();
        assert_eq!(s.next_alarm().unwrap(), Some(due + HOUR));
        let resumed = due + 105 * HOUR + 900_000;
        assert_eq!(
            s.take_due(resumed).unwrap().system,
            Some("喝水 · 每小时".into())
        );
        assert_eq!(s.take_due(resumed).unwrap().system, None);
        assert_eq!(s.next_alarm().unwrap(), Some(due + 106 * HOUR));
        assert_eq!(
            s.0.query_row("SELECT count(*) FROM reminders", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
    }

    #[test]
    fn monthly_short_months_and_offline_recovery_keep_original_date() {
        let mut store = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let due = local("2027-12-31T09:15:00");
        store
            .change(
                Change::Create {
                    id: "bills".into(),
                    title: "账单".into(),
                    due,
                    repeat_days: 0,
                    hourly: false,
                    monthly: true,
                    centered: Some(false),
                    manual: Some(false),
                },
                due - 1,
            )
            .unwrap();
        store
            .change(Change::Snooze { id: "bills".into() }, due)
            .unwrap();
        assert_eq!(
            store.repeat_rule("bills").unwrap(),
            "每月 31 日 09:15，短月在月末提醒"
        );
        store.take_due(due + 600_000).unwrap();
        for date in [
            "2028-01-31T09:15:00",
            "2028-02-29T09:15:00",
            "2028-03-31T09:15:00",
        ] {
            let expected = local(date);
            assert_eq!(store.next_alarm().unwrap(), Some(expected));
            assert_eq!(
                store.take_due(expected).unwrap().system,
                Some("账单 · 每月".into())
            );
        }
        let resumed = local("2030-02-28T09:14:00");
        store.take_due(resumed).unwrap();
        let february = local("2030-02-28T09:15:00");
        assert_eq!(store.next_alarm().unwrap(), Some(february));
        store.take_due(february).unwrap();
        assert_eq!(
            store.next_alarm().unwrap(),
            Some(local("2030-03-31T09:15:00"))
        );
        assert_eq!(
            store
                .0
                .query_row("SELECT count(*) FROM reminders", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            7
        );
    }

    #[test]
    fn clock_change_rebases_series_head_only() {
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let due = local("2028-03-06T09:00:00");
        s.change(
            Change::Create {
                id: "head".into(),
                title: "晨会".into(),
                due,
                repeat_days: 1,
                hourly: false,
                monthly: false,
                centered: Some(false),
                manual: Some(false),
            },
            due - 1,
        )
        .unwrap();
        s.0.execute("UPDATE reminders SET due=due-3600000 WHERE id='head'", [])
            .unwrap();
        s.rebase_series().unwrap();
        assert_eq!(s.next_alarm().unwrap(), Some(due));
        s.change(Change::Snooze { id: "head".into() }, due).unwrap();
        s.rebase_series().unwrap();
        assert_eq!(s.next_alarm().unwrap(), Some(due + 600000));
    }

    #[test]
    fn upgrades_version_one_without_changing_existing_reminders_or_preferences() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE reminders(id TEXT PRIMARY KEY,title TEXT,due INTEGER,done INTEGER,notified INTEGER,notification_failed INTEGER,created INTEGER,updated INTEGER);
            CREATE TABLE preferences(key TEXT PRIMARY KEY,value TEXT);
            INSERT INTO reminders VALUES('old','原提醒',123,NULL,124,0,3,4);
            INSERT INTO preferences VALUES('pinned','true'); PRAGMA user_version=1;").unwrap();
        let mut s = Store::initialize(db).unwrap();
        assert_eq!(s.pref("pinned").unwrap().unwrap(), "true");
        let old = s.summary(200, [0, 0]).unwrap().next.unwrap();
        assert_eq!((old.id.as_str(), old.due, old.repeat_days), ("old", 123, 0));
        assert!(s.take_due(200).unwrap().system.is_none());
        assert_eq!(
            s.0.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
    }

    #[test]
    fn edits_and_completion_invalidate_old_alarms() {
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let id = String::from("one");
        s.change(
            Change::Create {
                id: id.clone(),
                title: "初稿".into(),
                due: 200,
                repeat_days: 0,
                hourly: false,
                monthly: false,
                centered: Some(false),
                manual: Some(false),
            },
            100,
        )
        .unwrap();
        s.change(
            Change::Edit {
                centered: None,
                manual: None,
                id: id.clone(),
                title: "改期".into(),
                due: 300,
            },
            110,
        )
        .unwrap();
        assert!(s.take_due(200).unwrap().system.is_none());
        assert_eq!(s.take_due(300).unwrap().system, Some("改期".into()));
        assert!(s.take_due(301).unwrap().system.is_none());
        s.change(Change::Snooze { id: id.clone() }, 310).unwrap();
        assert_eq!(s.next_alarm().unwrap(), Some(600310));
        s.change(Change::Complete { id }, 400).unwrap();
        assert!(s.next_alarm().unwrap().is_none());
        assert_eq!(s.page(0, 700000, true, 0).unwrap().items.len(), 1);
    }
    #[test]
    fn busy_day_paginates_without_loading_history() {
        let s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        s.0.execute_batch(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<10000)
            INSERT INTO reminders(id,title,due,done,created,updated)
            SELECT printf('history-%05d',i),'历史提醒',i,i,0,0 FROM n;
            WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<199)
            INSERT INTO reminders(id,title,due,created,updated)
            SELECT printf('today-%03d',i),'当日提醒',20000+i,0,0 FROM n;",
        )
        .unwrap();
        let grid: Vec<i64> = (0..43).map(|day| day * 1000).collect();
        assert_eq!(s.counts(&grid).unwrap()[20], 200);
        let first = s.page(20000, 21000, false, 0).unwrap();
        let second = s.page(20000, 21000, false, 1).unwrap();
        assert_eq!(first.pages, 5);
        assert_eq!(first.items.len(), 40);
        assert_eq!(first.items[39].id, "today-039");
        assert_eq!(second.items[0].id, "today-040");
        assert_eq!(s.page(20000, 21000, false, u32::MAX).unwrap().index, 4);
        s.0.execute("DELETE FROM reminders WHERE due>=20160", [])
            .unwrap();
        assert_eq!(s.page(20000, 21000, false, 4).unwrap().index, 3);
        let empty = s.page(30000, 31000, false, 4).unwrap();
        assert_eq!((empty.index, empty.pages, empty.items.len()), (0, 0, 0));
        assert_eq!(s.summary(20000, [0, 0]).unwrap().overdue, 1);
        assert_eq!(s.next_alarm().unwrap(), Some(20000));
    }

    #[test]
    fn recovery_preserves_overdue_and_groups_a_batch() {
        let path = std::env::temp_dir().join(format!(
            "mytip-test-{}-{}.sqlite",
            std::process::id(),
            now()
        ));
        {
            let mut s = Store::open(&path).unwrap();
            for id in ["a", "b"] {
                s.change(
                    Change::Create {
                        id: id.into(),
                        title: id.into(),
                        due: 500,
                        repeat_days: 0,
                        hourly: false,
                        monthly: false,
                        centered: Some(false),
                        manual: Some(false),
                    },
                    100,
                )
                .unwrap();
            }
        }
        let mut s = Store::open(&path).unwrap();
        assert_eq!(
            s.take_due(600).unwrap().system.as_deref(),
            Some("有 2 条提醒到时间了")
        );
        assert!(s.take_due(601).unwrap().system.is_none());
        assert_eq!(s.summary(601, [0, 0]).unwrap().overdue, 2);
        assert_eq!(
            s.counts(&(0..43).map(|i| i * 100).collect::<Vec<_>>())
                .unwrap()[5],
            2
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
