use super::{error, reminder, Reminder, Result, Store, FIELDS, PAGE_SIZE};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

pub(super) fn initialize(conn: &Connection) -> Result<()> {
    conn.execute_batch("CREATE TEMP TABLE overdue_session(token TEXT PRIMARY KEY);
        CREATE TEMP TABLE overdue_selection(id TEXT PRIMARY KEY, picked INTEGER NOT NULL DEFAULT 0);
        CREATE TEMP TRIGGER overdue_deleted AFTER DELETE ON main.reminders
        BEGIN DELETE FROM overdue_selection WHERE id=OLD.id; END;
        CREATE TEMP TRIGGER overdue_changed AFTER UPDATE OF done,due,title,series_id ON main.reminders
        WHEN NEW.done IS NOT NULL OR OLD.due != NEW.due OR OLD.title != NEW.title OR OLD.series_id IS NOT NEW.series_id
        BEGIN DELETE FROM overdue_selection WHERE id=OLD.id; END;").map_err(error)
}

#[derive(Serialize)]
pub struct Group {
    item: Reminder,
    series: Option<String>,
    count: u32,
    picked: u32,
}

#[derive(Serialize)]
pub struct Page {
    rows: Vec<Group>,
    pages: u32,
    index: u32,
    total: u32,
    picked: u32,
    singles: u32,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Selection {
    Begin,
    Close,
    All { checked: bool },
    Series { id: String, checked: bool },
    Item { id: String, checked: bool },
    Complete,
    Skip,
}

fn active(conn: &Connection, token: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM overdue_session WHERE token=?1)",
        [token],
        |r| r.get(0),
    )
    .map_err(error)
}

