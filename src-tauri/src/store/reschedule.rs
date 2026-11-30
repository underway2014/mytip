use super::{error, Result};
use crate::recurrence;
use chrono::Datelike;
use rusqlite::{params, OptionalExtension, Transaction};

struct Occurrence {
    id: String,
    done: bool,
    head: bool,
    slot: Option<String>,
    due: i64,
}

impl Occurrence {
    fn planned(&self, hourly: bool) -> Result<chrono::NaiveDateTime> {
        match &self.slot {
            Some(slot) => slot.parse().map_err(error),
            // Older backups retain the due time of detached occurrences.
            None if hourly => recurrence::utc(self.due),
            None => recurrence::civil(self.due),
        }
    }
}

pub(super) fn from_occurrence(
    tx: &Transaction<'_>,
    id: &str,
    expected_due: i64,
    due: i64,
    at: i64,
) -> Result<()> {
    let (series, rowid, current, days, hourly, month_day): (
        String,
        Option<i64>,
        i64,
        u32,
        bool,
        Option<u32>,
    ) = tx
        .query_row(
            "SELECT series_id,CASE WHEN nominal IS NULL THEN rowid END,due,repeat_days,hourly,month_day FROM reminders
             WHERE id=?1 AND done IS NULL AND series_id IS NOT NULL",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()
        .map_err(error)?
        .ok_or("这次重复提醒已被处理，请返回列表")?;
    if !hourly && month_day.is_none() && !matches!(days, 1 | 7) {
        return Err("重复计划的周期无效".into());
    }
    if current == due {
        return Ok(());
    }
    if current != expected_due {
        return Err("提醒时间已改变，请返回详情后重试".into());
    }
    if due <= at {
        return Err("请选择未来的时间".into());
    }

    let first = if hourly {
        recurrence::utc(due)?
    } else {
        recurrence::civil(due)?
    };
    // Successors are appended as the scheduler advances. Sorting by due would
    // move earlier snoozed occurrences across the user's chosen boundary.
    let mut query = tx
        .prepare(
            "SELECT id,done IS NOT NULL,nominal IS NOT NULL,coalesce(nominal,slot),due FROM reminders
         WHERE series_id=?1 AND (rowid>=?2 OR nominal IS NOT NULL)
         ORDER BY nominal IS NOT NULL,rowid",
        )
        .map_err(error)?;
    let members = query
        .query_map(params![series, rowid], |r| {
            Ok(Occurrence {
                id: r.get(0)?,
                done: r.get(1)?,
                head: r.get(2)?,
                slot: r.get(3)?,
                due: r.get(4)?,
            })
        })
        .map_err(error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(error)?;
    let selected = members
        .first()
        .filter(|member| member.id == id)
        .ok_or("重复计划无效")?;
    let head = members
        .last()
        .filter(|member| member.head)
        .ok_or("重复计划缺少下一次提醒")?;
    let old_start = selected.planned(hourly)?;
    let old_end = head.planned(hourly)?;
    if let Some(day) = month_day {
        if first.day() != day.min(u32::from(first.num_days_in_month())) {
            return Err(format!(
                "该计划在每月 {day} 日提醒，请选择相应日期，短月请选择月末"
            ));
        }
    }
    let mut update = tx.prepare(
        "UPDATE reminders SET due=?2,nominal=?3,slot=?4,updated=?5,notified=NULL,notification_failed=0
         WHERE id=?1 AND done IS NULL"
    ).map_err(error)?;
    let mut period = 0u32;
    for (index, member) in members.iter().enumerate() {
        if index > 0 {
            period = period.checked_add(1).ok_or("重复日期超出范围")?;
        }
        if member.done {
            continue;
        }
        if index > 0 {
            // An old one-off edit may have moved its due date beyond the series
            // head. Only a stored slot identifies that occurrence with certainty.
            let old_slot = member.planned(hourly)?;
            if member.slot.is_some() || old_slot <= old_end {
                let offset = recurrence::periods_between(
                    old_start,
                    old_slot,
                    days,
                    hourly,
                    month_day.is_some(),
                );
                if offset > i64::from(period) {
                    period = u32::try_from(offset).map_err(error)?;
                }
            }
        }
        let (planned, next_due) = if index == 0 {
            (first, due)
        } else {
            recurrence::at_period(first, period, days, hourly, month_day)?
        };
        let stamp = format!("{planned:?}");
        update
            .execute(params![
                member.id,
                next_due,
                member.head.then_some(&stamp),
                (!member.head).then_some(&stamp),
                at
            ])
            .map_err(error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::backup;
    use crate::store::{Change, Store};
    use rusqlite::Connection;

    fn head(s: &Store) -> String {
        s.0.query_row(
            "SELECT id FROM reminders WHERE nominal IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn rescheduling_a_notified_occurrence_preserves_history_and_survives_restore() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calendar.sqlite3");
        let mut s = Store::open(&path).unwrap();
        let start = 2_400_000_000_000;
        let hour = 3_600_000;
        let new_due = start + 10 * hour;
        s.change(
            serde_json::from_value(serde_json::json!({
                "kind":"create","id":"first","title":"喝水","due":start,"hourly":true
            }))
            .unwrap(),
            start - 1,
        )
        .unwrap();
        s.take_due(start).unwrap(); // Earlier overdue occurrence.
        let selected = head(&s);
        s.take_due(start + hour).unwrap();
        let finished = head(&s);
        s.change(
            Change::Complete {
                id: finished.clone(),
            },
            start + hour,
        )
        .unwrap();
        let future = head(&s);
        let change = |expected_due, due| Change::Reschedule {
            id: selected.clone(),
            expected_due,
            due,
        };
        s.change(change(start + hour, new_due), start + hour)
            .unwrap();
        s.change(change(start + hour, new_due), start + hour)
            .unwrap(); // Retry.
        assert!(s
            .change(change(start + hour, new_due + 1), start + hour)
            .is_err());
        assert!(!s.popup_pending(&selected, start + hour).unwrap());
        assert_eq!(s.summary(start + hour, [0, 0]).unwrap().overdue, 1);
        assert_eq!(s.next_alarm().unwrap(), Some(new_due));
        drop(s);

        let s = Store::open(&path).unwrap();
        assert_eq!(s.next_alarm().unwrap(), Some(new_due));
        let json = dir.path().join("calendar.json");
        backup::export(&path, &json).unwrap();
        let mut restored = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        backup::preview(&json)
            .unwrap()
            .restore(&mut restored, dir.path())
            .unwrap();
        let item = |id: &str| {
            restored
                .0
                .query_row("SELECT due,done FROM reminders WHERE id=?1", [id], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
                })
                .unwrap()
        };
        assert_eq!(item("first"), (start, None));
        assert_eq!(item(&selected), (new_due, None));
        assert_eq!(item(&finished), (start + 2 * hour, Some(start + hour)));
        assert_eq!(item(&future), (new_due + 2 * hour, None));
        assert!(restored
            .take_due(start + 3 * hour)
            .unwrap()
            .center
            .is_none());
        assert_eq!(
            restored.take_due(new_due).unwrap().center.unwrap().first.id,
            selected
        );
        assert!(restored.take_due(new_due).unwrap().center.is_none());
        restored.take_due(new_due + 2 * hour).unwrap();
        assert_eq!(restored.next_alarm().unwrap(), Some(new_due + 3 * hour));
    }

    #[test]
    fn legacy_series_keeps_an_earlier_exception_and_a_skipped_period() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.sqlite3");
        let mut s = Store::open(&path).unwrap();
        let start = 2_400_000_000_000;
        let hour = 3_600_000;
        s.change(
            serde_json::from_value(serde_json::json!({
                "kind":"create","id":"earlier","title":"喝水","due":start,"hourly":true
            }))
            .unwrap(),
            start - 1,
        )
        .unwrap();
        // Push an earlier occurrence beyond the chosen one.
        s.change(
            Change::Edit {
                id: "earlier".into(),
                title: "单次例外".into(),
                due: start + 8 * hour,
                centered: None,
                manual: None,
            },
            start - 1,
        )
        .unwrap();
        let selected = head(&s);
        s.take_due(start + hour).unwrap();
        s.change(Change::Skip { id: head(&s) }, start + hour)
            .unwrap();
        s.0.execute_batch("ALTER TABLE reminders DROP COLUMN slot; PRAGMA user_version=6")
            .unwrap();
        drop(s);

        let mut migrated = Store::open(&path).unwrap();
        let due = start + hour + 600_000;
        migrated
            .change(
                Change::Reschedule {
                    id: selected,
                    expected_due: start + hour,
                    due,
                },
                start + hour,
            )
            .unwrap();
        assert_eq!(migrated.next_alarm().unwrap(), Some(due));
        migrated.take_due(due).unwrap();
        assert_eq!(migrated.next_alarm().unwrap(), Some(due + 2 * hour));
        let earlier: i64 = migrated
            .0
            .query_row("SELECT due FROM reminders WHERE id='earlier'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(earlier, start + 8 * hour);
    }

    #[test]
    fn changing_the_time_in_a_short_month_keeps_the_month_end_rule() {
        let local = |t: &str| crate::recurrence::resolve(t.parse().unwrap()).unwrap();
        let jan = local("2040-01-31T09:00:00");
        let feb = local("2040-02-29T09:00:00");
        let mut s = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        s.change(
            serde_json::from_value(serde_json::json!({
                "kind":"create","id":"monthly","title":"月末","due":jan,"monthly":true
            }))
            .unwrap(),
            jan - 1,
        )
        .unwrap();
        s.take_due(jan).unwrap();
        let change = |due| Change::Reschedule {
            id: head(&s),
            expected_due: feb,
            due,
        };
        let invalid = change(local("2040-02-28T16:00:00"));
        let valid = change(local("2040-02-29T16:00:00"));
        assert!(s.change(invalid, jan).is_err());
        s.change(valid, jan).unwrap();
        assert!(s.take_due(feb).unwrap().center.is_none());
        s.take_due(local("2040-02-29T16:00:00")).unwrap();
        assert_eq!(s.next_alarm().unwrap(), Some(local("2040-03-31T16:00:00")));
    }
}