impl Store {
    pub fn overdue_page(
        &self,
        at: i64,
        token: Option<&str>,
        series: Option<&str>,
        index: u32,
    ) -> Result<Page> {
        let (source, picked) = if let Some(token) = token {
            if !active(&self.0, token)? {
                return Err("批量选择已过期，请重新进入".into());
            }
            ("reminders JOIN overdue_selection USING(id)", "picked")
        } else {
            ("reminders", "0")
        };
        let from = format!("FROM {source} WHERE done IS NULL AND due<=?1");
        let (total, picked_count, singles) = self.0.query_row(
            &format!("SELECT COUNT(*),coalesce(sum({picked}),0),coalesce(sum(({picked}) AND series_id IS NULL),0) {from}"),
            [at], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        ).map_err(error)?;
        let group_by = if series.is_some() {
            "id"
        } else {
            "series_id IS NULL, coalesce(series_id,id)"
        };
        let groups = format!("{from} AND (?2 IS NULL OR series_id=?2) GROUP BY {group_by}");
        let count: u32 = self
            .0
            .query_row(
                &format!("SELECT COUNT(*) FROM (SELECT 1 {groups})"),
                params![at, series],
                |r| r.get(0),
            )
            .map_err(error)?;
        let pages = count.div_ceil(PAGE_SIZE);
        let index = index.min(pages.saturating_sub(1));
        // With a single MIN aggregate, SQLite takes the representative row from the earliest occurrence.
        let sql = format!(
            "SELECT {FIELDS},series_id,count(*),sum({picked}),min(due) AS first_due {groups}
                           ORDER BY first_due,coalesce(series_id,id),id LIMIT ?3 OFFSET ?4"
        );
        let mut stmt = self.0.prepare_cached(&sql).map_err(error)?;
        let rows = stmt
            .query_map(params![at, series, PAGE_SIZE, index * PAGE_SIZE], |r| {
                Ok(Group {
                    item: reminder(r)?,
                    series: r.get(10)?,
                    count: r.get(11)?,
                    picked: r.get(12)?,
                })
            })
            .map_err(error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(error)?;
        Ok(Page {
            rows,
            pages,
            index,
            total,
            picked: picked_count,
            singles,
        })
    }

    pub fn overdue_select(&mut self, token: &str, action: Selection, at: i64) -> Result<usize> {
        let tx = self.0.transaction().map_err(error)?;
        let mut changed = 0;
        if matches!(action, Selection::Begin) {
            tx.execute_batch("DELETE FROM overdue_selection; DELETE FROM overdue_session;")
                .map_err(error)?;
            tx.execute("INSERT INTO overdue_session VALUES(?1)", [token])
                .map_err(error)?;
            tx.execute("INSERT INTO overdue_selection(id) SELECT id FROM reminders WHERE done IS NULL AND due<=?1", [at]).map_err(error)?;
        } else if !active(&tx, token)? {
            if matches!(action, Selection::Close) {
                return Ok(0);
            }
            return Err("批量选择已过期，请重新进入".into());
        } else {
            match action {
                Selection::Begin => unreachable!(),
                Selection::Close => {
                    tx.execute_batch("DELETE FROM overdue_selection; DELETE FROM overdue_session;")
                        .map_err(error)?;
                }
                Selection::All { checked } => {
                    tx.execute("UPDATE overdue_selection SET picked=?1", [checked])
                        .map_err(error)?;
                }
                Selection::Series { id, checked } => {
                    tx.execute("UPDATE overdue_selection SET picked=?2 WHERE id IN (SELECT id FROM reminders WHERE series_id=?1)", params![id,checked]).map_err(error)?;
                }
                Selection::Item { id, checked } => {
                    tx.execute(
                        "UPDATE overdue_selection SET picked=?2 WHERE id=?1",
                        params![id, checked],
                    )
                    .map_err(error)?;
                }
                Selection::Complete | Selection::Skip => {
                    let skip = matches!(action, Selection::Skip);
                    let eligible = "FROM reminders JOIN overdue_selection USING(id) WHERE picked=1 AND done IS NULL AND due<=?1";
                    if skip
                        && tx
                            .query_row(
                                &format!(
                                    "SELECT EXISTS(SELECT 1 {eligible} AND series_id IS NULL)"
                                ),
                                [at],
                                |r| r.get::<_, bool>(0),
                            )
                            .map_err(error)?
                    {
                        return Err("只有重复提醒可以跳过本次".into());
                    }
                    let heads: Vec<String> = tx
                        .prepare(&format!("SELECT id {eligible} AND nominal IS NOT NULL"))
                        .map_err(error)?
                        .query_map([at], |r| r.get(0))
                        .map_err(error)?
                        .collect::<rusqlite::Result<_>>()
                        .map_err(error)?;
                    for id in heads {
                        Self::advance(&tx, &id, at)?;
                    }
                    let operation = if skip {
                        "DELETE FROM reminders"
                    } else {
                        "UPDATE reminders SET done=?1,updated=?1"
                    };
                    changed = tx
                        .execute(
                            &format!("{operation} WHERE id IN (SELECT id {eligible})"),
                            [at],
                        )
                        .map_err(error)?;
                    tx.execute_batch("DELETE FROM overdue_selection; DELETE FROM overdue_session;")
                        .map_err(error)?;
                }
            }
        }
        tx.commit().map_err(error)?;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Change;

    #[test]
    fn overdue_batches_freeze_membership_across_pages_and_preserve_series() {
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        for id in ["series-a", "series-b"] {
            s.change(
                serde_json::from_value(serde_json::json!({
                    "kind":"create", "id":id, "title":"喝水", "due":1000, "hourly":true
                }))
                .unwrap(),
                0,
            )
            .unwrap();
        }
        for n in 0..45 {
            s.0.execute(
                "INSERT INTO reminders(id,title,due,created,updated,series_id,hourly)
                VALUES(?1,'喝水',2,1,1,'series-a',1)",
                [format!("old-{n:02}")],
            )
            .unwrap();
        }
        s.0.execute_batch(
            "INSERT INTO reminders(id,title,due,created,updated) VALUES
            ('single','喝水',10,1,1),('later','稍后到期',1100,1,1);",
        )
        .unwrap();
        s.overdue_select("test", Selection::Begin, 1000).unwrap();
        let list = s.overdue_page(1000, Some("test"), None, 0).unwrap();
        assert_eq!((list.rows.len(), list.total), (3, 48));
        assert_eq!(list.rows[0].count, 46);
        let page = s
            .overdue_page(1000, Some("test"), Some("series-a"), 1)
            .unwrap();
        assert_eq!((page.pages, page.rows.len()), (2, 6));
        s.overdue_select("test", Selection::All { checked: true }, 1200)
            .unwrap();
        assert!(s.overdue_select("test", Selection::Skip, 1200).is_err());
        s.overdue_select("test", Selection::All { checked: false }, 1200)
            .unwrap();
        s.overdue_select(
            "test",
            Selection::Series {
                id: "series-a".into(),
                checked: true,
            },
            1200,
        )
        .unwrap();
        s.overdue_select(
            "test",
            Selection::Item {
                id: "old-01".into(),
                checked: false,
            },
            1200,
        )
        .unwrap();
        let mixed = s.overdue_page(1200, Some("test"), None, 0).unwrap();
        assert_eq!(
            (mixed.picked, mixed.rows[0].picked, mixed.singles),
            (45, 45, 0)
        );
        s.change(
            Change::Snooze {
                id: "old-02".into(),
            },
            1200,
        )
        .unwrap();
        assert_eq!(s.overdue_select("test", Selection::Skip, 1200).unwrap(), 44);
        assert!(s.overdue_select("test", Selection::Skip, 1200).is_err());
        assert_eq!(s.overdue_page(1200, None, None, 0).unwrap().total, 4);
        let next: usize = s.0.query_row("SELECT count(*) FROM reminders WHERE series_id='series-a' AND nominal IS NOT NULL AND due>1200",[],|r|r.get(0)).unwrap();
        assert_eq!(next, 1);

        s.overdue_select("complete", Selection::Begin, 1200)
            .unwrap();
        s.overdue_select("complete", Selection::All { checked: true }, 1200)
            .unwrap();
        // Even a new row backdated to before the snapshot must not be touched.
        s.0.execute(
            "INSERT INTO reminders(id,title,due,created,updated) VALUES('new','补录',5,1201,1201)",
            [],
        )
        .unwrap();
        assert_eq!(
            s.overdue_select("complete", Selection::Complete, 1201)
                .unwrap(),
            4
        );
        let remaining = s.overdue_page(1201, None, None, 0).unwrap();
        assert_eq!(remaining.rows[0].item.id, "new");
        assert_eq!(remaining.total, 1);
    }
}
